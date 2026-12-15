//! HTTP `Range` загрузчик бинарников ONNX Runtime из NuGet и модели HTDemucs 6s с проверкой SHA-256.

use super::{default_provider, is_supported, stems_dir, NugetAsset, MODEL_FILE, MODEL_SHA256, MODEL_SIZE, MODEL_URL, ORT_ASSETS};
use crate::audio::stem_types::StemProvider;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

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
pub(super) struct ZipEntry {
    pub(super) name: String,
    pub(super) comp_method: u16,
    pub(super) comp_size: u64,
    uncomp_size: u64,
    pub(super) local_header_offset: u64,
}

pub(super) fn read_u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Находит EOCD (`PK\x05\x06`) с конца буфера и возвращает `(cd_offset, cd_size)`.
pub(super) fn parse_zip_eocd(tail: &[u8]) -> Result<(u64, u64), String> {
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
pub(super) fn parse_zip_central_dir(cd: &[u8]) -> Result<Vec<ZipEntry>, String> {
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
pub(super) fn decompress_zip_entry(comp_method: u16, data: &[u8]) -> Result<Vec<u8>, String> {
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

pub(super) fn hex_sha256_file(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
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

pub(super) fn rename_replace(from: &Path, to: &Path) -> io::Result<()> {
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
