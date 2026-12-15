//! Разделение аудио на 6 стемов на базе модели HTDemucs 6s (`Ryan5453/demucs-next`, ONNX FP16-веса, 59 МБ),
//! HTTP `Range` загрузчик ONNX Runtime из NuGet, живой микшер и экспорт в WAV.

mod download;
mod export;
mod infer;
mod mixer;

pub use download::download_all;
pub use export::export_stems_wav;
pub use infer::extract_stems;
#[cfg(test)]
pub(crate) use infer::{compute_segments, overlap_add_segment};
pub use mixer::{StemBuffers, StemGains, StemMixerSource};

use crate::audio::stem_types::StemProvider;
use crate::config::cache_dir;
use std::fs;
use std::path::PathBuf;

/// Частота дискретизации буферов модели и микшера.
pub const STEM_SAMPLE_RATE: u32 = 44_100;

/// Спецификация файла модели `Ryan5453/demucs-next` (`htdemucs_6s_fp16.onnx`, без встроенного ConvTranspose iSTFT).
pub(super) const MODEL_FILE: &str = "htdemucs_6s_fp16.onnx";
pub(super) const MODEL_URL: &str =
    "https://huggingface.co/Ryan5453/demucs-next/resolve/main/htdemucs_6s_fp16.onnx";
pub(super) const MODEL_SIZE: u64 = 59_382_714;
pub(super) const MODEL_SHA256: &str = "0fcaed84ca1f48781db053a5dc44f379cefc29734e36200cf05941aa03a40388";

/// Спецификация бинарника, извлекаемого точечно из NuGet `.nupkg` через HTTP `Range`.
pub(super) struct NugetAsset {
    nupkg_url: &'static str,
    entry_path: &'static str,
    file_name: &'static str,
    size: u64,
    sha256: &'static str,
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub(super) const ORT_ASSETS: &[NugetAsset] = &[
    NugetAsset {
        nupkg_url: "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.24.4/microsoft.ml.onnxruntime.directml.1.24.4.nupkg",
        entry_path: "runtimes/win-x64/native/onnxruntime.dll",
        file_name: "onnxruntime.dll",
        size: 17_328_152,
        sha256: "e7eedec6a6f26dc39dc948276a75ef6d2bee3fff944d874ceed0bbd3b97bff40",
    },
    NugetAsset {
        nupkg_url: "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.directml/1.24.4/microsoft.ml.onnxruntime.directml.1.24.4.nupkg",
        entry_path: "runtimes/win-x64/native/onnxruntime_providers_shared.dll",
        file_name: "onnxruntime_providers_shared.dll",
        size: 22_040,
        sha256: "265c8daf29637cb259cac8be9f08f2cd45f3883f0f0e4949cbfddd5b4cbec3b6",
    },
    NugetAsset {
        nupkg_url: "https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/1.15.4/microsoft.ai.directml.1.15.4.nupkg",
        entry_path: "bin/x64-win/DirectML.dll",
        file_name: "DirectML.dll",
        size: 18_527_776,
        sha256: "9c9e6d822561c6c41b90e6994b3e8857cf1d66dbfb1e0c4c799c7c89b4e92da1",
    },
];

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) const ORT_ASSETS: &[NugetAsset] = &[NugetAsset {
    nupkg_url: "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.24.4/microsoft.ml.onnxruntime.1.24.4.nupkg",
    entry_path: "runtimes/linux-x64/native/libonnxruntime.so",
    file_name: "libonnxruntime.so",
    size: 22_159_232,
    sha256: "d132535d051344ff5c64c9c200004150559049a81ed330eb4422c1962fb6b7e4",
}];

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
pub(super) const ORT_ASSETS: &[NugetAsset] = &[NugetAsset {
    nupkg_url: "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.24.4/microsoft.ml.onnxruntime.1.24.4.nupkg",
    entry_path: "runtimes/linux-arm64/native/libonnxruntime.so",
    file_name: "libonnxruntime.so",
    size: 18_625_376,
    sha256: "52b2a0e75e79468404284fec38ad5ee1a7a996232274f5e1b84f3e793fb07554",
}];

#[cfg(not(any(
    all(target_os = "windows", target_arch = "x86_64"),
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "linux", target_arch = "aarch64"),
)))]
pub(super) const ORT_ASSETS: &[NugetAsset] = &[];

/// Поддерживается ли текущая платформа для локального разделения на стемы.
pub const fn is_supported() -> bool {
    !ORT_ASSETS.is_empty()
}

/// Ускоритель по умолчанию для текущей платформы.
pub const fn default_provider() -> StemProvider {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        StemProvider::DirectMl
    }
    #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
    {
        StemProvider::Cpu
    }
}

