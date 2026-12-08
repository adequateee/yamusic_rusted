//! Локальный анализ играющего трека: BPM (на базе вейвлет-преобразования D4, детектора
//! огибающей и автокорреляции, по мотивам `not-jan/bpm-analyzer`) и тональность по алгоритму
//! Крумхансла–Шмуклера (Krumhansl–Schmuckler) поверх хромаграммы из STFT.

use crate::audio::decode::Decoded;
use crate::audio::stream::Buf;
use rodio::Source;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Целевая частота дискретизации для анализа, как в `bpm-analyzer` (22.05 кГц).
const TARGET_RATE: f32 = 22050.0;
/// Сколько секунд с начала трека максимум декодируем для анализа.
const MAX_ANALYZE_SECS: usize = 75;
/// Общая частота огибающей для всех полос DWT (`22050 / 64 = 344.53125 Гц`).
const DWT_LEVELS: usize = 4;
const ENV_DECIM_FROM_22K: usize = 64;
const ENV_RATE: f32 = TARGET_RATE / ENV_DECIM_FROM_22K as f32;

/// Размер окна STFT для хромаграммы (`22050 / 8192 ≈ 2.69 Гц` на бин — хватает даже для баса C2).
const FFT_SIZE: usize = 8192;
const FFT_HOP: usize = 4096;

