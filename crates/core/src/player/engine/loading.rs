//! Загрузка треков: скачивание, префетч следующего и запуск загруженного.

use std::sync::Arc;
use std::thread;
use std::time::Instant;

use crate::api::{Api, Res, StreamUrl, Track};
use crate::audio::decode::Decoded;
use crate::audio::stream::Buf;
use crate::config::log;
use crate::player::{Audio, Msg, PrefetchKey};

use super::Engine;

pub(super) fn load_track(api: Option<&Api>, vk: Option<&crate::vk_api::VkApi>, t: &Track, quality: u8) -> Res<Audio> {
    if let Some((path, format)) = crate::data::offline::resolve(&t.id) {
        if let Ok(buf) = Buf::from_file(&path) {
            let (reader, ctrl) = buf.controlled_reader();
            if let Ok(dec) = Decoded::open(reader) {
                let label = if format.is_empty() {
                    dec.codec_label().unwrap_or("OFFLINE").to_string()
                } else {
                    format
                };
                return Ok((buf, dec, ctrl, label));
            }
        }
    }
    if let Some(path) = crate::data::overrides::resolve_local_audio(&t.id) {
        match Buf::from_file(&path).and_then(|buf| {
            let (reader, ctrl) = buf.controlled_reader();
            let dec = Decoded::open(reader).map_err(|e| format!("не удалось декодировать: {e}"))?;
            let label = format!("LOCAL {}", dec.codec_label().unwrap_or("AUDIO"));
            Ok((buf, dec, ctrl, label))
        }) {
            Ok(audio) => return Ok(audio),
            Err(e) => log(format!("трек {}: локальная подмена не открылась ({e})", t.id)),
        }
    }
    if crate::vk_api::is_vk_track(&t.id) {
        let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
        let (buf, bitrate_kbps, fallback_format) = vk.open_track(&t.id, t.duration_ms)?;
        let (reader, ctrl) = buf.controlled_reader();
        let dec = Decoded::open(reader).map_err(|e| format!("не удалось декодировать: {e}"))?;
        let codec = dec.codec_label().unwrap_or(fallback_format);
        let kbps = bitrate_kbps.load(std::sync::atomic::Ordering::Acquire);
        let format = if kbps > 0 { format!("{codec} {kbps}") } else { codec.to_string() };
        return Ok((buf, dec, ctrl, format));
    }
    if let Some((url, _)) = crate::data::overrides::resolve_remote_audio(&t.id) {
        match open_remote_override(&url) {
            Ok(audio) => return Ok(audio),
            Err(e) => log(format!("трек {}: внешняя подмена не открылась ({e}), откат на Яндекс", t.id)),
        }
    }
    let yandex_res = match api {
        Some(api) => {
            let link = api.stream_url(&t.id, quality)?;
            if !link.expects_flac() {
                open_track(api, t, link)
            } else {
                open_track(api, t, link).or_else(|e| {
                    log(format!("трек {}: FLAC не открылся ({e}), играет mp3", t.id));
                    open_track(api, t, api.mp3_url(&t.id, quality)?)
                })
            }
        }
        None => Err("Войдите в Яндекс Музыку".to_string()),
    };
    match yandex_res {
        Ok(audio) => Ok(audio),
        Err(orig_err) => {
            if crate::data::overrides::vk_fallback_enabled() {
                if let Some(vk) = vk {
                    if let Ok(audio) = try_vk_fallback(vk, t) {
                        return Ok(audio);
                    }
                }
            }
            Err(orig_err)
        }
    }
}

fn open_remote_override(url: &str) -> Res<Audio> {
    let first = crate::data::overrides::open_remote_stream(url, 0)?;
    let reopen_url = url.to_string();
    let buf = Buf::download(first, move |from| {
        crate::data::overrides::open_remote_stream(&reopen_url, from)
    })?;
    let (reader, ctrl) = buf.controlled_reader();
    let dec = Decoded::open(reader).map_err(|e| format!("не удалось декодировать: {e}"))?;
    let label = format!("EXT {}", dec.codec_label().unwrap_or("AUDIO"));
    Ok((buf, dec, ctrl, label))
}

