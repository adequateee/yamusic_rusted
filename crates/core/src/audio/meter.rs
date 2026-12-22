//! Лёгкий анализатор живого аудиопотока для визуализации: энергия сигнала и удар баса (beat).
//! Работает прямо внутри аудиотракта без аллокаций и мьютексов (передаёт значения через AtomicU32).

use rodio::source::SeekError;
use rodio::Source;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Общие показатели уровня звука, читаемые из UI без блокировок.
#[derive(Default)]
pub struct AudioMeter {
    energy_bits: AtomicU32,
    bass_bits: AtomicU32,
    beat_bits: AtomicU32,
    /// Поколение активного источника: не даёт старому потоку (при кроссфейде) перебивать новый.
    active_gen: AtomicU64,
}

impl AudioMeter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&self) {
        self.active_gen.fetch_add(1, Ordering::AcqRel);
        self.energy_bits.store(0, Ordering::Relaxed);
        self.bass_bits.store(0, Ordering::Relaxed);
        self.beat_bits.store(0, Ordering::Relaxed);
    }

    fn next_gen(&self) -> u64 {
        self.active_gen.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Текущие `(energy, bass, beat)` в диапазоне `0.0..=1.0`.
    pub fn snapshot(&self) -> (f32, f32, f32) {
        (
            f32::from_bits(self.energy_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
            f32::from_bits(self.bass_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
            f32::from_bits(self.beat_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0),
        )
    }

    fn store_if_active(&self, gen: u64, energy: f32, bass: f32, beat: f32) {
        if self.active_gen.load(Ordering::Acquire) != gen {
            return;
        }
        self.energy_bits.store(energy.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.bass_bits.store(bass.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
        self.beat_bits.store(beat.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

/// Прозрачный `rodio::Source`, замеряющий общий RMS и низкочастотный (басовый) удар.
pub struct MeterSource<S> {
    inner: S,
    meter: Arc<AudioMeter>,
    gen: u64,
    channels: usize,
    ch_idx: usize,
    frame_sum: f32,
    /// Однополюсный ФНЧ ~160 Гц для выделения кика и суббаса.
    lp_alpha: f32,
    lp_state: f32,
    /// Аккумуляторы текущего окна (~11 мс).
    win_frames: usize,
    win_size: usize,
    sum_sq: f32,
    bass_sq: f32,
    /// Скользящая огибающая баса для выделения резких ударов (beat/kick).
    bass_avg: f32,
    energy_env: f32,
    bass_env: f32,
    beat_env: f32,
}

impl<S: Source<Item = f32>> MeterSource<S> {
    pub fn new(inner: S, meter: Arc<AudioMeter>) -> Self {
        let rate = inner.sample_rate().max(8_000) as f32;
        let channels = inner.channels().max(1) as usize;
        // Частота среза ФНЧ ~160 Гц.
        let rc = 1.0 / (2.0 * std::f32::consts::PI * 160.0);
        let dt = 1.0 / rate;
        let lp_alpha = (dt / (rc + dt)).clamp(0.001, 0.5);
        // Окно ~12 мс (на 44.1 кГц ~512 кадров).
        let win_size = ((rate * 0.012) as usize).clamp(128, 2048);
        let gen = meter.next_gen();
        Self {
            inner,
            meter,
            gen,
            channels,
            ch_idx: 0,
            frame_sum: 0.0,
            lp_alpha,
            lp_state: 0.0,
            win_frames: 0,
            win_size,
            sum_sq: 0.0,
            bass_sq: 0.0,
            bass_avg: 0.05,
            energy_env: 0.0,
            bass_env: 0.0,
            beat_env: 0.0,
        }
    }

    #[inline]
    fn push_frame(&mut self, mono: f32) {
        self.sum_sq += mono * mono;
        self.lp_state += self.lp_alpha * (mono - self.lp_state);
        self.bass_sq += self.lp_state * self.lp_state;
        self.win_frames += 1;
        if self.win_frames >= self.win_size {
            let inv = 1.0 / self.win_frames as f32;
            let rms = (self.sum_sq * inv).sqrt();
            let bass_rms = (self.bass_sq * inv).sqrt();
            self.sum_sq = 0.0;
            self.bass_sq = 0.0;
            self.win_frames = 0;

            // Мягкая нормализация в [0, 1] под типичную мастеринговую громкость (-14..-6 LUFS).
            let energy_now = (rms * 2.6).clamp(0.0, 1.0);
            let bass_now = (bass_rms * 3.8).clamp(0.0, 1.0);

            // Скользящее среднее баса: удар = заметное превышение над фоном.
            self.bass_avg = self.bass_avg * 0.92 + bass_now * 0.08;
            let flux = (bass_now - self.bass_avg * 1.12).max(0.0);
            let beat_raw = (flux * 3.6).clamp(0.0, 1.0);

            // Быстрая атака и плавный спад для приятной визуальной реакции.
            self.energy_env = if energy_now > self.energy_env {
                self.energy_env * 0.45 + energy_now * 0.55
            } else {
                self.energy_env * 0.84 + energy_now * 0.16
            };
            self.bass_env = if bass_now > self.bass_env {
                self.bass_env * 0.35 + bass_now * 0.65
            } else {
                self.bass_env * 0.82 + bass_now * 0.18
            };
            self.beat_env = if beat_raw > self.beat_env {
                beat_raw
            } else {
                self.beat_env * 0.80
            };

            self.meter.store_if_active(self.gen, self.energy_env, self.bass_env, self.beat_env);
        }
    }
}

impl<S: Source<Item = f32>> Iterator for MeterSource<S> {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        let s = self.inner.next()?;
        let v = if s.is_finite() { s } else { 0.0 };
        self.frame_sum += v;
        self.ch_idx += 1;
        if self.ch_idx >= self.channels {
            let mono = self.frame_sum / self.channels as f32;
            self.frame_sum = 0.0;
            self.ch_idx = 0;
            self.push_frame(mono);
        }
        Some(s)
    }
}

impl<S: Source<Item = f32>> Source for MeterSource<S> {
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }

    fn channels(&self) -> u16 {
        self.inner.channels()
    }

    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.ch_idx = 0;
        self.frame_sum = 0.0;
        self.lp_state = 0.0;
        self.win_frames = 0;
        self.sum_sq = 0.0;
        self.bass_sq = 0.0;
        self.beat_env = 0.0;
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sine {
        freq: f32,
        rate: u32,
        amp: f32,
        n: usize,
        total: usize,
    }

    impl Iterator for Sine {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            if self.n >= self.total {
                return None;
            }
            let t = (self.n / 2) as f32 / self.rate as f32;
            self.n += 1;
            Some((2.0 * std::f32::consts::PI * self.freq * t).sin() * self.amp)
        }
    }

    impl Source for Sine {
        fn current_frame_len(&self) -> Option<usize> { None }
        fn channels(&self) -> u16 { 2 }
        fn sample_rate(&self) -> u32 { self.rate }
        fn total_duration(&self) -> Option<Duration> { None }
    }

    #[test]
    fn meter_detects_bass_impulse_and_separates_low_from_high() {
        let meter = Arc::new(AudioMeter::new());
        // Низкий 60 Гц бас: энергия и бас высокие.
        let low = MeterSource::new(Sine { freq: 60.0, rate: 44_100, amp: 0.7, n: 0, total: 44_100 }, meter.clone());
        for _ in low {}
        let (e_low, b_low, _) = meter.snapshot();
        assert!(e_low > 0.4, "ожидалась заметная энергия на 60 Гц, получили {e_low}");
        assert!(b_low > 0.4, "ожидался заметный бас на 60 Гц, получили {b_low}");

        // Высокий 4 кГц тон: энергия высокая, но ФНЧ ~160 Гц режет бас.
        let meter2 = Arc::new(AudioMeter::new());
        let high = MeterSource::new(Sine { freq: 4000.0, rate: 44_100, amp: 0.7, n: 0, total: 44_100 }, meter2.clone());
        for _ in high {}
        let (e_hi, b_hi, _) = meter2.snapshot();
        assert!(e_hi > 0.4);
        assert!(b_hi < b_low * 0.25, "ФНЧ должен ослаблять 4 кГц: low={b_low}, high={b_hi}");
    }

    #[test]
    fn newer_meter_source_supersedes_older_during_crossfade() {
        let meter = Arc::new(AudioMeter::new());
        let mut old = MeterSource::new(Sine { freq: 60.0, rate: 44_100, amp: 0.9, n: 0, total: 44_100 }, meter.clone());
        let new = MeterSource::new(Sine { freq: 60.0, rate: 44_100, amp: 0.0, n: 0, total: 44_100 }, meter.clone());
        for _ in new {}
        // Старый затухающий поток (кроссфейд) больше не должен перебивать новый метр.
        for _ in &mut old {}
        let (e, b, _) = meter.snapshot();
        assert_eq!(e, 0.0);
        assert_eq!(b, 0.0);
    }
}
