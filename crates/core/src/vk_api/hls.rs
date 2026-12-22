//! Стриминг VK HLS (`.m3u8`), расшифровка AES-128 и демуксинг аудио из MPEG-TS.

use aes::Aes128;
use cbc::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use reqwest::blocking::Client;

use super::Res;

pub(super) trait HlsSink {
    fn stopped(&self) -> bool;
    fn push(&mut self, bytes: &[u8]) -> Res<()>;
}

impl HlsSink for crate::audio::stream::ProduceSink<'_> {
    fn stopped(&self) -> bool {
        crate::audio::stream::ProduceSink::stopped(self)
    }
    fn push(&mut self, bytes: &[u8]) -> Res<()> {
        crate::audio::stream::ProduceSink::push(self, bytes)
    }
}

pub(super) struct FileHlsSink<'a> {
    pub(super) file: &'a mut std::fs::File,
    pub(super) stop: &'a std::sync::atomic::AtomicBool,
    pub(super) written: u64,
}

impl HlsSink for FileHlsSink<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn push(&mut self, bytes: &[u8]) -> Res<()> {
        use std::io::Write as _;
        if self.stopped() {
            return Err(crate::api::STOPPED.into());
        }
        self.file.write_all(bytes).map_err(|e| e.to_string())?;
        self.written += bytes.len() as u64;
        Ok(())
    }
}

/// Скачивает HLS `.m3u8` (мастер или медиа), расшифровывает AES-128 при наличии `#EXT-X-KEY`
/// и вынимает элементарный аудиопоток из MPEG-TS сегментов прямо во время воспроизведения.
pub(super) fn stream_hls(
    http: &Client,
    url: &str,
    sink: &mut crate::audio::stream::ProduceSink<'_>,
    bitrate_kbps: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
) -> Res<()> {
    stream_hls_to(http, url, sink, bitrate_kbps.as_deref())
}

/// Выбирает вариант потока с максимальным `BANDWIDTH` из мастер-плейлиста `#EXT-X-STREAM-INF`.
pub(super) fn select_best_hls_variant(body: &str) -> Option<(String, Option<u32>)> {
    let mut best: Option<(u64, String)> = None;
    let mut pending_bw: Option<u64> = None;
    let mut first_uri: Option<String> = None;
    for raw in body.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let bw = extract_attr(attrs, "BANDWIDTH")
                .or_else(|| extract_attr(attrs, "AVERAGE-BANDWIDTH"))
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            pending_bw = Some(bw);
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if first_uri.is_none() {
            first_uri = Some(line.to_string());
        }
        if let Some(bw) = pending_bw.take() {
            if best.as_ref().is_none_or(|(best_bw, _)| bw > *best_bw) {
                best = Some((bw, line.to_string()));
            }
        }
    }
    if let Some((bw, uri)) = best {
        let kbps = (bw >= 32_000).then(|| snap_bitrate((bw / 1000) as u32));
        return Some((uri, kbps));
    }
    first_uri.map(|uri| (uri, None))
}

/// Округляет оценку битрейта к стандартной ступени (64..384 kbps), если отклонение не выше 6%.
pub(super) fn snap_bitrate(raw_kbps: u32) -> u32 {
    const STANDARD: [u32; 9] = [64, 96, 128, 160, 192, 224, 256, 320, 384];
    for std_bw in STANDARD {
        if raw_kbps.abs_diff(std_bw) * 100 <= std_bw * 6 {
            return std_bw;
        }
    }
    raw_kbps
}

