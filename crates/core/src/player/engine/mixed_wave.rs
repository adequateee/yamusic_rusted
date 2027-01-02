//! Микс волн: параллельная подгрузка «Моей волны» Яндекса и «VK Микса»,
//! настраиваемое чередование (1:1 / по балансу / блоками / случайно) и кросс-дедупликация.

use std::collections::{HashSet, VecDeque};

use crate::api::{Batch, Track, WAVE};
use crate::player::{MixWaveCfg, Msg, Reaction, Source};

use super::Engine;

const RECENT_LIMIT: usize = 80;
const POOL_LOW_WATERMARK: usize = 3;
const QUEUE_TARGET: usize = 8;

/// Режим смешивания волн.
#[cfg_attr(not(test), allow(dead_code))]
pub const PATTERN_ALTERNATE: u8 = 0;
pub const PATTERN_BLOCKS: u8 = 1;
pub const PATTERN_RANDOM: u8 = 2;

pub(super) struct MixedWaveState {
    pub cfg: MixWaveCfg,
    pub gen: u64,
    pub ym_fetching: bool,
    pub vk_fetching: bool,
    pub ym_failed: bool,
    pub vk_failed: bool,
    ym_pool: VecDeque<Track>,
    vk_pool: VecDeque<Track>,
    recent_keys: VecDeque<String>,
    recent_set: HashSet<String>,
    /// Накопитель алгоритма Брезенхэма для точного соблюдения доли Яндекса (`10..=90`%).
    accum: i32,
    block_left: u8,
    block_is_vk: bool,
    rng: u64,
}

impl Default for MixedWaveState {
    fn default() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15)
            | 1;
        Self {
            cfg: MixWaveCfg::default(),
            gen: 0,
            ym_fetching: false,
            vk_fetching: false,
            ym_failed: false,
            vk_failed: false,
            ym_pool: VecDeque::new(),
            vk_pool: VecDeque::new(),
            recent_keys: VecDeque::new(),
            recent_set: HashSet::new(),
            accum: 0,
            block_left: 0,
            block_is_vk: false,
            rng: seed,
        }
    }
}

impl MixedWaveState {
    pub fn reset(&mut self) {
        self.gen = self.gen.wrapping_add(1);
        self.ym_fetching = false;
        self.vk_fetching = false;
        self.ym_failed = false;
        self.vk_failed = false;
        self.ym_pool.clear();
        self.vk_pool.clear();
        self.accum = 0;
        self.block_left = 0;
        self.block_is_vk = false;
    }

    pub fn set_config(&mut self, cfg: MixWaveCfg) {
        self.cfg = MixWaveCfg {
            ratio: cfg.ratio.clamp(10, 90),
            pattern: cfg.pattern.min(PATTERN_RANDOM),
        };
        self.accum = 0;
        self.block_left = 0;
    }

    pub fn push_ym(&mut self, tracks: Vec<Track>) {
        let no_explicit = !crate::api::allow_explicit();
        for t in tracks {
            if no_explicit && t.explicit {
                continue;
            }
            let key = normalize_track_key(&t.artists, &t.title);
            if self.is_seen_or_in_ym(&t.id, &key) {
                continue;
            }
            // Если такой же трек уже лежит в буфере VK, убираем его оттуда — у Яндекса выше качество.
            if !key.is_empty() {
                self.vk_pool.retain(|v| normalize_track_key(&v.artists, &v.title) != key);
            }
            self.ym_pool.push_back(t);
        }
    }

    pub fn push_vk(&mut self, tracks: Vec<Track>) {
        let no_explicit = !crate::api::allow_explicit();
        for t in tracks {
            if no_explicit && t.explicit {
                continue;
            }
            let key = normalize_track_key(&t.artists, &t.title);
            if self.is_seen_or_in_either(&t.id, &key) {
                continue;
            }
            self.vk_pool.push_back(t);
        }
    }

    pub fn remember(&mut self, t: &Track) {
        let key = normalize_track_key(&t.artists, &t.title);
        if key.is_empty() || !self.recent_set.insert(key.clone()) {
            return;
        }
        self.recent_keys.push_back(key);
        while self.recent_keys.len() > RECENT_LIMIT {
            if let Some(old) = self.recent_keys.pop_front() {
                self.recent_set.remove(&old);
            }
        }
    }

