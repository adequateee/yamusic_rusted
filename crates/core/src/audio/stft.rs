//! Стерео STFT / iSTFT на базе `realfft` для `HTDemucs` (`n_fft = 4096`, `hop = 1024`,
//! периодическое окно Ханна, `center = true`, `normalized = true`, Demucs-паддинг `1536` / `T = 336`).

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::f32::consts::TAU;
use std::sync::Arc;

pub const N_FFT: usize = 4096;
pub const HOP_LENGTH: usize = 1024;
pub const N_BINS_FULL: usize = N_FFT / 2 + 1; // 2049
pub const N_BINS_MODEL: usize = N_FFT / 2; // 2048 (верхний бин отбрасывается)
pub const CENTER_PAD: usize = N_FFT / 2; // 2048

/// Фиксированный сегмент HTDemucs (7.8 с при 44.1 кГц).
pub const CHUNK_SAMPLES: usize = 343_980;
pub const DEMUCS_LE: usize = CHUNK_SAMPLES.div_ceil(HOP_LENGTH); // 336
pub const DEMUCS_PAD: usize = 1536; // (N_FFT / 4) * 3 / 2
pub const DEMUCS_PAD_RIGHT: usize = DEMUCS_PAD + DEMUCS_LE * HOP_LENGTH - CHUNK_SAMPLES; // 1620
pub const DEMUCS_FRAME_TRIM: usize = 2;
pub const DEMUCS_FRAMES: usize = DEMUCS_LE; // 336

/// Периодическое окно Ханна (`torch.hann_window(n, periodic=True)`).
pub fn hann_window_periodic(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 * (1.0 - (TAU * i as f32 / n as f32).cos())).collect()
}

/// Reflect-паддинг `pad_left` слева и `pad_right` справа (`torch.nn.functional.pad(..., mode='reflect')`).
pub fn reflect_pad_asym(signal: &[f32], pad_left: usize, pad_right: usize, out: &mut Vec<f32>) {
    let n = signal.len();
    out.clear();
    out.reserve(n + pad_left + pad_right);
    if n == 0 {
        out.resize(pad_left + pad_right, 0.0);
        return;
    }
    if n == 1 {
        out.resize(1 + pad_left + pad_right, signal[0]);
        return;
    }
    let reflect_idx = |mut idx: isize| -> usize {
        let max = (n - 1) as isize;
        while idx < 0 || idx > max {
            if idx < 0 {
                idx = -idx;
            }
            if idx > max {
                idx = 2 * max - idx;
            }
        }
        idx as usize
    };
    for i in 0..pad_left {
        out.push(signal[reflect_idx((pad_left - i) as isize)]);
    }
    out.extend_from_slice(signal);
    for i in 0..pad_right {
        out.push(signal[reflect_idx((n as isize) - 2 - (i as isize))]);
    }
}

/// Переиспользуемый процессор STFT/iSTFT для HTDemucs.
pub struct DemucsStft {
    r2c: Arc<dyn RealToComplex<f32>>,
    c2r: Arc<dyn ComplexToReal<f32>>,
    window: Vec<f32>,
    inv_win_sum: Vec<f32>,
    demucs_padded: Vec<f32>,
    center_padded: Vec<f32>,
    time_buf: Vec<f32>,
    freq_buf: Vec<Complex<f32>>,
    accum: Vec<f32>,
    scratch_fwd: Vec<Complex<f32>>,
    scratch_inv: Vec<Complex<f32>>,
}

impl Default for DemucsStft {
    fn default() -> Self {
        Self::new()
    }
}