pub(super) fn stream_hls_to(
    http: &Client,
    url: &str,
    sink: &mut impl HlsSink,
    bitrate_kbps: Option<&std::sync::atomic::AtomicU32>,
) -> Res<()> {
    use std::sync::atomic::Ordering;

    let mut cur_url = url.to_string();
    let mut body = fetch_text(http, &cur_url)?;
    // Если отдали мастер-плейлист, выбираем вариант с максимальным BANDWIDTH.
    if body.contains("#EXT-X-STREAM-INF") {
        if let Some((next_rel, bw_kbps)) = select_best_hls_variant(&body) {
            if let (Some(slot), Some(kbps)) = (bitrate_kbps, bw_kbps) {
                slot.store(kbps, Ordering::Release);
            }
            cur_url = resolve_url(&cur_url, &next_rel);
            body = fetch_text(http, &cur_url)?;
        }
    }

    let mut media_seq: u64 = 0;
    let mut seg_idx: u64 = 0;
    let mut seg_dur: Option<f64> = None;
    let mut key: Option<([u8; 16], Option<[u8; 16]>)> = None;

    for raw_line in body.lines() {
        if sink.stopped() {
            return Ok(());
        }
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(seq) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            media_seq = seq.trim().parse().unwrap_or(0);
            continue;
        }
        if let Some(extinf) = line.strip_prefix("#EXTINF:") {
            seg_dur = extinf.split(',').next().and_then(|s| s.trim().parse::<f64>().ok());
            continue;
        }
        if let Some(attrs) = line.strip_prefix("#EXT-X-KEY:") {
            key = parse_hls_key(http, &cur_url, attrs)?;
            continue;
        }
        if let Some(attrs) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = extract_attr(attrs, "URI") {
                let map_bytes = fetch_bytes(http, &resolve_url(&cur_url, &uri))?;
                sink.push(&map_bytes)?;
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let dur = seg_dur.take();
        let seg_url = resolve_url(&cur_url, line);
        let mut seg = fetch_bytes(http, &seg_url)?;
        if let Some((k, explicit_iv)) = key {
            let iv = explicit_iv.unwrap_or_else(|| media_seq.wrapping_add(seg_idx).to_be_bytes_16());
            seg = decrypt_aes128(&k, &iv, &mut seg)?;
        }
        let payload = if seg.first() == Some(&0x47) { demux_mpegts_audio(&seg) } else { seg };
        if let (Some(slot), Some(secs)) = (bitrate_kbps, dur) {
            if secs >= 1.0 && !payload.is_empty() && slot.load(Ordering::Relaxed) == 0 {
                let raw = ((payload.len() as f64 * 8.0) / (secs * 1000.0)).round() as u32;
                if (32..=512).contains(&raw) {
                    slot.store(snap_bitrate(raw), Ordering::Release);
                }
            }
        }
        sink.push(&payload)?;
        seg_idx += 1;
    }
    Ok(())
}

trait U64ToIv {
    fn to_be_bytes_16(self) -> [u8; 16];
}
impl U64ToIv for u64 {
    fn to_be_bytes_16(self) -> [u8; 16] {
        let mut iv = [0u8; 16];
        iv[8..16].copy_from_slice(&self.to_be_bytes());
        iv
    }
}

fn ensure_https(url: &str) -> Res<()> {
    if !url.starts_with("https://") {
        return Err("HLS: разрешены только адреса https://".into());
    }
    Ok(())
}

fn fetch_text(http: &Client, url: &str) -> Res<String> {
    ensure_https(url)?;
    let r = http.get(url).send().map_err(|e| format!("HLS: {e}"))?;
    if r.url().scheme() != "https" {
        return Err("HLS: небезопасный редирект".into());
    }
    if !r.status().is_success() {
        return Err(format!("HLS HTTP {}", r.status()));
    }
    r.text().map_err(|e| format!("HLS текст: {e}"))
}

fn fetch_bytes(http: &Client, url: &str) -> Res<Vec<u8>> {
    ensure_https(url)?;
    let r = http.get(url).send().map_err(|e| format!("HLS сегмент: {e}"))?;
    if r.url().scheme() != "https" {
        return Err("HLS сегмент: небезопасный редирект".into());
    }
    if !r.status().is_success() {
        return Err(format!("HLS сегмент HTTP {}", r.status()));
    }
    r.bytes().map(|b| b.to_vec()).map_err(|e| format!("HLS сегмент: {e}"))
}

type HlsKey = ([u8; 16], Option<[u8; 16]>);

fn parse_hls_key(http: &Client, base_url: &str, attrs: &str) -> Res<Option<HlsKey>> {
    let method = extract_unquoted_or_quoted(attrs, "METHOD").unwrap_or_default();
    if method.eq_ignore_ascii_case("NONE") || method.is_empty() {
        return Ok(None);
    }
    if !method.eq_ignore_ascii_case("AES-128") {
        return Err(format!("неподдерживаемый HLS метод шифрования: {method}"));
    }
    let uri = extract_attr(attrs, "URI").ok_or_else(|| "HLS ключ без URI".to_string())?;
    let key_bytes = fetch_bytes(http, &resolve_url(base_url, &uri))?;
    if key_bytes.len() != 16 {
        return Err("неверная длина HLS-ключа".into());
    }
    let mut k = [0u8; 16];
    k.copy_from_slice(&key_bytes);
    let iv = extract_unquoted_or_quoted(attrs, "IV").and_then(|s| parse_hex_iv(&s));
    Ok(Some((k, iv)))
}

