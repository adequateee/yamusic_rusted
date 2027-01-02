//! Синхронизация плеера, очереди, анализатора, трейлера, эквалайзера и скачивания.

use super::*;

pub(super) fn music_dir(cfg: &Config) -> std::path::PathBuf {
    if !cfg.download_dir.is_empty() {
        return cfg.download_dir.clone().into();
    }
    sys::music_dir().join("Яндекс Музыка")
}


impl Ctx {
    pub(super) fn sync_window_hidden(&self) -> bool {
        let ui = self.ui();
        let app = ui.global::<App>();
        #[cfg(windows)]
        let hidden = sys::is_occluded(ui.window());
        #[cfg(not(windows))]
        let hidden = self.occluded.get() || sys::is_occluded(ui.window());
        if app.get_window_hidden() != hidden {
            app.set_window_hidden(hidden);
        }
        hidden
    }

    pub(super) fn wake_from_hidden(self: &Rc<Self>) {
        self.occluded.set(false);
        let ui = self.ui();
        let app = ui.global::<App>();
        if app.get_window_hidden() {
            app.set_window_hidden(false);
            self.sync_player();
        }
    }

    pub(super) fn sync_player(self: &Rc<Self>) {
        let s = self.player.state();
        let ui = self.ui();
        let app = ui.global::<App>();

        if let Status::Failed(e) = &s.status {
            // Токен отозван или истёк — обратно на экран входа.
            if self.st.borrow().uid.is_empty() && e.contains("токен") && !app.get_logged_out() {
                let mut st = self.st.borrow_mut();
                st.cfg.forget_token();
                st.cfg.save();
                drop(st);
                self.login_start();
            } else if app.get_toast().is_empty() && !app.get_logged_out() {
                self.toast(e.clone());
            }
        }
        if s.status == Status::Ready && self.st.borrow().uid.is_empty() {
            self.on_ready(&s.uid);
        }

        if s.resumed && !self.st.borrow().started {
            self.st.borrow_mut().started = true;
        }
        let started = self.st.borrow().started;
        #[cfg(windows)]
        {
            crate::thumbbar::update(ui.window(), started && s.track.is_some(), s.playing);
            crate::volume_keys::set_playing(s.playing);
        }

        // Когда окно свёрнуто или полностью перекрыто другим окном, не дёргаем свойства Slint,
        // чтобы не вызывать лишние перерисовки Skia и не нагружать CPU/GPU в фоне.
        if self.sync_window_hidden() {
            return;
        }

        if app.get_page() == Page::Settings {
            app.set_discord_status(self.discord.status().into());
        }
        app.set_has_track(started && s.track.is_some());
        app.set_playing(s.playing);
        app.set_user_paused(s.paused);
        self.update_source(&s.source);
        app.set_likes_revision(s.likes_revision);
        app.set_loading(s.loading);
        app.set_position(s.position);
        app.set_track_format(s.format.as_str().into());
        self.sync_audio_analysis(&app, &s, started);
        self.sync_stems(&app, &s, started);
        app.set_duration(s.duration);
        app.set_volume(s.volume);
        app.set_shuffle(s.shuffle);
        app.set_repeat(match s.repeat {
            Repeat::Off => 0,
            Repeat::All => 1,
            Repeat::One => 2,
        });
        app.set_is_wave(s.source.is_infinite_wave());
        app.set_mixed_wave(s.source == Source::MixedWave);
        app.set_nonmusic(s.track.as_ref().is_some_and(Track::is_nonmusic));
        // Обычная «Моя волна» / «VK Микс» / «Микс волн» подписаны просто; всё остальное — «челка» со сбросом.
        let cur_is_vk = s.track.as_ref().is_some_and(|t| crate::vk_api::is_vk_track(&t.id));
        let (source_title, context) = match &s.source {
            Source::Wave => ("Моя волна".to_string(), false),
            Source::VkMix => ("VK Микс".to_string(), false),
            Source::MixedWave => {
                let label = if s.track.is_none() {
                    "Микс волн"
                } else if cur_is_vk {
                    "Микс волн · VK"
                } else {
                    "Микс волн · Яндекс"
                };
                (label.to_string(), false)
            }
            Source::Seed { header, title, .. } if title.is_empty() => (header.clone(), !header.is_empty()),
            Source::Seed { header, title, .. } if header == "Моя волна" => (title.clone(), true),
            Source::Seed { header, title, .. } => (format!("{header} «{title}»"), true),
            Source::List { kind, title, .. } => {
                let name = if !title.is_empty() {
                    title.clone()
                } else {
                    match kind {
                        ListKind::Likes => "Мне нравится",
                        ListKind::Playlist => "Плейлист",
                        ListKind::Album => "Альбом",
                        ListKind::Artist => "Исполнитель",
                        ListKind::Tracks => "Очередь",
                    }
                    .to_string()
                };
                (name, true)
            }
        };
        app.set_source_title(source_title.into());
        app.set_wave_context(context);
        app.set_wave_context_clickable(context && Self::wave_source_clickable(&s));

        let has_track = started && s.track.is_some();
        let vk_mode = app.get_vk_mode();
        let (switch_needed, switch_label) = if !has_track || s.source == Source::MixedWave {
            (false, "")
        } else if vk_mode {
            if app.get_vk_logged_out() {
                (false, "")
            } else if s.source == Source::VkMix && !cur_is_vk {
                (true, "Включить VK Микс сейчас")
            } else if s.source != Source::VkMix {
                (true, "Перейти на VK Микс")
            } else {
                (false, "")
            }
        } else if app.get_logged_out() {
            (false, "")
        } else if s.source.station().is_some() && cur_is_vk {
            (true, "Включить Мою волну сейчас")
        } else if s.source == Source::VkMix || cur_is_vk {
            (true, "Перейти на Мою волну")
        } else {
            (false, "")
        };
        app.set_wave_switch_needed(switch_needed);
        app.set_wave_switch_label(switch_label.into());

        app.set_can_prev(s.track.is_some());
        let playing_now = started && s.playing;
        self.sync_vibe(playing_now, s.track.as_ref().and_then(|t| t.color));

        self.sync_trailer(&s);
        self.sync_queue(&s);
        let plays_sent = std::mem::replace(&mut self.st.borrow_mut().plays_sent, s.plays_sent) != s.plays_sent;
        if plays_sent && app.get_page() == Page::History {
            if let Some(net) = self.st.borrow().net.clone() {
                net.refresh("history");
            }
        }
        let tid = s.track.as_ref().map(|t| t.id.clone());
        if self.st.borrow().lyrics_track != tid {
            self.st.borrow_mut().lyrics_track = tid;
            self.reset_lyrics();
        }
        self.update_lyric_current(s.position);
        if app.get_fullscreen() && app.get_fs_mode() == 2 {
            self.sync_lyrics();
        }
        let Some(t) = s.track.filter(|_| started) else {
            app.set_audio_info_open(false);
            app.set_title(SharedString::new());
            app.set_artists(SharedString::new());
            return;
        };
        app.set_liked(self.player.is_liked(&t.id));
        app.set_disliked(s.disliked);
        let changed = self.st.borrow().track_id.as_deref() != Some(t.id.as_str());
        if changed {
            self.st.borrow_mut().track_id = Some(t.id.clone());
            app.set_title(t.title.clone().into());
            app.set_artists(t.artists.clone().into());
            let names: Vec<SharedString> = if !crate::vk_api::is_vk_track(&t.id) && t.artist_list.iter().all(|a| a.id.is_empty()) {
                Vec::new()
            } else {
                t.artist_list.iter().map(|a| SharedString::from(a.name.as_str())).collect()
            };
            app.set_artist_list(ModelRc::from(Rc::new(VecModel::from(names))));
            let longest = t.artists.split_whitespace().max_by_key(|w| w.chars().count()).unwrap_or("");
            app.set_artists_longest(longest.into());
            app.set_track_version(t.version.clone().into());
            app.set_track_explicit(t.explicit);
            let is_overridden = yamusic_core::data::overrides::is_track_overridden(&t.id)
                || (!crate::vk_api::is_vk_track(&t.id) && s.format.starts_with("VK "));
            app.set_track_overridden(is_overridden);
            app.set_has_lyrics(t.lyrics);
            if !t.lyrics && !t.is_nonmusic() {
                if let Some(net) = self.st.borrow().net.clone() {
                    let key = if crate::vk_api::is_vk_track(&t.id) {
                        format!("vk:lyrics:{}", t.id)
                    } else {
                        format!("lyrics:{}", t.id)
                    };
                    let _ = net.get(&key);
                }
            }
            if let Some(c) = t.color {
                app.set_tint(player_tint(c));
                app.set_accent(rgb(c));
            }
            if app.get_fullscreen() {
                self.load_cover_big();
            }
            self.update_artist_current();
            self.update_likes_current();
            self.load_current_cover(&t, true);
            self.update_list_current();
        }
    }

