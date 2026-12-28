//! Движок плеера: главный цикл, команды и сообщения; выход, реакции, очередь и загрузка — в подмодулях.

mod flow;
mod loading;
mod mixed_wave;
mod output;
mod progress;
mod reactions;
mod stems;
mod ynison;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rodio::Sink;

use crate::api::{Api, Track};
use crate::audio::analyze::TrackAnalysis;
use crate::audio::decode::Decoded;
use crate::audio::eq::EqParams;
use crate::audio::fade::FadeOut;
use crate::audio::output::Output;
#[cfg(feature = "stems")]
use crate::audio::stem_types::StemProvider;
use crate::audio::stem_types::{StemMixSnapshot, StemState};
use crate::audio::stream::{Buf, ReaderControl};
use crate::config::log;

use super::queue::QueueState;
use super::wave_session::{fetch_resume, Feedback, WaveTracker};
use super::{Audio, Cmd, Job, Likes, Loudness, Msg, Notify, PrefetchKey, Reaction, ReactionOwner, Repeat, Shared, Source, Status};

use reactions::ReactionWrite;
use mixed_wave::MixedWaveState;
use ynison::Ynison;

/// Пауза перед повтором входа после сетевой ошибки: 2, 5, 10, 20, 30 с, дальше раз в минуту.
fn account_retry_delay(attempt: u32) -> Duration {
    const STEPS: [u64; 5] = [2, 5, 10, 20, 30];
    Duration::from_secs(STEPS.get(attempt.saturating_sub(1) as usize).copied().unwrap_or(60))
}

enum End {
    Finished,
    Skip,
    Dislike,
    /// Волну запустили заново: пропуск, но очередь уже свежая.
    Restart,
}

pub(super) struct Engine {
    tx: Sender<Msg>,
    bg: Sender<Job>,
    shared: Arc<Mutex<Shared>>,
    likes: Likes,
    // Запоминаем подтверждённые реакции, чтобы запоздалый список с сервера их не заменил.
    reaction_writes: HashMap<String, ReactionWrite>,
    reaction_seq: u64,
    pub(super) dislikes: Likes,
    notify: Notify,
    eq: Arc<EqParams>,
    pub(super) meter: Arc<crate::audio::meter::AudioMeter>,
    audio: Option<(Output, Sink)>,
    playback_ctrl: Option<Arc<ReaderControl>>,
    fade_out: Arc<FadeOut>,
    fading: Option<Sink>,
    fading_ctrl: Option<Arc<ReaderControl>>,
    crossfade: Duration,
    fade_in: Duration,
    #[cfg(windows)]
    out_name: Option<String>,
    #[cfg(windows)]
    out_checked: Instant,
    broke_at: Option<Instant>,
    held_pos: Option<f32>,
    stall: (f32, Instant),
    api: Option<Api>,
    vk: Option<crate::vk_api::VkApi>,
    uid: String,
    account_gen: u64,
    vk_gen: u64,
    q: QueueState,
    wave: WaveTracker,
    current_buf: Option<Arc<Buf>>,
    analysis_cache: HashMap<String, TrackAnalysis>,
    analysis_cancel: Option<(Arc<AtomicBool>, Arc<Buf>)>,
    stem_state: StemState,
    stem_mix: StemMixSnapshot,
    #[cfg(feature = "stems")]
    stem_bypass: bool,
    #[cfg(feature = "stems")]
    stem_provider: StemProvider,
    #[cfg(feature = "stems")]
    stem_buffers: Option<(String, Arc<crate::audio::stems::StemBuffers>)>,
    #[cfg(feature = "stems")]
    stem_gains: Arc<crate::audio::stems::StemGains>,
    #[cfg(feature = "stems")]
    stem_extract_cancel: Option<(Arc<AtomicBool>, Arc<Buf>)>,
    #[cfg(feature = "stems")]
    stem_download_cancel: Option<Arc<AtomicBool>>,
    #[cfg(feature = "stems")]
    stem_extract_gen: u64,
    #[cfg(feature = "stems")]
    stem_download_gen: u64,
    vk_mix_seen: HashSet<String>,
    vk_mix_offset: usize,
    mixed_wave: MixedWaveState,
    resume_at: Option<(String, f32)>,
    /// Места в выпусках, записанные за этот запуск: свежее, чем `streamProgress` в треках.
    progress: HashMap<String, f32>,
    progress_at: Instant,
    ynison: Ynison,
    account_retry: Option<(Instant, u32)>,
    gen: u64,
    loaded: bool,
    paused: bool,
    volume: f32,
    ducked: bool,
    loudness: Loudness,
    prefetch: Option<(PrefetchKey, Audio)>,
    prefetching: Option<PrefetchKey>,
    prefetch_request: u64,
    errors_in_row: u32,
    was_playing: bool,
    handled_seek: u64,
}

