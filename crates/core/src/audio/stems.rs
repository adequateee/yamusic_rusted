//! Разделение аудио на 6 стемов на базе модели HTDemucs 6s (`Ryan5453/demucs-next`, ONNX FP16-веса, 59 МБ),
//! HTTP `Range` загрузчик ONNX Runtime из NuGet, живой микшер и экспорт в WAV.

use crate::api::Track;
use crate::audio::ahead::Resampler;
use crate::audio::decode::Decoded;
use crate::audio::stem_types::{
    StemKind, StemProvider, MAX_STEM_FRAMES, STEM_COUNT,
};
use crate::audio::stft::{DemucsStft, CHUNK_SAMPLES, DEMUCS_FRAMES, N_BINS_MODEL};
use crate::audio::stream::Buf;
use crate::config::{cache_dir, log};
use rodio::source::SeekError;
use rodio::Source;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Частота дискретизации буферов модели и микшера.
pub const STEM_SAMPLE_RATE: u32 = 44_100;

/// Спецификация файла модели `Ryan5453/demucs-next` (`htdemucs_6s_fp16.onnx`, без встроенного ConvTranspose iSTFT).
const MODEL_FILE: &str = "htdemucs_6s_fp16.onnx";
const MODEL_URL: &str =
    "https://huggingface.co/Ryan5453/demucs-next/resolve/main/htdemucs_6s_fp16.onnx";
const MODEL_SIZE: u64 = 59_382_714;
const MODEL_SHA256: &str = "0fcaed84ca1f48781db053a5dc44f379cefc29734e36200cf05941aa03a40388";