    pub fn ym_len(&self) -> usize {
        self.ym_pool.len()
    }

    pub fn vk_len(&self) -> usize {
        self.vk_pool.len()
    }

    /// Выбрать следующий трек согласно настроенному балансу и режиму смешивания.
    /// `allow_fallback`: если один из буферов пуст, брать ли из второго (например, когда нечего играть
    /// или второй сервис ответил ошибкой).
    pub fn pop_next(&mut self, allow_fallback: bool) -> Option<Track> {
        let has_ym = !self.ym_pool.is_empty();
        let has_vk = !self.vk_pool.is_empty();
        if !has_ym && !has_vk {
            return None;
        }
        let want_vk = self.peek_is_vk();
        let chosen = match (want_vk, has_ym, has_vk) {
            (false, true, _) => {
                self.commit_step(false);
                self.ym_pool.pop_front()
            }
            (true, _, true) => {
                self.commit_step(true);
                self.vk_pool.pop_front()
            }
            // При фолбэке на доступный пул сдвигаем состояние на реально выбранный сервис,
            // чтобы следующий трек сразу выровнял баланс, а не повторял тот же сервис.
            (false, false, true) if allow_fallback || self.ym_failed => {
                self.sync_fallback(true);
                self.vk_pool.pop_front()
            }
            (true, true, false) if allow_fallback || self.vk_failed => {
                self.sync_fallback(false);
                self.ym_pool.pop_front()
            }
            _ => None,
        }?;
        self.remember(&chosen);
        Some(chosen)
    }

    /// Вернуть треки обратно в начало пулов (например, при смене баланса/режима на лету).
    pub fn requeue_front(&mut self, tracks: impl DoubleEndedIterator<Item = Track>) {
        for t in tracks.rev() {
            if crate::vk_api::is_vk_track(&t.id) {
                self.vk_pool.push_front(t);
            } else {
                self.ym_pool.push_front(t);
            }
        }
    }

    /// Убрать треки 18+ из обоих буферов при выключении explicit.
    pub fn filter_explicit(&mut self) {
        self.ym_pool.retain(|t| !t.explicit);
        self.vk_pool.retain(|t| !t.explicit);
    }

    fn peek_is_vk(&mut self) -> bool {
        let ym_ratio = i32::from(self.cfg.ratio.clamp(10, 90));
        let vk_ratio = 100 - ym_ratio;
        match self.cfg.pattern {
            PATTERN_BLOCKS => {
                if self.block_left == 0 {
                    self.accum + vk_ratio >= 100
                } else {
                    self.block_is_vk
                }
            }
            PATTERN_RANDOM => {
                let r = (self.next_rand() % 100) as i32;
                r >= ym_ratio
            }
            _ => self.accum + vk_ratio >= 100,
        }
    }

    fn commit_step(&mut self, picked_vk: bool) {
        let ym_ratio = i32::from(self.cfg.ratio.clamp(10, 90));
        let vk_ratio = 100 - ym_ratio;
        match self.cfg.pattern {
            PATTERN_BLOCKS => {
                if self.block_left == 0 {
                    self.block_is_vk = self.step_bresenham(vk_ratio);
                    self.block_left = 2;
                }
                self.block_left -= 1;
            }
            PATTERN_RANDOM => {}
            _ => {
                let _ = self.step_bresenham(vk_ratio);
                let _ = picked_vk;
            }
        }
    }

    /// Синхронизирует счётчик чередования после уже играющего трека, чтобы следующий трек
    /// в миксе (при стандартном чередовании) пошёл из противоположного сервиса.
    pub(super) fn sync_after_current(&mut self, is_vk: bool) {
        self.sync_fallback(is_vk);
    }

    fn sync_fallback(&mut self, picked_vk: bool) {
        let ym_ratio = i32::from(self.cfg.ratio.clamp(10, 90));
        let vk_ratio = 100 - ym_ratio;
        match self.cfg.pattern {
            PATTERN_BLOCKS => {
                if self.block_left == 0 || self.block_is_vk != picked_vk {
                    self.block_is_vk = picked_vk;
                    self.block_left = 1;
                } else {
                    self.block_left -= 1;
                }
            }
            PATTERN_RANDOM => {}
            _ => {
                if picked_vk {
                    self.accum = (self.accum + vk_ratio - 100).max(0);
                } else {
                    self.accum = (self.accum + vk_ratio).min(99);
                }
            }
        }
    }

