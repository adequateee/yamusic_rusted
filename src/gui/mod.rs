//! Окно на Slint: связывает интерфейс с плеером и данными.

slint::include_modules!();

mod album_about;
mod callbacks;
mod covers;
mod fullscreen;
mod keys;
use yamusic_core::kinetic;
mod menus;
mod modals;
mod nav;
mod overrides_ui;
mod pages;
mod player_ui;
mod playlist_cards;
mod scroll_memory;
mod shell;
mod state;
mod track_about;
mod track_card;
mod wave_layout;

use crate::api::{album_kind_word, Album, Api, Card, Collection, Pin, Playlist, Track};
use crate::config::{log, Config};
use crate::net::{tracks_word, Data, ListData, Net};
use crate::player::{After, Cmd, ListKind, Loudness, Player, Repeat, Source, Status};
use crate::save::{list_dir, save_track, save_vk_track, saved_already, Naming};
use crate::sprites::Sprite;
use crate::sys;
use covers::Images;
use pages::wave::player_tint;
use pages::{history as history_ui, landing as landing_ui};
use player_ui::music_dir;
use shell::*;
use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{Color, ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, TimerMode, VecModel};
use state::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Ctx {
    ui: slint::Weak<AppWindow>,
    /// Лёгкий режим работы: без анимаций, кэши меньше.
    lite: Cell<bool>,
    /// Флаг перекрытия от winit (используется на Linux/Wayland; на Windows проверяем Z-порядок).
    occluded: Cell<bool>,
    player: Player,
    discord: Arc<crate::discord::Discord>,
    images: Images,
    tracks: Rc<VecModel<TrackItem>>,
    kinetic_words: Rc<VecModel<KineticWord>>,
    kinetic_prev_words: Rc<VecModel<KineticWord>>,
    st: RefCell<State>,
}

thread_local! {
    static CTX: RefCell<Option<Rc<Ctx>>> = const { RefCell::new(None) };
}

fn with_ctx(f: impl FnOnce(&Rc<Ctx>)) {
    let c = CTX.with(|c| c.borrow().clone());
    if let Some(c) = c {
        f(&c);
    }
}

fn rgb(c: [u8; 3]) -> Color {
    Color::from_rgb_u8(c[0], c[1], c[2])
}

fn mmss(secs: f32) -> String {
    let s = secs.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn mm_ss(ms: u64) -> String {
    let s = (ms + 500) / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

use crate::net::group_digits;

fn matches_track_filter(t: &Track, query: &str) -> bool {
    query.is_empty() || t.title.to_lowercase().contains(query) || t.artists.to_lowercase().contains(query)
}

fn plural<'a>(n: u64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    }
}

/// «4,5 часа», «4 часа», «45 минут» — как в «Любимых исполнителях».
fn listen_time(secs: u64) -> String {
    if secs < 3600 {
        let m = (secs + 30) / 60;
        return format!("{m} {}", plural(m, "минута", "минуты", "минут"));
    }
    let halves = (secs + 900) / 1800;
    let (h, half) = (halves / 2, halves % 2 == 1);
    if half {
        format!("{h},5 часа")
    } else {
        format!("{h} {}", plural(h, "час", "часа", "часов"))
    }
}

use yamusic_core::fmt::date_ru;


fn card_from_artist(a: &crate::api::Artist) -> Card {
    Card {
        title: a.name.clone(),
        subtitle: String::new(),
        year: String::new(),
        likes: None,
        covers: a.cover.iter().cloned().collect(),
        round: true,
        explicit: false,
        target: format!("artist:{}", a.id),
        kind: String::new(),
    }
}

fn card_from_album(a: &Album) -> Card {
    Card {
        title: a.title.clone(),
        subtitle: a.artists.clone(),
        year: a.year.map(|y| y.to_string()).unwrap_or_default(),
        likes: None,
        covers: a.cover.iter().cloned().collect(),
        round: false,
        explicit: false,
        target: format!("album:{}", a.id),
        kind: a.kind.clone(),
    }
}

fn card_from_playlist(p: &Playlist) -> Card {
    Card {
        title: p.title.clone(),
        subtitle: p.owner.clone(),
        year: String::new(),
        likes: None,
        covers: p.covers.clone(),
        round: false,
        explicit: false,
        target: format!("playlist:{}:{}", p.uid, p.kind),
        kind: String::new(),
    }
}

fn track_link(t: &Track) -> String {
    yamusic_core::api::links::track_link(t)
}

pub(super) fn escape_html(s: &str) -> String {
    yamusic_core::api::links::escape_html(s)
}

/// Код для вставки плеера на сайт, как в окне «HTML-код» оригинала.
fn iframe_code(path: &str, w: u32, h: u32, link: &str) -> String {
    yamusic_core::api::links::iframe_code(path, w, h, link)
}


impl Ctx {
    fn ui(&self) -> AppWindow {
        self.ui.upgrade().expect("окно живо")
    }

    pub(super) fn save_cfg_soon(&self) {
        let timer = Timer::default();
        timer.start(TimerMode::SingleShot, Duration::from_millis(300), || {
            with_ctx(|c| {
                let target_px = {
                    let mut st = c.st.borrow_mut();
                    st.cfg_save_timer = None;
                    st.cfg.save();
                    let css = st.cfg.wave_layout.cover_size().max(96) as f32;
                    c.size_for(css)
                };
                if c.st.borrow().loaded_cover_px != target_px {
                    c.reload_current_cover();
                }
            });
        });
        self.st.borrow_mut().cfg_save_timer = Some(timer);
    }


    /// Ближайший размер обложки для `css` логических пикселей.
    fn size_for(&self, css: f32) -> u32 {
        // Ровно под экран: картинка 1:1 рисуется без сглаживания, а это вдвое быстрее.
        // Адрес на сервере округляет `api::pic`.
        ((css * self.ui().window().scale_factor()).round() as u32).clamp(1, 1000)
    }


    fn toast(self: &Rc<Self>, msg: impl Into<String>) {
        let ui = self.ui();
        ui.global::<App>().set_toast_has_cover(false);
        ui.global::<App>().set_toast(crate::i18n::tr(&msg.into()).into());
        ui.global::<App>().set_toast_link(SharedString::new());
        ui.global::<App>().set_toast_path(SharedString::new());
        let t = Timer::default();
        let weak = self.ui.clone();
        t.start(TimerMode::SingleShot, Duration::from_secs(4), move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<App>().set_toast(SharedString::new());
            }
        });
        let mut st = self.st.borrow_mut();
        st.toast_cover_gen = st.toast_cover_gen.wrapping_add(1);
        st.toast_timer = Some(t);
    }

    /// «Сохранено: путь»: клик по тосту показывает файл в папке.
    fn toast_saved(self: &Rc<Self>, path: &std::path::Path) {
        self.toast(format!("Сохранено: {}", path.display()));
        self.ui().global::<App>().set_toast_path(path.to_string_lossy().as_ref().into());
    }


    fn load_cover<T: Clone + 'static>(&self, model: &Rc<VecModel<T>>, i: usize, uri: Option<&str>, css: f32, set: fn(&mut T, Image)) {
        let Some(uri) = uri else { return };
        let size = self.size_for(css);
        let url = if uri.starts_with(crate::covers::LOOKUP_PREFIX) {
            uri.to_string()
        } else {
            crate::covers::expand_template(uri, size)
        };
        let m = model.clone();
        self.images.get_cancellable(&url, size, move |img| {
            if let Some(mut row) = m.row_data(i) {
                set(&mut row, img.clone());
                m.set_row_data(i, row);
            }
        });
    }


    fn track_item(&self, t: &Track) -> TrackItem {
        TrackItem {
            id: t.id.as_str().into(),
            title: t.title.clone().into(),
            version: t.version.clone().into(),
            artists: t.artists.clone().into(),
            duration: mm_ss(t.duration_ms).into(),
            cover: Image::default(),
            explicit: t.explicit,
            overridden: yamusic_core::data::overrides::is_track_overridden(&t.id),
            best: t.best,
            available: true,
            artist_names: ModelRc::from(Rc::new(VecModel::from(
                if !crate::vk_api::is_vk_track(&t.id) && t.artist_list.iter().all(|a| a.id.is_empty()) {
                    Vec::new()
                } else {
                    t.artist_list.iter().map(|a| SharedString::from(a.name.as_str())).collect::<Vec<_>>()
                },
            ))),
            shift: 0,
            num: 0,
            date: SharedString::new(),
            soon: false,
            dl_state: 0,
        }
    }


    /// Пользователь что-то включил: показать плеер и снять с паузы.
    fn start(self: &Rc<Self>) {
        self.st.borrow_mut().started = true;
        self.player.send(Cmd::Resume);
        self.st.borrow_mut().track_id = None;
        self.sync_player();
        self.warn_no_plus_if_yandex();
    }


    fn card_model(self: &Rc<Self>, block: &str, cards: &[Card], css: f32) -> ModelRc<CardItem> {
        let items: Vec<CardItem> = cards
            .iter()
            .map(|c| CardItem {
                title: c.title.clone().into(),
                playlist_target: playlist_cards::card_target(&c.target, &c.kind),
                subtitle: c.subtitle.clone().into(),
                round: c.round,
                year: c.year.clone().into(),
                likes: c.likes.map(group_digits).unwrap_or_default().into(),
                explicit: c.explicit,
                ..Default::default()
            })
            .collect();
        let model = Rc::new(VecModel::from(items));
        for (i, c) in cards.iter().enumerate() {
            self.load_cover(&model, i, c.covers.first().map(|s| s.as_str()), css, |r, img| r.cover = img);
            self.load_cover(&model, i, c.covers.get(1).map(|s| s.as_str()), css * 0.6, |r, img| r.cover2 = img);
            self.load_cover(&model, i, c.covers.get(2).map(|s| s.as_str()), css * 0.6, |r, img| r.cover3 = img);
        }
        self.st.borrow_mut().cards.insert(block.to_string(), cards.to_vec());
        ModelRc::from(model)
    }


    fn track_model(self: &Rc<Self>, tracks: &[Track]) -> ModelRc<TrackItem> {
        let model = Rc::new(VecModel::from(tracks.iter().map(|t| self.track_item(t)).collect::<Vec<_>>()));
        for (i, t) in tracks.iter().enumerate() {
            let uri = crate::covers::track_uri(t);
            self.load_cover(&model, i, uri.as_deref(), 40.0, |r, img| r.cover = img);
        }
        ModelRc::from(model)
    }

}

