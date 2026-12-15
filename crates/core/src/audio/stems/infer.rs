//! Инициализация ONNX Runtime, декодирование трека в 44.1 кГц и сегментный инференс HTDemucs 6s.

use super::download::hex_sha256_file;
use super::mixer::StemBuffers;
use super::{is_installed, stems_dir, MODEL_FILE, ORT_ASSETS, STEM_SAMPLE_RATE};
use crate::audio::ahead::Resampler;
use crate::audio::decode::Decoded;
use crate::audio::stem_types::{StemKind, StemProvider, MAX_STEM_FRAMES, STEM_COUNT};
use crate::audio::stft::{DemucsStft, CHUNK_SAMPLES, DEMUCS_FRAMES, N_BINS_MODEL};
use crate::audio::stream::Buf;
use crate::config::log;
use rodio::Source;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

// ---------------------------------------------------------------------------
// Инициализация ORT и инференс BS-RoFormer-SW
// ---------------------------------------------------------------------------

pub(super) static ORT_ENV: OnceLock<ort::environment::Environment> = OnceLock::new();
static ORT_INIT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static DML_FAILED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
pub(super) static PRELOADED_DLLS: OnceLock<Vec<libloading::Library>> = OnceLock::new();

fn verify_ort_assets(dir: &Path) -> Result<(), String> {
    let never = AtomicBool::new(false);
    for asset in ORT_ASSETS {
        let path = dir.join(asset.file_name);
        let got = hex_sha256_file(&path, &never)?;
        if got != asset.sha256 {
            return Err(format!("не совпал SHA-256 для {}", asset.file_name));
        }
    }
    Ok(())
}

fn ensure_ort_env() -> Result<&'static ort::environment::Environment, String> {
    if let Some(env) = ORT_ENV.get() {
        return Ok(env);
    }
    let _init_guard = ORT_INIT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(env) = ORT_ENV.get() {
        return Ok(env);
    }
    let dir = stems_dir();
    verify_ort_assets(&dir)?;
    #[cfg(windows)]
    {
        if PRELOADED_DLLS.get().is_none() {
            let mut libs = Vec::new();
            for name in ["DirectML.dll", "onnxruntime_providers_shared.dll"] {
                let path = dir.join(name);
                let lib = unsafe { libloading::Library::new(&path) }
                    .map_err(|e| format!("не удалось загрузить {name}: {e}"))?;
                libs.push(lib);
            }
            let _ = PRELOADED_DLLS.set(libs);
        }
        let dylib = dir.join("onnxruntime.dll");
        let env = ort::init_from(&dylib)
            .map_err(|e| format!("инициализация ONNX Runtime: {e}"))?
            .with_name("yamusic_stems")
            .build()
            .map_err(|e| format!("среда ONNX Runtime: {e}"))?;
        let _ = ORT_ENV.set(env);
    }
    #[cfg(not(windows))]
    {
        let dylib = dir.join("libonnxruntime.so");
        let env = ort::init_from(&dylib)
            .map_err(|e| format!("инициализация ONNX Runtime: {e}"))?
            .with_name("yamusic_stems")
            .build()
            .map_err(|e| format!("среда ONNX Runtime: {e}"))?;
        let _ = ORT_ENV.set(env);
    }
    ORT_ENV.get().ok_or_else(|| "не удалось инициализировать ONNX Runtime".into())
}

fn create_cpu_session(model_path: &Path) -> Result<ort::session::Session, String> {
    let env = ensure_ort_env()?;
    let build_cpu = || -> ort::Result<ort::session::Session> {
        let mut builder = ort::session::Session::builder(env)?;
        builder = builder.with_memory_pattern(true)?;
        builder.commit_from_file(model_path)
    };
    build_cpu().map_err(|e| format!("загрузка модели ONNX (CPU): {e}"))
}

