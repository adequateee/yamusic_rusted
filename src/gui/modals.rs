//! Авторизация (Яндекс и VK), переключение источника, настройки и профиль.

use super::*;

impl Ctx {
    pub(super) fn login_gen() -> &'static std::sync::atomic::AtomicU64 {
        static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        &GEN
    }

    /// Показать экран входа и запросить код устройства; дальше поток ждёт подтверждения.
    pub(super) fn login_start(self: &Rc<Self>) {
        let gen = Self::login_gen().fetch_add(1, Ordering::SeqCst) + 1;
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_logged_out(true);
        app.set_login_code(SharedString::new());
        app.set_login_code_chars(ModelRc::default());
        app.set_login_error(SharedString::new());
        let weak = self.ui.clone();
        std::thread::spawn(move || {
            let alive = || Self::login_gen().load(Ordering::SeqCst) == gen;
            let set = move |code: String, err: String| {
                let w = weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if Self::login_gen().load(Ordering::SeqCst) != gen {
                        return;
                    }
                    if let Some(ui) = w.upgrade() {
                        let app = ui.global::<App>();
                        let chars: Vec<SharedString> = code.chars().map(|c| SharedString::from(c.to_string())).collect();
                        app.set_login_code_chars(ModelRc::from(Rc::new(VecModel::from(chars))));
                        app.set_login_code(code.into());
                        app.set_login_error(err.into());
                    }
                });
            };
            let dc = match crate::auth::device_code(env!("APP_NAME"), sys::hostname().as_deref()) {
                Ok(dc) => dc,
                Err(e) => {
                    if alive() {
                        set(String::new(), format!("Не удалось получить код: {e}"));
                    }
                    return;
                }
            };
            if !alive() {
                return;
            }
            set(dc.user_code.clone(), String::new());
            let deadline = Instant::now() + Duration::from_secs(dc.expires_in);
            while alive() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_secs(dc.interval));
                if !alive() {
                    return;
                }
                match crate::auth::poll(&dc.device_code) {
                    crate::auth::Poll::Pending => continue,
                    crate::auth::Poll::Failed(e) => {
                        if alive() {
                            set(String::new(), format!("Вход не удался: {e}"));
                        }
                        return;
                    }
                    crate::auth::Poll::Done(t) => {
                        if alive() {
                            let _ = slint::invoke_from_event_loop(move || {
                                if Self::login_gen().load(Ordering::SeqCst) == gen {
                                    with_ctx(|c| c.login_done(t));
                                }
                            });
                        }
                        return;
                    }
                }
            }
            if alive() {
                set(String::new(), "Код устарел".into());
            }
        });
    }


    pub(super) fn login_done(self: &Rc<Self>, t: crate::auth::Token) {
        Self::login_gen().fetch_add(1, Ordering::SeqCst);
        {
            let mut st = self.st.borrow_mut();
            st.cfg.token = Some(t.access.clone());
            if t.refresh.is_some() {
                st.cfg.refresh_token = t.refresh;
            }
            st.cfg.token_expires = t.expires_in.map(|s| crate::config::now_secs() + s);
            st.cfg.save();
        }
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_logged_out(false);
        app.set_login_code(SharedString::new());
        app.set_login_code_chars(ModelRc::default());
        app.set_login_error(SharedString::new());
        self.player.send(Cmd::Login(t.access));
    }


    /// Токен живёт около года: за месяц до конца продлеваем его в фоне.
    pub(super) fn refresh_token_if_needed(self: &Rc<Self>) {
        let (refresh, expires) = {
            let st = self.st.borrow();
            (st.cfg.refresh_token.clone(), st.cfg.token_expires)
        };
        let (Some(refresh), Some(expires)) = (refresh, expires) else { return };
        if expires > crate::config::now_secs() + 30 * 86400 {
            return;
        }
        std::thread::spawn(move || match crate::auth::refresh(&refresh) {
            Ok(t) => {
                let _ = slint::invoke_from_event_loop(move || {
                    with_ctx(|c| {
                        let net = {
                            let mut st = c.st.borrow_mut();
                            if st.cfg.refresh_token.as_deref() != Some(refresh.as_str()) {
                                return;
                            }
                            st.cfg.token = Some(t.access.clone());
                            if t.refresh.is_some() {
                                st.cfg.refresh_token = t.refresh;
                            }
                            st.cfg.token_expires = t.expires_in.map(|s| crate::config::now_secs() + s);
                            st.cfg.save();
                            st.net.clone()
                        };
                        // Обновляем токен на лету без Cmd::Login, чтобы не рвать воспроизведение.
                        if let Some(net) = net {
                            net.api.set_token(&t.access);
                        }
                        c.player.send(Cmd::UpdateToken(t.access));
                    })
                });
            }
            Err(e) => log(format!("продление токена: {e}")),
        });
    }


    pub(super) fn logout(self: &Rc<Self>) {
        Self::login_gen().fetch_add(1, Ordering::SeqCst);
        crate::covers::set_yandex_api(None);
        self.player.send(Cmd::Logout);
        {
            let mut st = self.st.borrow_mut();
            if let Some(token) = st.cfg.token.clone() {
                std::thread::spawn(move || match crate::auth::revoke(&token) {
                    Ok(()) => log("выход: токен отозван"),
                    Err(e) => log(format!("выход: токен не отозван: {e}")),
                });
            }
            if let Some(d) = st.download.take() {
                d.stop.store(true, Ordering::Relaxed);
            }
            st.cfg.forget_token();
            st.cfg.forget_refresh();
            st.cfg.token_expires = None;
            st.cfg.save();
            st.net = None;
            st.started = false;
            st.plus_warned = false;
            st.likes_private = false;
            st.uid.clear();
            st.wheel.clear();
            st.ym_pins.clear();
            st.pins.clear();
            st.liked_albums.clear();
            st.liked_playlists.clear();
            st.liked_artists.clear();
            st.disliked_artists = None;
            st.pending_playlist_likes.clear();
            st.playlist_card_menu = None;
            st.play_target_request = st.play_target_request.wrapping_add(1);
            st.playlists.clear();
            st.albums.clear();
            st.coll_shown = None;
            st.my_artists_top_shown = None;
            st.list_key = None;
            st.list_shown = None;
            st.list_covers_recent.clear();
            st.view.clear();
            st.cards.clear();
            st.search_shown = None;
            st.results_key = None;
            st.results_shown = None;
            st.results.clear();
            st.search_timer = None;
            st.chart.clear();
            st.search_history.clear();
            st.vk_section_tracks.clear();
            st.artist_key = None;
            st.artist_shown = None;
            st.artist_tracks.clear();
            st.menu_track = None;
            st.menu_playlists.clear();
            st.menu_image = None;
            st.rename_key = None;
            st.grid_key = None;
            st.grid_titles.clear();
            st.grid.clear();
            st.grid_tab = 0;
            st.landing_key = None;
            st.landing_titles.clear();
            st.queue_ids.clear();
            st.trailer = None;
            st.lyrics_for = None;
            st.lyrics_track = None;
            st.lyrics.clear();
            st.lyrics_static = false;
            st.lyric_target = -1;
            st.lyrics_wheel_timer = None;
            st.lyrics_mouse_timer = None;
            st.analysis_shown = None;
            st.stems_shown = None;
            st.vibe_key = None;
            st.pl_tab = 0;
            st.album_tab = 0;
            st.toast_timer = None;
            st.plays_sent = 0;
            st.wave_tune.clear();
            st.track_id = None;
            st.toast_cover_gen = st.toast_cover_gen.wrapping_add(1);
            st.cover_view_gen = st.cover_view_gen.wrapping_add(1);
            st.history.clear();
            st.forward.clear();
        }
        track_card::reset();
        track_about::reset();
        scroll_memory::clear();
        self.reset_landing();
        self.release_history();
        self.tracks.set_vec(Vec::new());
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_login(SharedString::new());
        app.set_avatar(Image::default());
        app.set_plus(false);
        app.set_pins(ModelRc::default());
        app.set_wheel(ModelRc::default());
        app.set_wave_settings(ModelRc::default());
        app.set_queue(ModelRc::default());
        app.set_lyrics(ModelRc::default());
        app.set_likes_preview(ModelRc::default());
        app.set_likes_cover(Image::default());
        app.set_stash_tracks(ModelRc::default());
        app.set_stash_cover(Image::default());
        app.set_vibe_rooms(ModelRc::default());
        app.set_top_artists(ModelRc::default());
        app.set_my_artists(ModelRc::default());
        app.set_playlists(ModelRc::default());
        app.set_albums(ModelRc::default());
        app.set_search_text(SharedString::new());
        app.set_searching(false);
        app.set_sr_tracks(ModelRc::default());
        app.set_sr_artists(ModelRc::default());
        app.set_sr_albums(ModelRc::default());
        app.set_sr_playlists(ModelRc::default());
        app.set_search_history_rows(ModelRc::default());
        app.set_vk_search_sections(ModelRc::default());
        app.set_fullscreen(false);
        app.set_menu_open(false);
        app.set_submenu_open(-1);
        app.set_account_open(false);
        app.set_account_sub(-1);
        app.set_track_card_open(false);
        app.set_track_about_open(false);
        app.set_eq_open(false);
        app.set_audio_info_open(false);
        app.set_wave_settings_open(false);
        app.set_vibe_invite_open(false);
        app.set_cover_open(false);
        app.set_cover_view(Image::default());
        app.set_cover_big(Image::default());
        self.navigate(Page::Wave, None, false);
        self.login_start();
    }


    pub(super) fn ensure_net(&self) -> Net {
        if let Some(net) = self.st.borrow().net.clone() {
            return net;
        }
        let token = self.st.borrow().cfg.token.clone().unwrap_or_default();
        let uid = self.st.borrow().uid.clone();
        let net = Net::new(Api::new(&token), uid, notifier());
        self.attach_vk_from_cfg(&net);
        self.st.borrow_mut().net = Some(net.clone());
        net
    }


    pub(super) fn attach_vk_from_cfg(&self, net: &Net) {
        let (tok, client, uid, cached_name) = {
            let st = self.st.borrow();
            (
                st.cfg.vk_token.clone(),
                st.cfg.vk_client.clone(),
                st.cfg.vk_user_id.clone().unwrap_or_default(),
                st.cfg.vk_name.clone(),
            )
        };
        let ui = self.ui();
        let app = ui.global::<App>();
        let Some(tok) = tok else {
            app.set_vk_logged_out(true);
            net.set_vk(None);
            return;
        };
        app.set_vk_logged_out(false);
        if let Some(name) = cached_name {
            app.set_vk_login(name.into());
        }
        let vk = crate::vk_api::VkApi::new(&tok, &client, &uid);
        net.set_vk(Some(vk.clone()));
        self.player.send(Cmd::Vk(Some(vk.clone())));
        let weak = self.ui.clone();
        let expected_tok = tok.clone();
        std::thread::spawn(move || {
            let Ok(u) = vk.user_info() else { return };
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    {
                        let mut st = c.st.borrow_mut();
                        if st.cfg.vk_token.as_deref() != Some(expected_tok.as_str()) {
                            return;
                        }
                        let need_save = st.cfg.vk_user_id.as_deref() != Some(u.uid.as_str())
                            || st.cfg.vk_name.as_deref() != Some(u.name.as_str());
                        if need_save {
                            st.cfg.vk_user_id = Some(u.uid.clone());
                            st.cfg.vk_name = Some(u.name.clone());
                            st.cfg.save();
                        }
                        if let Some(net) = &st.net {
                            if net.vk().is_some_and(|v| v.uid != u.uid) {
                                let updated = crate::vk_api::VkApi::new(
                                    &expected_tok,
                                    &st.cfg.vk_client,
                                    &u.uid,
                                );
                                net.set_vk(Some(updated.clone()));
                                c.player.send(Cmd::Vk(Some(updated)));
                            }
                        }
                    }
                    if let Some(ui) = weak.upgrade() {
                        ui.global::<App>().set_vk_login(u.name.into());
                    }
                    if let Some(url) = u.avatar {
                        let w = weak.clone();
                        let tok_check = expected_tok.clone();
                        c.images.get(&url, 100, move |img| {
                            with_ctx(|c| {
                                if c.st.borrow().cfg.vk_token.as_deref() == Some(tok_check.as_str()) {
                                    if let Some(ui) = w.upgrade() {
                                        ui.global::<App>().set_vk_avatar(img.clone());
                                    }
                                }
                            });
                        });
                    }
                });
            });
        });
    }


    pub(super) fn switch_source(self: &Rc<Self>, vk_mode: bool) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if app.get_vk_mode() == vk_mode {
            return;
        }
        app.set_vk_mode(vk_mode);
        app.set_account_open(false);
        {
            let mut st = self.st.borrow_mut();
            st.coll_shown = None;
            st.my_artists_top_shown = None;
            st.search_shown = None;
            st.search_timer = None;
            st.results_key = None;
            st.results_shown = None;
            st.results.clear();
            st.chart.clear();
            st.search_history.clear();
            st.vk_section_tracks.clear();
            st.list_key = None;
            st.list_shown = None;
            st.list_covers_recent.clear();
            st.grid_key = None;
            st.grid.clear();
            st.grid_tab = 0;
            st.cards.clear();
        }
        app.set_sr_tracks(ModelRc::default());
        app.set_sr_artists(ModelRc::default());
        app.set_sr_albums(ModelRc::default());
        app.set_sr_playlists(ModelRc::default());
        app.set_search_mixes(ModelRc::default());
        app.set_search_missed(ModelRc::default());
        app.set_search_newpl(ModelRc::default());
        app.set_search_history(ModelRc::default());
        app.set_search_history_rows(ModelRc::default());
        app.set_search_chart(ModelRc::default());
        app.set_vk_search_sections(ModelRc::default());
        app.set_playlists(ModelRc::default());
        app.set_playlist_tabs(ModelRc::default());
        app.set_albums(ModelRc::default());
        app.set_album_tabs(ModelRc::default());
        app.set_top_artists(ModelRc::default());
        app.set_likes_preview(ModelRc::default());
        app.set_likes_subtitle(SharedString::new());
        app.set_likes_cover(Image::default());
        app.set_stash_tracks(ModelRc::default());
        app.set_stash_cover(Image::default());
        app.set_vibe_rooms(ModelRc::default());
        app.set_grid_tabs(ModelRc::default());
        app.set_grid_cards(ModelRc::default());

        let logged_out = self.st.borrow().cfg.vk_token.is_none();
        app.set_vk_logged_out(logged_out);
        self.sync_pins();
        if vk_mode {
            let _ = self.ensure_net();
            if logged_out {
                self.vk_qr_start();
            } else {
                let page = match app.get_page() {
                    Page::Search => Page::Search,
                    Page::Wave => Page::Wave,
                    _ => Page::Collection,
                };
                self.navigate(page, None, false);
            }
        } else {
            let page = app.get_page();
            if matches!(page, Page::Collection | Page::Search | Page::Wave) {
                self.navigate(page, None, false);
            } else {
                self.navigate(Page::Wave, None, false);
            }
        }
        if !(vk_mode && logged_out) {
            let query = app.get_search_text().to_string();
            if !query.trim().is_empty() {
                self.search_now(query);
            }
        }

        // При смене режима «Яндекс ↔ VK» во время игры волны применяем выбранную стратегию.
        let target_ready = if vk_mode { !logged_out } else { !app.get_logged_out() };
        let (started, wave_mode) = {
            let st = self.st.borrow();
            (st.started, st.cfg.vk_wave_switch)
        };
        if target_ready && started && wave_mode < 2 {
            let s = self.player.state();
            let switch_to_vk = vk_mode && s.source.station().is_some();
            let switch_to_ym = !vk_mode && s.source == Source::VkMix;
            if switch_to_vk {
                if wave_mode == 1 {
                    self.vk_play_mix();
                } else {
                    self.player.send(Cmd::QueueWave(Source::VkMix));
                    self.toast("После этого трека заиграет VK Микс");
                }
            } else if switch_to_ym {
                if wave_mode == 1 {
                    self.player.send(Cmd::Wave(Source::Wave));
                    self.start();
                } else {
                    self.player.send(Cmd::QueueWave(Source::Wave));
                    self.toast("После этого трека заиграет Моя волна");
                }
            }
        }
        self.sync_player();
    }

    pub(super) fn switch_wave_now(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if app.get_vk_mode() {
            self.vk_play_mix();
        } else {
            self.player.send(Cmd::Wave(Source::Wave));
            self.start();
        }
    }

    pub(super) fn toggle_mixed_wave(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let state = self.player.state();
        let has_track = state.track.is_some();
        if state.source == Source::MixedWave {
            let target = if app.get_vk_mode() { Source::VkMix } else { Source::Wave };
            self.player.send(Cmd::QueueWave(target));
            if !has_track {
                self.start();
            } else {
                self.sync_player();
                self.toast(if app.get_vk_mode() {
                    "После этого трека заиграет VK Микс"
                } else {
                    "После этого трека заиграет Моя волна"
                });
            }
            return;
        }
        let (has_ym, has_vk, cfg_mix) = {
            let st = self.st.borrow();
            (
                st.cfg.token.is_some(),
                st.cfg.vk_token.is_some(),
                crate::player::MixWaveCfg {
                    ratio: st.cfg.mix_wave_ratio(),
                    pattern: st.cfg.mix_wave_pattern.min(2),
                },
            )
        };
        if !has_ym || !has_vk {
            self.toast("Для микса волн войдите в Яндекс Музыку и VK Музыку");
            return;
        }
        self.player.send(Cmd::MixWaveConfig(cfg_mix));
        self.player.send(Cmd::QueueWave(Source::MixedWave));
        if !has_track || !self.st.borrow().started {
            self.start();
        } else {
            self.sync_player();
            self.toast("Микс Я + VK включён — следующий трек из микса");
        }
    }


    pub(super) fn vk_qr_gen() -> &'static std::sync::atomic::AtomicU64 {
        static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        &GEN
    }


    pub(super) fn vk_qr_start(self: &Rc<Self>) {
        let gen = Self::vk_qr_gen().fetch_add(1, Ordering::SeqCst) + 1;
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_vk_logged_out(true);
        app.set_vk_qr_loading(true);
        app.set_vk_qr_need_otp(false);
        app.set_vk_qr_otp_busy(false);
        app.set_vk_qr_image(Image::default());
        app.set_vk_qr_error(SharedString::new());
        app.set_vk_qr_status("Создаём QR-код...".into());
        self.st.borrow_mut().vk_qr_session = None;
        let weak = self.ui.clone();
        std::thread::spawn(move || {
            let alive = || Self::vk_qr_gen().load(Ordering::SeqCst) == gen;
            let weak_otp = weak.clone();
            let set_ui = move |loading: bool, svg: Option<Vec<u8>>, status: String, err: String| {
                let w = weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if Self::vk_qr_gen().load(Ordering::SeqCst) != gen {
                        return;
                    }
                    if let Some(ui) = w.upgrade() {
                        let app = ui.global::<App>();
                        app.set_vk_qr_loading(loading);
                        if let Some(bytes) = svg {
                            if let Ok(img) = Image::load_from_svg_data(&bytes) {
                                app.set_vk_qr_image(img);
                            }
                        } else if !err.is_empty() {
                            app.set_vk_qr_image(Image::default());
                        }
                        app.set_vk_qr_status(status.into());
                        app.set_vk_qr_error(err.into());
                    }
                });
            };
            let sess = match crate::vk_auth::qr_start() {
                Ok(s) => s,
                Err(e) => {
                    if alive() {
                        set_ui(false, None, String::new(), format!("Не удалось получить QR: {e}"));
                    }
                    return;
                }
            };
            if !alive() {
                return;
            }
            let sess_store = sess.clone();
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    if Self::vk_qr_gen().load(Ordering::SeqCst) == gen {
                        c.st.borrow_mut().vk_qr_session = Some(sess_store);
                    }
                });
            });
            let svg = match crate::vk_auth::qr_svg(&sess.auth_url) {
                Ok(v) => v,
                Err(e) => {
                    if alive() {
                        set_ui(false, None, String::new(), e);
                    }
                    return;
                }
            };
            if !alive() {
                return;
            }
            set_ui(
                false,
                Some(svg),
                "Отсканируйте QR-код камерой или приложением ВКонтакте".into(),
                String::new(),
            );
            let deadline = Instant::now() + Duration::from_secs(sess.expires_in);
            while alive() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(2500));
                if !alive() {
                    return;
                }
                match crate::vk_auth::qr_poll(&sess) {
                    crate::vk_auth::QrPoll::Pending => continue,
                    crate::vk_auth::QrPoll::Scanned => {
                        if alive() {
                            set_ui(false, None, "QR-код отсканирован — подтвердите вход на телефоне".into(), String::new());
                        }
                    }
                    crate::vk_auth::QrPoll::NeedOtp => {
                        if alive() {
                            let w2 = weak_otp.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                if Self::vk_qr_gen().load(Ordering::SeqCst) != gen {
                                    return;
                                }
                                if let Some(ui) = w2.upgrade() {
                                    let app = ui.global::<App>();
                                    app.set_vk_qr_need_otp(true);
                                    app.set_vk_qr_status("Введите 6-значный код с экрана телефона".into());
                                    app.set_vk_qr_error(SharedString::new());
                                }
                            });
                        }
                    }
                    crate::vk_auth::QrPoll::Done(tok) => {
                        if alive() {
                            let _ = slint::invoke_from_event_loop(move || {
                                if Self::vk_qr_gen().load(Ordering::SeqCst) == gen {
                                    with_ctx(|c| c.vk_login_done(tok));
                                }
                            });
                        }
                        return;
                    }
                    crate::vk_auth::QrPoll::Expired => {
                        if alive() {
                            set_ui(false, None, String::new(), "QR-код устарел — нажмите «Обновить QR»".into());
                        }
                        return;
                    }
                    crate::vk_auth::QrPoll::Failed(e) => {
                        if alive() {
                            set_ui(false, None, String::new(), e);
                        }
                        return;
                    }
                }
            }
            if alive() {
                set_ui(false, None, String::new(), "QR-код устарел — нажмите «Обновить QR»".into());
            }
        });
    }


    pub(super) fn vk_qr_submit_otp(self: &Rc<Self>, code: String) {
        let Some(sess) = self.st.borrow().vk_qr_session.clone() else {
            self.ui().global::<App>().set_vk_qr_error("QR-сессия не найдена — обновите QR".into());
            return;
        };
        let gen = Self::vk_qr_gen().load(Ordering::SeqCst);
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_vk_qr_otp_busy(true);
        app.set_vk_qr_error(SharedString::new());
        std::thread::spawn(move || {
            let res = crate::vk_auth::qr_validate_otp(&sess, &code);
            let immediate_tok = if res.is_ok() && Self::vk_qr_gen().load(Ordering::SeqCst) == gen {
                match crate::vk_auth::qr_poll(&sess) {
                    crate::vk_auth::QrPoll::Done(t) => Some(t),
                    _ => None,
                }
            } else {
                None
            };
            let _ = slint::invoke_from_event_loop(move || {
                if Self::vk_qr_gen().load(Ordering::SeqCst) != gen {
                    return;
                }
                with_ctx(|c| {
                    let ui = c.ui();
                    let app = ui.global::<App>();
                    app.set_vk_qr_otp_busy(false);
                    match res {
                        Ok(()) => {
                            if let Some(tok) = immediate_tok {
                                c.vk_login_done(tok);
                            } else {
                                app.set_vk_qr_status("Код принят — завершаем вход...".into());
                            }
                        }
                        Err(e) => app.set_vk_qr_error(e.into()),
                    }
                });
            });
        });
    }


    pub(super) fn vk_login_done(self: &Rc<Self>, tok: crate::vk_auth::VkToken) {
        Self::vk_qr_gen().fetch_add(1, Ordering::SeqCst);
        {
            let mut st = self.st.borrow_mut();
            st.cfg.vk_token = Some(tok.access);
            st.cfg.vk_client = tok.client;
            if tok.user_id.is_some() {
                st.cfg.vk_user_id = tok.user_id;
            }
            st.cfg.save();
            st.coll_shown = None;
            st.search_shown = None;
            st.vk_qr_session = None;
        }
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_vk_logged_out(false);
        app.set_vk_qr_need_otp(false);
        app.set_vk_qr_otp_busy(false);
        app.set_vk_qr_image(Image::default());
        app.set_vk_qr_status(SharedString::new());
        app.set_vk_qr_error(SharedString::new());
        let net = self.ensure_net();
        self.attach_vk_from_cfg(&net);
        if app.get_vk_mode() {
            self.navigate(Page::Collection, None, false);
        }
    }


    pub(super) fn vk_logout(self: &Rc<Self>) {
        Self::vk_qr_gen().fetch_add(1, Ordering::SeqCst);
        {
            let mut st = self.st.borrow_mut();
            st.cfg.forget_vk_token();
            st.cfg.save();
            st.coll_shown = None;
            st.search_shown = None;
            st.list_shown = None;
            st.vk_qr_session = None;
            st.vk_section_tracks.clear();
            st.results.clear();
            if let Some(net) = &st.net {
                net.set_vk(None);
            }
        }
        self.player.send(Cmd::Vk(None));
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_vk_login(SharedString::new());
        app.set_vk_avatar(Image::default());
        app.set_vk_search_sections(ModelRc::default());
        app.set_vk_logged_out(true);
        if app.get_vk_mode() {
            self.vk_qr_start();
        }
    }


    pub(super) fn vk_play_mix(self: &Rc<Self>) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        if net.vk().is_none() {
            self.vk_qr_start();
            return;
        }
        self.st.borrow_mut().started = true;
        self.player.send(Cmd::VkMix);
        self.sync_player();
    }


    /// Итоговая тёмная тема: на «Моей волне» и при стеклянном фоне всегда тёмная,
    /// переключение светлая/тёмная работает только со стандартным непрозрачным фоном.
    pub(super) fn effective_dark(&self, page: Page) -> bool {
        let st = self.st.borrow();
        page == Page::Wave || (cfg!(windows) && st.cfg.glass) || st.dark
    }

    pub(super) fn account_action(self: &Rc<Self>, id: &str) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if let Some(l) = id.strip_prefix("lang:") {
            crate::api::set_lang(l);
            crate::i18n::set_lang(l);
            app.set_lang(l.into());
            ui.global::<T>().set_lang(l.into());
            keys::show(&app);
            let mut st = self.st.borrow_mut();
            st.cfg.lang = l.to_string();
            st.cfg.save();
            return;
        }
        if id == "explicit" {
            let allow = !app.get_allow_explicit();
            app.set_allow_explicit(allow);
            self.player.send(Cmd::AllowExplicit(allow));
            let mut st = self.st.borrow_mut();
            st.cfg.allow_explicit = allow;
            st.cfg.save();
            return;
        }
        app.set_account_open(false);
        match id {
            "account" => sys::open_url("https://id.yandex.ru"),
            "settings" => {
                app.set_settings_tab(0);
                self.navigate(Page::Settings, None, true);
            }
            "appearance" => {
                app.set_settings_tab(1);
                self.navigate(Page::Settings, None, true);
            }
            "support" => sys::open_url(SUPPORT_CHAT),
            _ => {}
        }
    }


    pub(super) fn setting(self: &Rc<Self>, id: &str) {
        let ui = self.ui();
        let app = ui.global::<App>();
        match id {
            "clear" => {
                self.images.clear();
                sys::release_memory();
                self.toast("Память очищена");
            }
            "mode:smooth" | "mode:lite" => {
                let lite = id == "mode:lite";
                apply_mode(&ui, lite);
                self.lite.set(lite);
                self.images.set_lite(lite);
                if lite {
                    sys::release_memory();
                }
                let mut st = self.st.borrow_mut();
                st.cfg.mode = if lite { "lite" } else { "smooth" }.to_string();
                st.cfg.save();
            }
            "less-ai" => {
                let on = !app.get_less_ai();
                app.set_less_ai(on);
                crate::api::LESS_AI.store(on, std::sync::atomic::Ordering::Relaxed);
                let Some(net) = self.st.borrow().net.clone() else { return };
                std::thread::spawn(move || {
                    if let Err(e) = net.api.set_account_setting("aiContentReductionEnabled", if on { "true" } else { "false" }) {
                        net.say(format!("Не удалось сохранить настройку: {e}"));
                    }
                });
            }
            "download-dir" => {
                let cur = music_dir(&self.st.borrow().cfg).display().to_string();
                let Some(dir) = sys::pick_folder(ui.window(), &crate::i18n::tr("Папка для скачивания"), &cur) else { return };
                app.set_download_dir(dir.clone().into());
                let mut st = self.st.borrow_mut();
                st.cfg.download_dir = dir;
                st.cfg.save();
            }
            "log-volume" => {
                let on = !app.get_log_volume();
                app.set_log_volume(on);
                self.player.send(Cmd::Loudness(if on { Loudness::Decibels } else { Loudness::Square }));
                let mut st = self.st.borrow_mut();
                st.cfg.log_volume = on;
                st.cfg.save();
            }
            "crossfade" => {
                let on = !app.get_crossfade();
                app.set_crossfade(on);
                let mut st = self.st.borrow_mut();
                st.cfg.crossfade_secs = if on { st.cfg.crossfade_len() } else { 0 };
                self.player.send(Cmd::Crossfade(st.cfg.crossfade()));
                st.cfg.save();
            }
            "wave-motion" => {
                let on = !app.get_wave_motion();
                app.set_wave_motion(on);
                let mut st = self.st.borrow_mut();
                st.cfg.wave_motion = on;
                st.cfg.save();
            }
            "nav-trends" | "nav-concerts" | "nav-nonmusic" => {
                let mut st = self.st.borrow_mut();
                let cfg = &mut st.cfg;
                match id {
                    "nav-trends" => {
                        cfg.hide_nav_trends = !cfg.hide_nav_trends;
                        app.set_hide_nav_trends(cfg.hide_nav_trends);
                    }
                    "nav-concerts" => {
                        cfg.hide_nav_concerts = !cfg.hide_nav_concerts;
                        app.set_hide_nav_concerts(cfg.hide_nav_concerts);
                    }
                    _ => {
                        cfg.hide_nav_nonmusic = !cfg.hide_nav_nonmusic;
                        app.set_hide_nav_nonmusic(cfg.hide_nav_nonmusic);
                    }
                }
                cfg.save();
            }
            "system-frame" => {
                let on = !app.get_system_frame();
                app.set_system_frame(on);
                sync_decorations(&ui);
                #[cfg(windows)]
                sys::set_glass(ui.window(), app.get_glass(), ui.global::<Theme>().get_dark());
                let mut st = self.st.borrow_mut();
                st.cfg.system_frame = on;
                st.cfg.save();
            }
            "glass" => {
                let on = !app.get_glass();
                app.set_glass(on);
                {
                    let mut st = self.st.borrow_mut();
                    st.cfg.glass = on;
                    st.cfg.save();
                }
                let dark = self.effective_dark(app.get_page());
                ui.global::<Theme>().set_dark(dark);
                sys::set_glass(ui.window(), on, dark);
                sync_titlebar(&ui);
            }
            "glass-gradient" => {
                let on = !app.get_glass_gradient();
                app.set_glass_gradient(on);
                let mut st = self.st.borrow_mut();
                st.cfg.glass_gradient = on;
                st.cfg.save();
            }
            "download-flac" => {
                let on = !app.get_download_flac();
                app.set_download_flac(on);
                let mut st = self.st.borrow_mut();
                st.cfg.download_flac = on;
                st.cfg.save();
            }
            "vk-cover-lookup" => {
                let on = !app.get_vk_cover_lookup();
                app.set_vk_cover_lookup(on);
                crate::covers::set_enabled(on);
                if on {
                    self.images.clear();
                }
                let mut st = self.st.borrow_mut();
                st.cfg.vk_cover_lookup = on;
                st.cfg.save();
            }
            "show-wave-switch-btn" => {
                let on = !app.get_show_wave_switch_btn();
                app.set_show_wave_switch_btn(on);
                let mut st = self.st.borrow_mut();
                st.cfg.show_wave_switch_btn = on;
                st.cfg.save();
            }
            "cover-disk-cache" => {
                let on = !app.get_cover_disk_cache();
                app.set_cover_disk_cache(on);
                yamusic_core::data::images::set_disk_cache(on);
                if !on {
                    yamusic_core::data::images::clear_disk_cache();
                }
                let mut st = self.st.borrow_mut();
                st.cfg.cover_disk_cache = on;
                st.cfg.save();
            }
            "hidden-blocks" => {
                {
                    let mut st = self.st.borrow_mut();
                    st.cfg.hidden_blocks.clear();
                    st.cfg.save();
                }
                app.set_hidden_blocks(SharedString::new());
                self.toast("Скрытые блоки снова на главной");
            }
            "about" => sys::open_url(env!("CARGO_PKG_REPOSITORY")),
            "donate" => sys::open_url(DONATE_URL),
            "discord" => {
                let on = !app.get_discord_on();
                app.set_discord_on(on);
                self.discord.cfg.lock().unwrap().enabled = on;
                let mut st = self.st.borrow_mut();
                st.cfg.discord_enabled = on;
                st.cfg.save();
            }
            "autostart" => {
                let on = !app.get_autostart();
                if sys::set_autostart(on) {
                    app.set_autostart(on);
                } else {
                    self.toast("Не удалось изменить автозапуск");
                }
            }
            "check-updates" => {
                let on = !app.get_check_updates();
                app.set_check_updates(on);
                crate::update::ENABLED.store(on, Ordering::Relaxed);
                if !on {
                    app.set_update_version(SharedString::new());
                    UPDATE.with(|u| *u.borrow_mut() = None);
                }
                let mut st = self.st.borrow_mut();
                st.cfg.check_updates = on;
                st.cfg.save();
            }
            "logout" => self.logout(),
            "vk-login" => {
                if app.get_vk_mode() {
                    self.navigate(Page::Collection, None, true);
                    self.vk_qr_start();
                } else {
                    self.switch_source(true);
                    if app.get_page() == Page::Settings {
                        self.navigate(Page::Collection, None, true);
                    }
                }
            }
            "vk-logout" => self.vk_logout(),
            "overrides-enabled"
            | "overrides-audio"
            | "overrides-metadata"
            | "overrides-albums"
            | "overrides-local"
            | "overrides-vk-fallback" => self.override_toggle(id),
            _ => {
                if let Some(mode) = id.strip_prefix("theme:") {
                    if app.get_glass() {
                        return;
                    }
                    let dark = match mode {
                        "dark" => true,
                        "light" => false,
                        _ => !sys::system_light_theme(),
                    };
                    app.set_theme_mode(mode.into());
                    {
                        let mut st = self.st.borrow_mut();
                        st.dark = dark;
                        st.cfg.theme = mode.to_string();
                        st.cfg.save();
                    }
                    ui.global::<Theme>().set_dark(self.effective_dark(app.get_page()));
                    sync_titlebar(&ui);
                    return;
                }
                if let Some(mode) = id.strip_prefix("vk-wave-switch:").and_then(|n| n.parse::<u8>().ok()) {
                    let mode = mode.min(2);
                    app.set_vk_wave_switch(mode as i32);
                    let mut st = self.st.borrow_mut();
                    st.cfg.vk_wave_switch = mode;
                    st.cfg.save();
                    return;
                }
                if let Some(pattern) = id.strip_prefix("mix-wave-pattern:").and_then(|n| n.parse::<u8>().ok()) {
                    let pattern = pattern.min(2);
                    app.set_mix_wave_pattern(pattern as i32);
                    let ratio = {
                        let mut st = self.st.borrow_mut();
                        st.cfg.mix_wave_pattern = pattern;
                        let r = st.cfg.mix_wave_ratio();
                        st.cfg.save();
                        r
                    };
                    self.player.send(Cmd::MixWaveConfig(crate::player::MixWaveCfg { ratio, pattern }));
                    return;
                }
                if let Some(ratio) = id.strip_prefix("mix-wave-ratio:").and_then(|n| n.parse::<u8>().ok()) {
                    let (clamped, pattern) = {
                        let mut st = self.st.borrow_mut();
                        st.cfg.mix_wave_ratio = ratio;
                        let clamped = st.cfg.mix_wave_ratio();
                        st.cfg.mix_wave_ratio = clamped;
                        (clamped, st.cfg.mix_wave_pattern.min(2))
                    };
                    app.set_mix_wave_ratio(clamped as i32);
                    self.player.send(Cmd::MixWaveConfig(crate::player::MixWaveCfg { ratio: clamped, pattern }));
                    self.save_cfg_soon();
                    return;
                }
                if let Some(mode) = id.strip_prefix("volume-keys:").and_then(|n| n.parse::<u8>().ok()) {
                    let mode = mode.min(3);
                    #[cfg(windows)]
                    if !crate::volume_keys::set_mode(mode) {
                        app.set_volume_keys_mode(0);
                        let mut st = self.st.borrow_mut();
                        st.cfg.volume_keys_mode = 0;
                        st.cfg.save();
                        self.toast("Не удалось включить перехват клавиш громкости");
                        return;
                    }
                    app.set_volume_keys_mode(mode as i32);
                    let mut st = self.st.borrow_mut();
                    st.cfg.volume_keys_mode = mode;
                    st.cfg.save();
                    return;
                }
                if let Some(step) = id.strip_prefix("volume-keys-step:").and_then(|n| n.parse::<u8>().ok()) {
                    let mut st = self.st.borrow_mut();
                    st.cfg.volume_keys_step = step;
                    let clamped = st.cfg.volume_keys_step();
                    st.cfg.volume_keys_step = clamped;
                    app.set_volume_keys_step(clamped as i32);
                    drop(st);
                    self.save_cfg_soon();
                    return;
                }
                let Some(secs) = id.strip_prefix("crossfade:").and_then(|n| n.parse::<u32>().ok()) else { return };
                let mut st = self.st.borrow_mut();
                st.cfg.crossfade_len = secs;
                let secs = st.cfg.crossfade_len();
                app.set_crossfade_secs(secs as i32);
                if st.cfg.crossfade_secs > 0 {
                    st.cfg.crossfade_secs = secs;
                    self.player.send(Cmd::Crossfade(st.cfg.crossfade()));
                }
                st.cfg.save();
            }
        }
    }


    pub(super) fn toggle_pin(self: &Rc<Self>, target: String) {
        if target.starts_with("vk:") {
            let pin = !self.is_pinned(&target);
            let is_artist = target.starts_with("vk:artist:");
            let is_album = target.starts_with("vk:album:");
            {
                let mut st = self.st.borrow_mut();
                if pin {
                    let meta = if is_artist {
                        st.artist_shown.as_deref().and_then(|d| match d {
                            Data::Artist(a) if st.artist_key.as_deref() == Some(target.as_str()) => Some(Pin {
                                title: a.name.clone(),
                                subtitle: "Исполнитель VK".into(),
                                cover: a.cover.clone(),
                                round: true,
                                target: target.clone(),
                            }),
                            _ => None,
                        })
                    } else {
                        st.list_shown.as_deref().and_then(|d| match d {
                            Data::List(l) if st.list_key.as_deref() == Some(target.as_str()) => Some(Pin {
                                title: l.title.clone(),
                                subtitle: if target == "vk:likes" {
                                    "Мои аудиозаписи".into()
                                } else if is_album {
                                    "Альбом VK".into()
                                } else {
                                    "Плейлист VK".into()
                                },
                                cover: l.covers.first().cloned(),
                                round: false,
                                target: target.clone(),
                            }),
                            _ => None,
                        })
                    };
                    if let Some(item) = meta {
                        st.cfg.vk_pins.push(item);
                    } else {
                        let fallback = if is_artist {
                            "Исполнитель VK"
                        } else if is_album {
                            "Альбом VK"
                        } else {
                            "Плейлист VK"
                        };
                        st.cfg.vk_pins.push(Pin {
                            title: fallback.into(),
                            subtitle: fallback.into(),
                            cover: None,
                            round: is_artist,
                            target: target.clone(),
                        });
                    }
                } else {
                    st.cfg.vk_pins.retain(|p| p.target != target);
                }
                st.cfg.save();
            }
            if is_artist && self.st.borrow().artist_key.as_deref() == Some(target.as_str()) {
                self.ui().global::<App>().set_ar_pinned(pin);
            }
            if self.list_target().as_deref() == Some(target.as_str()) {
                self.ui().global::<App>().set_pinned(pin);
            }
            self.sync_pins();
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let pin = !self.is_pinned(&target);
        let ui = self.ui();
        let app = ui.global::<App>();
        if self.current_artist().is_some_and(|(id, _)| target.strip_prefix("artist:") == Some(id.as_str())) {
            app.set_ar_pinned(pin);
        }
        if self.list_target().as_deref() == Some(target.as_str()) {
            app.set_pinned(pin);
        }
        std::thread::spawn(move || {
            if let Err(e) = net.api.pin(&target, pin) {
                net.say(format!("Не удалось закрепить: {e}"));
            }
            Self::reload_pins(&net);
        });
    }


    pub(super) fn toggle_vk_card_pin(self: &Rc<Self>, block: &str, i: usize) {
        let maybe: Option<Pin> = if block == "collection-playlists" {
            self.st.borrow().playlists.get(i).and_then(|p| {
                p.uid.starts_with("vk_").then(|| Pin {
                    title: p.title.clone(),
                    subtitle: "Плейлист VK".into(),
                    cover: p.covers.first().cloned(),
                    round: false,
                    target: format!("vk:playlist:{}:{}", p.uid, p.kind),
                })
            })
        } else {
            self.st.borrow().cards.get(block).and_then(|cs| cs.get(i)).and_then(|c| {
                c.target.starts_with("playlist:vk_").then(|| Pin {
                    title: c.title.clone(),
                    subtitle: "Плейлист VK".into(),
                    cover: c.covers.first().cloned(),
                    round: false,
                    target: format!("vk:{}", c.target),
                })
            })
        };
        let Some(item) = maybe else { return };
        let target = item.target.clone();
        let pin = !self.is_pinned(&target);
        {
            let mut st = self.st.borrow_mut();
            if pin {
                st.cfg.vk_pins.push(item);
            } else {
                st.cfg.vk_pins.retain(|p| p.target != target);
            }
            st.cfg.save();
        }
        if self.list_target().as_deref() == Some(target.as_str()) {
            self.ui().global::<App>().set_pinned(pin);
        }
        self.sync_pins();
    }


    /// Тост подписки на подкаст, книгу или сказку, как BaseNotificationLike: «Подкаст {название}
    /// добавлен в Коллекцию»; название ведёт на страницу, «Коллекцию» — в коллекцию.
    pub(super) fn subscribe_toast(self: &Rc<Self>, kind: &str, title: &str, id: &str, cover: Option<&str>, liked: bool) {
        let (pre, mid) = match (kind, liked) {
            ("audiobook", true) => ("Аудиокнига", "добавлена в"),
            ("audiobook", false) => ("Аудиокнига", "удалена из"),
            ("fairy-tale", true) => ("Сказка", "добавлена в"),
            ("fairy-tale", false) => ("Сказка", "удалена из"),
            (_, true) => ("Подкаст", "добавлен в"),
            (_, false) => ("Подкаст", "удален из"),
        };
        self.toast(pre);
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_toast_title(title.into());
        app.set_toast_mid(crate::i18n::tr(mid).into());
        app.set_toast_link(crate::i18n::tr(if liked { "Коллекцию" } else { "Коллекции" }).into());
        app.set_toast_target(format!("album:{id}").into());
        app.set_toast_cover(Image::default());
        app.set_toast_has_cover(true);
        let size = self.size_for(40.0);
        let gen = self.st.borrow().toast_cover_gen;
        if let Some(url) = cover.map(|c| crate::api::pic(c, size)) {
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


    pub(super) fn load_disliked_artists(self: &Rc<Self>) {
        if self.st.borrow().disliked_artists.is_some() {
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let uid = self.st.borrow().uid.clone();
        std::thread::spawn(move || {
            let Ok(list) = net.api.disliked_artists(&uid) else { return };
            let ids = list.into_iter().map(|a| a.id).collect();
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    if c.st.borrow().uid == uid {
                        c.st.borrow_mut().disliked_artists = Some(ids);
                    }
                });
            });
        });
    }


    pub(super) fn toggle_artist_dislike(self: &Rc<Self>, id: String, name: String) {
        let disliked = {
            let mut st = self.st.borrow_mut();
            let set = st.disliked_artists.get_or_insert_default();
            let disliked = !set.remove(&id);
            if disliked {
                set.insert(id.clone());
            }
            disliked
        };
        if disliked && self.st.borrow_mut().liked_artists.remove(&id) {
            self.ui().global::<App>().set_ar_liked(false);
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let uid = self.st.borrow().uid.clone();
        std::thread::spawn(move || match net.api.dislike_artist(&uid, &id, !disliked) {
            Ok(()) if disliked => net.say(format!("{name}: не нравится")),
            Ok(()) => net.say(format!("{name} убран из «Не нравится»")),
            Err(e) => net.say(format!("Не удалось сохранить: {e}")),
        });
    }

}