pub fn run(start_hidden: bool) -> Result<(), slint::PlatformError> {
    let mut cfg = Config::load();
    if yamusic_core::data::overrides::upgrade_default_sources(&mut cfg) {
        cfg.save();
    }
    yamusic_core::data::overrides::init_from_config(&cfg);
    crate::api::set_lang(&cfg.lang);
    crate::i18n::set_lang(&cfg.lang);
    let dark = match cfg.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => !sys::system_light_theme(),
    };
    let assets = load_assets();
    if assets.is_none() {
        log("шрифты и иконки недоступны — нет ни оригинала, ни сети, пробуем ещё в фоне");
    }
    crate::sprites::register_kinetic_fonts();

    let ui = AppWindow::new()?;
    ui.global::<Theme>().set_dark(true);
    let lite = cfg.mode == "lite";
    apply_mode(&ui, lite);
    match &assets {
        Some(sprite) => set_icons(&ui, sprite),
        None => retry_assets(&ui),
    }
    load_id_icons(&ui);
    if let Ok(vk_mark) = slint::Image::load_from_svg_data(VK_LOGO_MARK_SVG.as_bytes()) {
        ui.global::<Icons>().set_vk_logo_mark(vk_mark);
    }
    if let Ok(vk_mix) = slint::Image::load_from_svg_data(NAV_VK_MIX_SVG.as_bytes()) {
        ui.global::<Icons>().set_nav_vk_mix(vk_mix);
    }
    if let Ok(shaka) = slint::Image::load_from_svg_data(SHAKA_SVG.as_bytes()) {
        ui.global::<Icons>().set_shaka(shaka);
    }
    crate::update::ENABLED.store(cfg.check_updates, Ordering::Relaxed);
    start_updates(&ui);

    crate::api::ALLOW_EXPLICIT.store(cfg.allow_explicit, Ordering::Relaxed);
    let player = Player::spawn(notifier());
    player.send(Cmd::Volume(cfg.volume));
    if cfg.log_volume {
        player.send(Cmd::Loudness(Loudness::Decibels));
    }
    player.send(Cmd::Crossfade(cfg.crossfade()));
    player.send(Cmd::MixWaveConfig(crate::player::MixWaveCfg {
        ratio: cfg.mix_wave_ratio(),
        pattern: cfg.mix_wave_pattern.min(2),
    }));
    if let Some(t) = cfg.token.clone() {
        player.send(Cmd::Login(t));
    }

    let tracks = Rc::new(VecModel::<TrackItem>::default());
    let kinetic_words = Rc::new(VecModel::<KineticWord>::default());
    let kinetic_prev_words = Rc::new(VecModel::<KineticWord>::default());
    let app = ui.global::<App>();
    app.set_tracks(ModelRc::from(tracks.clone()));
    app.set_kinetic_words(ModelRc::from(kinetic_words.clone()));
    app.set_kinetic_prev_words(ModelRc::from(kinetic_prev_words.clone()));
    app.set_version(concat!("v", env!("CARGO_PKG_VERSION"), " (Kitsune)").into());
    app.set_app_name(env!("APP_NAME").into());
    app.set_theme_mode(cfg.theme.clone().into());
    app.set_lang(cfg.lang.clone().into());
    ui.global::<T>().set_lang(cfg.lang.clone().into());
    ui.global::<T>().on_tr(|s: SharedString| SharedString::from(crate::i18n::tr(s.as_str())));
    app.set_nav_collapsed(cfg.navbar_collapsed);
    app.set_hide_nav_trends(cfg.hide_nav_trends);
    app.set_hide_nav_concerts(cfg.hide_nav_concerts);
    app.set_hide_nav_nonmusic(cfg.hide_nav_nonmusic);

    let discord = crate::discord::Discord::spawn(
        player.clone(),
        crate::discord::DiscordCfg { enabled: cfg.discord_enabled, app_id: cfg.discord_app_id.clone() },
    );
    app.set_discord_on(cfg.discord_enabled);
    app.set_autostart(sys::autostart_enabled());
    app.set_check_updates(cfg.check_updates);
    app.set_allow_explicit(cfg.allow_explicit);
    app.set_linux(cfg!(target_os = "linux"));
    app.set_translations(crate::i18n::available());
    app.set_download_dir(music_dir(&cfg).display().to_string().into());
    app.set_download_flac(cfg.download_flac);
    crate::covers::set_enabled(cfg.vk_cover_lookup);
    app.set_vk_cover_lookup(cfg.vk_cover_lookup);
    app.set_vk_wave_switch(cfg.vk_wave_switch.min(2) as i32);
    app.set_show_wave_switch_btn(cfg.show_wave_switch_btn);
    app.set_mix_wave_ratio(cfg.mix_wave_ratio() as i32);
    app.set_mix_wave_pattern(cfg.mix_wave_pattern.min(2) as i32);
    yamusic_core::data::images::set_disk_cache(cfg.cover_disk_cache);
    app.set_cover_disk_cache(cfg.cover_disk_cache);
    app.set_lyrics_kinetic(cfg.lyrics_kinetic);
    keys::init(&app, &cfg.hotkeys);
    app.set_volume(cfg.volume);
    app.set_unmuted_volume(if cfg.volume > 0.01 { cfg.volume } else { 0.6 });
    app.set_log_volume(cfg.log_volume);
    app.set_volume_keys_mode(cfg.volume_keys_mode.min(3) as i32);
    app.set_volume_keys_step(cfg.volume_keys_step() as i32);
    app.set_wave_motion(cfg.wave_motion);
    app.set_glass(cfg!(windows) && cfg.glass);
    app.set_glass_gradient(cfg.glass_gradient);
    app.set_system_frame(cfg.system_frame);
    app.set_crossfade(cfg.crossfade_secs > 0);
    app.set_crossfade_secs(cfg.crossfade_len() as i32);
    app.set_hidden_blocks(landing_ui::hidden_titles(&cfg).into());
    let places = Rc::new(Places::default());
    places.mini.set(cfg.mini_pos.map(|[x, y]| slint::PhysicalPosition::new(x, y)));
    if let Some([w, h]) = cfg.window_size {
        let size = slint::PhysicalSize::new(w, h);
        places.restored.set(Some(size));
        ui.window().set_size(size);
    }
    if let Some([x, y]) = cfg.window_pos {
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
    }
    if cfg.window_maximized {
        ui.window().set_maximized(true);
        app.set_maximized(true);
    }
    let ctx = Rc::new(Ctx {
        ui: ui.as_weak(),
        lite: Cell::new(lite),
        occluded: Cell::new(false),
        player: player.clone(),
        discord,
        images: Images::new(lite),
        tracks,
        kinetic_words,
        kinetic_prev_words,
        st: RefCell::new(State {
            cfg,
            dark,
            uid: String::new(),
            started: false,
            plus_warned: false,
            likes_private: false,
            wheel: Vec::new(),
            liked_albums: Default::default(),
            liked_playlists: Default::default(),
            pending_playlist_likes: HashMap::new(),
            playlist_card_menu: None,
            play_target_request: 0,
            grid_key: None,
            grid_titles: HashMap::new(),
            grid: Vec::new(),
            grid_tab: 0,
            landing_key: None,
            landing_titles: HashMap::new(),
            net: None,
            ym_pins: Vec::new(),
            pins: Vec::new(),
            playlists: Vec::new(),
            albums: Vec::new(),
            coll_shown: None,
            my_artists_top_shown: None,
            pl_tab: 0,
            album_tab: 0,
            list_key: None,
            list_shown: None,
            list_covers_recent: covers::Recent::default(),
            view: Vec::new(),
            history: Vec::new(),
            forward: Vec::new(),
            track_id: None,
            loaded_cover_px: 0,
            toast_timer: None,
            cfg_save_timer: None,
            toast_cover_gen: 0,
            cover_view_gen: 0,
            cards: HashMap::new(),
            search_shown: None,
            results_key: None,
            results_shown: None,
            results: Vec::new(),
            search_timer: None,
            recognize_cancel: None,
            recognize_gen: 0,
            recognize_paused_player: false,
            chart: Vec::new(),
            search_history: Vec::new(),
            vk_section_tracks: HashMap::new(),
            artist_key: None,
            artist_shown: None,
            artist_tracks: Vec::new(),
            liked_artists: Default::default(),
            disliked_artists: None,
            menu_track: None,
            rename_key: None,
            menu_playlists: Vec::new(),
            menu_image: None,
            lyrics_for: None,
            lyrics_track: None,
            lyrics: Vec::new(),
            lyrics_static: false,
            lyrics_offset: 0.0,
            kinetic: kinetic::KineticEngine::new(),
            lyric_target: -1,
            lyrics_wheel_timer: None,
            lyrics_mouse_timer: None,
            resize_rescale_timer: None,
            queue_ids: Vec::new(),
            blob_src: None,
            blob_requested: false,
            vibe_key: None,
            trailer: None,
            wave_tune: Vec::new(),
            download: None,
            vk_qr_session: None,
            analysis_shown: None,
            stems_shown: None,
            plays_sent: 0,
        }),
    });
    CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));
    ctx.sync_kinetic_cfg();
    ctx.sync_wave_layout();
    ctx.sync_overrides_ui();
    app.set_vk_logged_out(ctx.st.borrow().cfg.vk_token.is_none());
    if let Some(name) = ctx.st.borrow().cfg.vk_name.clone() {
        app.set_vk_login(name.into());
    }
    if ctx.st.borrow().cfg.token.is_none() {
        ctx.login_start();
    } else {
        ctx.refresh_token_if_needed();
    }
    if let Some(vk) = ctx.st.borrow().cfg.vk_token.as_ref().map(|t| {
        let cfg = &ctx.st.borrow().cfg;
        crate::vk_api::VkApi::new(t, &cfg.vk_client, cfg.vk_user_id.as_deref().unwrap_or(""))
    }) {
        ctx.player.send(Cmd::Vk(Some(vk)));
    }

    let p = player.clone();
    app.on_play_pause(move || {
        let (started, on_vk_wave) = CTX
            .with(|c| {
                c.borrow().as_ref().map(|c| {
                    let ui = c.ui();
                    let app = ui.global::<App>();
                    (c.st.borrow().started, app.get_vk_mode() && app.get_page() == Page::Wave)
                })
            })
            .unwrap_or((true, false));
        let st = p.state();
        if on_vk_wave && (!started || st.track.is_none() || (!st.playing && !matches!(st.source, Source::VkMix | Source::MixedWave))) {
            with_ctx(|c| c.vk_play_mix());
        } else if started {
            let paused = st.paused;
            p.send(Cmd::PlayPause);
            if paused {
                with_ctx(|c| c.warn_no_plus_if_yandex());
            }
        } else {
            with_ctx(|c| c.start());
        }
    });
    let p = player.clone();
    app.on_next(move || p.send(Cmd::Next));
    app.on_switch_wave_now(|| with_ctx(|c| c.switch_wave_now()));
    app.on_toggle_mixed_wave(|| with_ctx(|c| c.toggle_mixed_wave()));
    let p = player.clone();
    app.on_prev(move || p.send(Cmd::Prev));
    app.on_seek(|seconds| with_ctx(|c| {
        if let Some(position) = c.player.seek(seconds) {
            c.ui().global::<App>().set_position(position);
            c.after_lyric_seek(position);
        }
    }));
    let p = player.clone();
    app.on_track_liked(move |id, _revision| p.is_liked(id.as_str()));
    let p = player.clone();
    app.on_like(move || {
        if let Some(t) = p.state().track {
            with_ctx(|c| c.like(t));
        }
    });
    app.on_dislike(|| with_ctx(|c| c.dislike()));
    let p = player.clone();
    app.on_cycle_repeat(move || {
        let s = p.state();
        // В волне / VK Миксе / миксе волн повторять можно только трек, как у оригинала: «нет ↔ трек».
        let is_wave = s.source.is_infinite_wave();
        let next = match (s.repeat, is_wave) {
            (Repeat::Off, true) => Repeat::One,
            (_, true) => Repeat::Off,
            (Repeat::Off, false) => Repeat::All,
            (Repeat::All, false) => Repeat::One,
            (Repeat::One, false) => Repeat::Off,
        };
        p.send(Cmd::Repeat(next));
    });
    let p = player.clone();
    app.on_toggle_shuffle(move || p.send(Cmd::Shuffle(!p.state().shuffle)));
    let p = player.clone();
    app.on_set_volume(move |v| {
        p.send(Cmd::Volume(v));
        with_ctx(|c| {
            c.st.borrow_mut().cfg.volume = v;
            c.save_cfg_soon();
        });
    });
    app.on_format_time(|s| mmss(s).into());

    app.on_navigate(|page| with_ctx(|c| c.navigate(page, None, true)));
    app.on_open_pin(|i| with_ctx(|c| c.open_pin(i as usize)));
    app.on_open_pin_menu(|i, x, y| with_ctx(|c| {
        if let Some(pin) = c.st.borrow().pins.get(i as usize) {
            let item = c.menu_entry(&format!("unpin:{}", pin.target), "Открепить", c.ui().global::<Icons>().get_m_unpin(), false);
            c.show_menu(vec![item], x, y, true);
        }
    }));
    app.on_open_likes(|| {
        with_ctx(|c| {
            let key = if c.ui().global::<App>().get_vk_mode() { "vk:likes" } else { "likes" };
            c.navigate(Page::List, Some(key.into()), true);
        })
    });
    app.on_open_playlist(|i| {
        with_ctx(|c| {
            let p = c.st.borrow().playlists.get(i as usize).cloned();
            if let Some(p) = p {
                let key = if p.uid.starts_with("vk_") {
                    format!("vk:playlist:{}:{}", p.uid, p.kind)
                } else {
                    format!("playlist:{}:{}", p.uid, p.kind)
                };
                c.navigate(Page::List, Some(key), true);
            }
        })
    });
    app.on_open_album(|i| {
        with_ctx(|c| {
            let a = c.st.borrow().albums.get(i as usize).cloned();
            if let Some(a) = a {
                c.navigate(Page::List, Some(format!("album:{}", a.id)), true);
            }
        })
    });
    app.on_open_top_artist(|i| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            let Some(a) = col.top_artists.get(i as usize) else { return };
            c.navigate(Page::Artist, Some(format!("artist:{}", a.artist.id)), true);
        })
    });
    app.on_select_playlist_tab(|i| {
        with_ctx(|c| {
            c.st.borrow_mut().pl_tab = i.max(0) as usize;
            c.show_playlist_tab();
        })
    });
    app.on_select_album_tab(|i| {
        with_ctx(|c| {
            c.st.borrow_mut().album_tab = i.max(0) as usize;
            c.show_album_tab();
        })
    });
    app.on_create_playlist(|| {
        with_ctx(|c| {
            let Some(net) = c.st.borrow().net.clone() else { return };
            let title = crate::i18n::tr("Новый плейлист");
            std::thread::spawn(move || match net.api.create_playlist(&net.uid, &title) {
                Ok(pl) => {
                    net.refresh("playlists");
                    net.refresh("collection");
                    let key = format!("playlist:{}:{}", pl.uid, pl.kind);
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ctx(|c| {
                            c.st.borrow_mut().rename_key = Some(key.clone());
                            c.navigate(Page::List, Some(key), true);
                        })
                    });
                }
                Err(e) => net.say(format!("{}: {e}", crate::i18n::tr("Не удалось создать плейлист"))),
            });
        })
    });
    app.on_play_likes_preview(|i| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            let Some(t) = col.likes_preview.get(i as usize).cloned() else { return };
            let vk_mode = c.ui().global::<App>().get_vk_mode();
            let likes_key = if vk_mode { "vk:likes" } else { "likes" };
            let full = c.st.borrow().net.as_ref().and_then(|n| n.get(likes_key)).and_then(|r| r.ok());
            let tracks = match full.as_deref() {
                Some(Data::List(l)) => l.tracks.clone(),
                _ => col.likes_preview.clone(),
            };
            let start = tracks.iter().position(|x| x.id == t.id).unwrap_or(0);
            c.player.send(Cmd::PlayList {
                source: Source::List {
                    kind: ListKind::Likes,
                    id: likes_key.into(),
                    title: if vk_mode { "Мои аудиозаписи VK" } else { "Мне нравится" }.into(),
                },
                tracks,
                start,
                after: if vk_mode { After::Loop } else { After::Wave(Source::Wave) },
            });
            c.start();
        })
    });
    app.on_open_stash(|| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            if let Some(t) = col.stash.as_ref().and_then(|b| b.target.clone()) {
                c.open_target(&t, &crate::i18n::tr("Тайник"));
            }
        })
    });
    app.on_play_stash(|i| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            let Some(b) = col.stash.as_ref() else { return };
            let id = b.target.as_deref().unwrap_or_default().trim_start_matches("playlist:").to_string();
            c.play_tracks(b.tracks.clone(), i as usize, ListKind::Playlist, &id, &crate::i18n::tr("Тайник"));
        })
    });
    app.on_like_stash(|i| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            if let Some(t) = col.stash.as_ref().and_then(|b| b.tracks.get(i as usize).cloned()) {
                c.like(t);
            }
        })
    });
    app.on_play_vibe_room(|i| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            let Some(r) = col.vibe_rooms.get(i as usize) else { return };
            if c.ui().global::<App>().get_vibe_room_current() == i {
                c.player.send(Cmd::PlayPause);
                return;
            }
            c.player.send(Cmd::Wave(Source::Seed { station: r.station(), header: "Моя волна на двоих".into(), title: r.name.clone() }));
            c.start();
        })
    });
    app.on_create_vibe_room(|| {
        with_ctx(|c| {
            let Some(net) = c.st.borrow().net.clone() else { return };
            std::thread::spawn(move || match net.api.create_vibe_room() {
                Ok(id) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        sys::copy_text(&format!("https://music.yandex.ru/multivibe/{id}"));
                        with_ctx(|c| c.toast("Ссылка на Мою волну на двоих скопирована"));
                    });
                }
                Err(e) => net.say(format!("Не удалось создать ссылку: {e}")),
            });
        })
    });
    app.on_open_vibe_room_menu(|i, x, y| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            let Some(r) = col.vibe_rooms.get(i as usize) else { return };
            let item = c.menu_entry(&format!("vibe-room-exit:{}", r.id), "Покинуть Мою волну для двоих", c.ui().global::<Icons>().get_m_bucket(), false);
            c.show_menu(vec![item], x, y, true);
            // «Покинуть Мою волну для двоих» в 275 не влезает.
            c.ui().global::<App>().set_menu_width(320.0);
        })
    });
    app.on_like_preview(|i| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            if let Some(t) = col.likes_preview.get(i as usize).cloned() {
                c.like(t);
            }
        })
    });
    app.on_play_wheel(|i| with_ctx(|c| c.play_wheel(i as usize)));
    app.on_go_back(|| with_ctx(|c| c.go_back()));
    app.on_go_forward(|| with_ctx(|c| c.go_forward()));
    app.on_play_header(|| with_ctx(|c| c.play_header()));
    app.on_play_list(|i| with_ctx(|c| c.play_list(i as usize)));
    app.on_like_track(|i| {
        with_ctx(|c| {
            let Some(t) = c.view_track(i as usize) else { return };
            c.like(t);
        })
    });
    app.on_request_cover(|i| with_ctx(|c| c.request_cover(i as usize)));
    app.on_filter_changed(|_| with_ctx(|c| c.apply_filter()));

    callbacks::register_extra(&app);
    landing_ui::register(&app);
    playlist_cards::register(&app);
    history_ui::register(&app);
    scroll_memory::register(&app);
    track_about::register(&app);
    landing_ui::load_concert_assets(&app);

    let weak = ui.as_weak();
    app.on_drag_window(move || {
        if let Some(ui) = weak.upgrade() {
            #[cfg(windows)]
            sys::start_move(ui.window());
            #[cfg(not(windows))]
            {
                ui.window().with_winit_window(|w| {
                    let _ = w.drag_window();
                });
            }
            release_after_system_drag(&ui);
        }
    });
    let weak = ui.as_weak();
    let pl = places.clone();
    app.on_toggle_mini(move || {
        use winit::dpi::LogicalSize;
        let Some(ui) = weak.upgrade() else { return };
        let app = ui.global::<App>();
        let w = ui.window();
        if !app.get_mini() {
            let was_max = window_maximized(w);
            pl.normal.set(Some((window_pos(w), w.size(), was_max)));
            pl.normal_scale.set(Some(
                w.with_winit_window(|ww| ww.scale_factor() as f32)
                    .unwrap_or_else(|| w.scale_factor())
                    .max(0.5),
            ));
            app.set_mini(true);
            app.set_audio_info_open(false);
            app.set_maximized(false);
            // KWin в ответ на set_maximized(false) присылает текущий размер и перебивает размер плашки.
            w.set_maximized(false);
            #[cfg(windows)]
            {
                sys::set_own_frame(true);
                sys::set_mini_mode(w, true);
                sys::set_glass(w, app.get_glass(), ui.global::<Theme>().get_dark());
            }
            // Slint обновит ограничения размера только на следующем кадре, а Windows без этого не даст ужать окно.
            w.with_winit_window(|ww| {
                if was_max {
                    ww.set_maximized(false);
                }
                ww.set_decorations(false);
                ww.set_min_inner_size(Some(LogicalSize::new(320.0, 88.0)));
            });
            w.set_size(slint::LogicalSize::new(400.0, 88.0));
            // Композитор на Linux возвращает размер развёрнутого окна уже после нашего запроса.
            #[cfg(target_os = "linux")]
            {
                let weak = weak.clone();
                Timer::single_shot(Duration::from_millis(150), move || {
                    let Some(ui) = weak.upgrade() else { return };
                    let w = ui.window();
                    if ui.global::<App>().get_mini() && w.size().height as f32 > 120.0 * w.scale_factor() {
                        w.set_size(slint::LogicalSize::new(400.0, 88.0));
                    }
                });
            }
            let k = w.scale_factor();
            let (mw, mh, gap) = ((400.0 * k) as i32, (88.0 * k) as i32, (16.0 * k) as i32);
            let (l, t, r, b) = sys::work_area(w);
            let p = pl.mini.get().unwrap_or(slint::PhysicalPosition::new(r - mw - gap, b - mh - gap));
            w.set_position(slint::PhysicalPosition::new(p.x.min(r - mw).max(l), p.y.min(b - mh).max(t)));
        } else {
            pl.mini.set(window_pos(w).or(pl.mini.get()));
            app.set_mini(false);
            // Только если плашку всё же развернули: лишний set_maximized(false) на мониторе
            // со 125% возвращал обычное окно в 1,25 раза больше прежнего.
            if window_maximized(w) {
                w.set_maximized(false);
            }
            #[cfg(windows)]
            {
                sys::set_own_frame(!app.get_system_frame());
                sys::set_mini_mode(w, false);
                sys::set_glass(w, app.get_glass(), ui.global::<Theme>().get_dark());
            }
            w.with_winit_window(|ww| {
                ww.set_decorations(app.get_system_frame());
                ww.set_min_inner_size(Some(LogicalSize::new(960.0, 640.0)));
            });
            sync_titlebar(&ui);
            let (wl, wt, wr, wb) = sys::work_area(w);
            let cur_sf = w
                .with_winit_window(|ww| ww.scale_factor() as f32)
                .unwrap_or_else(|| w.scale_factor())
                .max(0.5);
            let old_sf = pl.normal_scale.take().unwrap_or(cur_sf).max(0.5);
            let (raw_target, saved_pos, max) = match pl.normal.take() {
                Some((pos, size, max)) => (if max { pl.restored.get().unwrap_or(size) } else { size }, pos, max),
                None => (slint::LogicalSize::new(1280.0, 800.0).to_physical(cur_sf), None, false),
            };
            // Если мини-плеер перетащили на другой монитор, разворачиваем окно прямо на нём,
            // пересчитав размер под его DPI, вместо телепорта обратно на старый монитор.
            let same_monitor = saved_pos.is_some_and(|p| {
                let cx = p.x + if max { 100 } else { (raw_target.width as i32 / 2).max(1) };
                let cy = p.y + if max { 100 } else { (raw_target.height as i32 / 2).max(1) };
                cx >= wl && cx < wr && cy >= wt && cy < wb
            });
            let (target, pos) = if same_monitor {
                (raw_target, saved_pos)
            } else {
                let avail_w = (wr - wl).max(320) as u32;
                let avail_h = (wb - wt).max(240) as u32;
                let min_w = ((960.0 * cur_sf).round() as u32).min(avail_w);
                let min_h = ((640.0 * cur_sf).round() as u32).min(avail_h);
                let lw = raw_target.width as f32 / old_sf;
                let lh = raw_target.height as f32 / old_sf;
                let nw = ((lw * cur_sf).round() as u32).clamp(min_w, avail_w);
                let nh = ((lh * cur_sf).round() as u32).clamp(min_h, avail_h);
                let nx = wl + (avail_w as i32 - nw as i32) / 2;
                let ny = wt + (avail_h as i32 - nh as i32) / 2;
                (slint::PhysicalSize::new(nw, nh), Some(slint::PhysicalPosition::new(nx, ny)))
            };
            if let Some(pos) = pos {
                w.set_position(pos);
            }
            w.set_size(target);
            // Оконный менеджер X11 может сдвинуть окно, пока применяет новый размер.
            #[cfg(target_os = "linux")]
            if let Some(pos) = pos {
                let weak = weak.clone();
                Timer::single_shot(Duration::from_millis(150), move || {
                    let Some(ui) = weak.upgrade() else { return };
                    if !ui.global::<App>().get_mini() && window_pos(ui.window()) != Some(pos) {
                        ui.window().set_position(pos);
                    }
                });
            }
            if max {
                w.set_maximized(true);
                app.set_maximized(true);
            }
            #[cfg(windows)]
            after_dpi_change();
            // Смена рамки и ответ композитора приходят уже после запроса и оставляют
            // обычное окно размером с плашку. Повторяем сохранённый размер, когда это уляжется.
            #[cfg(target_os = "linux")]
            if !max {
                let weak = weak.clone();
                Timer::single_shot(Duration::from_millis(150), move || {
                    let Some(ui) = weak.upgrade() else { return };
                    let w = ui.window();
                    if ui.global::<App>().get_mini() || window_maximized(w) {
                        return;
                    }
                    let cur = w.size();
                    let k = w.scale_factor();
                    if cur.width as f32 + 32.0 * k < target.width as f32 || cur.height as f32 + 32.0 * k < target.height as f32 {
                        w.set_size(target);
                    }
                });
            }
        }
        after_window_mode_change(&ui);
    });
    let weak = ui.as_weak();
    app.on_resize_window(move |dir| {
        if let Some(ui) = weak.upgrade() {
            #[cfg(windows)]
            sys::start_resize(ui.window(), dir);
            #[cfg(not(windows))]
            {
                use winit::window::ResizeDirection as D;
                let d = [D::North, D::NorthEast, D::East, D::SouthEast, D::South, D::SouthWest, D::West, D::NorthWest][dir.clamp(0, 7) as usize];
                ui.window().with_winit_window(|w| {
                    let _ = w.drag_resize_window(d);
                });
            }
            release_after_system_drag(&ui);
        }
    });
    let weak = ui.as_weak();
    app.on_toggle_maximize(move || {
        if let Some(ui) = weak.upgrade() {
            #[cfg(windows)]
            let m = !sys::is_maximized(ui.window());
            #[cfg(not(windows))]
            let m = !ui.window().is_maximized();
            ui.window().set_maximized(m);
            ui.global::<App>().set_maximized(m);
        }
    });
    let weak = ui.as_weak();
    app.on_minimize(move || {
        if let Some(ui) = weak.upgrade() {
            sys::minimize(ui.window());
            sys::trim_memory();
        }
    });
    // Пока играет трек и трей доступен, окно прячется в трей, иначе приложение закрывается.
    {
        let weak = ui.as_weak();
        let p = player.clone();
        app.on_close(move || {
            if p.state().playing && crate::platform::tray_active() {
                if let Some(ui) = weak.upgrade() {
                    if sys::created(ui.window()) {
                        sys::hide(ui.window());
                        sys::trim_memory();
                        #[cfg(target_os = "linux")]
                        crate::tray::refresh();
                        return;
                    }
                }
            }
            quit();
        });
        #[cfg(any(windows, target_os = "linux"))]
        install_tray(&ui, &player);
    }
    #[cfg(windows)]
    {
        install_smtc(&ui, &player);
        let vol_mode = ctx.st.borrow().cfg.volume_keys_mode;
        install_volume_keys(&ui, vol_mode);
    }
    #[cfg(not(windows))]
    {
        let weak = ui.as_weak();
        sys::on_wake(move || {
            let _ = weak.upgrade_in_event_loop(|ui| reveal(&ui));
        });
        install_mpris(&ui, &player);
    }
    // Alt+F4 и закрытие из панели задач: Slint сам только прячет окно, а процесс остаётся жить.
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<App>().invoke_close();
        }
        slint::CloseRequestResponse::KeepWindowShown
    });

    // Якорь логического размера окна на Windows: при переносе между мониторами с разным DPI
    // (например, 2K и 4K) winit может накапливать масштабирование или дрейф рамок.
    // Задаём целевой физический размер напрямую из стабильного логического размера и
    // ограничиваем его рабочей областью монитора.
    #[cfg(windows)]
    #[derive(Default)]
    struct DpiAnchor {
        logical: Option<(f32, f32)>,
        last_sf: Option<f32>,
        changed_at: Option<Instant>,
    }
    #[cfg(windows)]
    let dpi_anchor = Rc::new(RefCell::new(DpiAnchor::default()));
    #[cfg(windows)]
    let dpi_anchor_ev = dpi_anchor.clone();
    ui.window().on_winit_window_event(move |_w, ev| {
        use slint::winit_030::EventResult;
        use winit::event::{ElementState, MouseButton, WindowEvent};
        match ev {
            WindowEvent::RedrawRequested => {
                with_ctx(|c| c.on_redraw_kinetic());
                EventResult::Propagate
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f32>(_w.scale_factor() as f64);
                let p = slint::LogicalPosition::new(p.x, p.y);
                keys::set_cursor(p);
                #[cfg(target_os = "linux")]
                LAST_CURSOR.set(p);
                EventResult::Propagate
            }
            WindowEvent::ModifiersChanged(m) => {
                keys::set_modifiers(m.state());
                EventResult::Propagate
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                if let winit::keyboard::PhysicalKey::Code(code) = event.physical_key {
                    if keys::on_key(code, event.state == ElementState::Pressed, event.repeat) {
                        return EventResult::PreventDefault;
                    }
                    if let Some(ch) = keys::ctrl_letter(code) {
                        let text = slint::SharedString::from(ch.to_string());
                        _w.dispatch_event(match event.state {
                            ElementState::Pressed if event.repeat => slint::platform::WindowEvent::KeyPressRepeated { text },
                            ElementState::Pressed => slint::platform::WindowEvent::KeyPressed { text },
                            ElementState::Released => slint::platform::WindowEvent::KeyReleased { text },
                        });
                        return EventResult::PreventDefault;
                    }
                }
                EventResult::Propagate
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                keys::on_mouse_down();
                EventResult::Propagate
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Back, .. } => {
                with_ctx(|c| c.go_back());
                EventResult::PreventDefault
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Forward, .. } => {
                with_ctx(|c| c.go_forward());
                EventResult::PreventDefault
            }
            #[cfg(windows)]
            WindowEvent::ScaleFactorChanged { scale_factor, inner_size_writer } => {
                let is_max = sys::is_maximized(_w);
                let is_mini = CTX.with(|c| c.borrow().as_ref().is_some_and(|c| c.ui().global::<App>().get_mini()));
                let new_sf = (*scale_factor as f32).max(0.5);
                {
                    let mut st = dpi_anchor_ev.borrow_mut();
                    let old_sf = st.last_sf.unwrap_or_else(|| _w.scale_factor().max(0.5));
                    if !is_max && !is_mini {
                        let (lw, lh) = st.logical.unwrap_or_else(|| {
                            let s = _w.size();
                            ((s.width as f32 / old_sf).max(960.0), (s.height as f32 / old_sf).max(640.0))
                        });
                        let (l, t, r, b) = sys::work_area_at_cursor(_w);
                        let max_w = ((r - l).max(960)) as u32;
                        let max_h = ((b - t).max(640)) as u32;
                        let pw = ((lw * new_sf).round() as u32).clamp(320, max_w);
                        let ph = ((lh * new_sf).round() as u32).clamp(88, max_h);
                        st.logical = Some((pw as f32 / new_sf, ph as f32 / new_sf));
                        let _ = inner_size_writer.clone().request_inner_size(winit::dpi::PhysicalSize::new(pw, ph));
                    }
                    st.last_sf = Some(new_sf);
                    st.changed_at = Some(Instant::now());
                }
                after_dpi_change();
                EventResult::Propagate
            }
            #[cfg(not(windows))]
            WindowEvent::ScaleFactorChanged { .. } => {
                after_dpi_change();
                EventResult::Propagate
            }
            WindowEvent::Moved(_) => {
                after_move();
                EventResult::Propagate
            }
            // Кадры, нарисованные до того, как окно показано и растянуто, теряются (i3 — #87,
            // Windows под нагрузкой при открытии из трея — #194), а Slint дорисовывает только
            // изменившееся: окно оставалось пустым кусками. Ждём, пока окно сменит размер или станет видно.
            WindowEvent::Occluded(occluded) => {
                let occluded = *occluded;
                with_ctx(|c| {
                    c.occluded.set(occluded);
                    if occluded {
                        c.sync_window_hidden();
                    } else {
                        c.wake_from_hidden();
                    }
                });
                if !occluded {
                    Timer::single_shot(Duration::from_millis(150), || with_ctx(|c| full_repaint(&c.ui())));
                }
                EventResult::Propagate
            }
            WindowEvent::Focused(true) => {
                with_ctx(|c| c.wake_from_hidden());
                Timer::single_shot(Duration::from_millis(150), || with_ctx(|c| full_repaint(&c.ui())));
                EventResult::Propagate
            }
            WindowEvent::Focused(false) => {
                // После потери фокуса проверяем, не перекрыло ли окно другое приложение (например, браузер).
                Timer::single_shot(Duration::from_millis(120), || with_ctx(|c| {
                    c.sync_window_hidden();
                }));
                EventResult::Propagate
            }
            WindowEvent::Resized(size) => {
                #[cfg(windows)]
                if size.width > 0 && size.height > 0 && !sys::is_maximized(_w) && !sys::is_minimized(_w) {
                    let is_mini = CTX.with(|c| c.borrow().as_ref().is_some_and(|c| c.ui().global::<App>().get_mini()));
                    if !is_mini {
                        let mut st = dpi_anchor_ev.borrow_mut();
                        let cooling = st.changed_at.is_some_and(|t| t.elapsed() < Duration::from_millis(450));
                        let winit_sf = _w.with_winit_window(|ww| ww.scale_factor() as f32).unwrap_or_else(|| sys::scale(_w)).max(0.5);
                        if !cooling && (winit_sf - _w.scale_factor()).abs() < 0.02 {
                            let (l, t, r, b) = sys::work_area(_w);
                            let max_w = (r - l).max(960) as f32 / winit_sf;
                            let max_h = (b - t).max(640) as f32 / winit_sf;
                            let lw = (size.width as f32 / winit_sf).clamp(960.0, max_w);
                            let lh = (size.height as f32 / winit_sf).clamp(640.0, max_h);
                            st.logical = Some((lw, lh));
                            st.last_sf = Some(winit_sf);
                        }
                    }
                }
                let non_empty = size.width > 0 && size.height > 0;
                if non_empty {
                    Timer::single_shot(Duration::ZERO, || with_ctx(|c| apply_ui_scale(&c.ui())));
                    with_ctx(|c| {
                        let t = Timer::default();
                        t.start(TimerMode::SingleShot, Duration::from_millis(150), || {
                            with_ctx(|c| rescale(&c.ui(), true));
                        });
                        c.st.borrow_mut().resize_rescale_timer = Some(t);
                    });
                }
                EventResult::Propagate
            }
            _ => EventResult::Propagate,
        }
    });

    let tick = Timer::default();
    tick.start(TimerMode::Repeated, Duration::from_millis(250), || {
        with_ctx(|c| c.sync_player());
        #[cfg(target_os = "linux")]
        crate::tray::refresh();
    });
    // Строки текста переключаются точнее, чем раз в 250 мс.
    let lyric_tick = Timer::default();
    lyric_tick.start(TimerMode::Repeated, Duration::from_millis(50), || {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            if !app.get_window_hidden() && app.get_fullscreen() && app.get_fs_mode() == 2 && app.get_playing() {
                c.update_lyric_current(c.player.state().position);
            }
        })
    });
    // Страховочный тик кинетики (основной рендер идёт по VSync на RedrawRequested до 240 Гц).
    let kinetic_tick = Timer::default();
    kinetic_tick.start(TimerMode::Repeated, Duration::from_millis(100), || {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            if !app.get_window_hidden() && app.get_fullscreen() && app.get_fs_mode() == 2 && app.get_lyrics_kinetic() && !app.get_motion() {
                c.update_kinetic();
            }
        })
    });

    // «Как в системе» следит за темой Windows и на ходу. На Linux её отдаёт портал через
    // gdbus, запускать его каждые пару секунд не стоит.
    #[cfg(windows)]
    let theme_tick = Timer::default();
    #[cfg(windows)]
    theme_tick.start(TimerMode::Repeated, Duration::from_secs(2), || {
        with_ctx(|c| {
            if c.st.borrow().cfg.theme != "system" {
                return;
            }
            let dark = !sys::system_light_theme();
            if c.st.borrow().dark == dark {
                return;
            }
            c.st.borrow_mut().dark = dark;
            let ui = c.ui();
            ui.global::<Theme>().set_dark(c.effective_dark(ui.global::<App>().get_page()));
            sync_titlebar(&ui);
        })
    });

    let weak = ui.as_weak();
    let pl = places.clone();
    app.on_window_resized(move || {
        let weak = weak.clone();
        let pl = pl.clone();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                apply_ui_scale(&ui);
                let w = ui.window();
                // Snap и восстановление через Win32 обходят состояние кнопки в Slint.
                #[cfg(windows)]
                ui.global::<App>().set_maximized(sys::is_maximized(w));
                if !window_maximized(w) && !w.is_minimized() && !ui.global::<App>().get_mini() {
                    pl.restored.set(Some(w.size()));
                }
            }
        });
    });

    if !start_hidden || !crate::platform::tray_active() {
        reveal(&ui);
    }
    // Отключаем Raw Input (`DeviceEvents::WhenFocused`): Slint не использует `DeviceEvent`,
    // но на Windows при активном окне высокочастотная мышь (1000+ Гц) засыпает очередь
    // некоалесцированными `WM_INPUT`, из-за чего голодают `WM_PAINT` и анимации.
    let _ = slint::winit_030::invoke_from_active_event_loop(|el| {
        el.listen_device_events(winit::event_loop::DeviceEvents::Never);
    });
    slint::run_event_loop_until_quit()?;
    crate::covers::flush();
    player.leave();
    save_places(&ui, &places);
    sys::cleanup();
    // Фоновые потоки (аудио, сеть, обложки) не ждём: иначе процесс может остаться
    // без окна и держать мьютекс, и следующий запуск молча закроется.
    std::process::exit(0)
}