pub(super) fn create_session(model_path: &Path) -> Result<(ort::session::Session, StemProvider), String> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    if !DML_FAILED.load(Ordering::Relaxed) {
        use ort::ep::directml::{DeviceFilter, PerformancePreference};
        let env = ensure_ort_env()?;
        let try_dml = || -> ort::Result<ort::session::Session> {
            let mut builder = ort::session::Session::builder(env)?;
            builder = builder.with_memory_pattern(false)?;
            builder = builder.with_parallel_execution(false)?;
            let dml = ort::ep::DirectML::default()
                .with_performance_preference(PerformancePreference::HighPerformance)
                .with_device_filter(DeviceFilter::Gpu)
                .build()
                .error_on_failure();
            builder = builder.with_execution_providers([dml])?;
            builder.commit_from_file(model_path)
        };
        match try_dml() {
            Ok(session) => return Ok((session, StemProvider::DirectMl)),
            Err(e) => {
                DML_FAILED.store(true, Ordering::Relaxed);
                log(format!("stems: DirectML недоступен ({e}), откат на CPU"));
            }
        }
    }
    let session = create_cpu_session(model_path)?;
    Ok((session, StemProvider::Cpu))
}

/// Простая обёртка для сведения >2 каналов в стерео до ресемплинга.
struct DownmixStereo<S> {
    inner: S,
    in_channels: usize,
    sample_rate: u32,
    pending_r: Option<f32>,
}

impl<S: Source<Item = f32>> Iterator for DownmixStereo<S> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.pending_r.take() {
            return Some(r);
        }
        let l = self.inner.next()?;
        let r = self.inner.next().unwrap_or(l);
        // Для 5.1/7.1 добавляем центр и тыл поровну с нормировкой.
        let mut extra = 0.0f32;
        for _ in 2..self.in_channels {
            extra += self.inner.next().unwrap_or(0.0);
        }
        let norm = if self.in_channels > 2 {
            1.0 / (1.0 + 0.5 * (self.in_channels - 2) as f32)
        } else {
            1.0
        };
        let extra_half = extra * 0.5;
        self.pending_r = Some((r + extra_half) * norm);
        Some((l + extra_half) * norm)
    }
}

impl<S: Source<Item = f32>> Source for DownmixStereo<S> {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
}

/// Декодирует `Buf` в стерео 44.1 кГц `(left, right)`, проверяя `cancel` каждые 4096 кадров
/// и лимит `MAX_STEM_FRAMES`.
fn decode_to_stereo_44k(
    buf: &Arc<Buf>,
    cancel: &Arc<AtomicBool>,
    mut on_progress: impl FnMut(&str, usize, usize, f32),
) -> Result<(Vec<f32>, Vec<f32>), String> {
    // 1. Если трек ещё качается — отслеживаем прогресс загрузки.
    while !buf.done() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Отменено".into());
        }
        if let Some(e) = buf.error() {
            return Err(format!("ошибка загрузки трека: {e}"));
        }
        let (have, total, _) = buf.progress();
        let frac = total.filter(|&t| t > 0).map(|t| (have as f32 / t as f32).clamp(0.0, 1.0)).unwrap_or(0.0);
        on_progress("Загрузка трека…", 0, 0, frac * 0.05);
        std::thread::sleep(Duration::from_millis(50));
    }
    if let Some(e) = buf.error() {
        return Err(format!("ошибка загрузки трека: {e}"));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Отменено".into());
    }

    // 2. Декодирование и ресемплинг в 44.1 кГц.
    on_progress("Декодирование…", 0, 0, 0.08);
    let reader = buf.reader_with_cancel(cancel.clone());
    let dec = Decoded::open(reader).map_err(|e| format!("декодирование: {e}"))?;
    let ch = dec.channels();
    let sr = dec.sample_rate();

    let mut left = Vec::new();
    let mut right = Vec::new();

    if ch <= 1 {
        // Моно: ресемплим 1 канал (вдвое быстрее), затем дублируем в стерео.
        let resampled = Resampler::new(dec, STEM_SAMPLE_RATE);
        let mut frames = 0usize;
        for s in resampled {
            left.push(s);
            frames += 1;
            if frames & 4095 == 0 {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Отменено".into());
                }
                if frames > MAX_STEM_FRAMES {
                    return Err("Трек длиннее 15 минут не поддерживается".into());
                }
            }
        }
        right = left.clone();
    } else if ch == 2 {
        let mut resampled = Resampler::new(dec, STEM_SAMPLE_RATE);
        let mut frames = 0usize;
        while let Some(l) = resampled.next() {
            let r = resampled.next().unwrap_or(l);
            left.push(l);
            right.push(r);
            frames += 1;
            if frames & 4095 == 0 {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Отменено".into());
                }
                if frames > MAX_STEM_FRAMES {
                    return Err("Трек длиннее 15 минут не поддерживается".into());
                }
            }
        }
    } else {
        let down = DownmixStereo {
            inner: dec,
            in_channels: ch as usize,
            sample_rate: sr,
            pending_r: None,
        };
        let mut resampled = Resampler::new(down, STEM_SAMPLE_RATE);
        let mut frames = 0usize;
        while let Some(l) = resampled.next() {
            let r = resampled.next().unwrap_or(l);
            left.push(l);
            right.push(r);
            frames += 1;
            if frames & 4095 == 0 {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Отменено".into());
                }
                if frames > MAX_STEM_FRAMES {
                    return Err("Трек длиннее 15 минут не поддерживается".into());
                }
            }
        }
    }

    if left.is_empty() {
        return Err("пустой аудиотрек".into());
    }
    Ok((left, right))
}