    /// Детерминированное распределение с точным соблюдением `vk_ratio` из 100
    /// (при 50/50 даёт строгое чередование YM, VK, YM, VK…).
    fn step_bresenham(&mut self, vk_ratio: i32) -> bool {
        self.accum += vk_ratio;
        if self.accum >= 100 {
            self.accum -= 100;
            true
        } else {
            false
        }
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng | 1;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }

    fn is_seen_or_in_ym(&self, id: &str, key: &str) -> bool {
        if !key.is_empty() && self.recent_set.contains(key) {
            return true;
        }
        self.ym_pool
            .iter()
            .any(|t| t.id == id || (!key.is_empty() && normalize_track_key(&t.artists, &t.title) == key))
    }

    fn is_seen_or_in_either(&self, id: &str, key: &str) -> bool {
        if self.is_seen_or_in_ym(id, key) {
            return true;
        }
        self.vk_pool
            .iter()
            .any(|t| t.id == id || (!key.is_empty() && normalize_track_key(&t.artists, &t.title) == key))
    }
}

/// Нормализованный ключ `(главный артист, название)` для кросс-дедупликации треков Яндекса и VK.
pub(crate) fn normalize_track_key(artists: &str, title: &str) -> String {
    let artist = strip_brackets(artists);
    let primary_artist = artist
        .split([',', '&', '×'])
        .next()
        .unwrap_or("")
        .split(" feat.")
        .next()
        .unwrap_or("")
        .split(" ft.")
        .next()
        .unwrap_or("");
    let clean_title = strip_brackets(title);
    let a = only_alnum_lower(primary_artist);
    let t = only_alnum_lower(&clean_title);
    if a.is_empty() || t.is_empty() {
        return String::new();
    }
    format!("{a}::{t}")
}

