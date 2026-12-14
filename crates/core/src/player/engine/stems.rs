//! Интеграция разделения на стемы в движок плеера: загрузка модели, инференс,
//! переключение `Decoded ↔ StemMixerSource` на лету и фоновый экспорт WAV.

use std::path::PathBuf;
#[cfg(feature = "stems")]
use std::time::Duration;

use crate::audio::stem_types::{StemExportDone, StemPreset, StemProvider, StemState};
#[cfg(feature = "stems")]
use crate::audio::stem_types::MAX_STEM_DURATION_SECS;
#[cfg(feature = "stems")]
use crate::audio::decode::Decoded;
#[cfg(feature = "stems")]
use crate::config::log;
#[cfg(feature = "stems")]
use crate::player::Msg;
#[cfg(feature = "stems")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(feature = "stems")]
use std::sync::Arc;
#[cfg(feature = "stems")]
use std::thread;

use super::Engine;

pub(super) fn initial_stem_state() -> (StemState, StemProvider) {
    #[cfg(feature = "stems")]
    {
        if !crate::audio::stems::is_supported() {
            return (StemState::Unsupported, StemProvider::Cpu);
        }
        let provider = crate::audio::stems::default_provider();
        if crate::audio::stems::is_installed() {
            (StemState::Idle { provider }, provider)
        } else {
            (StemState::NotInstalled, provider)
        }
    }
    #[cfg(not(feature = "stems"))]
    {
        (StemState::Unsupported, StemProvider::Cpu)
    }
}

impl Engine {
    /// Активен ли сейчас микшер стемов (буферы готовы для текущего трека и байпас выключен).
    pub(super) fn is_stems_active(&self) -> bool {
        #[cfg(feature = "stems")]
        {
            self.active_stem_buffers().is_some()
        }
        #[cfg(not(feature = "stems"))]
        {
            false
        }
    }

    #[cfg(feature = "stems")]
    pub(super) fn active_stem_buffers(&self) -> Option<Arc<crate::audio::stems::StemBuffers>> {
        if self.stem_bypass {
            return None;
        }
        let cur_id = self.q.current.as_ref()?.id.as_str();
        self.stem_buffers
            .as_ref()
            .filter(|(id, _)| id == cur_id)
            .map(|(_, b)| b.clone())
    }

    /// Отменить только разделение текущего трека и очистить буферы (не трогая активное скачивание модели).
    pub(super) fn clear_track_stems(&mut self) {
        #[cfg(feature = "stems")]
        {
            self.stem_extract_gen = self.stem_extract_gen.wrapping_add(1);
            if let Some((flag, buf)) = self.stem_extract_cancel.take() {
                flag.store(true, Ordering::SeqCst);
                buf.wake_readers();
            }
            self.stem_buffers = None;
            self.stem_bypass = false;
            match &self.stem_state {
                StemState::Running { .. }
                | StemState::Ready { .. }
                | StemState::Failed { retry_download: false, .. } => {
                    if crate::audio::stems::is_installed() {
                        self.stem_state = StemState::Idle { provider: self.stem_provider };
                    } else if crate::audio::stems::is_supported() {
                        self.stem_state = StemState::NotInstalled;
                    } else {
                        self.stem_state = StemState::Unsupported;
                    }
                }
                _ => {}
            }
        }
    }