fn try_vk_fallback(vk: &crate::vk_api::VkApi, t: &Track) -> Res<Audio> {
    let query = format!("{} {}", t.artists, t.title);
    let query = query.trim();
    if query.is_empty() {
        return Err("пустой поисковый запрос".into());
    }
    let candidates = vk.search_audios(query, 15)?;
    let matched = crate::data::overrides::pick_vk_fallback_match(t, &candidates)
        .ok_or_else(|| "совпадение в VK не найдено".to_string())?;
    let (buf, bitrate_kbps, fallback_format) = vk.open_track(&matched.id, matched.duration_ms)?;
    let (reader, ctrl) = buf.controlled_reader();
    let dec = Decoded::open(reader).map_err(|e| format!("не удалось декодировать: {e}"))?;
    let codec = dec.codec_label().unwrap_or(fallback_format);
    let kbps = bitrate_kbps.load(std::sync::atomic::Ordering::Acquire);
    let format = if kbps > 0 { format!("VK {codec} {kbps}") } else { format!("VK {codec}") };
    Ok((buf, dec, ctrl, format))
}

fn open_track(api: &Api, t: &Track, link: StreamUrl) -> Res<Audio> {
    let expect_flac = link.expects_flac();
    let (first, format) = (api.open_from(&link.url, 0)?, link.format.clone());
    let (again, id) = (api.clone(), t.id.clone());
    let buf = Buf::download(first, move |from| again.open_from(&again.stream_again(&id, &link)?, from))?;
    let (reader, ctrl) = buf.controlled_reader();
    let dec = Decoded::open_stream(reader, expect_flac).map_err(|e| format!("не удалось декодировать: {e}"))?;
    Ok((buf, dec, ctrl, format))
}

impl Engine {
    pub(super) fn start_current(&mut self) {
        self.gen += 1;
        self.loaded = false;
        self.ynison.seek_due = None;
        self.cancel_analysis();
        self.clear_track_stems();
        self.wave.listen = None;
        self.current_buf = None;
        let Some(t) = self.q.current.clone() else { return };
        if crate::vk_api::is_vk_track(&t.id) {
            self.stop_ynison_for_vk();
        }
        self.wave.begin_listen(&self.q.source, &self.uid, &t, false, false);
        self.feedback("trackStarted", Some(&t), None);
        {
            let mut s = self.sh();
            s.track_generation = self.gen;
            s.disliked = self.dislikes.lock().unwrap().contains(&t.id);
            s.track = Some(t.clone());
            s.position = 0.0;
            s.duration = t.duration_ms as f32 / 1000.0;
            s.loading = true;
            s.analysis = None;
        }
        if self.prefetch.as_ref().is_some_and(|(key, _)| key.matches(&t.id)) {
            let (_, b) = self.prefetch.take().unwrap();
            self.play_loaded(b);
            return;
        }
        if self.prefetching.as_ref().is_some_and(|key| key.matches(&t.id)) {
            return;
        }
        self.prefetching = None;
        self.prefetch = None;
        self.start_download();
    }

    pub(super) fn start_download(&mut self) {
        let Some(t) = self.q.current.clone() else { return };
        let (api, vk) = (self.api.clone(), self.vk.clone());
        let gen = self.gen;
        let tx = self.tx.clone();
        let quality = crate::api::QUALITY.load(std::sync::atomic::Ordering::Relaxed);
        thread::spawn(move || {
            let res = load_track(api.as_ref(), vk.as_ref(), &t, quality);
            let _ = tx.send(Msg::Audio { gen, res });
        });
    }