#[cfg(test)]
#[test]
fn download_cancellation_belongs_to_the_selected_list() {
    let job = ListDownload { uid: "10".into(), list_key: "playlist:10:7".into(), stop: Arc::default(), done: 3, total: 4, active_id: None };
    assert_eq!(job.pct(), 75);
    // У плейлистов разных владельцев могут совпадать и название, и номер.
    assert!(job.stop_for("10", Some("playlist:20:7")).is_none());
    assert!(job.stop_for("10", Some("album:7")).is_none());
    assert!(job.stop_for("10", None).is_none());
    job.stop_for("10", Some("playlist:10:7")).unwrap().store(true, Ordering::Relaxed);
    assert!(job.stop.load(Ordering::Relaxed));

    // У «Мне нравится» ключ страницы одинаков для всех аккаунтов.
    let likes = ListDownload { list_key: ListDownload::key("10", "likes"), ..job };
    assert!(likes.stop_for("10", Some("playlist:10:3")).is_some());
    assert!(likes.stop_for("20", Some("likes")).is_none());
    assert!(likes.stop_for("10", Some("likes")).is_some());
}

const SHAKA_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none">
  <path d="M8.5 11.2 L4.6 7.3 C3.9 6.6 3.9 5.5 4.6 4.9 C5.3 4.2 6.3 4.2 7.0 4.9 L10.2 8.1 C10.6 7.1 12.1 7.2 12.4 8.2 C12.8 7.5 14.3 7.7 14.5 8.8 C15.0 8.2 16.3 8.7 16.4 9.7 L18.6 6.2 C19.1 5.4 20.1 5.2 20.9 5.7 C21.6 6.2 21.7 7.1 21.2 7.8 L17.8 14.8 C16.8 17.9 14.3 19.8 11.0 19.8 C7.5 19.8 5.2 17.4 5.2 14.1 C5.2 12.8 5.7 11.7 6.5 11.0" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M10.2 11.4 L10.2 13.6 M12.5 11.2 L12.5 13.4 M14.8 11.5 L14.8 13.6" stroke="#ffffff" stroke-width="1.6" stroke-linecap="round"/>
