//! Очередь и волна: переходы между треками, подгрузка волны, позиция в Ynison и продолжение.

use crate::api::{Batch, Track};
use crate::player::wave_session::Resume;
use crate::player::{After, Cmd, Msg, Reaction, Source, Status};

use super::output::NO_OUTPUT;
use super::{End, Engine, Repeat};

impl Engine {
    pub(super) fn start_wave(&mut self, src: Source, fetch: bool) {
        self.end_current(Some("skip"), true, "other_track");
        self.stop_ynison_for_vk();
        self.clear_queue();
        self.q.list = None;
        self.set_source(src);
        self.feedback("radioStarted", None, None);
        if fetch {
            self.fetch_batch_with(true);
        }
    }

    pub(super) fn start_vk_mix(&mut self) {
        let Some(vk) = self.vk.clone() else {
            self.error("Войдите в VK Музыку");
            return;
        };
        self.load_vk_mix_seen();
        self.end_current(Some("skip"), true, "other_track");
        self.stop_ynison_for_vk();
        self.clear_queue();
        self.q.list = None;
        self.paused = false;
        self.vk_mix_offset = 0;
        self.set_source(Source::VkMix);
        self.sh().loading = true;
        self.fetch_vk_mix(true, vk);
    }

    /// Плавно переключить волну после текущего трека: текущий трек доигрывает, а остаток очереди
    /// заменяется новой волной (Яндекс ↔ VK).
    pub(super) fn queue_wave(&mut self, target: Source) {
        if self.q.current.is_none() {
            if target == Source::VkMix {
                self.start_vk_mix();
            } else if target == Source::MixedWave {
                self.start_mixed_wave();
            } else {
                self.start_wave(target, true);
            }
            return;
        }
        if target == Source::MixedWave {
            if self.api.is_none() || self.vk.is_none() {
                self.error("Для микса волн войдите в Яндекс Музыку и VK Музыку");
                return;
            }
            self.load_vk_mix_seen();
            self.stop_ynison_for_vk();
            self.clear_queue();
            self.q.list = None;
            self.vk_mix_offset = 0;
            self.mixed_wave.reset();
            self.set_source(Source::MixedWave);
            self.feedback("radioStarted", None, None);
            self.refill_mixed_wave();
            return;
        }
        if target == Source::VkMix {
            let Some(vk) = self.vk.clone() else {
                self.error("Войдите в VK Музыку");
                return;
            };
            if self.vk_mix_seen.is_empty() {
                if let Ok(text) = std::fs::read_to_string(crate::config::dir().join("vk-mix.json")) {
                    if let Ok(ids) = serde_json::from_str::<Vec<String>>(&text) {
                        self.vk_mix_seen.extend(ids.into_iter().take(200));
                    }
                }
            }
            self.clear_queue();
            self.q.list = None;
            self.vk_mix_offset = 0;
            self.set_source(Source::VkMix);
            self.fetch_vk_mix(false, vk);
            return;
        }
        if self.api.is_none() {
            return;
        }
        self.clear_queue();
        self.q.list = None;
        self.set_source(target);
        self.feedback("radioStarted", None, None);
        self.fetch_batch_with(false);
    }

    pub(super) fn fetch_vk_mix(&mut self, replace: bool, vk: crate::vk_api::VkApi) {
        if self.wave.fetching || self.q.list.is_some() || self.q.source != Source::VkMix {
            return;
        }
        self.wave.fetching = true;
        self.wave.retry_at = None;
        let offset = self.vk_mix_offset;
        let tx = self.tx.clone();
        let gen = self.wave.batch_gen;
        let _ = self.bg.send(Box::new(move || {
            let res = vk.stream_mix_page(25, offset);
            let _ = tx.send(Msg::VkMix { res, replace, gen });
        }));
    }

    pub(super) fn on_vk_mix(&mut self, mut raw: Vec<Track>, replace: bool) {
        if raw.is_empty() {
            if self.vk_mix_offset > 0 {
                self.vk_mix_offset = 0;
                if let Some(vk) = self.vk.clone() {
                    self.fetch_vk_mix(replace, vk);
                    return;
                }
            }
            self.error("VK не вернул треки для микса");
            self.sh().loading = false;
            if self.q.current.is_none() || self.q.queue.is_empty() {
                self.wave.retry_replace |= replace;
                self.wave.retry_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
            }
            return;
        }
        self.vk_mix_offset += raw.len();
        let no_explicit = !crate::api::allow_explicit();
        let queued = |t: &Track| {
            self.q.queue.iter().any(|q| q.id == t.id)
                || (!replace && self.q.current.as_ref().is_some_and(|c| c.id == t.id))
                || self.vk_mix_seen.contains(&t.id)
        };
        let mut tracks: Vec<Track> = raw
            .iter()
            .filter(|t| !(no_explicit && t.explicit) && !queued(t))
            .cloned()
            .collect();
        if tracks.is_empty() {
            self.vk_mix_seen.clear();
            tracks = std::mem::take(&mut raw)
                .into_iter()
                .filter(|t| !(no_explicit && t.explicit))
                .collect();
        }
        if tracks.is_empty() {
            self.error("В VK Миксе остались только треки 18+");
            self.sh().loading = false;
            return;
        }
        for t in &tracks {
            if self.vk_mix_seen.len() >= 500 {
                self.vk_mix_seen.clear();
            }
            self.vk_mix_seen.insert(t.id.clone());
        }
        let seen_dump: Vec<String> = self.vk_mix_seen.iter().take(200).cloned().collect();
        let _ = self.bg.send(Box::new(move || {
            if let Ok(json) = serde_json::to_string(&seen_dump) {
                let _ = std::fs::write(crate::config::dir().join("vk-mix.json"), json);
            }
        }));
        if replace {
            self.q.queue.clear();
            self.q.returned = 0;
            self.prefetch = None;
        }
        self.q.queue.extend(tracks);
        if replace {
            self.advance(End::Restart);
        } else if self.q.current.is_none() {
            self.play_from_queue();
        } else if self.loaded {
            self.prefetch_next();
        }
    }