/// Папка кэша модели и бинарников ONNX Runtime.
pub fn stems_dir() -> PathBuf {
    cache_dir().join("stems")
}

/// Быстрая проверка при старте: наличие всех файлов и совпадение их точных размеров
/// (без синхронного SHA-256 хеширования ~350 МБ на запуске).
pub fn is_installed() -> bool {
    if !is_supported() {
        return false;
    }
    let dir = stems_dir();
    let model_ok = fs::metadata(dir.join(MODEL_FILE)).is_ok_and(|m| m.len() == MODEL_SIZE);
    if !model_ok {
        return false;
    }
    ORT_ASSETS
        .iter()
        .all(|a| fs::metadata(dir.join(a.file_name)).is_ok_and(|m| m.len() == a.size))
}


#[cfg(test)]
mod tests {
    use super::*;
    use super::download::{decompress_zip_entry, parse_zip_central_dir, parse_zip_eocd, read_u16_le};
    use super::infer::{compute_track_norm, ORT_ENV};
    #[cfg(windows)]
    use super::infer::PRELOADED_DLLS;
    use crate::audio::stem_types::{StemKind, STEM_COUNT};
    use crate::audio::stft::{DemucsStft, CHUNK_SAMPLES, DEMUCS_FRAMES, N_BINS_MODEL};
    use rodio::Source;
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn overlap_add_preserves_constant_signal_without_edge_drops() {
        for &(total_frames, overlap, step) in &[
            (100_000usize, 85_995usize, 257_985usize),  // короче одного чанка
            (343_980, 85_995, 257_985),                 // ровно 1 чанк
            (600_000, 85_995, 257_985),                 // 25% overlap, некратная длина
            (900_000, 171_990, 171_990),                // 50% overlap, некратная длина
        ] {
            let segments = compute_segments(total_frames, step);
            let mut out = vec![0.0f32; total_frames * 2];
            let ones_l = vec![0.5f32; CHUNK_SAMPLES];
            let ones_r = vec![-0.25f32; CHUNK_SAMPLES];
            for (i, &start) in segments.iter().enumerate() {
                overlap_add_segment(&mut out, &ones_l, &ones_r, i, segments.len(), start, overlap, total_frames);
            }
            for f in 0..total_frames {
                let l = out[f * 2];
                let r = out[f * 2 + 1];
                assert!(l.is_finite() && (l - 0.5).abs() < 1e-5, "frame {f}: l={l}");
                assert!(r.is_finite() && (r + 0.25).abs() < 1e-5, "frame {f}: r={r}");
            }
        }
    }