/// Спецификация бинарника, извлекаемого точечно из NuGet `.nupkg` через HTTP `Range`.
struct NugetAsset {
    nupkg_url: &'static str,
    entry_path: &'static str,
    file_name: &'static str,
    size: u64,
    sha256: &'static str,
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const ORT_ASSETS: &[NugetAsset] = &[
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
const ORT_ASSETS: &[NugetAsset] = &[NugetAsset {
    nupkg_url: "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.24.4/microsoft.ml.onnxruntime.1.24.4.nupkg",
    entry_path: "runtimes/linux-x64/native/libonnxruntime.so",
    file_name: "libonnxruntime.so",
    size: 22_159_232,
    sha256: "d132535d051344ff5c64c9c200004150559049a81ed330eb4422c1962fb6b7e4",
}];

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const ORT_ASSETS: &[NugetAsset] = &[NugetAsset {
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
const ORT_ASSETS: &[NugetAsset] = &[];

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

// ---------------------------------------------------------------------------
// HTTP-загрузчик + точечное извлечение из ZIP (NuGet .nupkg) через HTTP Range
// ---------------------------------------------------------------------------

fn download_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .tcp_keepalive(Some(Duration::from_secs(15)))
        .user_agent("yamusic_rusted/1.1")
        .build()
        .map_err(|e| format!("HTTP-клиент: {e}"))
}

#[derive(Debug, Clone)]
struct ZipEntry {
    name: String,
    comp_method: u16,
    comp_size: u64,
    uncomp_size: u64,
    local_header_offset: u64,
}

fn read_u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Находит EOCD (`PK\x05\x06`) с конца буфера и возвращает `(cd_offset, cd_size)`.
fn parse_zip_eocd(tail: &[u8]) -> Result<(u64, u64), String> {
    if tail.len() < 22 {
        return Err("архив слишком короткий".into());
    }
    for pos in (0..=tail.len() - 22).rev() {
        if &tail[pos..pos + 4] == b"PK\x05\x06" {
            let comment_len = read_u16_le(tail, pos + 20) as usize;
            if pos + 22 + comment_len <= tail.len() {
                let cd_size = read_u32_le(tail, pos + 12) as u64;
                let cd_offset = read_u32_le(tail, pos + 16) as u64;
                return Ok((cd_offset, cd_size));
            }
        }
    }
    Err("не найдена структура ZIP EOCD".into())
}

/// Парсит записи Central Directory (`PK\x01\x02`).
fn parse_zip_central_dir(cd: &[u8]) -> Result<Vec<ZipEntry>, String> {
    let mut entries = Vec::new();
    let mut pos = 0usize;
    while pos + 46 <= cd.len() {
        if &cd[pos..pos + 4] != b"PK\x01\x02" {
            break;
        }
        let comp_method = read_u16_le(cd, pos + 10);
        let comp_size = read_u32_le(cd, pos + 20) as u64;
        let uncomp_size = read_u32_le(cd, pos + 24) as u64;
        let name_len = read_u16_le(cd, pos + 28) as usize;
        let extra_len = read_u16_le(cd, pos + 30) as usize;
        let comment_len = read_u16_le(cd, pos + 32) as usize;
        let local_header_offset = read_u32_le(cd, pos + 42) as u64;
        let name_end = pos + 46 + name_len;
        if name_end + extra_len + comment_len > cd.len() {
            return Err("обрезанная запись ZIP Central Directory".into());
        }
        let name = String::from_utf8_lossy(&cd[pos + 46..name_end]).into_owned();
        entries.push(ZipEntry {
            name,
            comp_method,
            comp_size,
            uncomp_size,
            local_header_offset,
        });
        pos = name_end + extra_len + comment_len;
    }
    Ok(entries)
}

/// Распаковывает данные записи ZIP (методы 0 = Stored и 8 = Deflate через `miniz_oxide`).
fn decompress_zip_entry(comp_method: u16, data: &[u8]) -> Result<Vec<u8>, String> {
    match comp_method {
        0 => Ok(data.to_vec()),
        8 => miniz_oxide::inflate::decompress_to_vec(data)
            .map_err(|e| format!("ошибка распаковки Deflate: {e:?}")),
        other => Err(format!("неподдерживаемый метод сжатия ZIP: {other}")),
    }
}

fn fetch_range(
    client: &reqwest::blocking::Client,
    url: &str,
    start: u64,
    end_inclusive: u64,
    cancel: &AtomicBool,
    mut on_chunk: impl FnMut(u64),
) -> Result<Vec<u8>, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Отменено".into());
    }
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(90))
        .header(reqwest::header::RANGE, format!("bytes={start}-{end_inclusive}"))
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .send()
        .map_err(|e| format!("сеть: {e}"))?;
    if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(format!("сервер не поддержал Range (HTTP {})", resp.status().as_u16()));
    }
    let expected = end_inclusive
        .checked_sub(start)
        .and_then(|d| d.checked_add(1))
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| "некорректный диапазон HTTP Range".to_string())?;
    let mut out = Vec::with_capacity(expected);
    let mut reader = resp;
    let mut buf = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Отменено".into());
        }
        let n = reader.read(&mut buf).map_err(|e| format!("сеть: {e}"))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        on_chunk(n as u64);
    }
    if out.len() != expected {
        return Err(format!("неполный Range-ответ: получено {} из {expected}", out.len()));
    }
    Ok(out)
}