/// Профили тональных весов Крумхансла–Кесслер (Krumhansl-Schmuckler, 1982/1990).
const MAJOR_PROFILE: [f32; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR_PROFILE: [f32; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

const MAJOR_NAMES: [&str; 12] = [
    "До мажор (C)",
    "Ре♭ мажор (D♭)",
    "Ре мажор (D)",
    "Ми♭ мажор (E♭)",
    "Ми мажор (E)",
    "Фа мажор (F)",
    "Фа♯ мажор (F♯)",
    "Соль мажор (G)",
    "Ля♭ мажор (A♭)",
    "Ля мажор (A)",
    "Си♭ мажор (B♭)",
    "Си мажор (B)",
];

const MINOR_NAMES: [&str; 12] = [
    "До минор (Cm)",
    "До♯ минор (C♯m)",
    "Ре минор (Dm)",
    "Ми♭ минор (E♭m)",
    "Ми минор (Em)",
    "Фа минор (Fm)",
    "Фа♯ минор (F♯m)",
    "Соль минор (Gm)",
    "Соль♯ минор (G♯m)",
    "Ля минор (Am)",
    "Си♭ минор (B♭m)",
    "Си минор (Bm)",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackAnalysis {
    pub track_id: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub bpm: Option<u16>,
    pub key_index: Option<usize>,
    pub key_minor: bool,
    pub key_confidence: f32,
    pub chroma: [f32; 12],
    pub analyzing: bool,
}

impl TrackAnalysis {
    pub fn key_label(&self) -> String {
        match self.key_index {
            Some(idx) if idx < 12 => {
                if self.key_minor {
                    MINOR_NAMES[idx].to_string()
                } else {
                    MAJOR_NAMES[idx].to_string()
                }
            }
            _ => String::new(),
        }
    }

    pub fn format_detail(&self, base_format: &str) -> String {
        let mut parts = Vec::new();
        if !base_format.is_empty() {
            parts.push(base_format.to_string());
        }
        if self.sample_rate > 0 {
            let khz = self.sample_rate as f32 / 1000.0;
            if (khz - khz.round()).abs() < 0.05 {
                parts.push(format!("{:.0} кГц", khz));
            } else {
                parts.push(format!("{:.1} кГц", khz));
            }
        }
        if self.channels == 1 {
            parts.push("Моно".to_string());
        } else if self.channels == 2 {
            parts.push("Стерео".to_string());
        } else if self.channels > 2 {
            parts.push(format!("{} кан.", self.channels));
        }
        parts.join(" · ")
    }
}

/// Читает до `MAX_ANALYZE_SECS` из скачанного/потокового буфера трека, ресемплирует в моно 22.05 кГц
/// и считает BPM + тональность + хромаграмму. При установке `cancel` досрочно возвращает `None`.
pub fn analyze_buf(
    track_id: &str,
    buf: &Arc<Buf>,
    cancel: &Arc<AtomicBool>,
) -> Option<TrackAnalysis> {
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let mut dec = Decoded::open(buf.reader_with_cancel(cancel.clone())).ok()?;
    let sample_rate = dec.sample_rate().max(1);
    let channels = dec.channels().max(1);
    let max_in_frames = (sample_rate as usize).saturating_mul(MAX_ANALYZE_SECS);
    let mono = decode_mono_22k(&mut dec, sample_rate, channels as usize, max_in_frames, cancel)?;
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    let mut out = analyze_pcm(&mono, cancel)?;
    out.track_id = track_id.to_string();
    out.sample_rate = sample_rate;
    out.channels = channels;
    out.analyzing = false;
    Some(out)
}

/// Чистый расчёт BPM и тональности по моно-сигналу на 22050 Гц (выделен отдельно для тестов).
pub fn analyze_pcm(mono: &[f32], cancel: &AtomicBool) -> Option<TrackAnalysis> {
    let active = trim_silence(mono);
    if active.len() < (TARGET_RATE as usize) * 3 {
        return Some(TrackAnalysis {
            analyzing: false,
            ..Default::default()
        });
    }

    // Для BPM пропускаем потенциально бесбитное интро (до 10 с, если трек достаточно длинный).
    let bpm_slice = if active.len() > (TARGET_RATE as usize) * 45 {
        let start = (TARGET_RATE as usize) * 10;
        let end = (start + (TARGET_RATE as usize) * 55).min(active.len());
        &active[start..end]
    } else {
        active
    };
    let bpm = detect_bpm(bpm_slice);
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    let key = detect_key_and_chroma(active, cancel);
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let (key_index, key_minor, key_confidence, chroma) = match key {
        Some((idx, minor, conf, chroma)) => (Some(idx), minor, conf, chroma),
        None => (None, false, 0.0, [0.0; 12]),
    };
    Some(TrackAnalysis {
        bpm,
        key_index,
        key_minor,
        key_confidence,
        chroma,
        analyzing: false,
        ..Default::default()
    })
}

fn decode_mono_22k(
    dec: &mut Decoded,
    sample_rate: u32,
    channels: usize,
    max_in_frames: usize,
    cancel: &AtomicBool,
) -> Option<Vec<f32>> {
    let expected_out = ((max_in_frames as f64) * (TARGET_RATE as f64) / (sample_rate as f64))
        .ceil() as usize
        + 16;
    let mut out = Vec::with_capacity(expected_out.min(MAX_ANALYZE_SECS * TARGET_RATE as usize + 64));

    let ratio = sample_rate as f64 / TARGET_RATE as f64;
    let mut frames_read = 0usize;

    if (ratio - 1.0).abs() < 0.01 {
        while frames_read < max_in_frames {
            if frames_read.is_multiple_of(4096) && cancel.load(Ordering::Relaxed) {
                return None;
            }
            let Some(m) = next_mono_frame(dec, channels) else {
                break;
            };
            out.push(m);
            frames_read += 1;
        }
        return Some(out);
    }

    if ratio > 1.0 {
        // Анти-алиасинговое блочное усреднение в целевой интервал [phase .. phase + ratio).
        let mut phase = 0.0f64;
        let mut acc = 0.0f32;
        let mut cnt = 0usize;
        while frames_read < max_in_frames {
            if frames_read.is_multiple_of(4096) && cancel.load(Ordering::Relaxed) {
                return None;
            }
            let Some(m) = next_mono_frame(dec, channels) else {
                break;
            };
            acc += m;
            cnt += 1;
            phase += 1.0;
            if phase >= ratio {
                out.push(acc / cnt as f32);
                acc = 0.0;
                cnt = 0;
                phase -= ratio;
            }
            frames_read += 1;
        }
        if cnt > 0 {
            out.push(acc / cnt as f32);
        }
    } else {
        // Редкий случай (например, 16 кГц): простая линейная интерполяция вверх до 22.05 кГц.
        let mut prev = next_mono_frame(dec, channels)?;
        let mut curr = next_mono_frame(dec, channels).unwrap_or(prev);
        let mut pos = 0.0f64;
        while frames_read < max_in_frames {
            if frames_read.is_multiple_of(4096) && cancel.load(Ordering::Relaxed) {
                return None;
            }
            while pos >= 1.0 {
                pos -= 1.0;
                prev = curr;
                let Some(next) = next_mono_frame(dec, channels) else {
                    out.push(prev);
                    return Some(out);
                };
                curr = next;
                frames_read += 1;
                if frames_read >= max_in_frames {
                    break;
                }
            }
            let t = pos as f32;
            out.push(prev + (curr - prev) * t);
            pos += ratio;
        }
    }

    Some(out)
}

#[inline]
fn next_mono_frame(dec: &mut Decoded, channels: usize) -> Option<f32> {
    let first = dec.next()?;
    if channels == 1 {
        return Some(first.clamp(-1.0, 1.0));
    }
    let mut sum = first;
    let mut got = 1usize;
    for _ in 1..channels {
        if let Some(s) = dec.next() {
            sum += s;
            got += 1;
        } else {
            break;
        }
    }
    Some((sum / got as f32).clamp(-1.0, 1.0))
}

/// Отбрасывает тишину в начале и конце, чтобы нули не сбивали автокорреляцию и хромаграмму.
fn trim_silence(samples: &[f32]) -> &[f32] {
    let block = (TARGET_RATE as usize) / 4; // 0.25 с
    if samples.len() <= block * 2 {
        return samples;
    }
    let is_loud = |chunk: &[f32]| -> bool {
        let energy: f32 = chunk.iter().map(|x| x * x).sum();
        (energy / chunk.len() as f32).sqrt() > 0.004
    };
    let mut start = 0usize;
    while start + block <= samples.len() && !is_loud(&samples[start..start + block]) {
        start += block;
    }
    if start >= samples.len() {
        return samples;
    }
    let mut end = samples.len();
    while end >= start + block && !is_loud(&samples[end - block..end]) {
        end -= block;
    }
    if end <= start {
        samples
    } else {
        &samples[start..end]
    }
}

/// Один уровень дискретного вейвлет-преобразования Daubechies-4 (Db4): возвращает `(approx, detail)`.
fn dwt_db4_step(input: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let sqrt3 = 3.0_f32.sqrt();
    let denom = 4.0 * 2.0_f32.sqrt();
    let h = [
        (1.0 + sqrt3) / denom,
        (3.0 + sqrt3) / denom,
        (3.0 - sqrt3) / denom,
        (1.0 - sqrt3) / denom,
    ];
    let g = [h[3], -h[2], h[1], -h[0]];

    let n = input.len();
    let half = n / 2;
    let mut approx = Vec::with_capacity(half);
    let mut detail = Vec::with_capacity(half);

    for i in 0..half {
        let idx = 2 * i;
        let s0 = input[idx];
        let s1 = input[(idx + 1) % n];
        let s2 = input[(idx + 2) % n];
        let s3 = input[(idx + 3) % n];
        approx.push(h[0] * s0 + h[1] * s1 + h[2] * s2 + h[3] * s3);
        detail.push(g[0] * s0 + g[1] * s1 + g[2] * s2 + g[3] * s3);
    }
    (approx, detail)
}

/// Полное двухполупериодное выпрямление + однополюсный ФНЧ + приведение полосы к `ENV_RATE` (344.53 Гц)
/// + полуволновая производная для выделения атак ударных.
fn band_onset_envelope(band: &[f32], decimation_to_env: usize, band_rate: f32) -> Vec<f32> {
    if band.len() < decimation_to_env * 4 {
        return Vec::new();
    }
    // Постоянная времени ~25 мс, как в огибающей `alpha_lpf` у `bpm-analyzer`.
    let alpha = (-1.0 / (0.025 * band_rate)).exp().clamp(0.85, 0.998);
    let one_minus = 1.0 - alpha;

    let out_len = band.len() / decimation_to_env;
    let mut env = Vec::with_capacity(out_len);
    let mut prev = 0.0f32;
    let mut acc = 0.0f32;
    let mut cnt = 0usize;

    for &x in band {
        let rect = x.abs();
        prev = one_minus * rect + alpha * prev;
        acc += prev;
        cnt += 1;
        if cnt == decimation_to_env {
            env.push(acc / decimation_to_env as f32);
            acc = 0.0;
            cnt = 0;
        }
    }

    if env.len() < 8 {
        return Vec::new();
    }

    // Полуволновая разность (усиливает фронты бочки/малого/хэтов) + доля самой огибающей.
    let mut onset = Vec::with_capacity(env.len());
    onset.push(0.0);
    for i in 1..env.len() {
        let diff = (env[i] - env[i - 1]).max(0.0);
        onset.push(diff * 0.75 + env[i] * 0.25);
    }

    // Удаление среднего и нормировка по СКО, чтобы разные частотные полосы честно суммировались.
    let mean = onset.iter().sum::<f32>() / onset.len() as f32;
    let mut var = 0.0f32;
    for v in &mut onset {
        *v -= mean;
        var += *v * *v;
    }
    let std = (var / onset.len() as f32).sqrt();
    if std > 1e-6 {
        for v in &mut onset {
            *v /= std;
        }
    }
    onset
}

/// Детектор BPM по схеме Tzanetakis/Essl/Cook & `not-jan/bpm-analyzer`:
/// 4-уровневый DWT (Daubechies D4) -> выпрямление + ФНЧ огибающей -> взвешенная сумма полос ->
/// автокорреляция и отбор лучшего периода с гармонической проверкой.
pub fn detect_bpm(samples: &[f32]) -> Option<u16> {
    if samples.len() < (TARGET_RATE as usize) * 3 {
        return None;
    }

    let mut cur = samples.to_vec();
    let mut bands: Vec<(Vec<f32>, usize, f32)> = Vec::with_capacity(DWT_LEVELS + 1);
    let mut decimated = 1usize;
    let mut rate = TARGET_RATE;

    for _ in 0..DWT_LEVELS {
        if cur.len() < 16 {
            break;
        }
        let (approx, detail) = dwt_db4_step(&cur);
        decimated *= 2;
        rate *= 0.5;
        let to_env = (ENV_DECIM_FROM_22K / decimated).max(1);
        bands.push((detail, to_env, rate));
        cur = approx;
    }
    // Последняя аппроксимация (< ~688 Гц): бочка и низкий бас.
    let low_to_env = (ENV_DECIM_FROM_22K / decimated).max(1);
    bands.push((cur, low_to_env, rate));

    // Веса полос: бас/бочка (last), снэйр/вокал (d2, d3), транзиенты/хэты (d0, d1).
    let mut envelopes: Vec<(Vec<f32>, f32)> = Vec::with_capacity(bands.len());
    for (idx, (band, decim, brate)) in bands.into_iter().enumerate() {
        let weight = match idx {
            0 => 1.0, // d0: 5.5 - 11 kHz
            1 => 1.2, // d1: 2.75 - 5.5 kHz
            2 => 1.5, // d2: 1.37 - 2.75 kHz
            3 => 1.2, // d3: 0.69 - 1.37 kHz
            _ => 1.6, // a3: < 688 Hz (kick/sub)
        };
        let env = band_onset_envelope(&band, decim, brate);
        if !env.is_empty() {
            envelopes.push((env, weight));
        }
    }

    let min_len = envelopes.iter().map(|(e, _)| e.len()).min().unwrap_or(0);
    if min_len < (ENV_RATE as usize) * 2 {
        return None;
    }

    let mut combined = vec![0.0f32; min_len];
    for (env, w) in &envelopes {
        for i in 0..min_len {
            combined[i] += env[i] * w;
        }
    }

    let mean = combined.iter().sum::<f32>() / min_len as f32;
    for v in &mut combined {
        *v -= mean;
    }

    // Нужны лаги до ~4 тактов при 60 BPM (до ~4 с) для субгармонической проверки.
    let max_lag = ((ENV_RATE * 4.2) as usize).min(min_len / 2);
    if max_lag < 40 {
        return None;
    }

    let mut ac = vec![0.0f32; max_lag];
    let energy0: f32 = combined.iter().map(|x| x * x).sum::<f32>() / min_len as f32;
    if energy0 <= 1e-8 {
        return None;
    }
    for lag in 1..max_lag {
        let len = min_len - lag;
        let mut sum = 0.0f32;
        for i in 0..len {
            sum += combined[i] * combined[i + lag];
        }
        ac[lag] = (sum / len as f32) / energy0;
    }

    let ac_at = |lag_f: f32| -> f32 {
        if lag_f < 1.0 || lag_f >= (max_lag - 1) as f32 {
            return 0.0;
        }
        let lo = lag_f.floor() as usize;
        let frac = lag_f - lo as f32;
        ac[lo] * (1.0 - frac) + ac[lo + 1] * frac
    };

    // Поиск темпа от 60 до 190 BPM с учётом кратных периодов (2T, 3T, 4T) и мягкого
    // перцептивного априора около ~124 BPM (подавляет октавные ошибки).
    let mut best_bpm = 0.0f32;
    let mut best_score = f32::NEG_INFINITY;
    let mut bpm = 60.0f32;
    while bpm <= 190.0 {
        let t = ENV_RATE * 60.0 / bpm;
        let raw = ac_at(t).max(0.0)
            + 0.55 * ac_at(2.0 * t).max(0.0)
            + 0.25 * ac_at(3.0 * t).max(0.0)
            + 0.20 * ac_at(4.0 * t).max(0.0);
        let oct = (bpm / 124.0).log2();
        let prior = (-0.5 * (oct / 0.85).powi(2)).exp();
        let score = raw * (0.80 + 0.20 * prior);
        if score > best_score {
            best_score = score;
            best_bpm = bpm;
        }
        bpm += 0.25;
    }

    if best_bpm <= 0.0 || best_score <= 0.01 {
        return None;
    }

    // Если на половинном лаге (2x BPM) почти та же энергия автокорреляции, выбранный пик — субгармоника (half-time).
    let t_best = ENV_RATE * 60.0 / best_bpm;
    if 2.0 * best_bpm <= 190.0 && ac_at(0.5 * t_best) >= 0.72 * ac_at(t_best).max(1e-4) {
        best_bpm *= 2.0;
    }

    // Локальная параболическая уточнёнка пика автокорреляции вокруг найденного лага.
    let approx_lag = (ENV_RATE * 60.0 / best_bpm).round() as usize;
    let search_lo = approx_lag.saturating_sub(3).max(1);
    let search_hi = (approx_lag + 3).min(max_lag - 2);
    let mut peak_lag = approx_lag;
    let mut peak_val = ac[approx_lag];
    for (l, &val) in ac.iter().enumerate().take(search_hi + 1).skip(search_lo) {
        if val > peak_val {
            peak_val = val;
            peak_lag = l;
        }
    }
    let mut refined_lag = peak_lag as f32;
    if peak_lag > 1 && peak_lag + 1 < max_lag {
        let y0 = ac[peak_lag - 1];
        let y1 = ac[peak_lag];
        let y2 = ac[peak_lag + 1];
        let denom = y0 - 2.0 * y1 + y2;
        if denom.abs() > 1e-6 {
            let delta = (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5);
            refined_lag += delta;
        }
    }

    let final_bpm = (ENV_RATE * 60.0 / refined_lag).round();
    if !(55.0..=210.0).contains(&final_bpm) {
        return None;
    }
    Some(final_bpm as u16)
}

/// Итеративный Radix-2 Cooley-Tukey FFT на месте (для степени двойки `N`).
fn fft_in_place(buf: &mut [(f32, f32)]) {
    let n = buf.len();
    debug_assert!(n.is_power_of_two());

    // Перестановка бит-реверсом.
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len / 2;
        let angle = -2.0 * PI / len as f32;
        let (w_sin, w_cos) = angle.sin_cos();
        for start in (0..n).step_by(len) {
            let mut wr = 1.0f32;
            let mut wi = 0.0f32;
            for k in 0..half {
                let even = buf[start + k];
                let odd = buf[start + k + half];
                let tr = wr * odd.0 - wi * odd.1;
                let ti = wr * odd.1 + wi * odd.0;
                buf[start + k] = (even.0 + tr, even.1 + ti);
                buf[start + k + half] = (even.0 - tr, even.1 - ti);
                let next_wr = wr * w_cos - wi * w_sin;
                wi = wr * w_sin + wi * w_cos;
                wr = next_wr;
            }
        }
        len *= 2;
    }
}

/// Строит 12-полосную хромаграмму по STFT и определяет тональность методом Крумхансла–Шмуклера.
pub fn detect_key_and_chroma(
    samples: &[f32],
    cancel: &AtomicBool,
) -> Option<(usize, bool, f32, [f32; 12])> {
    if samples.len() < FFT_SIZE {
        return None;
    }

    // Окно Ханна для подавления спектральной утечки.
    let hann: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / FFT_SIZE as f32).cos()))
        .collect();

    // Таблица проекции бинов [60 Гц .. 2500 Гц] на 12 классов высот с гауссовым окном.
    let bin_lo = ((60.0 * FFT_SIZE as f32) / TARGET_RATE).ceil() as usize;
    let bin_hi = (((2500.0 * FFT_SIZE as f32) / TARGET_RATE).floor() as usize).min(FFT_SIZE / 2 - 1);
    let mut bin_weights: Vec<(usize, [(f32, usize); 2])> = Vec::with_capacity(bin_hi.saturating_sub(bin_lo) + 1);
    for k in bin_lo..=bin_hi {
        let freq = k as f32 * TARGET_RATE / FFT_SIZE as f32;
        let midi = 69.0 + 12.0 * (freq / 440.0).log2();
        let pc_f = midi.rem_euclid(12.0);
        let p0 = pc_f.floor() as usize % 12;
        let p1 = (p0 + 1) % 12;
        let d0 = pc_f - p0 as f32;
        let d1 = 1.0 - d0;
        // Мягкий спад выше 1000 Гц, чтобы обертоны не перевешивали основные тона.
        let hf_weight = if freq > 1000.0 {
            1000.0 / freq
        } else {
            1.0
        };
        let w0 = (-0.5 * (d0 / 0.28).powi(2)).exp() * hf_weight;
        let w1 = (-0.5 * (d1 / 0.28).powi(2)).exp() * hf_weight;
        bin_weights.push((k, [(w0, p0), (w1, p1)]));
    }

    let mut total_chroma = [0.0f32; 12];
    let mut frames_used = 0usize;
    let mut fft_buf = vec![(0.0f32, 0.0f32); FFT_SIZE];

    let mut offset = 0usize;
    let mut frame_idx = 0usize;
    while offset + FFT_SIZE <= samples.len() {
        if frame_idx.is_multiple_of(16) && cancel.load(Ordering::Relaxed) {
            return None;
        }
        let slice = &samples[offset..offset + FFT_SIZE];
        for i in 0..FFT_SIZE {
            fft_buf[i] = (slice[i] * hann[i], 0.0);
        }
        fft_in_place(&mut fft_buf);

        let mut frame_chroma = [0.0f32; 12];
        for &(k, [(w0, p0), (w1, p1)]) in &bin_weights {
            let (re, im) = fft_buf[k];
            let mag = (re * re + im * im).sqrt() / FFT_SIZE as f32;
            // Логарифмическое сжатие амплитуды выравнивает вклад баса и гармонии.
            let val = (1.0 + 24.0 * mag).ln();
            frame_chroma[p0] += val * w0;
            frame_chroma[p1] += val * w1;
        }

        let norm: f32 = frame_chroma.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm > 0.02 {
            for p in 0..12 {
                total_chroma[p] += frame_chroma[p] / norm;
            }
            frames_used += 1;
        }

        offset += FFT_HOP;
        frame_idx += 1;
    }

    if frames_used == 0 {
        return None;
    }

    let (tonic, is_minor, confidence) = krumhansl_schmuckler(&total_chroma);
    let max_val = total_chroma.iter().copied().fold(0.0f32, f32::max);
    if max_val > 1e-6 {
        for v in &mut total_chroma {
            *v = (*v / max_val).clamp(0.0, 1.0);
        }
    }

    Some((tonic, is_minor, confidence, total_chroma))
}

