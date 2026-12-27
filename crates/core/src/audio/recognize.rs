//! Распознавание музыки по аудиопотоку (акустический отпечаток формата Shazam v5).
//!
//! Чистый Rust без внешних DSP-зависимостей:
//! - даунмикс в моно + антиалиасинговый даунсэмплинг до 16 кГц `i16`;
//! - 2048-точечное БПФ с окном Ханна, шаг 128 сэмплов;
//! - выделение спектральных пиков по 4 полосам (`250..5500` Гц);
//! - бинарная упаковка с IEEE CRC-32 и запрос к `amp.shazam.com/discovery/v5`.

use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
const DATA_URI_PREFIX: &str = "data:audio/vnd.shazam.sig;base64,";
const FFT_SIZE: usize = 2048;
const FFT_BINS: usize = FFT_SIZE / 2 + 1; // 1025
const HOP_SIZE: usize = 128;

const USER_AGENTS: &[&str] = &[
    "Dalvik/2.1.0 (Linux; U; Android 11; Pixel 5 Build/RQ3A.210805.001.A1)",
    "Dalvik/2.1.0 (Linux; U; Android 12; SM-G991B Build/SP1A.210812.016)",
    "Dalvik/2.1.0 (Linux; U; Android 13; Pixel 7 Build/TQ3A.230805.001)",
    "Dalvik/2.1.0 (Linux; U; Android 10; SM-G973F Build/QP1A.190711.020)",
];

/// Результат распознавания трека.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecognizedTrack {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: Option<String>,
}