fn fetch_content_length(client: &reqwest::blocking::Client, url: &str) -> Result<u64, String> {
    let resp = client
        .head(url)
        .header(reqwest::header::ACCEPT_ENCODING, "identity")
        .send()
        .map_err(|e| format!("сеть: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    resp.headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| "сервер не вернул Content-Length".into())
}

/// Извлекает один файл из удалённого `.nupkg` через HTTP `Range` + `miniz_oxide`,
/// проверяет `SHA-256` и атомарно сохраняет в `dest`.
fn extract_nuget_asset(
    client: &reqwest::blocking::Client,
    asset: &NugetAsset,
    dest: &Path,
    cancel: &AtomicBool,
    mut on_bytes: impl FnMut(u64),
) -> Result<(), String> {
    let total = fetch_content_length(client, asset.nupkg_url)?;
    if total < 22 {
        return Err("слишком короткий ZIP-архив".into());
    }
    let tail_len = total.min(65_536);
    let tail_start = total - tail_len;
    let tail = fetch_range(client, asset.nupkg_url, tail_start, total - 1, cancel, |_| {})?;
    let (cd_off, cd_size) = parse_zip_eocd(&tail)?;
    if cd_size == 0 {
        return Err("пустой центральный каталог ZIP".into());
    }
    let cd_end = cd_off
        .checked_add(cd_size)
        .ok_or_else(|| "переполнение смещения каталога ZIP".to_string())?;
    let cd = if cd_off >= tail_start && cd_end <= total {
        let rel = usize::try_from(cd_off - tail_start).map_err(|_| "переполнение смещения ZIP".to_string())?;
        let sz = usize::try_from(cd_size).map_err(|_| "переполнение размера каталога ZIP".to_string())?;
        tail.get(rel..rel.saturating_add(sz))
            .ok_or_else(|| "каталог ZIP выходит за пределы буфера".to_string())?
            .to_vec()
    } else {
        fetch_range(client, asset.nupkg_url, cd_off, cd_end - 1, cancel, |_| {})?
    };
    let entries = parse_zip_central_dir(&cd)?;
    let entry = entries
        .into_iter()
        .find(|e| e.name == asset.entry_path)
        .ok_or_else(|| format!("в архиве не найден {}", asset.entry_path))?;
    if entry.uncomp_size != asset.size {
        return Err(format!(
            "неожиданный размер {}: {} вместо {}",
            asset.file_name, entry.uncomp_size, asset.size
        ));
    }

    let lfh_end = entry
        .local_header_offset
        .checked_add(29)
        .ok_or_else(|| "переполнение смещения LFH в ZIP".to_string())?;
    let lfh = fetch_range(
        client,
        asset.nupkg_url,
        entry.local_header_offset,
        lfh_end,
        cancel,
        |_| {},
    )?;
    if &lfh[0..4] != b"PK\x03\x04" {
        return Err("некорректный Local File Header в ZIP".into());
    }
    let l_name_len = read_u16_le(&lfh, 26) as u64;
    let l_extra_len = read_u16_le(&lfh, 28) as u64;
    let data_start = entry
        .local_header_offset
        .checked_add(30)
        .and_then(|v| v.checked_add(l_name_len))
        .and_then(|v| v.checked_add(l_extra_len))
        .ok_or_else(|| "переполнение смещения данных в ZIP".to_string())?;
    if entry.comp_size == 0 {
        return Err("пустые сжатые данные в ZIP".into());
    }
    let data_end = data_start
        .checked_add(entry.comp_size - 1)
        .ok_or_else(|| "переполнение конца данных в ZIP".to_string())?;
    let compressed = fetch_range(
        client,
        asset.nupkg_url,
        data_start,
        data_end,
        cancel,
        &mut on_bytes,
    )?;
    if cancel.load(Ordering::Relaxed) {
        return Err("Отменено".into());
    }

    let raw = decompress_zip_entry(entry.comp_method, &compressed)?;
    if raw.len() as u64 != asset.size {
        return Err(format!("размер после распаковки {} не совпал", asset.file_name));
    }
    let hash = hex_sha256_bytes(&raw);
    if hash != asset.sha256 {
        return Err(format!("не совпал SHA-256 для {}", asset.file_name));
    }

    let part = dest.with_extension("part");
    fs::write(&part, &raw).map_err(|e| format!("запись {}: {e}", asset.file_name))?;
    rename_replace(&part, dest).map_err(|e| format!("переименование {}: {e}", asset.file_name))?;
    Ok(())
}

fn hex_sha256_bytes(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn hex_sha256_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("чтение файла: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Отменено".into());
        }
        let n = f.read(&mut buf).map_err(|e| format!("чтение файла: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{b:02x}");
    }
    Ok(s)
}

fn rename_replace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    if to.exists() {
        let _ = fs::remove_file(to);
    }
    fs::rename(from, to)
}