    #[test]
    fn stem_mixer_preserves_peaks_ramps_smoothly_and_seeks() {
        let frames = 2000;
        let mut stems_f32: [Vec<f32>; STEM_COUNT] = std::array::from_fn(|_| vec![0.0f32; frames * 2]);
        // Стем 0 имеет пик 1.2 (выше 1.0) — не должен жёстко клиппироваться в StemBuffers.
        for f in 0..frames {
            stems_f32[0][f * 2] = 1.2;
            stems_f32[0][f * 2 + 1] = -1.2;
            stems_f32[1][f * 2] = 0.2;
            stems_f32[1][f * 2 + 1] = 0.2;
        }
        let buffers = Arc::new(StemBuffers::from_f32_stems(stems_f32, frames));
        assert!((buffers.peak_scale - 1.2).abs() < 1e-5);

        let gains = Arc::new(StemGains::new());
        gains.set_all([0.5, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let mut mixer = StemMixerSource::new(buffers.clone(), gains.clone());

        // 1.2 * 0.5 = 0.6 — ниже порога лимитера (0.98), без искажений.
        let l0 = mixer.next().unwrap();
        let r0 = mixer.next().unwrap();
        assert!((l0 - 0.6).abs() < 1e-3, "l0={l0}");
        assert!((r0 + 0.6).abs() < 1e-3, "r0={r0}");

        // Резко выключаем стем 0 (Mute) — следующий кадр должен сдвинуться плавно (рампа), без скачка до 0.
        gains.set_all([0.0; STEM_COUNT]);
        let l1 = mixer.next().unwrap();
        let _r1 = mixer.next().unwrap();
        assert!((l0 - l1).abs() < 0.01, "слишком резкий скачок: {l0} -> {l1}");

        // После >15 мс (~700 кадров) должно дойти до 0.0.
        for _ in 0..700 {
            let _ = mixer.next();
            let _ = mixer.next();
        }
        let l_muted = mixer.next().unwrap();
        assert!(l_muted.abs() < 1e-5, "не затухло: {l_muted}");

        // try_seek в середину и проверка оставшихся сэмплов.
        gains.set_all([0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        mixer.try_seek(Duration::from_secs_f64(1000.0 / STEM_SAMPLE_RATE as f64)).unwrap();
        let l_seek = mixer.next().unwrap();
        assert!((l_seek - 0.2).abs() < 1e-3, "l_seek={l_seek}");
    }

    #[test]
    fn zip_range_parser_and_deflate_roundtrip() {
        // Собираем валидный минимальный ZIP в памяти (1 файл с Deflate).
        let payload = b"hello onnxruntime range extractor!".repeat(64);
        let compressed = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let name = b"runtimes/win-x64/native/test.dll";

        let mut zip = Vec::new();
        // Local File Header
        let lfh_off = zip.len() as u32;
        zip.extend_from_slice(b"PK\x03\x04");
        zip.extend_from_slice(&20u16.to_le_bytes()); // version
        zip.extend_from_slice(&0u16.to_le_bytes()); // flags
        zip.extend_from_slice(&8u16.to_le_bytes()); // deflate
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod time
        zip.extend_from_slice(&0u16.to_le_bytes()); // mod date
        zip.extend_from_slice(&0u32.to_le_bytes()); // crc
        zip.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes()); // extra len
        zip.extend_from_slice(name);
        zip.extend_from_slice(&compressed);

        // Central Directory
        let cd_off = zip.len() as u32;
        zip.extend_from_slice(b"PK\x01\x02");
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&20u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&8u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u32.to_le_bytes());
        zip.extend_from_slice(&lfh_off.to_le_bytes());
        zip.extend_from_slice(name);
        let cd_size = (zip.len() as u32) - cd_off;

        // EOCD
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&cd_size.to_le_bytes());
        zip.extend_from_slice(&cd_off.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());

        let (parsed_off, parsed_size) = parse_zip_eocd(&zip).unwrap();
        assert_eq!(parsed_off, cd_off as u64);
        assert_eq!(parsed_size, cd_size as u64);

        let entries = parse_zip_central_dir(&zip[parsed_off as usize..(parsed_off + parsed_size) as usize]).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "runtimes/win-x64/native/test.dll");

        let lfh = entries[0].local_header_offset as usize;
        let l_name = read_u16_le(&zip, lfh + 26) as usize;
        let l_extra = read_u16_le(&zip, lfh + 28) as usize;
        let data_start = lfh + 30 + l_name + l_extra;
        let out = decompress_zip_entry(
            entries[0].comp_method,
            &zip[data_start..data_start + entries[0].comp_size as usize],
        )
        .unwrap();
        assert_eq!(out, payload);
    }