/// Вычисляет стартовые позиции сегментов длины `CHUNK_SAMPLES` с заданным `step`.
pub(crate) fn compute_segments(total_frames: usize, step: usize) -> Vec<usize> {
    if total_frames <= CHUNK_SAMPLES {
        return vec![0];
    }
    let mut starts = Vec::new();
    let mut pos = 0usize;
    while pos + CHUNK_SAMPLES < total_frames {
        starts.push(pos);
        pos += step;
    }
    starts.push(pos);
    starts
}

/// Склеивает один сегмент `[seg_start .. seg_start + seg_len]` в выходной буфер `out` (interleaved stereo)
/// с линейным кроссфейдом на зонах перекрытия и без краевых провалов на первом/последнем чанке.
#[allow(clippy::too_many_arguments)]
pub(crate) fn overlap_add_segment(
    out_interleaved: &mut [f32],
    seg_left: &[f32],
    seg_right: &[f32],
    seg_idx: usize,
    num_segments: usize,
    seg_start: usize,
    overlap: usize,
    total_frames: usize,
) {
    let seg_len = CHUNK_SAMPLES.min(total_frames.saturating_sub(seg_start));
    let has_fade_in = seg_idx > 0 && overlap > 0;
    let has_fade_out = seg_idx + 1 < num_segments && overlap > 0;
    let fade_out_start = CHUNK_SAMPLES.saturating_sub(overlap);

    for i in 0..seg_len {
        let mut w = 1.0f32;
        if has_fade_in && i < overlap {
            w = i as f32 / overlap as f32;
        }
        if has_fade_out && i >= fade_out_start {
            let out_w = 1.0 - (i - fade_out_start) as f32 / overlap as f32;
            w = w.min(out_w);
        }
        let dst = (seg_start + i) * 2;
        out_interleaved[dst] += seg_left[i] * w;
        out_interleaved[dst + 1] += seg_right[i] * w;
    }
}

/// Нормализация всего трека по спецификации HTDemucs:
/// `mean` и несмещённое `std` считаются по канальному среднему `0.5 * (L + R)`.
pub(super) fn compute_track_norm(left: &[f32], right: &[f32]) -> (f32, f32) {
    let n = left.len();
    if n == 0 {
        return (0.0, 1.0);
    }
    let sum: f64 = left
        .iter()
        .zip(right)
        .map(|(&l, &r)| 0.5 * (l as f64 + r as f64))
        .sum();
    let mean = sum / n as f64;
    let var_sum: f64 = left
        .iter()
        .zip(right)
        .map(|(&l, &r)| {
            let d = 0.5 * (l as f64 + r as f64) - mean;
            d * d
        })
        .sum();
    let denom = if n > 1 { (n - 1) as f64 } else { 1.0 };
    let std = (var_sum / denom).sqrt() as f32;
    (mean as f32, std)
}