    pub(super) fn fetch_batch(&mut self) {
        self.fetch_batch_with(false);
    }

    pub(super) fn fetch_batch_with(&mut self, replace: bool) {
        if self.q.list.is_some() {
            return;
        }
        if self.q.source == Source::MixedWave {
            self.drain_mixed_into_queue();
            self.refill_mixed_wave();
            return;
        }
        if self.wave.fetching {
            return;
        }
        if self.q.source == Source::VkMix {
            if let Some(vk) = self.vk.clone() {
                self.fetch_vk_mix(replace, vk);
            }
            return;
        }
        let Some(station) = self.q.source.station().map(String::from) else { return };
        let Some(api) = self.api.clone() else { return };
        self.wave.fetching = true;
        self.wave.retry_at = None;
        let (session, queue, feedbacks) =
            self.wave.next_batch_request(&station, &self.uid, replace, &self.q.history, self.q.current.as_ref());
        let sent_feedbacks = feedbacks.len();
        let tx = self.tx.clone();
        let gen = self.wave.batch_gen;
        let _ = self.bg.send(Box::new(move || {
            let res = api.wave_session(&station, session, &queue, &feedbacks);
            let _ = tx.send(Msg::Batch { res, replace, gen, sent_feedbacks });
        }));
    }

    pub(super) fn on_batch(&mut self, b: Batch, replace: bool, sent_feedbacks: usize) {
        let drop_n = sent_feedbacks.min(self.wave.deferred.len());
        self.wave.deferred.drain(..drop_n);
        self.wave.tune = None;
        self.wave.retry_replace = false;
        self.wave.batch_id = b.batch_id;
        self.wave.clone_pending = false;
        if !b.session.is_empty() {
            let changed = b.session != self.wave.session;
            if changed || !b.seeds.is_empty() {
                self.wave.seeds = b.seeds;
            }
            self.wave.session = b.session;
            if std::mem::take(&mut self.wave.radio_started_pending) {
                self.feedback("radioStarted", None, None);
            }
            if changed {
                self.wave.save_wave(&self.q.source, &self.uid, self.q.current.as_ref(), &self.bg);
            }
        }
        self.wave.restore_last = None;
        self.merge_reactions(b.liked, Reaction::Like);
        if replace {
            self.prefetch = None;
        }
        self.q.merge_batch_tracks(&b.tracks, replace);
        if replace {
            self.advance(End::Restart);
        } else if self.q.current.is_none() {
            self.play_from_queue();
        } else if self.loaded {
            self.prefetch_next();
            self.publish_queue();
        }
    }

    pub(super) fn advance(&mut self, end: End) {
        if self.loaded {
            self.errors_in_row = 0;
        }
        let (kind, reason) = match end {
            End::Finished => ("trackFinished", "finish"),
            End::Skip => ("skip", "skip"),
            End::Dislike => ("dislike", "dislike"),
            End::Restart => ("skip", "other_track"),
        };
        let loops = self.q.list.as_ref().is_some_and(|l| matches!(l.after, After::Loop) || self.q.repeat == Repeat::All);
        if self.q.queue.is_empty() && !loops {
            self.publish_end(matches!(end, End::Finished));
        }
        let prev_is_vk = self.q.current.as_ref().is_some_and(|t| crate::vk_api::is_vk_track(&t.id));
        self.end_current(Some(kind), true, reason);
        self.q.push_current_to_history();
        self.stop_audio();
        self.play_from_queue();
        if matches!(end, End::Skip | End::Dislike) && !prev_is_vk {
            self.refresh_wave();
        }
    }

    pub(super) fn refresh_wave(&mut self) {
        if !self.q.is_wave() || self.wave.session.is_empty() {
            return;
        }
        let before = self.q.queue.len();
        self.q.retain_wave_refresh();
        if self.q.queue.len() != before {
            self.publish_queue();
        }
        if let Some((key, _)) = &self.prefetch {
            if !self.q.queue.iter().any(|t| key.matches(&t.id)) {
                self.prefetch = None;
            }
        }
        self.fetch_batch();
    }