    pub(super) fn load_current_cover(&self, t: &Track, clear: bool) {
        if clear {
            self.ui().global::<App>().set_cover(Image::default());
        }
        let css = self.st.borrow().cfg.wave_layout.cover_size().max(96) as f32;
        let px = self.size_for(css);
        self.st.borrow_mut().loaded_cover_px = px;
        if let Some(url) = crate::covers::track_url(t, px) {
            let weak = self.ui.clone();
            let id = t.id.clone();
            self.images.get(&url, px, move |img| {
                with_ctx(|c| {
                    if c.st.borrow().track_id.as_deref() == Some(id.as_str()) {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<App>().set_cover(img.clone());
                        }
                    }
                })
            });
        }
    }

    pub(super) fn reload_current_cover(&self) {
        let s = self.player.state();
        if let Some(t) = s.track.as_ref() {
            if self.st.borrow().track_id.as_deref() == Some(t.id.as_str()) {
                self.load_current_cover(t, false);
            }
        }
    }


    pub(super) fn sync_audio_analysis(self: &Rc<Self>, app: &App<'_>, s: &crate::player::Shared, started: bool) {
        let cur = if started && s.track.is_some() {
            (s.analysis.clone(), s.format.clone())
        } else {
            (None, String::new())
        };
        if self.st.borrow().analysis_shown.as_ref() == Some(&cur) {
            return;
        }
        let (a, fmt) = &cur;
        app.set_audio_analyzing(a.as_ref().is_some_and(|x| x.analyzing));
        app.set_audio_format_detail(
            a.as_ref()
                .map(|x| x.format_detail(fmt))
                .unwrap_or_else(|| fmt.clone())
                .into(),
        );
        app.set_audio_bpm(a.as_ref().and_then(|x| x.bpm).map(i32::from).unwrap_or(0));
        app.set_audio_key(a.as_ref().map(|x| x.key_label()).unwrap_or_default().into());
        app.set_audio_tonic(a.as_ref().and_then(|x| x.key_index).map(|i| i as i32).unwrap_or(-1));
        let chroma: Vec<f32> = a.as_ref().map(|x| x.chroma.to_vec()).unwrap_or_else(|| vec![0.0; 12]);
        app.set_audio_chroma(ModelRc::from(Rc::new(VecModel::from(chroma))));
        self.st.borrow_mut().analysis_shown = Some(cur);
    }

    pub(super) fn sync_stems(self: &Rc<Self>, app: &App<'_>, s: &crate::player::Shared, started: bool) {
        use yamusic_core::audio::stem_types::{StemState, MAX_STEM_DURATION_SECS};

        let can_extract = started
            && s.track
                .as_ref()
                .is_some_and(|t| t.duration_ms <= MAX_STEM_DURATION_SECS * 1000);
        let cur = (s.stems_state.clone(), s.stems_mix.clone(), s.stems_active && started, can_extract);
        if self.st.borrow().stems_shown.as_ref() == Some(&cur) {
            return;
        }
        let (state, mix, active, can_extract) = &cur;
        app.set_stems_active(*active);
        app.set_stems_can_extract(*can_extract);

        match state {
            StemState::Unsupported => {
                app.set_stems_status("unsupported".into());
                app.set_stems_bypass(false);
                app.set_stems_progress(0.0);
                app.set_stems_message(SharedString::new());
                app.set_stems_error(SharedString::new());
                app.set_stems_retry_download(false);
            }
            StemState::NotInstalled => {
                app.set_stems_status("not-installed".into());
                app.set_stems_bypass(false);
                app.set_stems_progress(0.0);
                app.set_stems_message(SharedString::new());
                app.set_stems_error(SharedString::new());
                app.set_stems_retry_download(false);
            }
            StemState::Downloading { stage, done_bytes, total_bytes } => {
                app.set_stems_status("downloading".into());
                app.set_stems_bypass(false);
                let progress = if *total_bytes > 0 {
                    (*done_bytes as f32 / *total_bytes as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                app.set_stems_progress(progress);
                let msg = if *total_bytes > 0 {
                    let done_mb = *done_bytes as f64 / (1024.0 * 1024.0);
                    let total_mb = *total_bytes as f64 / (1024.0 * 1024.0);
                    let pct = (progress * 100.0).round() as u32;
                    format!("{stage} {done_mb:.1} / {total_mb:.1} МБ ({pct}%)")
                } else {
                    stage.clone()
                };
                app.set_stems_message(msg.into());
                app.set_stems_error(SharedString::new());
                app.set_stems_retry_download(false);
            }
            StemState::Idle { provider } => {
                app.set_stems_status("idle".into());
                app.set_stems_provider(provider.label().into());
                app.set_stems_bypass(false);
                app.set_stems_progress(0.0);
                app.set_stems_message(SharedString::new());
                app.set_stems_error(SharedString::new());
                app.set_stems_retry_download(false);
            }
            StemState::Running { stage, done_chunks, total_chunks, progress } => {
                app.set_stems_status("running".into());
                app.set_stems_bypass(false);
                app.set_stems_progress(progress.clamp(0.0, 1.0));
                let msg = if *total_chunks > 0 {
                    format!("{stage}: чанк {done_chunks} / {total_chunks}")
                } else {
                    stage.clone()
                };
                app.set_stems_message(msg.into());
                app.set_stems_error(SharedString::new());
                app.set_stems_retry_download(false);
            }
            StemState::Ready { provider, bypass, .. } => {
                app.set_stems_status("ready".into());
                app.set_stems_provider(provider.label().into());
                app.set_stems_bypass(*bypass);
                app.set_stems_progress(1.0);
                app.set_stems_message(SharedString::new());
                app.set_stems_error(SharedString::new());
                app.set_stems_retry_download(false);
            }
            StemState::Failed { message, retry_download } => {
                app.set_stems_status("failed".into());
                app.set_stems_bypass(false);
                app.set_stems_error(message.as_str().into());
                app.set_stems_retry_download(*retry_download);
            }
        }

        // Обновляем модели ползунков и кнопок M/S in-place через set_row_data, чтобы не срывать drag.
        let gains_model = app.get_stems_gains();
        if gains_model.row_count() == mix.gains.len() {
            for (i, &val) in mix.gains.iter().enumerate() {
                if gains_model.row_data(i) != Some(val) {
                    gains_model.set_row_data(i, val);
                }
            }
        } else {
            app.set_stems_gains(ModelRc::from(Rc::new(VecModel::from(mix.gains.to_vec()))));
        }

        let muted_model = app.get_stems_muted();
        if muted_model.row_count() == mix.muted.len() {
            for (i, &val) in mix.muted.iter().enumerate() {
                if muted_model.row_data(i) != Some(val) {
                    muted_model.set_row_data(i, val);
                }
            }
        } else {
            app.set_stems_muted(ModelRc::from(Rc::new(VecModel::from(mix.muted.to_vec()))));
        }

        let solo_model = app.get_stems_solo();
        if solo_model.row_count() == mix.solo.len() {
            for (i, &val) in mix.solo.iter().enumerate() {
                if solo_model.row_data(i) != Some(val) {
                    solo_model.set_row_data(i, val);
                }
            }
        } else {
            app.set_stems_solo(ModelRc::from(Rc::new(VecModel::from(mix.solo.to_vec()))));
        }

        self.st.borrow_mut().stems_shown = Some(cur);
    }


    pub(super) fn on_ready(self: &Rc<Self>, uid: &str) {
        let token = self.st.borrow().cfg.token.clone().unwrap_or_default();
        let notify = notifier();
        let net = Net::new(Api::new(&token), uid.to_string(), notify);
        crate::covers::set_yandex_api(Some(net.api.clone()));
        self.attach_vk_from_cfg(&net);
        self.st.borrow_mut().net = Some(net.clone());
        self.st.borrow_mut().uid = uid.to_string();
        net.get("collection");

        let weak = self.ui.clone();
        let api = net.api.clone();
        let uid = uid.to_string();
        std::thread::spawn(move || {
            let about = api.about();
            let pins = api.pins();
            let wheel = api.wheel(&[]);
            let liked_albums = api.liked_album_ids(&uid);
            let liked_playlists = api.liked_playlist_keys(&uid);
            let liked_artists = api.liked_artists(&uid);
            let settings = api.account_settings().ok();
            let less_ai = settings.as_ref().and_then(|v| v.get("aiContentReductionEnabled").and_then(|b| b.as_bool()));
            let likes_private = settings
                .as_ref()
                .and_then(|v| v.get("userMusicVisibility").and_then(|s| s.as_str()))
                .map(|s| s == "private");
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    if c.st.borrow().uid != uid {
                        return;
                    }
                    let Some(ui) = weak.upgrade() else { return };
                    let app = ui.global::<App>();
                    match about {
                        Ok((name, avatar)) => {
                            app.set_login(name.into());
                            if let Some(url) = avatar {
                                let w = weak.clone();
                                let expected_uid = uid.clone();
                                c.images.get(&url, 100, move |img| {
                                    with_ctx(|c| {
                                        if c.st.borrow().uid == expected_uid {
                                            if let Some(ui) = w.upgrade() {
                                                ui.global::<App>().set_avatar(img.clone());
                                            }
                                        }
                                    });
                                });
                            }
                        }
                        Err(e) => log(format!("профиль: {e}")),
                    }
                    match pins {
                        Ok(p) => {
                            c.st.borrow_mut().ym_pins = p;
                            c.sync_pins();
                        }
                        Err(e) => log(format!("pins: {e}")),
                    }
                    match liked_albums {
                        Ok(ids) => c.st.borrow_mut().liked_albums = ids.into_iter().collect(),
                        Err(e) => log(format!("понравившиеся альбомы: {e}")),
                    }
                    match liked_playlists {
                        Ok(keys) => c.st.borrow_mut().liked_playlists = keys.into_iter().collect(),
                        Err(e) => log(format!("понравившиеся плейлисты: {e}")),
                    }
                    match liked_artists {
                        Ok(list) => {
                            c.st.borrow_mut().liked_artists = list.into_iter().map(|a| a.id).collect();
                            if app.get_page() == Page::Artist {
                                if let Some((aid, _)) = c.current_artist() {
                                    app.set_ar_liked(c.st.borrow().liked_artists.contains(&aid));
                                }
                            }
                        }
                        Err(e) => log(format!("понравившиеся исполнители: {e}")),
                    }
                    c.update_playlist_cards();
                    if let Some(on) = less_ai {
                        crate::api::LESS_AI.store(on, std::sync::atomic::Ordering::Relaxed);
                        app.set_less_ai(on);
                    }
                    if let Some(private) = likes_private {
                        c.st.borrow_mut().likes_private = private;
                    }
                    match wheel {
                        Ok(w) => c.set_wheel(w),
                        Err(e) => log(format!("wheel: {e}")),
                    }
                })
            });
        });
        let s = self.player.state();
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_plus(s.has_plus);
        if app.get_login().is_empty() {
            app.set_login(s.login.into());
        }
    }


    pub(super) fn wave_source_target(source: &Source) -> Option<(Page, Option<String>)> {
        match source {
            Source::Wave | Source::VkMix | Source::MixedWave => None,
            Source::Seed { station, .. } => {
                let (kind, arg) = station.split_once(':')?;
                if arg.is_empty() {
                    return None;
                }
                match kind {
                    "artist" => Some((Page::Artist, Some(format!("artist:{arg}")))),
                    "album" => Some((Page::List, Some(format!("album:{arg}")))),
                    "playlist" => {
                        let key = if arg.contains(':') { arg.to_string() } else { arg.replacen('_', ":", 1) };
                        key.contains(':').then(|| (Page::List, Some(format!("playlist:{key}"))))
                    }
                    _ => None,
                }
            }
            Source::List { kind, id, .. } => match kind {
                ListKind::Likes => {
                    let key = if id == "vk:likes" { "vk:likes" } else { "likes" };
                    Some((Page::List, Some(key.into())))
                }
                ListKind::Playlist => {
                    if id.is_empty() {
                        return None;
                    }
                    if id.starts_with("vk:") || id.starts_with("playlist:") {
                        Some((Page::List, Some(id.clone())))
                    } else if id.starts_with("vk_") {
                        Some((Page::List, Some(format!("vk:playlist:{id}"))))
                    } else if id.contains(':') {
                        Some((Page::List, Some(format!("playlist:{id}"))))
                    } else {
                        None
                    }
                }
                ListKind::Album => {
                    if id.starts_with("vk:") {
                        Some((Page::List, Some(Ctx::album_page_key(id))))
                    } else {
                        let id = id.strip_prefix("album:").unwrap_or(id);
                        (!id.is_empty()).then(|| (Page::List, Some(format!("album:{id}"))))
                    }
                }
                ListKind::Artist => {
                    if let Some(raw) = id.strip_prefix("vk:") {
                        (!raw.is_empty()).then(|| (Page::Artist, Some(format!("vk:artist:{raw}"))))
                    } else {
                        let id = id.strip_prefix("artist:").unwrap_or(id);
                        (!id.is_empty()).then(|| (Page::Artist, Some(format!("artist:{id}"))))
                    }
                }
                ListKind::Tracks => match id.as_str() {
                    "dislikes" => Some((Page::List, Some("dislikes".into()))),
                    "new-episodes" => Some((Page::List, Some("new-episodes".into()))),
                    "search" => Some((Page::Search, None)),
                    _ => None,
                },
            },
        }
    }

    fn wave_source_clickable(s: &crate::player::Shared) -> bool {
        if Self::wave_source_target(&s.source).is_some() {
            return true;
        }
        if let Source::Seed { station, .. } = &s.source {
            if let Some(tid) = station.strip_prefix("track:") {
                return s.track.as_ref().is_some_and(|t| t.id == tid);
            }
        }
        false
    }

    pub(super) fn open_wave_source(self: &Rc<Self>) {
        let s = self.player.state();
        if let Some((page, key)) = Self::wave_source_target(&s.source) {
            self.navigate(page, key, true);
            return;
        }
        if let Source::Seed { station, .. } = &s.source {
            if let Some(tid) = station.strip_prefix("track:") {
                if let Some(t) = s.track.filter(|t| t.id == tid) {
                    self.open_track_card(t);
                }
            }
        }
    }

    /// Предупредить один раз за сессию, если нет подписки Яндекс Плюс.
    pub(super) fn warn_no_plus(self: &Rc<Self>) {
        let s = self.player.state();
        if s.status == Status::Ready && !s.has_plus && !self.st.borrow().plus_warned {
            self.st.borrow_mut().plus_warned = true;
            self.toast("Нет активной подписки Яндекс Плюс — сервер отдаёт рекламу вместо треков");
        }
    }

    /// Предупредить об отсутствии Плюса, только если сейчас играет Яндекс, а не VK.
    pub(super) fn warn_no_plus_if_yandex(self: &Rc<Self>) {
        let s = self.player.state();
        let is_vk = s.source == Source::VkMix
            || matches!(&s.source, Source::List { id, .. } if id.starts_with("vk:") || id.starts_with("vk-sec-"))
            || s.track.as_ref().is_some_and(|t| crate::vk_api::is_vk_track(&t.id));
        if !is_vk {
            self.warn_no_plus();
        }
    }

    pub(super) fn play_tracks(self: &Rc<Self>, tracks: Vec<Track>, start: usize, kind: ListKind, id: &str, title: &str) {
        if tracks.is_empty() {
            return;
        }
        let is_vk = id.starts_with("vk:")
            || id.starts_with("vk-sec-")
            || tracks.get(start).or_else(|| tracks.first()).is_some_and(|t| crate::vk_api::is_vk_track(&t.id));
        let playing = self.player.state();
        let same_playlist = matches!(&playing.source, Source::List { kind: ListKind::Playlist, id: current, .. } if current == id);
        if playing.track.as_ref().map(|t| t.id.as_str()) == tracks.get(start).map(|t| t.id.as_str())
            && (kind != ListKind::Playlist || same_playlist) {
            self.player.send(Cmd::PlayPause);
            if playing.paused && !is_vk {
                self.warn_no_plus();
            }
            return;
        }
        let after = if is_vk {
            After::Wave(Source::VkMix)
        } else {
            After::Wave(Source::Wave)
        };
        self.player.send(Cmd::PlayList {
            source: Source::List { kind, id: id.to_string(), title: title.to_string() },
            tracks,
            start,
            after,
        });
        self.start();
    }

    // ---------- меню трека ----------


    pub(super) fn sync_queue(self: &Rc<Self>, s: &crate::player::Shared) {
        let ids: Vec<String> = s.upcoming.iter().map(|t| t.id.clone()).collect();
        if self.st.borrow().queue_ids == ids {
            return;
        }
        self.st.borrow_mut().queue_ids = ids;
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_queue(self.track_model(&s.upcoming));
        let (header, title) = match &s.source {
            Source::Wave => (String::new(), "Моя волна".to_string()),
            Source::VkMix => (String::new(), "VK Микс".to_string()),
            Source::MixedWave => (String::new(), "Микс волн (Я + VK)".to_string()),
            Source::Seed { header, title, .. } => (header.clone(), title.clone()),
            Source::List { kind, title, .. } => (
                match kind {
                    ListKind::Album => "альбом",
                    ListKind::Artist => "исполнитель",
                    _ => "плейлист",
                }
                .to_string(),
                title.clone(),
            ),
        };
        app.set_queue_header(header.into());
        app.set_queue_title(title.into());
    }


    pub(super) fn apply_eq(&self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let st = self.st.borrow();
        let c = &st.cfg;
        self.player.eq.set(c.eq_on, c.eq_preamp, &c.eq_gains);
        app.set_eq_on(c.eq_on);
        app.set_eq_preamp(c.eq_preamp);
        app.set_eq_preset(c.eq_preset.min(crate::eq::PRESETS.len() - 1) as i32);
        let existing = app.get_eq_gains();
        if existing.row_count() == c.eq_gains.len() {
            for (i, &val) in c.eq_gains.iter().enumerate() {
                if existing.row_data(i) != Some(val) {
                    existing.set_row_data(i, val);
                }
            }
        } else {
            app.set_eq_gains(ModelRc::from(Rc::new(VecModel::from(c.eq_gains.to_vec()))));
        }
        app.set_quality(c.quality as i32);
        crate::api::QUALITY.store(c.quality, std::sync::atomic::Ordering::Relaxed);
        drop(st);
        self.save_cfg_soon();
    }

    pub(super) fn like(self: &Rc<Self>, t: Track) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        self.player.send(Cmd::LikeTrack(t, Some(Box::new(move |track, liked, result| {
            if let Err(e) = result {
                net.say(format!("Лайк не сохранился: {e}"));
                return;
            }
            net.like_saved(track, liked);
            let (track, uid) = (track.clone(), net.uid.clone());
            let _ = slint::invoke_from_event_loop(move || with_ctx(|c| {
                if c.st.borrow().uid == uid { c.like_toast(&track, liked); }
            }));
        }))));
    }


    pub(super) fn dislike(self: &Rc<Self>) {
        let net = self.st.borrow().net.clone();
        self.player.send(Cmd::Dislike(Some(Box::new(move |track, added, result| {
            let Some(net) = net.filter(|_| result.is_ok()) else { return };
            if added { net.dislike_saved(track) } else { net.forget("dislikes") }
        }))));
    }


    pub(super) fn like_toast(self: &Rc<Self>, t: &Track, liked: bool) {
        let msg = if liked {
            format!("Трек «{}» добавлен в плейлист «Мне нравится»", t.title)
        } else {
            format!("Трек «{}» удален из плейлиста «Мне нравится»", t.title)
        };
        self.toast(msg);
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_toast_cover(Image::default());
        app.set_toast_has_cover(true);
        let size = self.size_for(40.0);
        let gen = self.st.borrow().toast_cover_gen;
        if let Some(url) = crate::covers::track_url(t, size) {
            let w = self.ui.clone();
            self.images.get(&url, size, move |img| {
                with_ctx(|c| {
                    if c.st.borrow().toast_cover_gen == gen {
                        if let Some(ui) = w.upgrade() {
                            ui.global::<App>().set_toast_cover(img.clone());
                        }
                    }
                });
            });
        }
    }


    /// Трек из строки списка: `block` говорит, из какого.
    pub(super) fn row_track(&self, block: &str, i: usize) -> Option<Track> {
        match block {
            "list" => self.view_track(i),
            "ar-popular" => self.st.borrow().artist_tracks.get(i).cloned(),
            "chart" => self.st.borrow().chart.get(i).cloned(),
            b if b.starts_with("vk-sec-") => self.st.borrow().vk_section_tracks.get(b).and_then(|(_, ts)| ts.get(i).cloned()),
            "results" => self.st.borrow().results.get(i).cloned(),
            "search-history" => self.st.borrow().search_history.get(i).and_then(crate::api::SearchHistoryEntry::track).cloned(),
            "history" => self.history_track(i),
            "track-card" => self.track_card_similar(i),
            "likes-preview" => {
                let data = self.collection()?;
                let Data::Collection(c) = &*data else { return None };
                c.likes_preview.get(i).cloned()
            }
            "stash" => {
                let data = self.collection()?;
                let Data::Collection(c) = &*data else { return None };
                c.stash.as_ref()?.tracks.get(i).cloned()
            }
            _ => self.landing_track(block, i),
        }
    }


    pub(super) fn play_trailer(self: &Rc<Self>, path: String) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        let api = net.api.clone();
        std::thread::spawn(move || {
            let res = api.trailer(&path);
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| match res {
                    Ok((title, tracks)) => {
                        c.st.borrow_mut().trailer = Some(yamusic_core::player::trailer::Trailer::new(
                            tracks.iter().map(|t| t.id.clone()).collect(),
                        ));
                        c.player.send(Cmd::PlayList {
                            source: Source::List { kind: ListKind::Tracks, id: format!("trailer:{path}"), title },
                            tracks,
                            start: 0,
                            after: After::Wave(Source::Wave),
                        });
                        c.start();
                    }
                    Err(e) => c.toast(format!("Трейлер недоступен: {e}")),
                })
            });
        });
    }


    /// Трейлер: перемотать на первую треть, через 12,5 с — следующий, после последнего — пауза.
    pub(super) fn sync_trailer(self: &Rc<Self>, s: &crate::player::Shared) {
        let tick = {
            let mut st = self.st.borrow_mut();
            let Some(tr) = st.trailer.as_mut() else { return };
            let track_id = s.track.as_ref().map(|t| t.id.as_str()).unwrap_or("");
            tr.tick(track_id, s, Instant::now())
        };
        match tick {
            yamusic_core::player::trailer::Tick::Wait => {}
            yamusic_core::player::trailer::Tick::Seek(from) => self.player.send(Cmd::Seek(from)),
            yamusic_core::player::trailer::Tick::Next => self.player.send(Cmd::Next),
            yamusic_core::player::trailer::Tick::Done { pause } => {
                self.st.borrow_mut().trailer = None;
                if pause {
                    self.player.send(Cmd::Pause);
                }
            }
        }
    }


    /// Скачать список в «Музыка/Яндекс Музыка/<папка>», по одному треку, с прогрессом.
    pub(super) fn download_tracks(self: &Rc<Self>, folder: std::path::PathBuf, naming: Naming, tracks: Vec<Track>) {
        if tracks.is_empty() {
            return;
        }
        if let Some(stop) = self.st.borrow().download_stop() {
            stop.store(true, Ordering::Relaxed);
            return;
        }
        if self.st.borrow().download.is_some() {
            self.toast("Скачивание уже идёт");
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let vk = net.vk();
        if tracks.iter().all(|t| crate::vk_api::is_vk_track(&t.id)) && vk.is_none() {
            self.toast("Войдите в VK Музыку");
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let Some(list_key) = self.st.borrow().list_key.clone() else { return };
        let total = tracks.len();
        self.st.borrow_mut().download = Some(ListDownload {
            list_key: ListDownload::key(&net.uid, &list_key),
            uid: net.uid.clone(),
            stop: stop.clone(),
            done: 0,
            total,
            active_id: None,
        });
        self.sync_list_download();
        self.toast(format!("Скачиваем {}", tracks_word(total as u64)));
        if tracks.iter().any(|t| !crate::vk_api::is_vk_track(&t.id)) {
            self.warn_no_plus();
        }
        let api = net.api.clone();
        let dir = music_dir(&self.st.borrow().cfg).join(folder);
        let flac = self.st.borrow().cfg.download_flac;
        let stop_check = stop.clone();
        let report = move |done: usize, active: Option<String>, mark: Option<(String, i32)>| {
            let stop_ref = stop_check.clone();
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    let same = {
                        let mut st = c.st.borrow_mut();
                        let same = st.download.as_ref().is_some_and(|d| Arc::ptr_eq(&d.stop, &stop_ref) && d.matches(&st.uid, st.list_key.as_deref()));
                        if let Some(d) = st.download.as_mut().filter(|d| Arc::ptr_eq(&d.stop, &stop_ref)) {
                            d.done = done;
                            d.active_id = active.clone();
                        }
                        same
                    };
                    if same {
                        c.sync_list_download();
                        if let Some((id, state)) = mark {
                            c.set_track_dl_state(&id, state);
                        }
                        if let Some(id) = active {
                            c.set_track_dl_state(&id, 2);
                        }
                    }
                })
            });
        };
        std::thread::spawn(move || {
            let (mut ok, mut failed, mut last_pct) = (0usize, 0usize, 0usize);
            for t in &tracks {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if saved_already(&dir, t, naming) {
                    ok += 1;
                    let done = ok + failed;
                    let pct = done * 100 / total;
                    if pct != last_pct {
                        last_pct = pct;
                        report(done, None, Some((t.id.clone(), 1)));
                    }
                    continue;
                }
                report(ok + failed, Some(t.id.clone()), None);
                let res = if crate::vk_api::is_vk_track(&t.id) {
                    match &vk {
                        Some(vk) => save_vk_track(vk, &dir, t, naming, &stop),
                        None => Err("Войдите в VK Музыку".into()),
                    }
                } else {
                    save_track(&api, &dir, t, naming, flac, &stop)
                };
                let mark = match res {
                    Ok(_) => {
                        ok += 1;
                        1
                    }
                    Err(_) if stop.load(Ordering::Relaxed) => {
                        report(ok + failed, None, Some((t.id.clone(), 0)));
                        break;
                    }
                    Err(e) => {
                        failed += 1;
                        log(format!("скачивание {}: {e}", t.id));
                        0
                    }
                };
                let done = ok + failed;
                last_pct = done * 100 / total;
                report(done, None, Some((t.id.clone(), mark)));
            }
            net.say(if stop.load(Ordering::Relaxed) {
                format!("Скачивание отменено, скачано {ok} из {total}: {}", dir.display())
            } else if failed == 0 {
                format!("Скачано {ok} из {total}: {}", dir.display())
            } else {
                format!("Скачано {ok} из {total}, не удалось {failed}: {}", dir.display())
            });
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    let (same, active) = {
                        let mut st = c.st.borrow_mut();
                        let same = st.download.as_ref().is_some_and(|d| Arc::ptr_eq(&d.stop, &stop) && d.matches(&st.uid, st.list_key.as_deref()));
                        let active = if st.download.as_ref().is_some_and(|d| Arc::ptr_eq(&d.stop, &stop)) {
                            st.download.take().and_then(|d| d.active_id)
                        } else {
                            None
                        };
                        (same, active)
                    };
                    if same {
                        if let Some(id) = active {
                            c.set_track_dl_state(&id, 0);
                        }
                    }
                    c.sync_list_download();
                })
            });
        });
    }
}