fn strip_brackets(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth_round = 0usize;
    let mut depth_square = 0usize;
    for ch in s.chars() {
        match ch {
            '(' => depth_round += 1,
            ')' => depth_round = depth_round.saturating_sub(1),
            '[' => depth_square += 1,
            ']' => depth_square = depth_square.saturating_sub(1),
            _ if depth_round == 0 && depth_square == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn only_alnum_lower(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

impl Engine {
    pub(super) fn start_mixed_wave(&mut self) {
        if self.api.is_none() || self.vk.is_none() {
            self.error("Для микса волн войдите в Яндекс Музыку и VK Музыку");
            return;
        }
        self.load_vk_mix_seen();
        self.end_current(Some("skip"), true, "other_track");
        self.stop_ynison_for_vk();
        self.q.push_current_to_history();
        self.stop_audio();
        self.clear_queue();
        self.q.list = None;
        self.paused = false;
        self.vk_mix_offset = 0;
        self.mixed_wave.reset();
        self.set_source(Source::MixedWave);
        self.feedback("radioStarted", None, None);
        {
            let mut s = self.sh();
            s.track = None;
            s.loading = true;
        }
        self.refill_mixed_wave();
    }

    pub(super) fn refill_mixed_wave(&mut self) {
        if self.q.list.is_some() || self.q.source != Source::MixedWave {
            return;
        }
        let gen = self.mixed_wave.gen;

        if !self.mixed_wave.ym_fetching && self.mixed_wave.ym_len() <= POOL_LOW_WATERMARK {
            if let Some(api) = self.api.clone() {
                self.mixed_wave.ym_fetching = true;
                let (session, queue, feedbacks) = self.wave.next_batch_request(
                    WAVE,
                    &self.uid,
                    false,
                    &self.q.history,
                    self.q.current.as_ref().filter(|t| !crate::vk_api::is_vk_track(&t.id)),
                );
                let sent_feedbacks = feedbacks.len();
                let tx = self.tx.clone();
                let _ = self.bg.send(Box::new(move || {
                    let res = api.wave_session(WAVE, session, &queue, &feedbacks);
                    let _ = tx.send(Msg::MixedYmBatch { res, gen, sent_feedbacks });
                }));
            }
        }

        if !self.mixed_wave.vk_fetching && self.mixed_wave.vk_len() <= POOL_LOW_WATERMARK {
            if let Some(vk) = self.vk.clone() {
                self.mixed_wave.vk_fetching = true;
                let offset = self.vk_mix_offset;
                let tx = self.tx.clone();
                let _ = self.bg.send(Box::new(move || {
                    let res = vk.stream_mix_page(25, offset);
                    let _ = tx.send(Msg::MixedVkBatch { res, gen });
                }));
            }
        }
    }

    pub(super) fn on_mixed_ym_batch(&mut self, b: Batch, sent_feedbacks: usize) {
        let drop_n = sent_feedbacks.min(self.wave.deferred.len());
        self.wave.deferred.drain(..drop_n);
        self.wave.tune = None;
        self.wave.batch_id = b.batch_id;
        self.wave.clone_pending = false;
        if !b.session.is_empty() {
            if b.session != self.wave.session || !b.seeds.is_empty() {
                self.wave.seeds = b.seeds;
            }
            self.wave.session = b.session;
            if std::mem::take(&mut self.wave.radio_started_pending) {
                self.feedback("radioStarted", None, None);
            }
        }
        self.wave.restore_last = None;
        self.merge_reactions(b.liked, Reaction::Like);
        self.mixed_wave.ym_failed = false;
        self.mixed_wave.push_ym(b.tracks);
        self.drain_mixed_into_queue();
    }

    pub(super) fn on_mixed_vk_batch(&mut self, raw: Vec<Track>) {
        if raw.is_empty() {
            if self.vk_mix_offset > 0 && !self.mixed_wave.vk_failed {
                self.vk_mix_offset = 0;
                self.mixed_wave.vk_failed = true;
                self.refill_mixed_wave();
                return;
            }
            self.mixed_wave.vk_failed = true;
            self.drain_mixed_into_queue();
            return;
        }
        self.vk_mix_offset += raw.len();
        let mut fresh: Vec<Track> = raw
            .iter()
            .filter(|t| !self.vk_mix_seen.contains(&t.id))
            .cloned()
            .collect();
        if fresh.is_empty() {
            self.vk_mix_seen.clear();
            fresh = raw;
        }
        for t in &fresh {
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
        self.mixed_wave.vk_failed = false;
        self.mixed_wave.push_vk(fresh);
        self.drain_mixed_into_queue();
    }

    pub(super) fn drain_mixed_into_queue(&mut self) {
        if self.q.list.is_some() || self.q.source != Source::MixedWave {
            return;
        }
        while self.q.queue.len() < QUEUE_TARGET {
            let need_now = self.q.current.is_none() && self.q.queue.is_empty();
            let waiting_other = self.mixed_wave.ym_fetching || self.mixed_wave.vk_fetching;
            let allow_fallback = need_now || !waiting_other;
            let Some(next) = self.mixed_wave.pop_next(allow_fallback) else {
                break;
            };
            self.q.queue.push_back(next);
        }
        if self.q.current.is_none() && !self.q.queue.is_empty() {
            self.play_from_queue();
        } else if self.loaded && !self.q.queue.is_empty() {
            self.prefetch_next();
        } else if self.q.current.is_none()
            && self.q.queue.is_empty()
            && !self.mixed_wave.ym_fetching
            && !self.mixed_wave.vk_fetching
        {
            self.sh().loading = false;
        }
    }

    pub(super) fn load_vk_mix_seen(&mut self) {
        if self.vk_mix_seen.is_empty() {
            if let Ok(text) = std::fs::read_to_string(crate::config::dir().join("vk-mix.json")) {
                if let Ok(ids) = serde_json::from_str::<Vec<String>>(&text) {
                    self.vk_mix_seen.extend(ids.into_iter().take(200));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_track(id: &str, artist: &str, title: &str) -> Track {
        let mut t = crate::api::parse_track(&serde_json::json!({
            "id": 1,
            "title": title,
            "artists": [{"name": artist}],
        }))
        .expect("valid test track");
        t.id = id.into();
        t
    }

    #[test]
    fn normalize_key_deduplicates_across_services() {
        assert_eq!(
            normalize_track_key("Кино", "Группа крови (Remastered)"),
            normalize_track_key("КИНО", "Группа крови")
        );
        assert_eq!(
            normalize_track_key("Daft Punk, Pharrell Williams", "Get Lucky (feat. Pharrell)"),
            normalize_track_key("Daft Punk", "Get Lucky")
        );
    }

    #[test]
    fn alternate_50_50_interleaves_ym_and_vk_one_by_one() {
        let mut st = MixedWaveState::default();
        st.set_config(MixWaveCfg { ratio: 50, pattern: PATTERN_ALTERNATE });
        st.push_ym((0..4).map(|i| mk_track(&format!("ym{i}"), &format!("YM {i}"), &format!("Song {i}"))).collect());
        st.push_vk((0..4).map(|i| mk_track(&format!("vk:{i}"), &format!("VK {i}"), &format!("Track {i}"))).collect());

        let seq: Vec<bool> = (0..6)
            .map(|_| crate::vk_api::is_vk_track(&st.pop_next(false).unwrap().id))
            .collect();
        assert_eq!(seq, vec![false, true, false, true, false, true]);
    }

    #[test]
    fn ratio_70_produces_seven_ym_per_three_vk() {
        let mut st = MixedWaveState::default();
        st.set_config(MixWaveCfg { ratio: 70, pattern: PATTERN_ALTERNATE });
        st.push_ym((0..15).map(|i| mk_track(&format!("ym{i}"), &format!("YM {i}"), &format!("Song {i}"))).collect());
        st.push_vk((0..15).map(|i| mk_track(&format!("vk:{i}"), &format!("VK {i}"), &format!("Track {i}"))).collect());

        let mut ym = 0;
        let mut vk = 0;
        for _ in 0..10 {
            let t = st.pop_next(false).unwrap();
            if crate::vk_api::is_vk_track(&t.id) {
                vk += 1;
            } else {
                ym += 1;
            }
        }
        assert_eq!((ym, vk), (7, 3));
    }

    #[test]
    fn blocks_pattern_plays_pairs() {
        let mut st = MixedWaveState::default();
        st.set_config(MixWaveCfg { ratio: 50, pattern: PATTERN_BLOCKS });
        st.push_ym((0..6).map(|i| mk_track(&format!("ym{i}"), &format!("YM {i}"), &format!("Song {i}"))).collect());
        st.push_vk((0..6).map(|i| mk_track(&format!("vk:{i}"), &format!("VK {i}"), &format!("Track {i}"))).collect());

        let seq: Vec<bool> = (0..6)
            .map(|_| crate::vk_api::is_vk_track(&st.pop_next(false).unwrap().id))
            .collect();
        assert_eq!(seq, vec![false, false, true, true, false, false]);
    }

    #[test]
    fn duplicate_track_prefers_yandex_over_vk() {
        let mut st = MixedWaveState::default();
        st.push_vk(vec![mk_track("vk:1", "Кино", "Звезда по имени Солнце")]);
        st.push_ym(vec![mk_track("ym1", "КИНО", "Звезда по имени Солнце (Remaster)")]);
        assert_eq!(st.ym_len(), 1);
        assert_eq!(st.vk_len(), 0);
    }

    #[test]
    fn fallback_vk_first_balances_to_ym_next() {
        let mut st = MixedWaveState::default();
        st.set_config(MixWaveCfg { ratio: 50, pattern: PATTERN_ALTERNATE });
        // При старте VK пришёл быстрее Яндекса — берём VK по фолбэку.
        st.push_vk(vec![mk_track("vk:1", "VK 1", "One"), mk_track("vk:2", "VK 2", "Two")]);
        let first = st.pop_next(true).unwrap();
        assert!(crate::vk_api::is_vk_track(&first.id));
        // Подъехал Яндекс — следующий трек должен быть из Яндекса, а не второй VK подряд.
        st.push_ym(vec![mk_track("ym1", "YM 1", "Alpha"), mk_track("ym2", "YM 2", "Beta")]);
        let second = st.pop_next(false).unwrap();
        assert!(!crate::vk_api::is_vk_track(&second.id));
        let third = st.pop_next(false).unwrap();
        assert!(crate::vk_api::is_vk_track(&third.id));
    }
}