    pub(super) fn set_allow_explicit(&mut self, allow: bool) {
        crate::api::ALLOW_EXPLICIT.store(allow, std::sync::atomic::Ordering::Relaxed);
        let wave = self.q.is_wave();
        let skip_current = !allow && self.q.current.as_ref().is_some_and(|t| t.explicit);
        self.q.apply_explicit_filter(allow, wave, skip_current);
        self.prefetch = None;
        if skip_current {
            if self.q.queue.is_empty() {
                self.publish_end(false);
            }
            self.end_current(Some("skip"), true, "skip");
            self.q.push_current_to_history();
            self.stop_audio();
        }
        if wave {
            self.wave.flush_feedback(self.api.clone(), &self.bg);
            self.wave.session.clear();
            self.wave.fetching = false;
            self.wave.batch_gen += 1;
        }
        if !allow {
            self.mixed_wave.filter_explicit();
        }
        if skip_current {
            self.play_from_queue();
        } else {
            self.publish_queue();
        }
        if wave {
            self.fetch_batch();
        } else if self.q.source == Source::MixedWave && self.q.list.is_none() {
            self.drain_mixed_into_queue();
            self.refill_mixed_wave();
        }
    }

    pub(super) fn resume(&mut self) {
        let was_paused = self.paused;
        self.play();
        if was_paused && self.loaded && !self.paused {
            if self.ynison.session.is_none() {
                self.publish_start();
            } else {
                self.publish_status();
            }
        }
    }

    pub(super) fn play(&mut self) {
        self.paused = false;
        if let Some(pos) = self.held_pos.filter(|_| self.loaded && self.audio.is_none()) {
            if !self.restore_at(pos) {
                self.paused = true;
                self.error(NO_OUTPUT);
                return;
            }
        }
        let loaded = self.loaded;
        if let Some(l) = self.wave.listen.as_mut().filter(|_| loaded) {
            l.go();
        }
        if self.q.current.is_none() {
            if self.q.list.is_some() {
                self.play_from_queue();
                return;
            }
            if self.sh().status == Status::Ready || matches!(self.q.source, Source::VkMix | Source::MixedWave) {
                self.fetch_batch();
            }
        }
        if let Some(sink) = self.live_sink() {
            sink.play();
        } else if let Some(pos) = self.held_pos.filter(|_| self.loaded && self.audio.is_none()) {
            if !self.restore_at(pos) {
                self.paused = true;
                self.error(NO_OUTPUT);
            }
        }
    }

    pub(super) fn play_from_queue(&mut self) {
        let (next, wave_after) = self.q.pop_next();
        if let Some(src) = wave_after {
            self.wave.flush_feedback(self.api.clone(), &self.bg);
            self.set_source(src);
            self.wave.session.clear();
            self.feedback("radioStarted", None, None);
        }
        match next {
            Some(t) => {
                self.q.current = Some(t);
                self.start_current();
            }
            None => {
                self.q.current = None;
                self.current_buf = None;
                if self.q.list.is_some() {
                    self.paused = true;
                }
                self.release_output();
                self.gen += 1;
                let mut s = self.sh();
                s.track = None;
                s.loading = self.q.is_wave()
                    || (self.q.list.is_none() && matches!(self.q.source, Source::VkMix | Source::MixedWave));
            }
        }
        if self.q.source == Source::MixedWave && self.q.list.is_none() {
            self.drain_mixed_into_queue();
            self.refill_mixed_wave();
        } else if self.q.queue.is_empty() || (self.q.source == Source::VkMix && self.q.list.is_none() && self.q.queue.len() <= 3) {
            self.fetch_batch();
        }
    }

    pub(super) fn prev(&mut self) {
        if self.loaded && self.pos() > 4.0 {
            self.cmd(Cmd::Seek(0.0));
            return;
        }
        if self.q.has_prev() {
            self.end_current(Some("skip"), false, "back_skip");
            if let Some(p) = self.q.pop_prev() {
                self.stop_audio();
                self.q.current = Some(p);
                self.start_current();
            }
        } else if self.loaded {
            self.cmd(Cmd::Seek(0.0));
        }
    }

    pub(super) fn apply_resume(&mut self, r: Resume) {
        let Some(track) = r.tracks.get(r.index).cloned() else { return };
        if !crate::api::allow_explicit() && track.explicit {
            self.fetch_batch();
            return;
        }
        self.end_current(Some("skip"), true, "other_track");
        self.stop_audio();
        self.clear_queue();
        self.q.reset();
        self.ynison.last_playback = None;
        self.q.repeat = r.repeat;
        self.q.shuffle = r.order.is_some();
        self.set_source(r.source);
        self.resume_at = Some((track.id.clone(), r.position));
        self.ynison.remote_load = Some(self.gen + 1);
        if self.q.is_wave() {
            self.feedback("radioStarted", None, None);
            self.q.queue.push_back(track);
        } else {
            self.q.restore_list(r.tracks, r.index, r.order);
        }
        self.play_from_queue();
        if self.q.is_wave() {
            self.fetch_batch();
        }
        self.sh().resumed = true;
    }
}