impl Engine {
    pub(super) fn new(tx: Sender<Msg>, shared: Arc<Mutex<Shared>>, likes: Likes, notify: Notify, eq: Arc<EqParams>) -> Self {
        // Фидбек и лайки — по порядку в отдельном потоке, чтобы не блокировать плеер.
        let (bg, bg_rx) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("bg".into())
            .spawn(move || {
                for job in bg_rx {
                    job();
                }
            })
            .expect("bg thread");
        let (stem_state, _stem_provider) = stems::initial_stem_state();
        Engine {
            tx,
            bg,
            shared,
            likes,
            reaction_writes: HashMap::new(),
            reaction_seq: 0,
            dislikes: Default::default(),
            notify,
            eq,
            meter: Arc::new(crate::audio::meter::AudioMeter::new()),
            audio: None,
            playback_ctrl: None,
            #[cfg(windows)]
            out_name: None,
            #[cfg(windows)]
            out_checked: Instant::now(),
            broke_at: None,
            held_pos: None,
            stall: (0.0, Instant::now()),
            api: None,
            vk: None,
            uid: String::new(),
            account_gen: 0,
            vk_gen: 0,
            q: QueueState::default(),
            wave: WaveTracker::default(),
            current_buf: None,
            analysis_cache: HashMap::new(),
            analysis_cancel: None,
            stem_state,
            stem_mix: StemMixSnapshot::default(),
            #[cfg(feature = "stems")]
            stem_bypass: false,
            #[cfg(feature = "stems")]
            stem_provider: _stem_provider,
            #[cfg(feature = "stems")]
            stem_buffers: None,
            #[cfg(feature = "stems")]
            stem_gains: Arc::new(crate::audio::stems::StemGains::new()),
            #[cfg(feature = "stems")]
            stem_extract_cancel: None,
            #[cfg(feature = "stems")]
            stem_download_cancel: None,
            #[cfg(feature = "stems")]
            stem_extract_gen: 0,
            #[cfg(feature = "stems")]
            stem_download_gen: 0,
            vk_mix_seen: HashSet::new(),
            vk_mix_offset: 0,
            mixed_wave: MixedWaveState::default(),
            resume_at: None,
            progress: HashMap::new(),
            progress_at: Instant::now(),
            ynison: Ynison::default(),
            account_retry: None,
            gen: 0,
            loaded: false,
            paused: true,
            volume: 0.6,
            ducked: false,
            loudness: Loudness::Square,
            prefetch: None,
            prefetching: None,
            prefetch_request: 0,
            errors_in_row: 0,
            was_playing: false,
            handled_seek: 0,
            fade_out: Arc::default(),
            fading: None,
            fading_ctrl: None,
            crossfade: Duration::ZERO,
            fade_in: Duration::ZERO,
        }
    }

