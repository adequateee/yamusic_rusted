//! Буферы 6 стемов (`i16` + общий `peak_scale`) и живой микшер `StemMixerSource`.

use super::STEM_SAMPLE_RATE;
use crate::audio::stem_types::STEM_COUNT;
use crate::config::log;
use rodio::source::SeekError;
use rodio::Source;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Буферы стемов (i16 + единый peak_scale) и живой микшер
// ---------------------------------------------------------------------------

/// Шесть стерео-стемов (44.1 кГц) в `i16` с общим коэффициентом `peak_scale >= 1.0`,
/// чтобы не клиппировать отдельные стемы с пиками > 1.0 и экономить вдвое память.
pub struct StemBuffers {
    /// Стерео-сэмплы `[L0, R0, L1, R1, ...]` в UI-порядке (`StemKind::ALL`).
    pub stems: [Vec<i16>; STEM_COUNT],
    pub peak_scale: f32,
    pub frames: usize,
}

impl StemBuffers {
    /// Квантование 6 стерео-буферов `f32` (interleaved `[L, R, ...]`) в `i16` с общим `peak_scale`.
    pub fn from_f32_stems(stems_f32: [Vec<f32>; STEM_COUNT], frames: usize) -> Self {
        let mut peak = 1.0f32;
        let mut stem_peaks = [0.0f32; STEM_COUNT];
        for (idx, stem) in stems_f32.iter().enumerate() {
            let mut sp = 0.0f32;
            for &s in stem {
                let a = s.abs();
                if a.is_finite() && a > sp {
                    sp = a;
                }
            }
            stem_peaks[idx] = sp;
            if sp > peak {
                peak = sp;
            }
        }
        // Защита от единичного аномального выброса, чтобы не сжать весь трек в шум квантования.
        let peak_scale = peak.clamp(1.0, 4.0);
        log(format!(
            "stems peaks: vocals={:.3} drums={:.3} bass={:.3} guitar={:.3} piano={:.3} other={:.3} (peak_scale={:.3})",
            stem_peaks[0], stem_peaks[1], stem_peaks[2], stem_peaks[3], stem_peaks[4], stem_peaks[5], peak_scale
        ));
        let inv_peak = 32767.0 / peak_scale;
        let stems = stems_f32.map(|v| {
            v.into_iter()
                .map(|s| {
                    let scaled = if s.is_finite() { s * inv_peak } else { 0.0 };
                    scaled.clamp(-32767.0, 32767.0).round() as i16
                })
                .collect::<Vec<i16>>()
        });
        Self { stems, peak_scale, frames }
    }
}

/// Потокобезопасные целевые громкости 6 стемов для живого микшера.
pub struct StemGains([AtomicU32; STEM_COUNT]);

impl Default for StemGains {
    fn default() -> Self {
        Self::new()
    }
}

impl StemGains {
    pub fn new() -> Self {
        Self(std::array::from_fn(|_| AtomicU32::new(1.0f32.to_bits())))
    }

    pub fn set_all(&self, gains: [f32; STEM_COUNT]) {
        for (slot, val) in self.0.iter().zip(gains) {
            slot.store(val.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        }
    }

    pub fn load_all(&self) -> [f32; STEM_COUNT] {
        std::array::from_fn(|i| f32::from_bits(self.0[i].load(Ordering::Relaxed)))
    }
}

/// Мягкий лимитер с высоким порогом (`knee = 0.98`), не поджимающий чистый сигнал до 0.98.
#[inline]
fn soft_limit(x: f32) -> f32 {
    const KNEE: f32 = 0.98;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        let head = 1.0 - KNEE;
        let limited = KNEE + head * ((a - KNEE) / head).tanh();
        x.signum() * limited
    }
}

/// Источник `rodio::Source`, микширующий 6 стемов в реальном времени с de-zipper рампой (~15 мс).
pub struct StemMixerSource {
    buffers: Arc<StemBuffers>,
    gains: Arc<StemGains>,
    frame: usize,
    right_ch: bool,
    current_gains: [f32; STEM_COUNT],
    ramp_step: f32,
    cached_right: f32,
}

impl StemMixerSource {
    pub fn new(buffers: Arc<StemBuffers>, gains: Arc<StemGains>) -> Self {
        let current_gains = gains.load_all();
        // Рампа ~15 мс (≈661 кадр при 44.1 кГц) устраняет щелчки при M/S и движении ползунков.
        let ramp_step = 1.0 / (0.015 * STEM_SAMPLE_RATE as f32);
        Self {
            buffers,
            gains,
            frame: 0,
            right_ch: false,
            current_gains,
            ramp_step,
            cached_right: 0.0,
        }
    }
}

impl Iterator for StemMixerSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.right_ch {
            self.right_ch = false;
            return Some(self.cached_right);
        }
        if self.frame >= self.buffers.frames {
            return None;
        }
        let target = self.gains.load_all();
        let step = self.ramp_step;
        for i in 0..STEM_COUNT {
            let diff = target[i] - self.current_gains[i];
            if diff.abs() <= step {
                self.current_gains[i] = target[i];
            } else {
                self.current_gains[i] += diff.signum() * step;
            }
        }
        let idx = self.frame * 2;
        let scale = self.buffers.peak_scale / 32767.0;
        let mut sum_l = 0.0f32;
        let mut sum_r = 0.0f32;
        for s in 0..STEM_COUNT {
            let g = self.current_gains[s];
            if g > 0.0 {
                let stem = &self.buffers.stems[s];
                sum_l += stem[idx] as f32 * g;
                sum_r += stem[idx + 1] as f32 * g;
            }
        }
        self.frame += 1;
        self.right_ch = true;
        self.cached_right = soft_limit(sum_r * scale);
        Some(soft_limit(sum_l * scale))
    }
}

impl Source for StemMixerSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        2
    }

    fn sample_rate(&self) -> u32 {
        STEM_SAMPLE_RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(self.buffers.frames as f64 / STEM_SAMPLE_RATE as f64))
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let target = (pos.as_secs_f64() * STEM_SAMPLE_RATE as f64).round() as usize;
        self.frame = target.min(self.buffers.frames);
        self.right_ch = false;
        self.current_gains = self.gains.load_all();
        Ok(())
    }
}