/// Скачивает ONNX Runtime и модель `bs_roformer_sw_6stem_fp16.onnx` с проверкой `SHA-256`.
/// Поддерживает докачку `.part` и отмену через `cancel`.
pub fn download_all(
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(&str, u64, u64),
) -> Result<StemProvider, String> {
    if !is_supported() {
        return Err("Платформа не поддерживается".into());
    }
    let dir = stems_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("папка кэша: {e}"))?;
    let client = download_client()?;

    // 1. ONNX Runtime (и DirectML на Windows) из NuGet через HTTP Range.
    let ort_total: u64 = ORT_ASSETS.iter().map(|a| a.size).sum();
    let mut ort_done = 0u64;
    for asset in ORT_ASSETS {
        let dest = dir.join(asset.file_name);
        if fs::metadata(&dest).is_ok_and(|m| m.len() == asset.size) {
            ort_done += asset.size;
            on_progress("Загрузка ONNX Runtime…", ort_done, ort_total);
            continue;
        }
        on_progress("Загрузка ONNX Runtime…", ort_done, ort_total);
        let base_done = ort_done;
        let mut comp_done = 0u64;
        extract_nuget_asset(&client, asset, &dest, cancel, |n| {
            comp_done += n;
            on_progress("Загрузка ONNX Runtime…", (base_done + comp_done).min(ort_total), ort_total);
        })?;
        ort_done += asset.size;
        on_progress("Загрузка ONNX Runtime…", ort_done, ort_total);
    }

    // 2. Модель BS-RoFormer-SW FP16 с докачкой `.part` сегментами по 8 МБ (с per-request таймаутом).
    const SEGMENT_BYTES: u64 = 8 * 1024 * 1024;
    let model_dest = dir.join(MODEL_FILE);
    if !fs::metadata(&model_dest).is_ok_and(|m| m.len() == MODEL_SIZE) {
        let part = dir.join(format!("{MODEL_FILE}.part"));
        let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        if have > MODEL_SIZE {
            let _ = fs::remove_file(&part);
            have = 0;
        }
        let mut buf = vec![0u8; 64 * 1024];
        let mut last_report = have;
        on_progress("Загрузка модели…", have, MODEL_SIZE);
        while have < MODEL_SIZE {
            if cancel.load(Ordering::Relaxed) {
                return Err("Отменено".into());
            }
            let seg_end = (have + SEGMENT_BYTES - 1).min(MODEL_SIZE - 1);
            let mut resp = client
                .get(MODEL_URL)
                .timeout(Duration::from_secs(90))
                .header(reqwest::header::ACCEPT_ENCODING, "identity")
                .header(reqwest::header::RANGE, format!("bytes={have}-{seg_end}"))
                .send()
                .map_err(|e| format!("сеть: {e}"))?;
            let status = resp.status();
            let mut file = if have > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT {
                OpenOptions::new()
                    .append(true)
                    .open(&part)
                    .map_err(|e| format!("файл модели: {e}"))?
            } else if status == reqwest::StatusCode::PARTIAL_CONTENT || status.is_success() {
                if status != reqwest::StatusCode::PARTIAL_CONTENT {
                    have = 0;
                }
                if have == 0 {
                    File::create(&part).map_err(|e| format!("файл модели: {e}"))?
                } else {
                    OpenOptions::new()
                        .append(true)
                        .open(&part)
                        .map_err(|e| format!("файл модели: {e}"))?
                }
            } else {
                return Err(format!("ошибка загрузки модели: HTTP {}", status.as_u16()));
            };
            let mut got_any = false;
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Отменено".into());
                }
                let n = resp.read(&mut buf).map_err(|e| format!("сеть: {e}"))?;
                if n == 0 {
                    break;
                }
                got_any = true;
                file.write_all(&buf[..n]).map_err(|e| format!("запись модели: {e}"))?;
                have += n as u64;
                if have.saturating_sub(last_report) >= 512 * 1024 || have >= MODEL_SIZE {
                    last_report = have;
                    on_progress("Загрузка модели…", have.min(MODEL_SIZE), MODEL_SIZE);
                }
            }
            file.flush().map_err(|e| format!("запись модели: {e}"))?;
            if !got_any {
                break;
            }
        }
        if have != MODEL_SIZE {
            return Err(format!("модель скачалась не полностью ({have} из {MODEL_SIZE} байт)"));
        }
        on_progress("Проверка SHA-256…", MODEL_SIZE, MODEL_SIZE);
        let hash = hex_sha256_file(&part, cancel)?;
        if hash != MODEL_SHA256 {
            let _ = fs::remove_file(&part);
            return Err("не совпал SHA-256 файла модели — скачайте заново".into());
        }
        rename_replace(&part, &model_dest).map_err(|e| format!("сохранение модели: {e}"))?;
    }

    Ok(default_provider())
}