</svg>"##;

#[cfg(test)]
#[test]
fn vk_logo_svg_loads() {
    let img = slint::Image::load_from_svg_data(VK_LOGO_MARK_SVG.as_bytes()).expect("valid VK SVG");
    assert_eq!((img.size().width, img.size().height), (48, 48));
    let mix = slint::Image::load_from_svg_data(NAV_VK_MIX_SVG.as_bytes()).expect("valid VK Mix SVG");
    assert_eq!((mix.size().width, mix.size().height), (24, 24));
    let shaka = slint::Image::load_from_svg_data(SHAKA_SVG.as_bytes()).expect("valid Shaka SVG");
    assert_eq!((shaka.size().width, shaka.size().height), (24, 24));
}

#[cfg(test)]
#[test]
fn collection_header_distinguishes_its_playback_queue() {
    let mut list = ListData {
        kind: ListKind::Tracks, title: String::new(), covers: Vec::new(), tracks: Vec::new(),
        playlist: None, album: None, artist: None,
    };
    let dislikes = Ctx::list_id(&list, "dislikes");
    let episodes = Ctx::list_id(&list, "new-episodes");
    list.kind = ListKind::Likes;
    let likes = Ctx::list_id(&list, "likes");
    let vk_likes = Ctx::list_id(&list, "vk:likes");
    assert_ne!(dislikes, episodes);
    assert_ne!(dislikes, likes);
    assert_ne!(episodes, likes);
    assert_ne!(likes, vk_likes);
    assert_eq!(vk_likes, "vk:likes");
    assert_eq!(escape_html("A & <B> \"C\" 'D'"), "A &amp; &lt;B&gt; &quot;C&quot; &#39;D&#39;");
}