    /// Smoke-тест `htdemucs_6s_fp16.onnx` (`demucs-next`) на DirectML GPU vs CPU с проверкой пиков и расхождения.
    #[test]
    #[ignore]
    fn reference_model_smoke_check() {
        let dir = if stems_dir().join(MODEL_FILE).exists() {
            stems_dir()
        } else {
            PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
                .join("yamusic_rusted")
                .join("stems")
        };
        let model_path = dir.join(MODEL_FILE);
        assert!(model_path.exists(), "модель не найдена: {}", model_path.display());

        #[cfg(windows)]
        if PRELOADED_DLLS.get().is_none() {
            let mut libs = Vec::new();
            for name in ["DirectML.dll", "onnxruntime_providers_shared.dll"] {
                let lib = unsafe { libloading::Library::new(dir.join(name)) }.expect(name);
                libs.push(lib);
            }
            let _ = PRELOADED_DLLS.set(libs);
        }
        if ORT_ENV.get().is_none() {
            #[cfg(windows)]
            let dylib = dir.join("onnxruntime.dll");
            #[cfg(not(windows))]
            let dylib = dir.join("libonnxruntime.so");
            let env = ort::init_from(&dylib).unwrap().with_name("yamusic_stems_test").build().unwrap();
            let _ = ORT_ENV.set(env);
        }
        let env = ORT_ENV.get().unwrap();

        let mut left = vec![0.0f32; CHUNK_SAMPLES];
        let mut right = vec![0.0f32; CHUNK_SAMPLES];
        for i in 0..CHUNK_SAMPLES {
            let t = i as f32 / STEM_SAMPLE_RATE as f32;
            let s = 0.30 * (std::f32::consts::TAU * 80.0 * t).sin()
                + 0.25 * (std::f32::consts::TAU * 440.0 * t).sin()
                + 0.15 * (std::f32::consts::TAU * 2200.0 * t).sin();
            left[i] = s;
            right[i] = s * 0.9;
        }
        let (mean, std) = compute_track_norm(&left, &right);
        let norm_scale = 1e-5 + std;
        let norm_l: Vec<f32> = left.iter().map(|&x| (x - mean) / norm_scale).collect();
        let norm_r: Vec<f32> = right.iter().map(|&x| (x - mean) / norm_scale).collect();
        let mut audio_buf = vec![0.0f32; 2 * CHUNK_SAMPLES];
        audio_buf[..CHUNK_SAMPLES].copy_from_slice(&norm_l);
        audio_buf[CHUNK_SAMPLES..].copy_from_slice(&norm_r);

        let mut stft = DemucsStft::new();
        let t_stft = std::time::Instant::now();
        let (spec_re, spec_im) = stft.stft_stereo(&norm_l, &norm_r);
        eprintln!("STFT 1 chunk: {:?}", t_stft.elapsed());
        let audio_shape = [1usize, 2, CHUNK_SAMPLES];
        let spec_shape = [1usize, 2, N_BINS_MODEL, DEMUCS_FRAMES];
        let spec_stride = 2 * N_BINS_MODEL * DEMUCS_FRAMES;
        let wave_stride = 2 * CHUNK_SAMPLES;

        let mut run_with = |sess: &mut ort::session::Session, label: &str| -> [Vec<f32>; STEM_COUNT] {
            let t_run = std::time::Instant::now();
            let in_a = ort::value::Tensor::from_array((audio_shape, audio_buf.clone())).unwrap();
            let in_r = ort::value::Tensor::from_array((spec_shape, spec_re.clone())).unwrap();
            let in_i = ort::value::Tensor::from_array((spec_shape, spec_im.clone())).unwrap();
            let out = sess
                .run(ort::inputs!["audio" => in_a, "spec_real" => in_r, "spec_imag" => in_i])
                .unwrap();
            let infer_dt = t_run.elapsed();
            let t_istft = std::time::Instant::now();
            let (_, out_re) = out["out_spec_real"].try_extract_tensor::<f32>().unwrap();
            let (_, out_im) = out["out_spec_imag"].try_extract_tensor::<f32>().unwrap();
            let (_, out_w) = out["out_wave"].try_extract_tensor::<f32>().unwrap();
            let res = std::array::from_fn(|ui_idx| {
                let kind = StemKind::from_ui_index(ui_idx).unwrap();
                let m = kind.model_index();
                let (s_l, s_r) = stft.istft_stereo(
                    &out_re[m * spec_stride..(m + 1) * spec_stride],
                    &out_im[m * spec_stride..(m + 1) * spec_stride],
                );
                let w_l = &out_w[m * wave_stride..m * wave_stride + CHUNK_SAMPLES];
                let w_r = &out_w[m * wave_stride + CHUNK_SAMPLES..(m + 1) * wave_stride];
                let mut combined = Vec::with_capacity(2 * CHUNK_SAMPLES);
                for k in 0..CHUNK_SAMPLES {
                    combined.push((s_l[k] + w_l[k]) * norm_scale + mean);
                    combined.push((s_r[k] + w_r[k]) * norm_scale + mean);
                }
                combined
            });
            eprintln!("{label}: infer={:?}, 6x_istft={:?}", infer_dt, t_istft.elapsed());
            res
        };

        let mut cpu_sess = ort::session::Session::builder(env)
            .unwrap()
            .with_memory_pattern(true)
            .unwrap()
            .commit_from_file(&model_path)
            .unwrap();
        #[cfg_attr(not(windows), allow(unused_variables))]
        let cpu_stems = run_with(&mut cpu_sess, "CPU");
        drop(cpu_sess);

        #[cfg(windows)]
        {
            use ort::ep::directml::{DeviceFilter, PerformancePreference};
            let dml = ort::ep::DirectML::default()
                .with_performance_preference(PerformancePreference::HighPerformance)
                .with_device_filter(DeviceFilter::Gpu)
                .build()
                .error_on_failure();
            let mut gpu_sess = ort::session::Session::builder(env)
                .unwrap()
                .with_memory_pattern(false)
                .unwrap()
                .with_parallel_execution(false)
                .unwrap()
                .with_execution_providers([dml])
                .unwrap()
                .commit_from_file(&model_path)
                .unwrap();
            let gpu_stems = run_with(&mut gpu_sess, "DML #1 (warmup)");
            let _ = run_with(&mut gpu_sess, "DML #2");
            let mut max_diff = 0.0f32;
            for s in 0..STEM_COUNT {
                for (&a, &b) in gpu_stems[s].iter().zip(&cpu_stems[s]) {
                    max_diff = max_diff.max((a - b).abs());
                }
            }
            eprintln!("DML vs CPU max_diff = {:.6}", max_diff);
            assert!(max_diff < 1e-2, "DML vs CPU расхождение слишком велико: {max_diff}");
        }
    }
}