/// Подбор тональности (12 мажорных + 12 минорных) по максимальной корреляции Пирсона
/// с эталонными профилями Крумхансла–Шмуклера.
pub fn krumhansl_schmuckler(chroma: &[f32; 12]) -> (usize, bool, f32) {
    let mut best_tonic = 0usize;
    let mut best_minor = false;
    let mut best_r = f32::NEG_INFINITY;

    for tonic in 0..12 {
        let r_maj = pearson_rotated(chroma, &MAJOR_PROFILE, tonic);
        if r_maj > best_r {
            best_r = r_maj;
            best_tonic = tonic;
            best_minor = false;
        }
        let r_min = pearson_rotated(chroma, &MINOR_PROFILE, tonic);
        if r_min > best_r {
            best_r = r_min;
            best_tonic = tonic;
            best_minor = true;
        }
    }

    (best_tonic, best_minor, best_r)
}

fn pearson_rotated(chroma: &[f32; 12], profile: &[f32; 12], tonic: usize) -> f32 {
    let mut mx = 0.0f32;
    let mut my = 0.0f32;
    for i in 0..12 {
        mx += chroma[(tonic + i) % 12];
        my += profile[i];
    }
    mx /= 12.0;
    my /= 12.0;

    let mut num = 0.0f32;
    let mut dx2 = 0.0f32;
    let mut dy2 = 0.0f32;
    for i in 0..12 {
        let dx = chroma[(tonic + i) % 12] - mx;
        let dy = profile[i] - my;
        num += dx * dy;
        dx2 += dx * dx;
        dy2 += dy * dy;
    }
    let denom = (dx2 * dy2).sqrt();
    if denom <= 1e-8 {
        0.0
    } else {
        num / denom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_beat(bpm: f32, secs: f32) -> Vec<f32> {
        let n = (TARGET_RATE * secs) as usize;
        let mut out = vec![0.0f32; n];
        let period = (60.0 / bpm * TARGET_RATE) as usize;
        let mut beat_idx = 0usize;
        while beat_idx < n {
            // Бочка на каждый удар + короткий снэйр/хэт на сильной/слабой доле.
            let pulse_len = (TARGET_RATE * 0.07) as usize;
            for k in 0..pulse_len {
                if beat_idx + k >= n {
                    break;
                }
                let t = k as f32 / TARGET_RATE;
                let kick = (2.0 * PI * (110.0 * (-t * 25.0).exp() + 45.0) * t).sin() * (-t * 35.0).exp();
                let transient = if k < 200 { (k as f32 * 0.7).sin() * 0.4 } else { 0.0 };
                out[beat_idx + k] += (kick * 0.8 + transient).clamp(-1.0, 1.0);
            }
            beat_idx += period;
        }
        out
    }

    fn synth_chord(freqs: &[f32], secs: f32) -> Vec<f32> {
        let n = (TARGET_RATE * secs) as usize;
        let mut out = vec![0.0f32; n];
        for (i, sample) in out.iter_mut().enumerate() {
            let t = i as f32 / TARGET_RATE;
            let mut sum = 0.0f32;
            for (idx, &f) in freqs.iter().enumerate() {
                let amp = if idx == 0 { 0.45 } else { 0.25 };
                sum += (2.0 * PI * f * t).sin() * amp;
                // Добавляем мягкую вторую гармонику, как у реальных инструментов.
                sum += (2.0 * PI * (2.0 * f) * t).sin() * (amp * 0.35);
            }
            *sample = sum.clamp(-1.0, 1.0);
        }
        out
    }

    #[test]
    fn detects_bpm_accurately_across_tempos() {
        for expected in [90u16, 120, 128, 140, 168] {
            let sig = synth_beat(expected as f32, 16.0);
            let got = detect_bpm(&sig).expect("bpm detected");
            assert!(
                got.abs_diff(expected) <= 2,
                "expected ~{expected} BPM, got {got}"
            );
        }
    }

    #[test]
    fn detects_key_with_krumhansl_schmuckler_and_chromagram() {
        let cancel = AtomicBool::new(false);

        // До мажор (C major): C4 (261.63), E4 (329.63), G4 (392.00)
        let c_maj = synth_chord(&[261.63, 329.63, 392.00], 3.0);
        let (idx, is_minor, r, chroma) = detect_key_and_chroma(&c_maj, &cancel).unwrap();
        assert_eq!(idx, 0, "expected C, chroma={chroma:?}");
        assert!(!is_minor, "expected C major");
        assert!(r > 0.5);

        // Ля минор (A minor): A3 (220.00), C4 (261.63), E4 (329.63), A4 (440.00)
        let a_min = synth_chord(&[220.00, 261.63, 329.63, 440.00], 3.0);
        let (idx, is_minor, _, chroma) = detect_key_and_chroma(&a_min, &cancel).unwrap();
        assert_eq!(idx, 9, "expected A, chroma={chroma:?}");
        assert!(is_minor, "expected A minor");

        // Си мажор (B major): B3 (246.94), D#4 (311.13), F#4 (369.99)
        let b_maj = synth_chord(&[246.94, 311.13, 369.99], 3.0);
        let (idx, is_minor, _, chroma) = detect_key_and_chroma(&b_maj, &cancel).unwrap();
        assert_eq!(idx, 11, "expected B, chroma={chroma:?}");
        assert!(!is_minor, "expected B major");
    }

    #[test]
    fn formats_key_labels_cleanly() {
        let a = TrackAnalysis {
            key_index: Some(9),
            key_minor: true,
            ..Default::default()
        };
        assert_eq!(a.key_label(), "Ля минор (Am)");

        let b = TrackAnalysis {
            key_index: Some(11),
            key_minor: false,
            ..Default::default()
        };
        assert_eq!(b.key_label(), "Си мажор (B)");
    }
}