/// Выполняет полное разделение `Buf` на 6 стемов (`HTDemucs 6s` от `demucs-next`).
pub fn extract_stems(
    buf: &Arc<Buf>,
    cancel: &Arc<AtomicBool>,
    mut on_progress: impl FnMut(&str, usize, usize, f32),
) -> Result<(Arc<StemBuffers>, StemProvider), String> {
    if !is_installed() {
        return Err("Модель стемов не установлена".into());
    }
    let (mut left, mut right) = decode_to_stereo_44k(buf, cancel, &mut on_progress)?;
    let total_frames = left.len();
    if cancel.load(Ordering::Relaxed) {
        return Err("Отменено".into());
    }

    // Внешняя нормализация всего трека (external_normalization = true для HTDemucs).
    let (norm_mean, norm_std) = compute_track_norm(&left, &right);
    let norm_scale = 1e-5f32 + norm_std;
    let inv_norm = 1.0 / norm_scale;
    for i in 0..total_frames {
        left[i] = (left[i] - norm_mean) * inv_norm;
        right[i] = (right[i] - norm_mean) * inv_norm;
    }

    on_progress("Загрузка модели…", 0, 0, 0.10);
    let model_path = stems_dir().join(MODEL_FILE);
    let (mut session, mut provider) = create_session(&model_path)?;

    let overlap = CHUNK_SAMPLES / 4; // 25% перекрытие (85_995)
    let step = CHUNK_SAMPLES - overlap; // 257_985
    let segments = compute_segments(total_frames, step);
    let num_segments = segments.len();

    let mut stft = DemucsStft::new();
    let mut istft_pool: [DemucsStft; STEM_COUNT] = std::array::from_fn(|_| DemucsStft::new());
    let mut chunk_l = vec![0.0f32; CHUNK_SAMPLES];
    let mut chunk_r = vec![0.0f32; CHUNK_SAMPLES];
    let mut audio_buf = vec![0.0f32; 2 * CHUNK_SAMPLES];
    let mut out_stems: [Vec<f32>; STEM_COUNT] =
        std::array::from_fn(|_| vec![0.0f32; total_frames * 2]);

    let spec_stem_stride = 2 * N_BINS_MODEL * DEMUCS_FRAMES;
    let wave_stem_stride = 2 * CHUNK_SAMPLES;
    let audio_shape = [1usize, 2, CHUNK_SAMPLES];
    let spec_shape = [1usize, 2, N_BINS_MODEL, DEMUCS_FRAMES];

    let process_outputs = |outputs: ort::session::SessionOutputs<'_>,
                           istft_pool: &mut [DemucsStft; STEM_COUNT],
                           out_stems: &mut [Vec<f32>; STEM_COUNT],
                           seg_idx: usize,
                           seg_start: usize|
     -> Result<(), String> {
        let (_, out_re) = outputs["out_spec_real"]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("выход out_spec_real: {e}"))?;
        let (_, out_im) = outputs["out_spec_imag"]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("выход out_spec_imag: {e}"))?;
        let (_, out_wave) = outputs["out_wave"]
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("выход out_wave: {e}"))?;
        if out_re.len() < STEM_COUNT * spec_stem_stride
            || out_im.len() < STEM_COUNT * spec_stem_stride
            || out_wave.len() < STEM_COUNT * wave_stem_stride
        {
            return Err("неожиданный размер выходного тензора модели".into());
        }
        std::thread::scope(|scope| {
            for (ui_idx, (proc, out_buf)) in istft_pool.iter_mut().zip(out_stems.iter_mut()).enumerate() {
                scope.spawn(move || {
                    let kind = StemKind::from_ui_index(ui_idx).unwrap();
                    let m = kind.model_index();
                    let s_off = m * spec_stem_stride;
                    let w_off = m * wave_stem_stride;
                    let (mut s_l, mut s_r) = proc.istft_stereo(
                        &out_re[s_off..s_off + spec_stem_stride],
                        &out_im[s_off..s_off + spec_stem_stride],
                    );
                    let w_l = &out_wave[w_off..w_off + CHUNK_SAMPLES];
                    let w_r = &out_wave[w_off + CHUNK_SAMPLES..w_off + 2 * CHUNK_SAMPLES];
                    for k in 0..CHUNK_SAMPLES {
                        s_l[k] = (s_l[k] + w_l[k]) * norm_scale + norm_mean;
                        s_r[k] = (s_r[k] + w_r[k]) * norm_scale + norm_mean;
                    }
                    overlap_add_segment(
                        out_buf,
                        &s_l,
                        &s_r,
                        seg_idx,
                        num_segments,
                        seg_start,
                        overlap,
                        total_frames,
                    );
                });
            }
        });
        Ok(())
    };

    for (seg_idx, &seg_start) in segments.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Отменено".into());
        }
        on_progress(
            "Разделение",
            seg_idx,
            num_segments,
            0.10 + 0.88 * (seg_idx as f32 / num_segments.max(1) as f32),
        );

        let copy_len = CHUNK_SAMPLES.min(total_frames - seg_start);
        chunk_l[..copy_len].copy_from_slice(&left[seg_start..seg_start + copy_len]);
        chunk_r[..copy_len].copy_from_slice(&right[seg_start..seg_start + copy_len]);
        if copy_len < CHUNK_SAMPLES {
            chunk_l[copy_len..].fill(0.0);
            chunk_r[copy_len..].fill(0.0);
        }
        audio_buf[..CHUNK_SAMPLES].copy_from_slice(&chunk_l);
        audio_buf[CHUNK_SAMPLES..].copy_from_slice(&chunk_r);

        let (spec_re, spec_im) = stft.stft_stereo(&chunk_l, &chunk_r);

        let mut need_cpu_fallback = None;
        {
            let in_audio = ort::value::TensorRef::from_array_view((audio_shape, audio_buf.as_slice()))
                .map_err(|e| format!("тензор audio: {e}"))?;
            let in_re = ort::value::TensorRef::from_array_view((spec_shape, spec_re.as_slice()))
                .map_err(|e| format!("тензор spec_real: {e}"))?;
            let in_im = ort::value::TensorRef::from_array_view((spec_shape, spec_im.as_slice()))
                .map_err(|e| format!("тензор spec_imag: {e}"))?;
            match session.run(ort::inputs![
                "audio" => in_audio,
                "spec_real" => in_re,
                "spec_imag" => in_im
            ]) {
                Ok(outputs) => {
                    process_outputs(outputs, &mut istft_pool, &mut out_stems, seg_idx, seg_start)?;
                }
                Err(e) if provider == StemProvider::DirectMl => {
                    need_cpu_fallback = Some(e.to_string());
                }
                Err(e) => return Err(format!("инференс ONNX: {e}")),
            }
        }
        if let Some(err_msg) = need_cpu_fallback {
            DML_FAILED.store(true, Ordering::Relaxed);
            log(format!("stems: DirectML сбой на инференсе ({err_msg}), откат на CPU"));
            drop(session);
            if cancel.load(Ordering::Relaxed) {
                return Err("Отменено".into());
            }
            on_progress(
                "Переключение на CPU…",
                seg_idx,
                num_segments,
                0.10 + 0.88 * (seg_idx as f32 / num_segments.max(1) as f32),
            );
            session = create_cpu_session(&model_path)?;
            provider = StemProvider::Cpu;
            let in_audio = ort::value::TensorRef::from_array_view((audio_shape, audio_buf.as_slice()))
                .map_err(|e| format!("тензор audio: {e}"))?;
            let in_re = ort::value::TensorRef::from_array_view((spec_shape, spec_re.as_slice()))
                .map_err(|e| format!("тензор spec_real: {e}"))?;
            let in_im = ort::value::TensorRef::from_array_view((spec_shape, spec_im.as_slice()))
                .map_err(|e| format!("тензор spec_imag: {e}"))?;
            let outputs = session
                .run(ort::inputs![
                    "audio" => in_audio,
                    "spec_real" => in_re,
                    "spec_imag" => in_im
                ])
                .map_err(|e| format!("инференс ONNX (CPU): {e}"))?;
            process_outputs(outputs, &mut istft_pool, &mut out_stems, seg_idx, seg_start)?;
        }
    }

    // Явно выгружаем сессию и промежуточные буферы до квантизации, чтобы снизить пиковое потребление RAM.
    drop(session);
    drop((left, right, stft, istft_pool, chunk_l, chunk_r, audio_buf));

    on_progress("Разделение", num_segments, num_segments, 1.0);
    let buffers = Arc::new(StemBuffers::from_f32_stems(out_stems, total_frames));
    Ok((buffers, provider))
}