    /// Отменить всё при закрытии приложения (`Shutdown`), включая скачивание модели.
    pub(super) fn cancel_all_stems(&mut self) {
        self.clear_track_stems();
        #[cfg(feature = "stems")]
        if let Some(flag) = self.stem_download_cancel.take() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    pub(super) fn stems_download(&mut self) {
        #[cfg(feature = "stems")]
        {
            if !crate::audio::stems::is_supported() {
                self.stem_state = StemState::Unsupported;
                return;
            }
            if matches!(self.stem_state, StemState::Downloading { .. }) {
                return;
            }
            self.stem_download_gen = self.stem_download_gen.wrapping_add(1);
            let dl_gen = self.stem_download_gen;
            let cancel = Arc::new(AtomicBool::new(false));
            self.stem_download_cancel = Some(cancel.clone());
            self.stem_state = StemState::Downloading {
                stage: "Загрузка ONNX Runtime…".into(),
                done_bytes: 0,
                total_bytes: 0,
            };
            let tx = self.tx.clone();
            let _ = thread::Builder::new().name("stems-dl".into()).spawn(move || {
                let res = crate::audio::stems::download_all(&cancel, |stage, done, total| {
                    let _ = tx.send(Msg::StemsDownloadProgress {
                        gen: dl_gen,
                        stage: stage.to_string(),
                        done,
                        total,
                    });
                });
                let _ = tx.send(Msg::StemsDownloadFinished { gen: dl_gen, res });
            });
        }
    }

    pub(super) fn stems_cancel(&mut self) {
        #[cfg(feature = "stems")]
        {
            if let Some(flag) = self.stem_download_cancel.take() {
                self.stem_download_gen = self.stem_download_gen.wrapping_add(1);
                flag.store(true, Ordering::SeqCst);
                self.stem_state = if crate::audio::stems::is_installed() {
                    StemState::Idle { provider: self.stem_provider }
                } else {
                    StemState::NotInstalled
                };
            }
            if let Some((flag, buf)) = self.stem_extract_cancel.take() {
                self.stem_extract_gen = self.stem_extract_gen.wrapping_add(1);
                flag.store(true, Ordering::SeqCst);
                buf.wake_readers();
                self.stem_state = if crate::audio::stems::is_installed() {
                    StemState::Idle { provider: self.stem_provider }
                } else {
                    StemState::NotInstalled
                };
            }
        }
    }

    pub(super) fn stems_extract(&mut self) {
        #[cfg(feature = "stems")]
        {
            if !crate::audio::stems::is_supported() {
                self.stem_state = StemState::Unsupported;
                return;
            }
            if !crate::audio::stems::is_installed() {
                self.stem_state = StemState::NotInstalled;
                return;
            }
            let (Some(track), Some(buf)) = (self.q.current.clone(), self.current_buf.clone()) else {
                return;
            };
            // Если уже готовы для текущего трека — просто включаем микшер.
            if self.stem_buffers.as_ref().is_some_and(|(id, _)| id == &track.id) {
                self.stems_set_bypass(false);
                return;
            }
            if track.duration_ms > MAX_STEM_DURATION_SECS * 1000 {
                self.stem_state = StemState::Failed {
                    message: "Трек длиннее 15 минут не поддерживается".into(),
                    retry_download: false,
                };
                return;
            }
            if let Some((flag, old_buf)) = self.stem_extract_cancel.take() {
                flag.store(true, Ordering::SeqCst);
                old_buf.wake_readers();
            }
            self.stem_extract_gen = self.stem_extract_gen.wrapping_add(1);
            let extract_gen = self.stem_extract_gen;
            let cancel = Arc::new(AtomicBool::new(false));
            self.stem_extract_cancel = Some((cancel.clone(), buf.clone()));
            self.stem_state = StemState::Running {
                stage: if buf.done() { "Декодирование…" } else { "Загрузка трека…" }.into(),
                done_chunks: 0,
                total_chunks: 0,
                progress: 0.0,
            };
            let gen = self.gen;
            let track_id = track.id.clone();
            let progress_track_id = track_id.clone();
            let tx = self.tx.clone();
            let _ = thread::Builder::new().name("stems-extract".into()).spawn(move || {
                let res = crate::audio::stems::extract_stems(&buf, &cancel, |stage, done, total, progress| {
                    let _ = tx.send(Msg::StemsExtractProgress {
                        extract_gen,
                        track_id: progress_track_id.clone(),
                        stage: stage.to_string(),
                        done_chunks: done,
                        total_chunks: total,
                        progress,
                    });
                });
                let _ = tx.send(Msg::StemsExtractFinished { gen, extract_gen, track_id, res });
            });
        }
    }

    pub(super) fn stems_set_bypass(&mut self, bypass: bool) {
        #[cfg(feature = "stems")]
        {
            let Some(cur_id) = self.q.current.as_ref().map(|t| t.id.clone()) else { return };
            if !self.stem_buffers.as_ref().is_some_and(|(id, _)| id == &cur_id) {
                return;
            }
            if self.stem_bypass == bypass {
                return;
            }
            let prev = self.stem_bypass;
            self.stem_bypass = bypass;
            if self.hot_swap_stems() {
                self.stem_state = StemState::Ready {
                    track_id: cur_id,
                    provider: self.stem_provider,
                    bypass,
                };
            } else {
                self.stem_bypass = prev;
            }
        }
        #[cfg(not(feature = "stems"))]
        {
            let _ = bypass;
        }
    }

    pub(super) fn stems_set_gain(&mut self, idx: usize, val: f32) {
        self.stem_mix.set_gain(idx, val);
        #[cfg(feature = "stems")]
        self.stem_gains.set_all(self.stem_mix.effective_gains());
    }

    pub(super) fn stems_toggle_mute(&mut self, idx: usize) {
        self.stem_mix.toggle_mute(idx);
        #[cfg(feature = "stems")]
        self.stem_gains.set_all(self.stem_mix.effective_gains());
    }

    pub(super) fn stems_toggle_solo(&mut self, idx: usize) {
        self.stem_mix.toggle_solo(idx);
        #[cfg(feature = "stems")]
        self.stem_gains.set_all(self.stem_mix.effective_gains());
    }

    pub(super) fn stems_reset_mix(&mut self) {
        self.stem_mix.reset();
        #[cfg(feature = "stems")]
        self.stem_gains.set_all(self.stem_mix.effective_gains());
    }

    pub(super) fn stems_preset(&mut self, preset: StemPreset) {
        self.stem_mix.apply_preset(preset);
        #[cfg(feature = "stems")]
        self.stem_gains.set_all(self.stem_mix.effective_gains());
    }

    pub(super) fn stems_export(&self, base_dir: PathBuf, stem: Option<usize>, on_done: StemExportDone) {
        #[cfg(feature = "stems")]
        {
            let Some(track) = self.q.current.clone() else {
                on_done(Err("Нет текущего трека".into()));
                return;
            };
            let Some((_, buffers)) = self.stem_buffers.as_ref().filter(|(id, _)| id == &track.id) else {
                on_done(Err("Стемы не готовы".into()));
                return;
            };
            let buffers = buffers.clone();
            let _ = thread::Builder::new().name("stems-export".into()).spawn(move || {
                let res = crate::audio::stems::export_stems_wav(&buffers, &track, &base_dir, stem);
                on_done(res);
            });
        }
        #[cfg(not(feature = "stems"))]
        {
            let _ = (base_dir, stem);
            on_done(Err("Функция стемов отключена в этой сборке".into()));
        }
    }

    #[cfg(feature = "stems")]
    pub(super) fn on_stems_download_progress(&mut self, gen: u64, stage: String, done: u64, total: u64) {
        if gen != self.stem_download_gen {
            return;
        }
        if matches!(self.stem_state, StemState::Downloading { .. }) {
            self.stem_state = StemState::Downloading {
                stage,
                done_bytes: done,
                total_bytes: total,
            };
        }
    }

    #[cfg(feature = "stems")]
    pub(super) fn on_stems_download_finished(&mut self, gen: u64, res: Result<StemProvider, String>) {
        if gen != self.stem_download_gen {
            return;
        }
        let cancelled = self
            .stem_download_cancel
            .take()
            .is_none_or(|f| f.load(Ordering::Relaxed));
        match res {
            Ok(provider) => {
                self.stem_provider = provider;
                self.stem_state = StemState::Idle { provider };
            }
            Err(_) if cancelled => {
                self.stem_state = if crate::audio::stems::is_installed() {
                    StemState::Idle { provider: self.stem_provider }
                } else {
                    StemState::NotInstalled
                };
            }
            Err(message) => {
                log(format!("stems download error: {message}"));
                self.stem_state = StemState::Failed {
                    message,
                    retry_download: true,
                };
            }
        }
    }

    #[cfg(feature = "stems")]
    pub(super) fn on_stems_extract_progress(
        &mut self,
        extract_gen: u64,
        track_id: &str,
        stage: String,
        done_chunks: usize,
        total_chunks: usize,
        progress: f32,
    ) {
        if extract_gen != self.stem_extract_gen || !self.q.current.as_ref().is_some_and(|t| t.id == track_id) {
            return;
        }
        if matches!(self.stem_state, StemState::Running { .. }) {
            self.stem_state = StemState::Running {
                stage,
                done_chunks,
                total_chunks,
                progress,
            };
        }
    }

    #[cfg(feature = "stems")]
    pub(super) fn on_stems_extract_finished(
        &mut self,
        gen: u64,
        extract_gen: u64,
        track_id: String,
        res: Result<(Arc<crate::audio::stems::StemBuffers>, StemProvider), String>,
    ) {
        if gen != self.gen
            || extract_gen != self.stem_extract_gen
            || !self.q.current.as_ref().is_some_and(|t| t.id == track_id)
        {
            return;
        }
        let cancelled = self
            .stem_extract_cancel
            .take()
            .is_none_or(|(f, _)| f.load(Ordering::Relaxed));
        match res {
            Ok((buffers, provider)) => {
                self.stem_provider = provider;
                self.stem_buffers = Some((track_id.clone(), buffers));
                self.stem_bypass = false;
                self.stem_gains.set_all(self.stem_mix.effective_gains());
                self.stem_state = StemState::Ready {
                    track_id,
                    provider,
                    bypass: false,
                };
                self.hot_swap_stems();
            }
            Err(_) if cancelled => {
                self.stem_state = StemState::Idle { provider: self.stem_provider };
            }
            Err(message) => {
                log(format!("stems extract error: {message}"));
                self.stem_state = StemState::Failed {
                    message,
                    retry_download: false,
                };
            }
        }
    }

    /// Переключает воспроизведение `Decoded ↔ StemMixerSource` на лету с сохранением позиции `pos`
    /// и мягким `fade_in = 25ms`. Возвращает `false`, если декодер оригинала не удалось переоткрыть.
    #[cfg(feature = "stems")]
    pub(super) fn hot_swap_stems(&mut self) -> bool {
        if !self.loaded {
            return true;
        }
        let pos = self.pos();
        let paused = self.paused;
        if self.audio.is_none() {
            self.held_pos = Some(pos);
            return true;
        }
        let fade_in = Duration::from_millis(25);
        let vol = self.gain();

        if let Some(buffers) = self.active_stem_buffers() {
            self.cancel_playback();
            let mixer = crate::audio::stems::StemMixerSource::new(buffers, self.stem_gains.clone());
            let src = self.source_with_ahead(mixer, None, fade_in, Duration::from_millis(50));
            {
                let Some((out, sink)) = &mut self.audio else {
                    self.held_pos = Some(pos);
                    return true;
                };
                if out.broken() {
                    self.drop_audio();
                    self.held_pos = Some(pos);
                    return true;
                }
                *sink = out.sink();
                sink.pause();
                sink.set_volume(vol);
                sink.append(src);
            }
        } else {
            let Some(buf) = self.current_buf.clone() else { return false };
            let (reader, ctrl) = buf.controlled_reader();
            let Ok(dec) = Decoded::open(reader) else { return false };
            self.cancel_playback();
            let src = self.source(dec, Some(ctrl.clone()), fade_in);
            {
                let Some((out, sink)) = &mut self.audio else {
                    self.held_pos = Some(pos);
                    return true;
                };
                if out.broken() {
                    self.drop_audio();
                    self.held_pos = Some(pos);
                    return true;
                }
                *sink = out.sink();
                sink.pause();
                sink.set_volume(vol);
                sink.append(src);
            }
            self.playback_ctrl = Some(ctrl);
        }

        // Обязательно вызываем seek_sink, чтобы rodio::Sink::get_pos() не сбросился в 0.0.
        if pos > 0.0 {
            if let Err(e) = self.seek_sink(Duration::from_secs_f32(pos)) {
                log(format!("stems hot-swap seek: {e:?}"));
            }
            if self.audio.is_none() {
                self.held_pos = Some(pos);
                return true;
            }
        }
        if !paused {
            if let Some(sink) = self.live_sink() {
                sink.play();
            } else {
                self.held_pos = Some(pos);
            }
        }
        true
    }
}