    pub(super) fn prefetch_next(&mut self) {
        let near_end = {
            let s = self.shared.lock().unwrap();
            s.duration > 0.0 && s.duration - s.position <= 45.0
        };
        if !near_end {
            return;
        }
        let Some(next) = self.q.queue.front().cloned() else { return };
        let have = self.prefetch.as_ref().is_some_and(|(key, _)| key.matches(&next.id));
        if have || self.prefetching.as_ref().is_some_and(|key| key.matches(&next.id)) {
            return;
        }
        let (api, vk) = (self.api.clone(), self.vk.clone());
        let key = PrefetchKey::current(&next.id);
        self.prefetch_request = self.prefetch_request.wrapping_add(1);
        let request = self.prefetch_request;
        self.prefetching = Some(key.clone());
        let tx = self.tx.clone();
        thread::spawn(move || {
            let res = load_track(api.as_ref(), vk.as_ref(), &next, key.quality);
            let _ = tx.send(Msg::Prefetch { request, key, res });
        });
    }

    pub(super) fn play_loaded(&mut self, (buf, src, ctrl, format): Audio) {
        let Some(t) = self.q.current.clone() else { return };
        let (sr, ch) = (rodio::Source::sample_rate(&src), rodio::Source::channels(&src));
        let paused = self.paused;
        let resume = self.resume_at.take().filter(|(id, _)| *id == t.id).map(|(_, pos)| pos);
        let initial_pos = resume.or_else(|| self.progress_of(&t));
        let no_output = |this: &mut Self, buf: Arc<Buf>, format: String| {
            this.current_buf = Some(buf);
            this.sh().format = format;
            this.fade_in = std::time::Duration::ZERO;
            this.loaded = true;
            this.held_pos = Some(initial_pos.unwrap_or(0.0));
            this.paused = true;
            this.sh().loading = false;
            this.error(super::output::NO_OUTPUT);
        };
        if !paused || self.audio.is_some() {
            if !self.ensure_audio() {
                no_output(self, buf, format);
                return;
            }
            let fade_in = std::mem::take(&mut self.fade_in);
            self.cancel_playback();
            let src = self.source(src, Some(ctrl.clone()), fade_in);
            let Some(sink) = self.track_sink() else {
                no_output(self, buf, format);
                return;
            };
            sink.append(src);
            if paused {
                sink.pause();
            } else {
                sink.play();
            }
            self.playback_ctrl = Some(ctrl);
            self.held_pos = None;
        } else {
            self.fade_in = std::time::Duration::ZERO;
            self.held_pos = Some(initial_pos.unwrap_or(0.0));
        }
        let buf_for_analysis = buf.clone();
        self.current_buf = Some(buf);
        self.sh().format = format;
        self.start_analysis(t.id.clone(), buf_for_analysis, sr, ch);
        self.loaded = true;
        self.sh().loading = false;
        if let Some(l) = self.wave.listen.as_mut().filter(|_| !paused) {
            l.go();
        }
        self.wave.remember_wave(&self.q.source, &self.uid, &t, &self.bg);
        self.progress_at = Instant::now();
        if self.audio.is_some() {
            if let Some(pos) = initial_pos.filter(|&p| p > 0.0) {
                self.seek_to(pos);
            }
        }
        let remote = self.ynison.remote_load.take() == Some(self.gen);
        if !remote || self.ynison.session.is_none() {
            self.publish_start();
        }
        self.prefetch_next();
    }

    pub(super) fn on_load_error(&mut self, e: String) {
        self.errors_in_row += 1;
        let name = self.q.current.as_ref().map(|t| t.title.clone()).unwrap_or_default();
        self.error(format!("«{name}» не загрузился: {e}"));
        self.wave.listen = None;
        if self.errors_in_row < 5 {
            self.q.current = None;
            self.stop_audio();
            self.play_from_queue();
        } else {
            self.sh().loading = false;
            self.release_output();
        }
    }
}
