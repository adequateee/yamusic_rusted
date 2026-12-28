//! Аудиовыход движка: устройство, громкость, кроссфейд, зависания и восстановление.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rodio::Sink;

use crate::audio::ahead::Ahead;
use crate::audio::decode::Decoded;
use crate::audio::eq::Eq;
use crate::audio::fade::Fade;
use crate::audio::meter::MeterSource;
use crate::audio::output::Output;
use crate::audio::stream::ReaderControl;
use crate::config::log;
use crate::player::{Loudness, Repeat};

use super::Engine;

/// Имя выхода Windows по умолчанию.
#[cfg(windows)]
fn default_output_name() -> Option<String> {
    use rodio::cpal::traits::HostTrait;
    use rodio::DeviceTrait;
    rodio::cpal::default_host().default_output_device()?.name().ok()
}

/// Многоканальные выходы Windows (виртуальные 7.1 у гарнитур) искажают f32, а i32 играют чисто: cpal#892.
#[cfg(windows)]
fn open_surround() -> Option<Output> {
    use rodio::cpal::traits::HostTrait;
    use rodio::cpal::SampleFormat;
    use rodio::DeviceTrait;
    let dev = rodio::cpal::default_host().default_output_device()?;
    let def = dev.default_output_config().ok()?;
    if def.channels() <= 2 || def.sample_format() == SampleFormat::I32 {
        return None;
    }
    let rate = def.sample_rate();
    let cfg = dev
        .supported_output_configs()
        .ok()?
        .find(|c| {
            c.sample_format() == SampleFormat::I32
                && c.channels() == def.channels()
                && c.min_sample_rate() <= rate
                && rate <= c.max_sample_rate()
        })?
        .with_sample_rate(rate);
    let out = Output::open_with(&dev, cfg).ok()?;
    log(format!("аудиовыход: {} каналов, i32", def.channels()));
    Some(out)
}

/// Только выход по умолчанию: `try_default` при неудаче молча берёт любое другое устройство (#53).
fn open_output() -> Result<Output, rodio::StreamError> {
    use rodio::cpal::traits::HostTrait;
    #[cfg(windows)]
    if let Some(out) = open_surround() {
        return Ok(out);
    }
    let dev = rodio::cpal::default_host().default_output_device().ok_or(rodio::StreamError::NoDevice)?;
    Output::open(&dev)
}

#[cfg(windows)]
pub(super) const NO_OUTPUT: &str = "Не найдено аудиоустройство";
#[cfg(target_os = "android")]
pub(super) const NO_OUTPUT: &str = "Не удалось открыть аудиовыход устройства";
#[cfg(all(not(windows), not(target_os = "android")))]
pub(super) const NO_OUTPUT: &str = "Не открылся звуковой выход по умолчанию. Для PipeWire нужен pipewire-alsa";

/// Сколько позиция может стоять на месте у играющего скачанного трека.
const STALL_LIMIT: Duration = Duration::from_secs(3);

/// Если выход снова сломался быстрее этого, не переоткрываем его, а ставим паузу до Play.
const BROKEN_AGAIN: Duration = Duration::from_secs(30);

// После естественного конца clear() оставляет в rodio позицию предыдущего трека
// до первого чтения нового источника. У нового Sink свой счётчик на том же выходе.
pub(super) fn prepare_sink(sink: &mut Sink, create: impl FnOnce() -> Sink) {
    sink.clear();
    if !sink.get_pos().is_zero() {
        *sink = create();
        sink.pause();
    }
}

impl Engine {
    pub(super) fn sink(&self) -> Option<&Sink> {
        self.audio.as_ref().map(|(_, s)| s)
    }

    pub(super) fn track_sink(&mut self) -> Option<&Sink> {
        if self.audio.as_ref().is_some_and(|(out, _)| out.broken()) {
            self.drop_audio();
            return None;
        }
        let gain = self.gain();
        let (out, sink) = self.audio.as_mut()?;
        prepare_sink(sink, || out.sink());
        sink.set_volume(gain);
        Some(sink)
    }

    pub(super) fn cancel_playback(&mut self) {
        if let Some(ctrl) = self.playback_ctrl.take() {
            ctrl.cancel();
        }
    }

    pub(super) fn cancel_fading(&mut self) {
        if let Some(ctrl) = self.fading_ctrl.take() {
            ctrl.cancel();
        }
    }

    pub(super) fn drop_fading(&mut self) {
        self.cancel_fading();
        self.fading = None;
    }

    pub(super) fn drop_audio(&mut self) {
        self.cancel_playback();
        self.cancel_fading();
        self.audio = None;
        self.fading = None;
        self.meter.reset();
    }

    pub(super) fn live_sink(&mut self) -> Option<&Sink> {
        if self.audio.as_ref().is_some_and(|(out, _)| out.broken()) {
            if self.loaded {
                self.held_pos = Some(self.pos());
            }
            self.drop_audio();
            return None;
        }
        self.audio.as_ref().map(|(_, s)| s)
    }