// ---------------------------------------------------------------------------
// Инициализация ORT и инференс BS-RoFormer-SW
// ---------------------------------------------------------------------------

static ORT_ENV: OnceLock<ort::environment::Environment> = OnceLock::new();
static ORT_INIT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static DML_FAILED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
static PRELOADED_DLLS: OnceLock<Vec<libloading::Library>> = OnceLock::new();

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

fn create_session(model_path: &Path) -> Result<(ort::session::Session, StemProvider), String> {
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
fn compute_track_norm(left: &[f32], right: &[f32]) -> (f32, f32) {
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

// ---------------------------------------------------------------------------
// Экспорт стемов в WAV (16-bit PCM, 44.1 кГц стерео)
// ---------------------------------------------------------------------------

static WAV_PART_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn write_wav_16bit(path: &Path, samples: &[i16], peak_scale: f32) -> Result<(), String> {
    let seq = WAV_PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let part = path.with_extension(format!("{}.{seq}.wav.part", std::process::id()));
    let mut f = io::BufWriter::new(File::create(&part).map_err(|e| format!("создание WAV: {e}"))?);
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let sample_rate = STEM_SAMPLE_RATE;
    let channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
    let block_align = channels * (bits_per_sample / 8);

    let mut hdr = [0u8; 44];
    hdr[0..4].copy_from_slice(b"RIFF");
    hdr[4..8].copy_from_slice(&riff_size.to_le_bytes());
    hdr[8..12].copy_from_slice(b"WAVE");
    hdr[12..16].copy_from_slice(b"fmt ");
    hdr[16..20].copy_from_slice(&16u32.to_le_bytes());
    hdr[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    hdr[22..24].copy_from_slice(&channels.to_le_bytes());
    hdr[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    hdr[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    hdr[32..34].copy_from_slice(&block_align.to_le_bytes());
    hdr[34..36].copy_from_slice(&bits_per_sample.to_le_bytes());
    hdr[36..40].copy_from_slice(b"data");
    hdr[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    f.write_all(&hdr).map_err(|e| format!("запись WAV: {e}"))?;

    if (peak_scale - 1.0).abs() < 1e-6 {
        for &s in samples {
            f.write_all(&s.to_le_bytes()).map_err(|e| format!("запись WAV: {e}"))?;
        }
    } else {
        let scale = peak_scale / 32767.0;
        for &s in samples {
            let v = (s as f32 * scale).clamp(-1.0, 1.0);
            let q = (v * 32767.0).round() as i16;
            f.write_all(&q.to_le_bytes()).map_err(|e| format!("запись WAV: {e}"))?;
        }
    }
    f.flush().map_err(|e| format!("запись WAV: {e}"))?;
    drop(f);
    rename_replace(&part, path).map_err(|e| format!("сохранение WAV: {e}"))?;
    Ok(())
}

/// Экспортирует один стем (`Some(ui_idx)`) или все 6 стемов (`None`) в `<base_dir>/Stems/<sanitized_track>/`.
pub fn export_stems_wav(
    buffers: &StemBuffers,
    track: &Track,
    base_dir: &Path,
    stem: Option<usize>,
) -> Result<PathBuf, String> {
    let raw_name = if track.artists.is_empty() {
        track.title.clone()
    } else {
        format!("{} - {}", track.artists, track.title)
    };
    let folder_name = crate::data::save::file_name_max(&raw_name, 120);
    let dir = base_dir.join("Stems").join(&folder_name);
    fs::create_dir_all(&dir).map_err(|e| format!("папка Stems: {e}"))?;

    match stem {
        Some(idx) => {
            let kind = StemKind::from_ui_index(idx).ok_or_else(|| "некорректный индекс стема".to_string())?;
            let path = dir.join(format!("{}.wav", kind.file_suffix()));
            write_wav_16bit(&path, &buffers.stems[idx], buffers.peak_scale)?;
            Ok(path)
        }
        None => {
            for kind in StemKind::ALL {
                let path = dir.join(format!("{}.wav", kind.file_suffix()));
                write_wav_16bit(&path, &buffers.stems[kind.ui_index()], buffers.peak_scale)?;
            }
            Ok(dir)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