    pub(super) fn run(mut self, rx: Receiver<Msg>) {
        loop {
            match rx.recv_timeout(self.ynison.timeout()) {
                Ok(Msg::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(msg) => {
                    let leave = matches!(msg, Msg::Cmd(Cmd::Leave(_)));
                    self.handle(msg);
                    if leave {
                        break;
                    }
                    self.sync();
                    (self.notify)();
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.tick();
        }
        self.drop_audio();
        self.cancel_analysis();
        self.cancel_all_stems();
    }

    pub(super) fn sh(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    pub(super) fn error(&self, e: impl Into<String>) {
        let e = e.into();
        log(format!("error: {e}"));
        self.sh().error = Some((e, Instant::now()));
        (self.notify)();
    }

    pub(super) fn feedback(&mut self, kind: &'static str, track: Option<&Track>, played: Option<f64>) {
        self.wave.send_feedback(&self.q.source, self.api.clone(), &self.bg, Feedback { kind, track, played, defer: true });
    }

    pub(super) fn end_current(&mut self, fb: Option<&'static str>, defer: bool, reason: &'static str) {
        if self.loaded && self.ynison.session.is_some() && !self.is_vk_playback() {
            if let Some(mut p) = self.playback() {
                if reason == "finish" {
                    p.progress_ms = p.duration_ms;
                }
                self.ynison.last_playback = Some(p);
            }
        }
        self.save_progress(reason == "finish");
        let pos = self.pos();
        let sent = self.play_sent();
        self.wave.end_current(&self.q.source, self.api.clone(), &self.uid, &self.bg, pos, fb, defer, reason, sent);
    }

    fn play_sent(&self) -> impl FnOnce() + Send + 'static {
        let tx = self.tx.clone();
        move || {
            let _ = tx.send(Msg::PlaySent);
        }
    }

    pub(super) fn clear_queue(&mut self) {
        self.wave.clear_queue(self.api.clone(), &self.bg);
        self.q.clear_queue();
        self.prefetch = None;
        self.prefetching = None;
    }

    fn reset(&mut self) {
        self.ynison.reset();
        self.paused = true;
        self.resume_at = None;
        self.stop_audio();
        self.release_output();
        self.cancel_analysis();
        self.clear_track_stems();
        self.gen += 1;
        self.wave.reset(self.api.clone(), &self.bg);
        self.mixed_wave.reset();
        self.q.reset();
        self.prefetch = None;
        self.prefetching = None;
        self.current_buf = None;
        let mut s = self.sh();
        s.track = None;
        s.source = Source::Wave;
        s.loading = false;
        s.analysis = None;
    }

    pub(super) fn cancel_analysis(&mut self) {
        if let Some((flag, buf)) = self.analysis_cancel.take() {
            flag.store(true, Ordering::SeqCst);
            buf.wake_readers();
        }
    }

    pub(super) fn start_analysis(&mut self, id: String, buf: Arc<Buf>, sample_rate: u32, channels: u16) {
        self.cancel_analysis();
        if let Some(mut cached) = self.analysis_cache.get(&id).cloned() {
            cached.sample_rate = sample_rate;
            cached.channels = channels;
            self.sh().analysis = Some(cached);
            return;
        }
        self.sh().analysis = Some(TrackAnalysis {
            track_id: id.clone(),
            sample_rate,
            channels,
            analyzing: true,
            ..Default::default()
        });
        let cancel = Arc::new(AtomicBool::new(false));
        self.analysis_cancel = Some((cancel.clone(), buf.clone()));
        let tx = self.tx.clone();
        let _ = thread::Builder::new().name("analyze".into()).spawn(move || {
            let res = crate::audio::analyze::analyze_buf(&id, &buf, &cancel);
            if !cancel.load(Ordering::Relaxed) {
                let _ = tx.send(Msg::Analysis { id, res });
            }
        });
    }

    pub(super) fn set_source(&mut self, src: Source) {
        self.q.set_source(src.clone());
        self.sh().source = src;
    }

    /// Состояние движка → Shared для UI.
    pub(super) fn sync(&mut self) {
        let playing = self.loaded && !self.paused && self.sink().map(|s| !s.is_paused()).unwrap_or(false);
        let pos = if self.loaded { self.pos() } else { 0.0 };
        let upcoming = self.q.upcoming(30);
        let stems_active = self.is_stems_active();
        let mut s = self.shared.lock().unwrap();
        s.playing = playing;
        s.paused = self.paused;
        if s.seek_request == self.handled_seek || s.track.is_none() {
            s.position = pos;
        }
        s.volume = self.volume;
        s.repeat = self.q.repeat;
        s.shuffle = self.q.shuffle;
        s.upcoming = upcoming;
        s.stems_state = self.stem_state.clone();
        s.stems_mix = self.stem_mix.clone();
        s.stems_active = stems_active;
    }

    fn tick(&mut self) {
        #[cfg(windows)]
        self.check_output();
        self.check_broken();
        self.check_stall();
        self.tick_ynison();
        let playing = self.loaded && !self.paused;
        if playing && self.progress_at.elapsed() >= progress::PROGRESS_EVERY {
            self.save_progress(false);
        }
        if playing {
            let (pos, sent) = (self.pos(), self.play_sent());
            self.wave.report_partial(self.api.clone(), &self.uid, &self.bg, pos, sent);
        }
        if let Some(at) = self.wave.retry_at {
            if Instant::now() >= at {
                self.wave.retry_at = None;
                let replace = std::mem::take(&mut self.wave.retry_replace);
                self.fetch_batch_with(replace);
            }
        }
        if let (Some((at, n)), Some(api)) = (self.account_retry, self.api.clone()) {
            if Instant::now() >= at {
                self.account_retry = Some((Instant::now() + Duration::from_secs(3600), n));
                self.sh().status = Status::Connecting;
                let tx = self.tx.clone();
                let gen = self.account_gen;
                thread::spawn(move || {
                    let _ = tx.send(Msg::Account { gen, res: api.account() });
                });
            }
        }
        if self.fading.as_ref().is_some_and(|s| s.empty()) {
            self.drop_fading();
        }
        if self.crossfade_due() {
            self.start_crossfade();
            self.sync();
            (self.notify)();
            return;
        }
        if self.loaded && !self.paused && self.sink().map(|s| s.empty()).unwrap_or(false) {
            self.finish_track();
            self.sync();
            (self.notify)();
            return;
        }
        self.sync();
        if self.loaded && !self.prefetch.as_ref().is_some_and(|(key, _)| self.q.queue.front().is_some_and(|t| key.matches(&t.id))) {
            self.prefetch_next();
        }
        let playing = self.sh().playing;
        if playing != self.was_playing {
            self.was_playing = playing;
            (self.notify)();
        }
    }

    pub(super) fn finish_track(&mut self) {
        if let Some(error) = self.current_buf.as_ref().and_then(|buf| buf.error()) {
            self.stop_audio();
            self.on_load_error(error);
            return;
        }
        self.errors_in_row = 0;
        if self.q.repeat == Repeat::One && self.current_buf.is_some() {
            self.end_current(None, true, "finish");
            if self.replay() {
                self.publish_status();
                if let Some(t) = self.q.current.clone() {
                    self.wave.begin_listen(&self.q.source, &self.uid, &t, self.loaded && !self.paused, true);
                }
                return;
            }
        }
        self.advance(End::Finished);
    }

    fn replay(&mut self) -> bool {
        #[cfg(feature = "stems")]
        if let Some(buffers) = self.active_stem_buffers() {
            if !self.ensure_audio() {
                return false;
            }
            self.cancel_playback();
            let mixer = crate::audio::stems::StemMixerSource::new(buffers, self.stem_gains.clone());
            let src = self.source_with_ahead(mixer, None, Duration::ZERO, Duration::from_millis(50));
            let vol = self.gain();
            let Some((out, sink)) = &mut self.audio else { return false };
            if out.broken() {
                self.drop_audio();
                return false;
            }
            *sink = out.sink();
            sink.set_volume(vol);
            sink.append(src);
            sink.play();
            return true;
        }
        let Some(buf) = self.current_buf.clone() else { return false };
        if !self.ensure_audio() {
            return false;
        }
        let (reader, ctrl) = buf.controlled_reader();
        let Ok(src) = Decoded::open(reader) else { return false };
        self.cancel_playback();
        let src = self.source(src, Some(ctrl.clone()), Duration::ZERO);
        let Some(sink) = self.track_sink() else { return false };
        sink.append(src);
        sink.play();
        self.playback_ctrl = Some(ctrl);
        true
    }

    pub(super) fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Cmd(c) => self.cmd(c),
            Msg::Remote { request, .. } if request != self.ynison.remote_request || self.ynison.session.is_none() => {}
            Msg::Remote { paused, res, .. } => {
                self.ynison.remote_pending = false;
                if let Ok(Some(r)) = res {
                    self.paused = paused;
                    self.apply_resume(r);
                } else {
                    self.lose_ynison();
                }
            }
            Msg::TransferOut => self.lose_ynison(),
            Msg::Claimed { res, done } => {
                match res {
                    Ok(Some(r)) => {
                        self.paused = false;
                        self.apply_resume(r);
                        self.ynison.remote_load = None;
                    }
                    _ => self.resume(),
                }
                done(Ok(()));
            }
            Msg::Seek { seconds, track_generation, request } => {
                if self.gen == track_generation && self.sh().seek_request == request {
                    self.cmd(Cmd::Seek(seconds));
                }
                self.handled_seek = request;
            }
            Msg::Shutdown => {}
            Msg::Account { gen, .. } if gen != self.account_gen => {}
            Msg::Account { gen, res } => match res {
                Ok(acc) => {
                    self.account_retry = None;
                    self.uid = acc.uid.clone();
                    {
                        let mut s = self.sh();
                        s.status = Status::Ready;
                        s.uid = acc.uid.clone();
                        s.login = acc.login;
                        s.has_plus = acc.has_plus;
                        s.error = None;
                    }
                    self.feedback("radioStarted", None, None);
                    if let Some(api) = self.api.clone() {
                        let tx = self.tx.clone();
                        let (resume_api, resume_tx, track_gen) = (api.clone(), tx.clone(), self.gen);
                        thread::spawn(move || {
                            let _ = resume_tx.send(Msg::Resume { account_gen: gen, track_gen, res: fetch_resume(&resume_api) });
                        });
                        let uid = acc.uid;
                        thread::spawn(move || {
                            let ids = api.liked_ids(&uid);
                            let _ = tx.send(Msg::Likes(ReactionOwner::Yandex(uid.clone()), ids));
                            let ids = api.disliked_ids(&uid);
                            let _ = tx.send(Msg::Dislikes(ReactionOwner::Yandex(uid), ids));
                        });
                    }
                }
                Err(e) if e.starts_with("сеть") && self.api.is_some() => {
                    log(format!("account: {e}"));
                    let n = self.account_retry.map_or(0, |(_, n)| n) + 1;
                    self.account_retry = Some((Instant::now() + account_retry_delay(n), n));
                    self.sh().status = if n == 1 { Status::Failed(e) } else { Status::Connecting };
                }
                Err(e) => {
                    log(format!("account: {e}"));
                    self.account_retry = None;
                    self.api = None;
                    self.sh().status = Status::Failed(e);
                }
            },
            Msg::PlaySent => self.sh().plays_sent += 1,
            Msg::Resume { account_gen, track_gen, .. } if account_gen != self.account_gen || track_gen != self.gen => {}
            Msg::Resume { res, .. } => {
                let idle_for_wave = !matches!(self.q.source, Source::VkMix | Source::MixedWave)
                    && self.q.list.is_none()
                    && self.q.current.is_none()
                    && self.q.queue.is_empty();
                match res {
                    Ok(Some(r)) if self.paused && idle_for_wave => self.apply_resume(r),
                    Ok(_) if idle_for_wave => self.fetch_batch(),
                    Ok(_) => {}
                    Err(e) => {
                        log(format!("продолжение: {e}"));
                        if idle_for_wave {
                            self.fetch_batch();
                        }
                    }
                }
            }
            Msg::Likes(owner, _) if !self.owner_matches(&owner) => {}
            Msg::Likes(_, res) => match res {
                Ok(ids) => self.merge_reactions(ids, Reaction::Like),
                Err(e) => log(format!("likes: {e}")),
            },
            Msg::Dislikes(owner, _) if !self.owner_matches(&owner) => {}
            Msg::Dislikes(_, res) => match res {
                Ok(ids) => self.merge_reactions(ids, Reaction::Dislike),
                Err(e) => log(format!("dislikes: {e}")),
            },
            Msg::ReactionFinished { owner, id, seq, kind, remove, result } => {
                if self.owner_matches(&owner) {
                    self.finish_reaction(&id, seq, kind, remove, result);
                }
            }
            Msg::Batch { res, replace, gen, sent_feedbacks } => {
                if gen != self.wave.batch_gen {
                    return;
                }
                self.wave.fetching = false;
                match res {
                    Ok(b) => self.on_batch(b, replace, sent_feedbacks),
                    Err(e) => {
                        self.error(format!("Не удалось получить треки волны: {e}"));
                        self.wave.retry_replace |= replace;
                        self.wave.retry_at = Some(Instant::now() + Duration::from_secs(5));
                    }
                }
            }
            Msg::VkMix { res, replace, gen } => {
                if gen != self.wave.batch_gen {
                    return;
                }
                self.wave.fetching = false;
                match res {
                    Ok(tracks) => self.on_vk_mix(tracks, replace),
                    Err(e) => {
                        self.error(format!("VK Микс: {e}"));
                        self.wave.retry_replace |= replace;
                        self.wave.retry_at = Some(Instant::now() + Duration::from_secs(5));
                    }
                }
            }
            Msg::MixedYmBatch { res, gen, sent_feedbacks } => {
                if gen != self.mixed_wave.gen {
                    return;
                }
                self.mixed_wave.ym_fetching = false;
                match res {
                    Ok(b) => self.on_mixed_ym_batch(b, sent_feedbacks),
                    Err(e) => {
                        log(format!("mixed_wave ym: {e}"));
                        self.mixed_wave.ym_failed = true;
                        self.drain_mixed_into_queue();
                        if self.mixed_wave.vk_failed {
                            self.error(format!("Микс волн: {e}"));
                            self.wave.retry_at = Some(Instant::now() + Duration::from_secs(5));
                        }
                    }
                }
            }
            Msg::MixedVkBatch { res, gen } => {
                if gen != self.mixed_wave.gen {
                    return;
                }
                self.mixed_wave.vk_fetching = false;
                match res {
                    Ok(tracks) => self.on_mixed_vk_batch(tracks),
                    Err(e) => {
                        log(format!("mixed_wave vk: {e}"));
                        self.mixed_wave.vk_failed = true;
                        self.drain_mixed_into_queue();
                        if self.mixed_wave.ym_failed {
                            self.error(format!("Микс волн (VK): {e}"));
                            self.wave.retry_at = Some(Instant::now() + Duration::from_secs(5));
                        }
                    }
                }
            }
            Msg::Analysis { id, res } => {
                if let Some(a) = res {
                    if self.analysis_cache.len() >= 128 {
                        self.analysis_cache.clear();
                    }
                    self.analysis_cache.insert(id.clone(), a.clone());
                    if self.q.current.as_ref().is_some_and(|t| t.id == id) {
                        self.sh().analysis = Some(a);
                    }
                } else if self.q.current.as_ref().is_some_and(|t| t.id == id) {
                    let mut s = self.sh();
                    if let Some(cur) = s.analysis.as_mut() {
                        cur.analyzing = false;
                    }
                }
            }
            #[cfg(feature = "stems")]
            Msg::StemsDownloadProgress { gen, stage, done, total } => {
                self.on_stems_download_progress(gen, stage, done, total);
            }
            #[cfg(feature = "stems")]
            Msg::StemsDownloadFinished { gen, res } => self.on_stems_download_finished(gen, res),
            #[cfg(feature = "stems")]
            Msg::StemsExtractProgress { extract_gen, track_id, stage, done_chunks, total_chunks, progress } => {
                self.on_stems_extract_progress(extract_gen, &track_id, stage, done_chunks, total_chunks, progress);
            }
            #[cfg(feature = "stems")]
            Msg::StemsExtractFinished { gen, extract_gen, track_id, res } => {
                self.on_stems_extract_finished(gen, extract_gen, track_id, res);
            }
            Msg::Audio { gen, res } => {
                if gen == self.gen {
                    match res {
                        Ok(b) => self.play_loaded(b),
                        Err(e) => self.on_load_error(e),
                    }
                }
            }
            Msg::Prefetch { request, key, res } => {
                if request != self.prefetch_request || self.prefetching.as_ref() != Some(&key) {
                    return;
                }
                self.prefetching = None;
                let id = &key.id;
                let waiting = !self.loaded && self.q.current.as_ref().is_some_and(|t| t.id == *id);
                if !key.matches(id) {
                    if waiting {
                        self.start_download();
                    }
                    return;
                }
                match res {
                    Ok(b) if waiting => self.play_loaded(b),
                    Ok(b) => self.prefetch = Some((key, b)),
                    Err(e) => {
                        log(format!("prefetch {id}: {e}"));
                        if waiting {
                            self.start_download();
                        }
                    }
                }
            }
        }
    }

    pub(super) fn pause(&mut self) {
        self.save_progress(false);
        self.paused = true;
        if let Some(l) = &mut self.wave.listen {
            l.stop();
            l.pause = true;
        }
        self.release_output();
    }

    pub(super) fn seek_to(&mut self, sec: f32) -> bool {
        if !self.loaded || !sec.is_finite() {
            return false;
        }
        let target = sec.max(0.0);
        if let Some(l) = &mut self.wave.listen {
            l.seek = true;
        }
        self.drop_fading();
        if target <= 1.0 {
            if let Some(t) = self.q.current.as_ref().filter(|t| t.remember_position) {
                self.progress.insert(t.id.clone(), 0.0);
            }
        }
        if self.audio.is_some() {
            if let Err(e) = self.seek_sink(Duration::from_secs_f32(target)) {
                log(format!("seek: {e:?}"));
                return false;
            }
            if self.audio.is_none() {
                self.held_pos = Some(target);
            }
        } else if self.held_pos.is_some() {
            self.held_pos = Some(target);
        } else {
            return false;
        }
        true
    }

    pub(super) fn cmd(&mut self, c: Cmd) {
        if matches!(
            c,
            Cmd::PlayList { .. }
                | Cmd::Next
                | Cmd::Prev
                | Cmd::Jump(_)
                | Cmd::MoveQueue { .. }
                | Cmd::RemoveQueue(_)
                | Cmd::Wave(_)
                | Cmd::VkMix
                | Cmd::MixedWave
                | Cmd::QueueWave(_)
                | Cmd::TuneWave(_)
                | Cmd::Seek(_)
                | Cmd::Resume
                | Cmd::PlayPause
                | Cmd::Pause
                | Cmd::Shuffle(_)
                | Cmd::Enqueue { .. }
                | Cmd::Repeat(_)
        ) {
            self.ynison.cancel_remote();
        }
        match c {
            Cmd::Login(token) => {
                self.account_gen += 1;
                self.account_retry = None;
                self.reset();
                self.uid.clear();
                self.reaction_writes.retain(|id, _| crate::vk_api::is_vk_track(id));
                self.dislikes.lock().unwrap().retain(|id| crate::vk_api::is_vk_track(id));
                self.sh().disliked = false;
                self.likes.lock().unwrap().retain(|id| crate::vk_api::is_vk_track(id));
                self.likes_changed();
                let api = Api::new(&token);
                self.api = Some(api.clone());
                {
                    let mut s = self.sh();
                    s.status = Status::Connecting;
                    s.login.clear();
                    s.uid.clear();
                    s.error = None;
                }
                let tx = self.tx.clone();
                let gen = self.account_gen;
                thread::spawn(move || {
                    let _ = tx.send(Msg::Account { gen, res: api.account() });
                });
            }
            Cmd::UpdateToken(token) => {
                if self.api.is_some() {
                    self.api = Some(Api::new(&token));
                }
            }
            Cmd::Logout => {
                self.account_gen += 1;
                self.account_retry = None;
                self.reset();
                self.api = None;
                self.uid.clear();
                self.likes.lock().unwrap().retain(|id| crate::vk_api::is_vk_track(id));
                self.reaction_writes.retain(|id, _| crate::vk_api::is_vk_track(id));
                self.dislikes.lock().unwrap().retain(|id| crate::vk_api::is_vk_track(id));
                self.sh().disliked = false;
                self.likes_changed();
                let mut s = self.sh();
                s.status = Status::LoggedOut;
                s.login.clear();
                s.uid.clear();
            }
            Cmd::Vk(vk) => {
                self.vk_gen += 1;
                self.vk = vk.clone();
                self.likes.lock().unwrap().retain(|id| !crate::vk_api::is_vk_track(id));
                self.reaction_writes.retain(|id, _| !crate::vk_api::is_vk_track(id));
                self.likes_changed();
                if vk.is_none() && self.q.source == Source::MixedWave {
                    self.mixed_wave.reset();
                    if self.api.is_some() {
                        self.queue_wave(Source::Wave);
                    }
                }
                if let Some(vk) = vk {
                    let gen = self.vk_gen;
                    let tx = self.tx.clone();
                    let _ = self.bg.send(Box::new(move || {
                        if let Ok(tracks) = vk.my_audios(500, 0) {
                            let ids = tracks.into_iter().map(|t| t.id).collect();
                            let _ = tx.send(Msg::Likes(ReactionOwner::Vk(gen), Ok(ids)));
                        }
                    }));
                }
            }
            Cmd::Resume => self.resume(),
            Cmd::Leave(done) => self.leave(done),
            Cmd::Suspend(done) => {
                if !self.paused {
                    self.pause();
                } else {
                    self.release_output();
                }
                self.leave(done);
            }
            Cmd::TransferDevice(target, done) => self.transfer_device(target, done),
            Cmd::PlayPause if self.paused => self.resume(),
            Cmd::Pause if self.paused => {}
            Cmd::PlayPause | Cmd::Pause => {
                self.pause();
                self.publish_status();
            }
            Cmd::Next => {
                self.errors_in_row = 0;
                if self.q.current.is_some() {
                    self.advance(End::Skip);
                }
            }
            Cmd::Prev => {
                self.errors_in_row = 0;
                self.prev();
            }
            Cmd::Seek(sec) => {
                if self.seek_to(sec) {
                    self.ynison.seek_due = Some(Instant::now() + Duration::from_millis(200));
                }
            }
            #[cfg(any(target_os = "android", test))]
            Cmd::SystemVolume(level, max) => {
                if max <= 0 {
                    return;
                }
                let v = level.clamp(0, max) as f32 / max as f32;
                if self.ynison.system_volume != Some(v) {
                    self.ynison.system_volume = Some(v);
                    self.ynison.volume_due = Some(Instant::now() + Duration::from_millis(250));
                }
            }
            Cmd::Volume(v) => {
                let v = v.clamp(0.0, 1.0);
                if v.is_finite() && v != self.volume {
                    self.volume = v;
                    self.apply_volume();
                    self.ynison.volume_due = Some(Instant::now() + Duration::from_millis(250));
                }
            }
            Cmd::Duck(on) => {
                if self.ducked != on {
                    self.ducked = on;
                    self.apply_volume();
                }
            }
            Cmd::Loudness(l) => {
                self.loudness = l;
                self.apply_volume();
            }
            Cmd::LikeTrack(t, saved) => self.toggle_like(t, saved),
            Cmd::Dislike(done) => {
                let Some(track) = self.q.current.clone() else { return };
                if crate::vk_api::is_vk_track(&track.id) {
                    self.advance(End::Dislike);
                    return;
                }
                let remove = self.dislikes.lock().unwrap().contains(&track.id);
                self.write_reaction(&track, Reaction::Dislike, remove, done);
                if !remove {
                    self.advance(End::Dislike);
                }
            }
            Cmd::DislikeTrack(track, done) => {
                if !crate::vk_api::is_vk_track(&track.id) {
                    let remove = self.dislikes.lock().unwrap().contains(&track.id);
                    self.write_reaction(&track, Reaction::Dislike, remove, done);
                }
            }
            Cmd::Wave(src) => {
                self.errors_in_row = 0;
                self.start_wave(src, true);
            }
            Cmd::VkMix => {
                self.errors_in_row = 0;
                self.start_vk_mix();
            }
            Cmd::MixedWave => {
                self.errors_in_row = 0;
                self.start_mixed_wave();
            }
            Cmd::MixWaveConfig(cfg) => {
                self.mixed_wave.set_config(cfg);
                if self.q.source == Source::MixedWave && self.q.list.is_none() {
                    let queued: Vec<Track> = self.q.queue.drain(..).collect();
                    self.q.returned = 0;
                    self.prefetch = None;
                    self.prefetching = None;
                    self.mixed_wave.requeue_front(queued.into_iter());
                    self.drain_mixed_into_queue();
                    self.refill_mixed_wave();
                }
            }
            Cmd::QueueWave(src) => {
                self.errors_in_row = 0;
                self.queue_wave(src);
            }
            Cmd::TuneWave(settings) => {
                self.errors_in_row = 0;
                if self.q.source == Source::MixedWave && self.q.list.is_none() {
                    self.wave.session.clear();
                    self.wave.clone_pending = false;
                    self.wave.restore_last = None;
                    self.wave.wave_restored = true;
                    self.wave.tune = Some(settings);
                    self.mixed_wave.reset();
                    self.clear_queue();
                    self.refill_mixed_wave();
                } else {
                    self.start_wave(Source::Wave, false);
                    self.wave.session.clear();
                    self.wave.clone_pending = false;
                    self.wave.restore_last = None;
                    self.wave.wave_restored = true;
                    self.wave.tune = Some(settings);
                    self.fetch_batch_with(true);
                }
            }
            Cmd::PlayList { source, tracks, start, after } => {
                if tracks.is_empty() {
                    return;
                }
                if !crate::api::allow_explicit() && tracks.iter().all(|t| t.explicit) {
                    self.error("Здесь только треки 18+. Их можно включить в меню профиля");
                    return;
                }
                self.errors_in_row = 0;
                self.end_current(Some("skip"), true, "other_track");
                let vk_list = matches!(&source, Source::List { id, .. } if id.starts_with("vk_") || id.starts_with("vk:"))
                    || tracks.get(start.min(tracks.len() - 1)).is_some_and(|t| crate::vk_api::is_vk_track(&t.id));
                if vk_list {
                    self.stop_ynison_for_vk();
                }
                self.clear_queue();
                self.q.push_current_to_history();
                self.q.prepare_play_list(tracks, start, after);
                self.set_source(source);
                self.advance(End::Skip);
            }
            Cmd::Jump(i) => {
                if i >= self.q.queue.len() {
                    return;
                }
                self.errors_in_row = 0;
                self.end_current(Some("skip"), true, "other_track");
                if self.q.jump(i) {
                    self.stop_audio();
                    self.play_from_queue();
                    self.refresh_wave();
                    self.wave.flush_feedback(self.api.clone(), &self.bg);
                }
            }
            Cmd::MoveQueue { from, to } => {
                if self.q.move_item(from, to) {
                    if from == 0 || to == 0 {
                        self.prefetch = None;
                        self.prefetching = None;
                        if self.loaded {
                            self.prefetch_next();
                        }
                    }
                    self.sh().upcoming = self.q.upcoming(30);
                    self.publish_queue();
                }
            }
            Cmd::RemoveQueue(idx) => {
                if self.q.remove_item(idx) {
                    if idx == 0 {
                        self.prefetch = None;
                        self.prefetching = None;
                        if self.loaded {
                            self.prefetch_next();
                        }
                    }
                    self.sh().upcoming = self.q.upcoming(30);
                    self.publish_queue();
                }
            }
            Cmd::Repeat(r) => {
                if r != self.q.repeat {
                    self.q.repeat = r;
                    self.publish_queue();
                }
            }
            Cmd::Enqueue { tracks, next } => {
                if tracks.is_empty() {
                    return;
                }
                self.q.enqueue(tracks, next);
                self.publish_queue();
                if next {
                    self.prefetch = None;
                    if self.loaded {
                        self.prefetch_next();
                    }
                }
            }
            Cmd::AllowExplicit(allow) => self.set_allow_explicit(allow),
            Cmd::Crossfade(over) => self.crossfade = over,
            Cmd::Shuffle(on) => {
                if self.q.set_shuffle(on) {
                    self.publish_queue();
                    self.prefetch = None;
                    if self.loaded {
                        self.prefetch_next();
                    }
                }
            }
            Cmd::StemsDownload => self.stems_download(),
            Cmd::StemsCancel => self.stems_cancel(),
            Cmd::StemsExtract => self.stems_extract(),
            Cmd::StemsSetBypass(bypass) => self.stems_set_bypass(bypass),
            Cmd::StemsSetGain(idx, val) => self.stems_set_gain(idx, val),
            Cmd::StemsToggleMute(idx) => self.stems_toggle_mute(idx),
            Cmd::StemsToggleSolo(idx) => self.stems_toggle_solo(idx),
            Cmd::StemsResetMix => self.stems_reset_mix(),
            Cmd::StemsPreset(preset) => self.stems_preset(preset),
            Cmd::StemsExport { base_dir, stem, on_done } => self.stems_export(base_dir, stem, on_done),
        }
    }
}