    pub(super) fn seek_sink(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        if self.audio.as_ref().is_some_and(|(out, _)| out.broken()) {
            if self.loaded {
                self.held_pos = Some(pos.as_secs_f32());
            }
            self.drop_audio();
            return Ok(());
        }
        if let Some(ctrl) = &self.playback_ctrl {
            ctrl.interrupt_for_seek();
        }
        let res = match self.audio.as_ref() {
            Some((_, sink)) => sink.try_seek(pos),
            None => Ok(()),
        };
        if let Some(ctrl) = &self.playback_ctrl {
            ctrl.clear_seek_interrupt();
        }
        res
    }

    pub(super) fn ensure_audio(&mut self) -> bool {
        if self.audio.as_ref().is_some_and(|(out, _)| out.broken()) {
            self.drop_audio();
        }
        if self.audio.is_none() {
            match open_output() {
                Ok(out) => {
                    let sink = out.sink();
                    self.audio = Some((out, sink));
                    #[cfg(windows)]
                    {
                        self.out_name = default_output_name();
                    }
                }
                Err(e) => log(format!("audio device: {e}")),
            }
        }
        self.audio.is_some()
    }

    pub(super) fn gain(&self) -> f32 {
        let v = self.volume;
        let base = match self.loudness {
            Loudness::Square => v * v,
            Loudness::Decibels if v <= 0.0 => 0.0,
            Loudness::Decibels => 10f32.powf((v - 1.0) * 50.0 / 20.0),
        };
        base * if self.ducked { 0.25 } else { 1.0 }
    }

    pub(super) fn apply_volume(&self) {
        let gain = self.gain();
        for s in self.sink().into_iter().chain(&self.fading) {
            s.set_volume(gain);
        }
    }