pub(super) fn extract_attr(attrs: &str, name: &str) -> Option<String> {
    let mut rest = attrs;
    while !rest.is_empty() {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if rest.is_empty() {
            break;
        }
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        let after_eq = &rest[eq + 1..];
        let (val, next) = if let Some(q) = after_eq.strip_prefix('"') {
            let end = q.find('"')?;
            (&q[..end], &q[end + 1..])
        } else {
            let end = after_eq.find(',').unwrap_or(after_eq.len());
            (after_eq[..end].trim(), &after_eq[end..])
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(val.to_string());
        }
        rest = next;
    }
    None
}

fn extract_unquoted_or_quoted(attrs: &str, name: &str) -> Option<String> {
    extract_attr(attrs, name)
}

fn parse_hex_iv(s: &str) -> Option<[u8; 16]> {
    let hex = s.trim().strip_prefix("0x").or_else(|| s.trim().strip_prefix("0X"))?;
    let padded = format!("{hex:0>32}");
    if padded.len() != 32 {
        return None;
    }
    let mut iv = [0u8; 16];
    for i in 0..16 {
        iv[i] = u8::from_str_radix(&padded[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(iv)
}

fn decrypt_aes128(key: &[u8; 16], iv: &[u8; 16], buf: &mut [u8]) -> Res<Vec<u8>> {
    let dec = cbc::Decryptor::<Aes128>::new(key.into(), iv.into());
    let plain = dec
        .decrypt_padded_mut::<Pkcs7>(buf)
        .map_err(|_| "ошибка расшифровки HLS-сегмента".to_string())?;
    Ok(plain.to_vec())
}

/// Разрешает относительный путь сегмента или ключа относительно URL плейлиста.
pub fn resolve_url(base: &str, rel: &str) -> String {
    if let Ok(u) = reqwest::Url::parse(base).and_then(|u| u.join(rel)) {
        return u.to_string();
    }
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    if rel.starts_with("//") {
        let scheme = base.split_once("://").map(|(s, _)| s).unwrap_or("https");
        return format!("{scheme}:{rel}");
    }
    let path_part = base.split_once('?').map(|(p, _)| p).unwrap_or(base);
    if let Some(slash) = path_part.rfind('/') {
        format!("{}{}", &path_part[..=slash], rel.trim_start_matches('/'))
    } else if path_part.is_empty() {
        rel.to_string()
    } else {
        format!("{path_part}/{}", rel.trim_start_matches('/'))
    }
}

/// Извлекает элементарный аудиопоток (ADTS AAC / MP3) из 188-байтных пакетов MPEG-TS.
pub fn demux_mpegts_audio(ts: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ts.len());
    let mut audio_pid: Option<u16> = None;
    let mut i = 0;
    while i + 188 <= ts.len() {
        if ts[i] != 0x47 {
            i += 1;
            continue;
        }
        let pkt = &ts[i..i + 188];
        i += 188;
        if (pkt[1] & 0x80) != 0 || (pkt[3] & 0xC0) != 0 {
            continue;
        }
        let pusi = (pkt[1] & 0x40) != 0;
        let pid = u16::from_be_bytes([pkt[1] & 0x1F, pkt[2]]);
        if pid == 0 || pid == 0x1FFF {
            continue;
        }
        let afc = (pkt[3] >> 4) & 0x03;
        let mut off = 4usize;
        if afc == 2 || afc == 3 {
            let afl = pkt[4] as usize;
            off = 5 + afl;
        }
        if afc == 0 || afc == 2 || off >= 188 {
            continue;
        }
        let mut payload = &pkt[off..];
        if pusi {
            if payload.len() < 9 || payload[0] != 0 || payload[1] != 0 || payload[2] != 1 {
                continue;
            }
            let stream_id = payload[3];
            // Аудиопоток MPEG-TS (0xC0..=0xDF).
            if (0xC0..=0xDF).contains(&stream_id) {
                audio_pid = Some(pid);
                let pes_hdr_len = payload[8] as usize;
                let skip = 9 + pes_hdr_len;
                if skip <= payload.len() {
                    payload = &payload[skip..];
                } else {
                    continue;
                }
            } else {
                continue;
            }
        }
        if audio_pid == Some(pid) {
            out.extend_from_slice(payload);
        }
    }
    out
}