impl RecognizedTrack {
    /// Запрос для поиска этого трека в Яндекс Музыке / VK Музыке.
    pub fn search_query(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else if self.title.is_empty() {
            self.artist.clone()
        } else {
            format!("{} — {}", self.artist, self.title)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum FrequencyBand {
    Hz250To520 = 0,
    Hz520To1450 = 1,
    Hz1450To3500 = 2,
    Hz3500To5500 = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrequencyPeak {
    pub fft_pass_number: u32,
    pub peak_magnitude: u16,
    pub corrected_peak_frequency_bin: u16,
}

/// Готовая акустическая сигнатура Shazam.
#[derive(Clone, Debug)]
pub struct Signature {
    pub sample_rate_hz: u32,
    pub number_samples: u32,
    pub bands: BTreeMap<FrequencyBand, Vec<FrequencyPeak>>,
}

impl Signature {
    /// Длительность проанализированного фрагмента в миллисекундах.
    pub fn sample_ms(&self) -> u32 {
        if self.sample_rate_hz == 0 {
            return 0;
        }
        ((u64::from(self.number_samples) * 1000) / u64::from(self.sample_rate_hz)) as u32
    }

    /// Общее число найденных спектральных пиков во всех полосах.
    pub fn peak_count(&self) -> usize {
        self.bands.values().map(Vec::len).sum()
    }

    /// Упаковать сигнатуру в бинарный пакет формата Shazam.
    pub fn encode_binary(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(512);
        let sr_id: u32 = match self.sample_rate_hz {
            8000 => 1,
            11025 => 2,
            16000 => 3,
            32000 => 4,
            44100 => 5,
            48000 => 6,
            _ => 3,
        };
        let shifted_sr = sr_id << 27;
        let samples_adj = self.number_samples.saturating_add((self.sample_rate_hz as f32 * 0.24) as u32);
        let fixed_val: u32 = (15 << 19) + 0x40000;

        // Заголовок 48 байт.
        push_u32(&mut out, 0xcafe_2580); // magic1
        push_u32(&mut out, 0); // crc32 (заполняется в конце)
        push_u32(&mut out, 0); // size_minus_header (заполняется в конце)
        push_u32(&mut out, 0x9411_9c00); // magic2
        push_u32(&mut out, 0);
        push_u32(&mut out, 0);
        push_u32(&mut out, 0);
        push_u32(&mut out, shifted_sr);
        push_u32(&mut out, 0);
        push_u32(&mut out, 0);
        push_u32(&mut out, samples_adj);
        push_u32(&mut out, fixed_val);

        // Первый TLV-маркер: повторяет длину полезной нагрузки.
        push_u32(&mut out, 0x4000_0000);
        push_u32(&mut out, 0);

        for (&band, peaks) in &self.bands {
            if peaks.is_empty() {
                continue;
            }
            let mut body = Vec::with_capacity(peaks.len() * 5);
            let mut last_pass: u32 = 0;
            for p in peaks {
                let delta = p.fft_pass_number.saturating_sub(last_pass);
                if delta >= 255 {
                    body.push(0xff);
                    push_u32(&mut body, p.fft_pass_number);
                    last_pass = p.fft_pass_number;
                }
                let step = p.fft_pass_number.saturating_sub(last_pass).min(254) as u8;
                body.push(step);
                body.extend_from_slice(&p.peak_magnitude.to_le_bytes());
                body.extend_from_slice(&p.corrected_peak_frequency_bin.to_le_bytes());
                last_pass = p.fft_pass_number;
            }
            push_u32(&mut out, 0x6003_0040 + band as u32);
            push_u32(&mut out, body.len() as u32);
            out.extend_from_slice(&body);
            let pad = (4 - (body.len() % 4)) % 4;
            out.resize(out.len() + pad, 0);
        }

        let size_minus_header = (out.len().saturating_sub(48)) as u32;
        out[8..12].copy_from_slice(&size_minus_header.to_le_bytes());
        out[52..56].copy_from_slice(&size_minus_header.to_le_bytes());
        let crc = crc32_ieee(&out[8..]);
        out[4..8].copy_from_slice(&crc.to_le_bytes());
        out
    }

    /// Data-URI вида `data:audio/vnd.shazam.sig;base64,...`.
    pub fn encode_uri(&self) -> String {
        let bin = self.encode_binary();
        let b64 = base64::engine::general_purpose::STANDARD.encode(bin);
        format!("{DATA_URI_PREFIX}{b64}")
    }
}

/// Потоковый генератор акустической сигнатуры (16 кГц моно `i16`).
pub struct SignatureGenerator {
    ring: [i16; FFT_SIZE],
    ring_idx: usize,
    window: [f32; FFT_SIZE],
    fft_re: [f32; FFT_SIZE],
    fft_im: [f32; FFT_SIZE],
    fft_outputs: Vec<[f32; FFT_BINS]>,
    fft_idx: usize,
    spread_outputs: Vec<[f32; FFT_BINS]>,
    spread_idx: usize,
    num_spread: u32,
    pending_16k: Vec<i16>,
    // Состояние антиалиасингового даунсэмплера (для произвольного `src_rate` → 16 кГц).
    resample_phase: f64,
    resample_acc: f64,
    resample_cnt: u32,
    sig: Signature,
}

impl Default for SignatureGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl SignatureGenerator {
    pub fn new() -> Self {
        // Окно Ханна длиной 2048 без крайних нулей (эквивалент таблицы SongRec).
        let mut window = [0.0f32; FFT_SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            *w = (0.5 * (1.0 - (TAU * (i + 1) as f64 / (FFT_SIZE as f64 + 1.0)).cos())) as f32;
        }
        Self {
            ring: [0; FFT_SIZE],
            ring_idx: 0,
            window,
            fft_re: [0.0; FFT_SIZE],
            fft_im: [0.0; FFT_SIZE],
            fft_outputs: vec![[0.0; FFT_BINS]; 256],
            fft_idx: 0,
            spread_outputs: vec![[0.0; FFT_BINS]; 256],
            spread_idx: 0,
            num_spread: 0,
            pending_16k: Vec::with_capacity(1024),
            resample_phase: 0.0,
            resample_acc: 0.0,
            resample_cnt: 0,
            sig: Signature {
                sample_rate_hz: TARGET_SAMPLE_RATE,
                number_samples: 0,
                bands: BTreeMap::new(),
            },
        }
    }

    /// Подать интерливный буфер `f32` (`-1.0..=1.0`) с произвольной частотой и числом каналов.
    /// Возвращает мгновенный уровень громкости RMS (`0.0..=1.0`) для индикатора.
    pub fn push_f32(&mut self, interleaved: &[f32], src_rate: u32, channels: u16) -> f32 {
        let ch = channels.max(1) as usize;
        if src_rate == 0 || interleaved.len() < ch {
            return 0.0;
        }
        let frames = interleaved.len() / ch;
        let step = f64::from(src_rate) / f64::from(TARGET_SAMPLE_RATE);
        let mut sq_sum = 0.0f64;

        for f in 0..frames {
            let base = f * ch;
            let mut mono = 0.0f64;
            for c in 0..ch {
                mono += f64::from(interleaved[base + c]);
            }
            mono /= ch as f64;
            sq_sum += mono * mono;

            if step >= 1.0 {
                // Box-фильтр (усреднение по шагу децимации) гасит частоты выше Найквиста 8 кГц.
                self.resample_acc += mono;
                self.resample_cnt += 1;
                self.resample_phase += 1.0;
                if self.resample_phase >= step {
                    self.resample_phase -= step;
                    let avg = self.resample_acc / f64::from(self.resample_cnt.max(1));
                    self.resample_acc = 0.0;
                    self.resample_cnt = 0;
                    let s = (avg.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                    self.pending_16k.push(s);
                }
            } else {
                // Апсэмплинг, если источник ниже 16 кГц.
                let s = (mono.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                self.resample_phase += 1.0 / step;
                while self.resample_phase >= 1.0 {
                    self.resample_phase -= 1.0;
                    self.pending_16k.push(s);
                }
            }
        }

        self.drain_pending();
        ((sq_sum / frames.max(1) as f64).sqrt() as f32).clamp(0.0, 1.0)
    }

    /// Подать готовые моно-сэмплы 16 кГц `i16`. Возвращает RMS (`0.0..=1.0`).
    pub fn push_s16_16k(&mut self, mono_16k: &[i16]) -> f32 {
        if mono_16k.is_empty() {
            return 0.0;
        }
        let mut sq_sum = 0.0f64;
        for &s in mono_16k {
            let v = f64::from(s) / 32768.0;
            sq_sum += v * v;
        }
        self.pending_16k.extend_from_slice(mono_16k);
        self.drain_pending();
        ((sq_sum / mono_16k.len() as f64).sqrt() as f32).clamp(0.0, 1.0)
    }

    /// Текущая длительность накопленного аудио в секундах.
    pub fn duration_secs(&self) -> f32 {
        self.sig.number_samples as f32 / TARGET_SAMPLE_RATE as f32
    }

    /// Снимок текущей сигнатуры (можно отправлять на сервер, продолжая запись).
    pub fn snapshot(&self) -> Signature {
        self.sig.clone()
    }

    fn drain_pending(&mut self) {
        let full_chunks = self.pending_16k.len() / HOP_SIZE;
        if full_chunks == 0 {
            return;
        }
        let take = full_chunks * HOP_SIZE;
        let drained: Vec<i16> = self.pending_16k.drain(..take).collect();
        for chunk in drained.as_chunks::<HOP_SIZE>().0 {
            self.sig.number_samples = self.sig.number_samples.saturating_add(HOP_SIZE as u32);
            self.process_hop(chunk);
            self.spread_peaks();
            self.num_spread += 1;
            if self.num_spread >= 46 {
                self.recognize_peaks();
            }
        }
    }

    fn process_hop(&mut self, hop: &[i16]) {
        self.ring[self.ring_idx..self.ring_idx + HOP_SIZE].copy_from_slice(hop);
        self.ring_idx = (self.ring_idx + HOP_SIZE) & (FFT_SIZE - 1);

        for i in 0..FFT_SIZE {
            let sample = self.ring[(i + self.ring_idx) & (FFT_SIZE - 1)] as f32;
            self.fft_re[i] = sample * self.window[i];
            self.fft_im[i] = 0.0;
        }
        fft_2048(&mut self.fft_re, &mut self.fft_im);

        let out = &mut self.fft_outputs[self.fft_idx];
        let norm = (1u32 << 17) as f32;
        for (i, dst) in out.iter_mut().enumerate() {
            let mag2 = self.fft_re[i] * self.fft_re[i] + self.fft_im[i] * self.fft_im[i];
            *dst = (mag2 / norm).max(1e-10);
        }
        self.fft_idx = (self.fft_idx + 1) & 255;
    }

    fn spread_peaks(&mut self) {
        let prev_fft = self.fft_idx.wrapping_sub(1) & 255;
        let src = self.fft_outputs[prev_fft];
        let mut spread = src;
        for pos in 0..=(FFT_BINS - 3) {
            spread[pos] = spread[pos].max(spread[pos + 1]).max(spread[pos + 2]);
        }
        self.spread_outputs[self.spread_idx] = spread;

        for &back in &[1usize, 3, 6] {
            let idx = self.spread_idx.wrapping_sub(back) & 255;
            let dst = &mut self.spread_outputs[idx];
            for pos in 0..FFT_BINS {
                if spread[pos] > dst[pos] {
                    dst[pos] = spread[pos];
                }
            }
        }
        self.spread_idx = (self.spread_idx + 1) & 255;
    }

    fn recognize_peaks(&mut self) {
        let fft_m46 = self.fft_outputs[self.fft_idx.wrapping_sub(46) & 255];
        let spr_m49 = self.spread_outputs[self.spread_idx.wrapping_sub(49) & 255];

        for bin in 10..=1014 {
            let val = fft_m46[bin];
            if val < 1.0 / 64.0 || val < spr_m49[bin - 1] {
                continue;
            }
            let mut max_neighbor = 0.0f32;
            for &off in &[-10isize, -7, -4, -3, 1, 2, 5, 8] {
                let idx = (bin as isize + off) as usize;
                max_neighbor = max_neighbor.max(spr_m49[idx]);
            }
            if val <= max_neighbor {
                continue;
            }
            let mut max_time = max_neighbor;
            for &off in &[
                -53isize, -45, 165, 172, 179, 186, 193, 200, 214, 221, 228, 235, 242, 249,
            ] {
                let idx = (self.spread_idx as isize + off).rem_euclid(256) as usize;
                max_time = max_time.max(self.spread_outputs[idx][bin - 1]);
            }
            if val <= max_time {
                continue;
            }

            let pass = self.num_spread - 46;
            let mag = val.ln().max(1.0 / 64.0) * 1477.3 + 6144.0;
            let mag_before = fft_m46[bin - 1].ln().max(1.0 / 64.0) * 1477.3 + 6144.0;
            let mag_after = fft_m46[bin + 1].ln().max(1.0 / 64.0) * 1477.3 + 6144.0;
            let var1 = mag * 2.0 - mag_before - mag_after;
            if var1 <= 0.0 {
                continue;
            }
            let var2 = (mag_after - mag_before) * 32.0 / var1;
            let corrected = ((bin as i32) * 64 + var2 as i32).clamp(0, i32::from(u16::MAX)) as u16;
            let freq_hz = f32::from(corrected) * (16000.0 / 2.0 / 1024.0 / 64.0);
            let band = match freq_hz as i32 {
                250..=519 => FrequencyBand::Hz250To520,
                520..=1449 => FrequencyBand::Hz520To1450,
                1450..=3499 => FrequencyBand::Hz1450To3500,
                3500..=5500 => FrequencyBand::Hz3500To5500,
                _ => continue,
            };
            self.sig.bands.entry(band).or_default().push(FrequencyPeak {
                fft_pass_number: pass,
                peak_magnitude: mag.clamp(0.0, f32::from(u16::MAX)) as u16,
                corrected_peak_frequency_bin: corrected,
            });
        }
    }
}

/// Отправить сигнатуру на Shazam discovery v5 и разобрать ответ.
pub fn recognize_signature(sig: &Signature) -> Result<Option<RecognizedTrack>, String> {
    if sig.peak_count() == 0 {
        return Ok(None);
    }
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let body = json!({
        "geolocation": {
            "altitude": 300,
            "latitude": 55.75,
            "longitude": 37.62
        },
        "signature": {
            "samplems": sig.sample_ms(),
            "timestamp": ts_ms as u32,
            "uri": sig.encode_uri()
        },
        "timestamp": ts_ms as u32,
        "timezone": "Europe/Moscow"
    });

    let uuid1 = uuid4().to_uppercase();
    let uuid2 = uuid4();
    let url = format!("https://amp.shazam.com/discovery/v5/ru/RU/android/-/tag/{uuid1}/{uuid2}");
    let ua = USER_AGENTS[(ts_ms as usize) % USER_AGENTS.len()];

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(ua)
        .build()
        .map_err(|e| format!("HTTP-клиент: {e}"))?;

    let resp = client
        .post(&url)
        .query(&[
            ("sync", "true"),
            ("webv3", "true"),
            ("sampling", "true"),
            ("connected", ""),
            ("shazamapiversion", "v3"),
            ("sharehub", "true"),
            ("video", "v3"),
        ])
        .header("Content-Language", "ru_RU")
        .json(&body)
        .send()
        .map_err(|e| format!("сеть: {}", crate::config::chain(&e)))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("Shazam HTTP {}", status.as_u16()));
    }
    let json: Value = resp.json().map_err(|e| format!("ответ Shazam: {e}"))?;
    Ok(parse_shazam_response(&json))
}

/// Извлечь распознанный трек из JSON-ответа Shazam discovery v5.
pub fn parse_shazam_response(v: &Value) -> Option<RecognizedTrack> {
    let track = v.get("track").or_else(|| {
        v.get("matches")
            .and_then(|m| m.as_array())
            .and_then(|arr| arr.first())
            .and_then(|m| m.get("track"))
    })?;
    let title = track.get("title").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let artist = track.get("subtitle").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if title.is_empty() && artist.is_empty() {
        return None;
    }
    let cover_url = track
        .get("images")
        .and_then(|i| i.get("coverarthq").or_else(|| i.get("coverart")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
        .map(str::to_string);
    let album = track
        .get("sections")
        .and_then(Value::as_array)
        .and_then(|secs| {
            secs.iter().find_map(|s| {
                s.get("metadata").and_then(Value::as_array).and_then(|meta| {
                    meta.iter().find_map(|m| {
                        let k = m.get("title").and_then(Value::as_str)?;
                        (k.eq_ignore_ascii_case("Album") || k == "Альбом")
                            .then(|| m.get("text").and_then(Value::as_str).map(str::to_string))
                            .flatten()
                    })
                })
            })
        })
        .unwrap_or_default();
    Some(RecognizedTrack { title, artist, album, cover_url })
}

fn push_u32(dst: &mut Vec<u8>, v: u32) {
    dst.extend_from_slice(&v.to_le_bytes());
}

/// Стандартный IEEE CRC-32 (`0xEDB88320`).
fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn uuid4() -> String {
    use sha2::{Digest, Sha256};
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let h = Sha256::digest(format!("shazam:{t}:{n}:{}", std::process::id()));
    let mut b = [0u8; 16];
    b.copy_from_slice(&h[..16]);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// Итеративное прямое БПФ Кули-Тьюки по основанию 2 длиной `2048`.
fn fft_2048(re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
    // Бит-реверсивная перестановка.
    let mut j = 0usize;
    for i in 1..FFT_SIZE {
        let mut bit = FFT_SIZE >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= FFT_SIZE {
        let half = len >> 1;
        let angle = -TAU / len as f64;
        let wlen_re = angle.cos() as f32;
        let wlen_im = angle.sin() as f32;
        let mut start = 0usize;
        while start < FFT_SIZE {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..half {
                let a = start + k;
                let b = a + half;
                let tr = re[b] * w_re - im[b] * w_im;
                let ti = re[b] * w_im + im[b] * w_re;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            start += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_ieee_vector() {
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn fft_2048_peaks_at_expected_bin() {
        // Синус с ровно 128 периодами на 2048 сэмплов (1000 Гц при 16 кГц) -> бин 128.
        let mut re = [0.0f32; FFT_SIZE];
        let mut im = [0.0f32; FFT_SIZE];
        for (i, dst) in re.iter_mut().enumerate() {
            *dst = (TAU * 128.0 * i as f64 / FFT_SIZE as f64).sin() as f32;
        }
        fft_2048(&mut re, &mut im);
        let mag = |k: usize| (re[k] * re[k] + im[k] * im[k]).sqrt();
        assert!((mag(128) - 1024.0).abs() < 1e-2, "bin 128 mag={}", mag(128));
        assert!(mag(127) < 1e-2);
        assert!(mag(129) < 1e-2);
    }

    #[test]
    fn signature_header_and_crc_are_valid() {
        let mut gen = SignatureGenerator::new();
        // Подаём 4 секунды сложного гармонического сигнала (48 кГц стерео), чтобы родились пики.
        let sr = 48_000u32;
        let frames = sr as usize * 4;
        let mut buf = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f64 / f64::from(sr);
            // Модулированные по амплитуде тоны в разных полосах, чтобы сработал временной максимум.
            let env = (0.5 + 0.5 * (TAU * 1.5 * t).sin()) as f32;
            let s = env
                * (0.35 * (TAU * 440.0 * t).sin() as f32
                    + 0.35 * (TAU * 1100.0 * t).sin() as f32
                    + 0.25 * (TAU * 2400.0 * t).sin() as f32);
            buf.push(s);
            buf.push(s);
        }
        let rms = gen.push_f32(&buf, sr, 2);
        assert!(rms > 0.1);
        assert!((gen.duration_secs() - 4.0).abs() < 0.05);

        let sig = gen.snapshot();
        assert!(sig.peak_count() > 0, "должны выделиться спектральные пики");
        let bin = sig.encode_binary();
        assert!(bin.len() > 56);
        assert_eq!(u32::from_le_bytes(bin[0..4].try_into().unwrap()), 0xcafe_2580);
        let stored_crc = u32::from_le_bytes(bin[4..8].try_into().unwrap());
        assert_eq!(stored_crc, crc32_ieee(&bin[8..]));
        let size_minus = u32::from_le_bytes(bin[8..12].try_into().unwrap()) as usize;
        assert_eq!(size_minus, bin.len() - 48);
        assert_eq!(u32::from_le_bytes(bin[12..16].try_into().unwrap()), 0x9411_9c00);
        assert_eq!(u32::from_le_bytes(bin[48..52].try_into().unwrap()), 0x4000_0000);
        assert_eq!(u32::from_le_bytes(bin[52..56].try_into().unwrap()) as usize, size_minus);
        assert!(sig.encode_uri().starts_with(DATA_URI_PREFIX));
    }

    #[test]
    fn parses_shazam_match_and_empty_responses() {
        let empty = json!({"matches": [], "tagid": "abc"});
        assert_eq!(parse_shazam_response(&empty), None);

        let found = json!({
            "matches": [{"id": "123"}],
            "track": {
                "title": "Группа крови",
                "subtitle": "Кино",
                "images": { "coverarthq": "https://example.com/hq.jpg" },
                "sections": [{
                    "type": "SONG",
                    "metadata": [{ "title": "Альбом", "text": "Группа крови" }]
                }]
            }
        });
        let r = parse_shazam_response(&found).expect("должен распознаться");
        assert_eq!(r.title, "Группа крови");
        assert_eq!(r.artist, "Кино");
        assert_eq!(r.album, "Группа крови");
        assert_eq!(r.cover_url.as_deref(), Some("https://example.com/hq.jpg"));
        assert_eq!(r.search_query(), "Кино — Группа крови");
    }
}