impl DemucsStft {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let r2c = planner.plan_fft_forward(N_FFT);
        let c2r = planner.plan_fft_inverse(N_FFT);
        let scratch_fwd = r2c.make_scratch_vec();
        let scratch_inv = c2r.make_scratch_vec();
        let window = hann_window_periodic(N_FFT);
        let padded_frames = DEMUCS_FRAMES + 2 * DEMUCS_FRAME_TRIM;
        let full_len = (padded_frames - 1) * HOP_LENGTH + N_FFT;
        let mut win_sum = vec![0.0f32; full_len];
        for frame in 0..padded_frames {
            let start = frame * HOP_LENGTH;
            for k in 0..N_FFT {
                let w = window[k];
                win_sum[start + k] += w * w;
            }
        }
        let inv_win_sum: Vec<f32> = win_sum
            .into_iter()
            .map(|d| if d > 1e-8 { 1.0 / d } else { 0.0 })
            .collect();
        Self {
            r2c,
            c2r,
            window,
            inv_win_sum,
            demucs_padded: Vec::with_capacity(CHUNK_SAMPLES + DEMUCS_PAD + DEMUCS_PAD_RIGHT),
            center_padded: Vec::with_capacity(CHUNK_SAMPLES + DEMUCS_PAD + DEMUCS_PAD_RIGHT + 2 * CENTER_PAD),
            time_buf: vec![0.0; N_FFT],
            freq_buf: vec![Complex::new(0.0, 0.0); N_BINS_FULL],
            accum: vec![0.0; full_len],
            scratch_fwd,
            scratch_inv,
        }
    }

    /// Прямое STFT по спецификации HTDemucs (`demucs-next`):
    /// reflect-паддинг `(1536, 1620)`, затем centered normalized STFT (`n_fft=4096, hop=1024`),
    /// отбрасывается верхний бин (`2049 -> 2048`), берутся кадры `2 .. 2 + 336`.
    /// Возвращает `(spec_real, spec_imag)` в плоском layout `[2, 2048, 336]`.
    pub fn stft_stereo(&mut self, left: &[f32], right: &[f32]) -> (Vec<f32>, Vec<f32>) {
        debug_assert_eq!(left.len(), CHUNK_SAMPLES);
        debug_assert_eq!(right.len(), CHUNK_SAMPLES);

        let inv_sqrt_n = 1.0 / (N_FFT as f32).sqrt(); // normalized = true -> / 64.0
        let ch_stride = N_BINS_MODEL * DEMUCS_FRAMES;
        let mut real = vec![0.0f32; 2 * ch_stride];
        let mut imag = vec![0.0f32; 2 * ch_stride];

        for (ch, channel) in [left, right].into_iter().enumerate() {
            reflect_pad_asym(channel, DEMUCS_PAD, DEMUCS_PAD_RIGHT, &mut self.demucs_padded);
            reflect_pad_asym(&self.demucs_padded, CENTER_PAD, CENTER_PAD, &mut self.center_padded);

            let ch_offset = ch * ch_stride;
            for t in 0..DEMUCS_FRAMES {
                let raw_frame = t + DEMUCS_FRAME_TRIM;
                let start = raw_frame * HOP_LENGTH;
                for k in 0..N_FFT {
                    self.time_buf[k] = self.center_padded[start + k] * self.window[k];
                }
                self.r2c
                    .process_with_scratch(&mut self.time_buf, &mut self.freq_buf, &mut self.scratch_fwd)
                    .expect("realfft forward");
                for (bin, &val) in self.freq_buf.iter().enumerate().take(N_BINS_MODEL) {
                    let idx = ch_offset + bin * DEMUCS_FRAMES + t;
                    real[idx] = val.re * inv_sqrt_n;
                    imag[idx] = val.im * inv_sqrt_n;
                }
            }
        }
        (real, imag)
    }

    /// Обратное iSTFT по спецификации HTDemucs (`HTDemucs._ispec`):
    /// восстанавливает нулевой верхний бин `2048`, добавляет по 2 нулевых кадра слева/справа (`336 -> 340`),
    /// выполняет centered normalized Hann iSTFT длины `347_136`, и вырезает `[1536 .. 1536 + 343_980]`.
    pub fn istft_stereo(&mut self, spec_real: &[f32], spec_imag: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let ch_stride = N_BINS_MODEL * DEMUCS_FRAMES;
        debug_assert!(spec_real.len() >= 2 * ch_stride);
        debug_assert!(spec_imag.len() >= 2 * ch_stride);

        // realfft inverse ненормированный -> / N_FFT; torch.istft(normalized=True) умножает на sqrt(N_FFT)
        // итоговый множитель: sqrt(N_FFT) / N_FFT = 1 / sqrt(N_FFT) = 1 / 64.0
        let scale = 1.0 / (N_FFT as f32).sqrt();
        let mut out_channels = [Vec::new(), Vec::new()];
        let slice_start = CENTER_PAD + DEMUCS_PAD;

        for (ch, out_ch) in out_channels.iter_mut().enumerate() {
            self.accum.fill(0.0);
            let ch_offset = ch * ch_stride;
            for t in 0..DEMUCS_FRAMES {
                for (bin, slot) in self.freq_buf.iter_mut().enumerate().take(N_BINS_MODEL) {
                    let idx = ch_offset + bin * DEMUCS_FRAMES + t;
                    *slot = Complex::new(spec_real[idx], spec_imag[idx]);
                }
                self.freq_buf[0].im = 0.0;
                self.freq_buf[N_BINS_MODEL] = Complex::new(0.0, 0.0); // верхний бин = 0
                self.c2r
                    .process_with_scratch(&mut self.freq_buf, &mut self.time_buf, &mut self.scratch_inv)
                    .expect("realfft inverse");
                let frame = t + DEMUCS_FRAME_TRIM;
                let start = frame * HOP_LENGTH;
                for k in 0..N_FFT {
                    self.accum[start + k] += self.time_buf[k] * scale * self.window[k];
                }
            }
            let mut out = vec![0.0f32; CHUNK_SAMPLES];
            for (i, dst) in out.iter_mut().enumerate() {
                let pos = slice_start + i;
                *dst = self.accum[pos] * self.inv_win_sum[pos];
            }
            *out_ch = out;
        }
        let [left, right] = out_channels;
        (left, right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflect_pad_matches_pytorch() {
        let mut out = Vec::new();
        reflect_pad_asym(&[1.0, 2.0, 3.0, 4.0], 2, 2, &mut out);
        assert_eq!(out, vec![3.0, 2.0, 1.0, 2.0, 3.0, 4.0, 3.0, 2.0]);
    }

    #[test]
    fn demucs_stft_istft_roundtrip_sine() {
        let mut proc = DemucsStft::new();
        let mut left = Vec::with_capacity(CHUNK_SAMPLES);
        let mut right = Vec::with_capacity(CHUNK_SAMPLES);
        for i in 0..CHUNK_SAMPLES {
            let s1 = (TAU * 440.0 * i as f32 / 44_100.0).sin() * 0.7;
            let s2 = (TAU * 1000.0 * i as f32 / 44_100.0).cos() * 0.5;
            left.push(s1);
            right.push(s2);
        }

        let (re, im) = proc.stft_stereo(&left, &right);
        assert_eq!(re.len(), 2 * N_BINS_MODEL * DEMUCS_FRAMES);
        assert_eq!(im.len(), 2 * N_BINS_MODEL * DEMUCS_FRAMES);

        let (rec_l, rec_r) = proc.istft_stereo(&re, &im);
        assert_eq!(rec_l.len(), CHUNK_SAMPLES);
        assert_eq!(rec_r.len(), CHUNK_SAMPLES);

        let rms = |a: &[f32], b: &[f32]| -> f32 {
            let sum: f64 = a.iter().zip(b).map(|(&x, &y)| ((x - y) as f64).powi(2)).sum();
            (sum / a.len() as f64).sqrt() as f32
        };
        // Внутренняя область (вне зоны обрезанных 2 крайних кадров STFT) восстанавливается с точностью < 1e-5.
        let margin = 2048;
        let err_l = rms(&left[margin..CHUNK_SAMPLES - margin], &rec_l[margin..CHUNK_SAMPLES - margin]);
        let err_r = rms(&right[margin..CHUNK_SAMPLES - margin], &rec_r[margin..CHUNK_SAMPLES - margin]);
        assert!(err_l < 1e-5, "left interior RMS error too high: {err_l}");
        assert!(err_r < 1e-5, "right interior RMS error too high: {err_r}");
    }
}