    /// Источник для звука: эквалайзер, декодирование наперёд и затухание для кроссфейда.
    pub(super) fn source(
        &mut self,
        src: Decoded,
        control: Option<Arc<ReaderControl>>,
        fade_in: Duration,
    ) -> impl rodio::Source<Item = f32> + Send + 'static {
        self.source_with_ahead(src, control, fade_in, Duration::from_millis(250))
    }

    /// Обобщённый источник с настраиваемой глубиной упреждающего буфера (`Ahead`).
    pub(super) fn source_with_ahead<S: rodio::Source<Item = f32> + Send + 'static>(
        &mut self,
        src: S,
        control: Option<Arc<ReaderControl>>,
        fade_in: Duration,
        ahead: Duration,
    ) -> impl rodio::Source<Item = f32> + Send + 'static {
        self.fade_out = Arc::default();
        let rate = self.audio.as_ref().map_or_else(|| src.sample_rate(), |(out, _)| out.sample_rate());
        let eq = Eq::new(src, self.eq.clone());
        let fade = Fade::new(Ahead::new_with_ahead(eq, rate, control, ahead), fade_in, self.fade_out.clone());
        MeterSource::new(fade, self.meter.clone())
    }

    pub(super) fn crossfade_due(&self) -> bool {
        if self.crossfade.is_zero() || !self.loaded || self.paused || self.fading.is_some() || self.q.repeat == Repeat::One {
            return false;
        }
        if self.current_buf.as_ref().is_some_and(|buf| !buf.done() || buf.error().is_some()) {
            return false;
        }
        let next_ready = match (self.q.queue.front(), &self.prefetch) {
            (Some(next), Some((key, _))) => key.matches(&next.id),
            _ => false,
        };
        let fade = self.crossfade.as_secs_f32();
        let duration = self.sh().duration;
        next_ready && duration > 3.0 * fade && duration - self.pos() <= fade
    }

    pub(super) fn start_crossfade(&mut self) {
        if self.audio.as_ref().is_some_and(|(out, _)| out.broken()) {
            self.drop_audio();
            return;
        }
        self.drop_fading();
        let Some((out, sink)) = &mut self.audio else { return };
        let old = std::mem::replace(sink, out.sink());
        let old_ctrl = self.playback_ctrl.take();
        self.fade_out.start(self.crossfade);
        self.fade_in = self.crossfade;
        if self.loaded {
            self.errors_in_row = 0;
        }
        self.end_current(Some("trackFinished"), true, "finish");
        self.q.push_current_to_history();
        self.stop_audio();
        // Ставим fading ПОСЛЕ stop_audio() и ДО play_from_queue(), чтобы он сразу участвовал в apply_volume().
        self.fading = Some(old);
        self.fading_ctrl = old_ctrl;
        self.play_from_queue();
        if !self.loaded {
            self.fade_in = Duration::ZERO;
        }
    }

    pub(super) fn pos(&self) -> f32 {
        match self.sink() {
            Some(s) => s.get_pos().as_secs_f32(),
            None => self.held_pos.unwrap_or(0.0),
        }
    }

    #[cfg(windows)]
    pub(super) fn check_output(&mut self) {
        if self.audio.is_none() || self.out_checked.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.out_checked = Instant::now();
        let now = default_output_name();
        if now == self.out_name {
            return;
        }
        log(format!("аудиовыход: {} → {}", self.out_name.as_deref().unwrap_or("нет"), now.as_deref().unwrap_or("нет")));
        let pos = self.pos();
        self.reopen_output(pos, now.is_some());
    }

    pub(super) fn check_stall(&mut self) {
        let pos = self.pos();
        let playing = self.loaded
            && !self.paused
            && self.current_buf.as_ref().is_some_and(|b| b.done())
            && self.sink().is_some_and(|s| !s.empty());
        if !playing || pos != self.stall.0 {
            self.stall = (pos, Instant::now());
            return;
        }
        if self.stall.1.elapsed() < STALL_LIMIT {
            return;
        }
        log(format!("звук встал на {pos:.1} с, выход переоткрывается"));
        self.stall = (pos, Instant::now());
        self.reopen_output(pos, true);
    }

    pub(super) fn check_broken(&mut self) {
        if !self.audio.as_ref().is_some_and(|(out, _)| out.broken()) {
            return;
        }
        let again = self.broke_at.is_some_and(|at| at.elapsed() < BROKEN_AGAIN);
        self.broke_at = Some(Instant::now());
        let pos = self.pos();
        log(if again { "выход сломался снова, пауза до Play" } else { "выход сломался, переоткрывается" });
        self.reopen_output(pos, !again);
    }

    fn reopen_output(&mut self, pos: f32, available: bool) {
        self.drop_audio();
        #[cfg(windows)]
        {
            self.out_name = None;
        }
        if !self.loaded {
            return;
        }
        if !available || !self.restore_at(pos) {
            self.held_pos = Some(pos);
            if !self.paused {
                self.paused = true;
                self.publish_status();
                if let Some(l) = &mut self.wave.listen {
                    l.stop();
                    l.pause = true;
                }
            }
            (self.notify)();
        }
    }

    pub(super) fn restore_at(&mut self, pos: f32) -> bool {
        #[cfg(feature = "stems")]
        if let Some(buffers) = self.active_stem_buffers() {
            if !self.ensure_audio() {
                return false;
            }
            self.cancel_playback();
            let mixer = crate::audio::stems::StemMixerSource::new(buffers, self.stem_gains.clone());
            let src = self.source_with_ahead(mixer, None, Duration::ZERO, Duration::from_millis(50));
            let (vol, paused) = (self.gain(), self.paused);
            {
                let Some((out, sink)) = &mut self.audio else { return false };
                if out.broken() {
                    self.drop_audio();
                    return false;
                }
                *sink = out.sink();
                sink.pause();
                sink.set_volume(vol);
                sink.append(src);
            }
            if pos > 0.0 {
                if let Err(e) = self.seek_sink(Duration::from_secs_f32(pos)) {
                    log(format!("seek: {e:?}"));
                }
                if self.audio.is_none() {
                    return false;
                }
            }
            if !paused {
                if let Some(sink) = self.live_sink() {
                    sink.play();
                } else {
                    return false;
                }
            }
            self.held_pos = None;
            return true;
        }
        let Some(buf) = self.current_buf.clone() else { return false };
        let (reader, ctrl) = buf.controlled_reader();
        let Ok(src) = Decoded::open(reader) else { return false };
        if !self.ensure_audio() {
            return false;
        }
        self.cancel_playback();
        let src = self.source(src, Some(ctrl.clone()), Duration::ZERO);
        let (vol, paused) = (self.gain(), self.paused);
        {
            let Some((out, sink)) = &mut self.audio else { return false };
            if out.broken() {
                self.drop_audio();
                return false;
            }
            *sink = out.sink();
            sink.pause();
            sink.set_volume(vol);
            sink.append(src);
        }
        self.playback_ctrl = Some(ctrl);
        if pos > 0.0 {
            if let Err(e) = self.seek_sink(Duration::from_secs_f32(pos)) {
                log(format!("seek: {e:?}"));
            }
            if self.audio.is_none() {
                return false;
            }
        }
        if !paused {
            if let Some(sink) = self.live_sink() {
                sink.play();
            } else {
                return false;
            }
        }
        self.held_pos = None;
        true
    }

    pub(super) fn stop_audio(&mut self) {
        self.cancel_playback();
        self.drop_fading();
        if let Some((out, sink)) = &mut self.audio {
            if out.broken() {
                self.audio = None;
            } else {
                *sink = out.sink();
            }
        }
        self.loaded = false;
        self.held_pos = None;
        self.meter.reset();
    }

    /// Закрыть звуковую карту на паузе/остановке, чтобы не держать устройство и не мешать сну.
    /// Позицию играющего трека запоминаем в `held_pos`: `resume()` восстановит её (включая стемы).
    pub(super) fn release_output(&mut self) {
        if self.loaded && self.audio.is_some() {
            self.held_pos = Some(self.pos());
        }
        self.drop_audio();
    }
}
