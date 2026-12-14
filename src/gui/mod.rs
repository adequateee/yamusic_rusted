//! Окно на Slint: связывает интерфейс с плеером и данными.

slint::include_modules!();

mod album_about;
mod covers;
mod fullscreen;
mod keys;
mod menus;
mod modals;
mod nav;
mod pages;
mod player_ui;
mod playlist_cards;
mod scroll_memory;
mod shell;
mod state;
mod track_about;
mod track_card;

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
                let mut st = c.st.borrow_mut();
                st.cfg_save_timer = None;
                st.cfg.save();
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
            best: t.best,
            available: true,
            artist_names: ModelRc::from(Rc::new(VecModel::from(
                t.artist_list.iter().map(|a| SharedString::from(a.name.as_str())).collect::<Vec<_>>(),
            ))),
            shift: 0,
            num: 0,
            date: SharedString::new(),
            soon: false,
        }
    }


    /// Пользователь что-то включил: показать плеер и снять с паузы.
    fn start(self: &Rc<Self>) {
        self.st.borrow_mut().started = true;
        self.player.send(Cmd::Resume);
        self.st.borrow_mut().track_id = None;
        self.sync_player();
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
    let cfg = Config::load();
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
    crate::update::ENABLED.store(cfg.check_updates, Ordering::Relaxed);
    start_updates(&ui);

    crate::api::ALLOW_EXPLICIT.store(cfg.allow_explicit, Ordering::Relaxed);
    let player = Player::spawn(notifier());
    player.send(Cmd::Volume(cfg.volume));
    if cfg.log_volume {
        player.send(Cmd::Loudness(Loudness::Decibels));
    }
    player.send(Cmd::Crossfade(cfg.crossfade()));
    if let Some(t) = cfg.token.clone() {
        player.send(Cmd::Login(t));
    }

    let tracks = Rc::new(VecModel::<TrackItem>::default());
    let app = ui.global::<App>();
    app.set_tracks(ModelRc::from(tracks.clone()));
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
    yamusic_core::data::images::set_disk_cache(cfg.cover_disk_cache);
    app.set_cover_disk_cache(cfg.cover_disk_cache);
    keys::init(&app, &cfg.hotkeys);
    app.set_log_volume(cfg.log_volume);
    app.set_wave_motion(cfg.wave_motion);
    app.set_glass(cfg!(windows) && cfg.glass);
    app.set_glass_gradient(cfg.glass_gradient);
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
        st: RefCell::new(State {
            cfg,
            dark,
            uid: String::new(),
            started: false,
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
            chart: Vec::new(),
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
            lyric_target: -1,
            lyrics_wheel_timer: None,
            lyrics_mouse_timer: None,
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
        if on_vk_wave && (!started || (!st.playing && st.source != Source::VkMix)) {
            with_ctx(|c| c.vk_play_mix());
        } else if started {
            p.send(Cmd::PlayPause);
        } else {
            with_ctx(|c| c.start());
        }
    });
    let p = player.clone();
    app.on_next(move || p.send(Cmd::Next));
    let p = player.clone();
    app.on_prev(move || p.send(Cmd::Prev));
    app.on_seek(|seconds| with_ctx(|c| {
        if let Some(position) = c.player.seek(seconds) {
            c.ui().global::<App>().set_position(position);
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
        // В волне / VK Миксе повторять можно только трек, как у оригинала: «нет ↔ трек».
        let is_wave = s.source.station().is_some() || s.source == Source::VkMix;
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

    register_extra(&app);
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
            app.set_mini(true);
            app.set_audio_info_open(false);
            app.set_maximized(false);
            // KWin в ответ на set_maximized(false) присылает текущий размер и перебивает размер плашки.
            w.set_maximized(false);
            #[cfg(windows)]
            {
                sys::set_mini_mode(w, true);
                sys::set_glass(w, app.get_glass(), ui.global::<Theme>().get_dark());
            }
            // Slint обновит ограничения размера только на следующем кадре, а Windows без этого не даст ужать окно.
            w.with_winit_window(|ww| {
                if was_max {
                    ww.set_maximized(false);
                }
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
                sys::set_mini_mode(w, false);
                sys::set_glass(w, app.get_glass(), ui.global::<Theme>().get_dark());
            }
            w.with_winit_window(|ww| ww.set_min_inner_size(Some(LogicalSize::new(960.0, 640.0))));
            match pl.normal.take() {
                Some((pos, size, max)) => {
                    w.set_size(if max { pl.restored.get().unwrap_or(size) } else { size });
                    if let Some(pos) = pos {
                        w.set_position(pos);
                        // Оконный менеджер X11 может сдвинуть окно, пока применяет новый размер.
                        #[cfg(target_os = "linux")]
                        {
                            let weak = weak.clone();
                            Timer::single_shot(Duration::from_millis(150), move || {
                                let Some(ui) = weak.upgrade() else { return };
                                if !ui.global::<App>().get_mini() && window_pos(ui.window()) != Some(pos) {
                                    ui.window().set_position(pos);
                                }
                            });
                        }
                    }
                    if max {
                        w.set_maximized(true);
                        app.set_maximized(true);
                    }
                }
                None => w.set_size(slint::LogicalSize::new(1280.0, 800.0)),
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
        }
    });
    // Как у оригинала на Windows: пока играет трек, окно прячется в трей, иначе приложение закрывается.
    // На Linux трея пока нет, там закрытие всегда выход.
    #[cfg(windows)]
    {
        let weak = ui.as_weak();
        let p = player.clone();
        app.on_close(move || {
            if p.state().playing {
                if let Some(ui) = weak.upgrade() {
                    if sys::created(ui.window()) {
                        sys::hide(ui.window());
                        sys::trim_memory();
                        return;
                    }
                }
            }
            quit();
        });
        install_tray(&ui, &player);
        install_smtc(&ui, &player);
    }
    #[cfg(not(windows))]
    {
        app.on_close(quit);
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
                if !is_max && !is_mini {
                    let mut st = dpi_anchor_ev.borrow_mut();
                    let old_sf = _w.scale_factor().max(0.5);
                    let (lw, lh) = st.logical.unwrap_or_else(|| {
                        let s = _w.size();
                        ((s.width as f32 / old_sf).max(960.0), (s.height as f32 / old_sf).max(640.0))
                    });
                    st.logical = Some((lw, lh));
                    st.changed_at = Some(Instant::now());
                    let (l, t, r, b) = sys::work_area(_w);
                    let max_w = ((r - l).max(960)) as u32;
                    let max_h = ((b - t).max(640)) as u32;
                    let new_sf = *scale_factor as f32;
                    let pw = ((lw * new_sf).round() as u32).clamp(320, max_w);
                    let ph = ((lh * new_sf).round() as u32).clamp(88, max_h);
                    let _ = inner_size_writer.clone().request_inner_size(winit::dpi::PhysicalSize::new(pw, ph));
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
                        if !cooling {
                            let sf = sys::scale(_w).max(0.5);
                            let (l, t, r, b) = sys::work_area(_w);
                            let max_w = (r - l).max(960) as f32 / sf;
                            let max_h = (b - t).max(640) as f32 / sf;
                            let lw = (size.width as f32 / sf).clamp(960.0, max_w);
                            let lh = (size.height as f32 / sf).clamp(640.0, max_h);
                            st.logical = Some((lw, lh));
                        }
                    }
                }
                #[cfg(not(windows))]
                let _ = size;
                Timer::single_shot(Duration::from_millis(150), || with_ctx(|c| full_repaint(&c.ui())));
                EventResult::Propagate
            }
            _ => EventResult::Propagate,
        }
    });

    let tick = Timer::default();
    tick.start(TimerMode::Repeated, Duration::from_millis(250), || with_ctx(|c| c.sync_player()));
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

    if !start_hidden {
        reveal(&ui);
    }
    slint::run_event_loop_until_quit()?;
    crate::covers::flush();
    player.leave();
    save_places(&ui, &places);
    sys::cleanup();
    // Фоновые потоки (аудио, сеть, обложки) не ждём: иначе процесс может остаться
    // без окна и держать мьютекс, и следующий запуск молча закроется.
    std::process::exit(0)
}


/// Колбэки новых экранов: поиск, исполнитель, полноэкранный плеер, меню, настройки звука.
fn register_extra(app: &App) {
    app.on_open_fullscreen(|m| with_ctx(|c| c.open_fullscreen(m)));
    app.on_open_track_menu(|x, y| with_ctx(|c| c.open_track_menu(x, y)));
    app.on_open_vibe_menu(|x, y| with_ctx(|c| c.open_vibe_menu(x, y)));
    app.on_open_current_artists(|x, y| with_ctx(|c| c.open_current_artists(x, y)));
    app.on_open_list_menu(|x, y| with_ctx(|c| c.open_list_menu(x, y)));
    app.on_row_menu(|block, i, x, y| {
        with_ctx(|c| {
            if let Some(t) = c.row_track(&block, i.max(0) as usize) {
                c.open_menu_for(t, x, y, true);
            }
        })
    });
    app.on_list_pin(|| {
        with_ctx(|c| {
            if let Some(t) = c.list_target() {
                c.toggle_pin(t);
            }
        })
    });
    app.on_list_like(|| with_ctx(|c| c.list_like()));
    app.on_list_save_title(|t| with_ctx(|c| c.list_save("name", t.to_string())));
    app.on_list_save_desc(|t| with_ctx(|c| c.list_save("description", t.to_string())));
    app.on_list_change_cover(|| with_ctx(|c| c.list_change_cover()));
    app.on_list_upload(|| with_ctx(|c| c.list_upload()));
    app.on_list_remove_track(|i| with_ctx(|c| c.list_remove_track(i.max(0) as usize)));
    app.on_account_action(|id| with_ctx(|c| c.account_action(&id)));
    app.on_setting(|id| with_ctx(|c| c.setting(&id)));
    app.on_toast_reveal(|| with_ctx(|c| sys::reveal_file(&c.ui().global::<App>().get_toast_path())));
    app.on_toast_open(|collection| {
        with_ctx(|c| {
            if collection {
                c.navigate(Page::Collection, None, true);
            } else {
                let target = c.ui().global::<App>().get_toast_target().to_string();
                c.navigate(Page::List, Some(target), true);
            }
        })
    });
    app.on_open_grid(|block, title| {
        with_ctx(|c| {
            if matches!(block.as_str(), "label-releases" | "label-artists") {
                let key = {
                    let st = c.st.borrow();
                    let Some(id) = st.grid_key.as_deref().and_then(|key| key.strip_prefix("label:")) else { return };
                    format!("{block}:{id}")
                };
                let label = c.ui().global::<App>().get_grid_title();
                c.st.borrow_mut().grid_titles.insert(key.clone(), format!("{title} {label}"));
                c.navigate(Page::Grid, Some(key), true);
                return;
            }
            // Полки исполнителя запоминают его id: страница должна открываться и из истории.
            let key = match c.current_artist() {
                Some((id, _)) if block.starts_with("ar-") => format!("{block}:{id}"),
                _ => block.to_string(),
            };
            c.st.borrow_mut().grid_titles.insert(key.clone(), title.to_string());
            c.navigate(Page::Grid, Some(key), true);
        })
    });
    app.on_share_label(|| {
        with_ctx(|c| {
            let url = {
                let st = c.st.borrow();
                let Some(id) = st.grid_key.as_deref().and_then(|key| key.strip_prefix("label:")) else { return };
                format!("https://music.yandex.ru/label/{id}")
            };
            sys::copy_text(&url);
            c.toast("Ссылка скопирована");
        });
    });
    app.on_open_label_sort(|x, y| {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            let by_popularity = app.get_grid_label_popular();
            let mut popular = c.menu_entry("label-sort-popular", "По популярности", Image::default(), false);
            popular.checked = by_popularity;
            let mut date = c.menu_entry("label-sort-date", "По дате выхода", Image::default(), false);
            date.checked = !by_popularity;
            c.show_menu(vec![popular, date], x, y, true);
        });
    });
    app.on_select_grid_tab(|i| {
        with_ctx(|c| {
            c.st.borrow_mut().grid_tab = i.max(0) as usize;
            c.show_grid_tab();
        })
    });
    app.on_open_cover(|what| {
        with_ctx(|c| {
            let uri = match what.as_str() {
                "artist" => c.st.borrow().artist_shown.clone().and_then(|d| match &*d {
                    Data::Artist(a) => a.cover.clone(),
                    _ => None,
                }),
                _ => c.list().and_then(|d| match &*d {
                    Data::List(l) => l.covers.first().cloned(),
                    _ => None,
                }),
            };
            let Some(uri) = uri else { return };
            let ui = c.ui();
            let app = ui.global::<App>();
            app.set_cover_view(Image::default());
            app.set_cover_open(true);
            let size = c.size_for(600.0);
            let gen = {
                let mut st = c.st.borrow_mut();
                st.cover_view_gen = st.cover_view_gen.wrapping_add(1);
                st.cover_view_gen
            };
            let w = c.ui.clone();
            c.images.get(&crate::api::pic(&uri, size), size, move |img| {
                with_ctx(|c| {
                    if c.st.borrow().cover_view_gen == gen {
                        if let Some(ui) = w.upgrade() {
                            if ui.global::<App>().get_cover_open() {
                                ui.global::<App>().set_cover_view(img.clone());
                            }
                        }
                    }
                });
            });
        })
    });
    app.on_toggle_navbar(|| {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            let v = !app.get_nav_collapsed();
            app.set_nav_collapsed(v);
            let mut st = c.st.borrow_mut();
            st.cfg.navbar_collapsed = v;
            st.cfg.save();
        })
    });
    app.on_text_menu(|| with_ctx(|c| c.open_copy_menu(None)));
    app.on_image_menu(|image| with_ctx(|c| c.open_copy_menu(Some(image))));
    app.on_menu_action(|id| with_ctx(|c| c.menu_action(&id)));
    app.on_login_start(|| with_ctx(|c| c.login_start()));
    app.on_switch_source(|vk| with_ctx(|c| c.switch_source(vk)));
    app.on_vk_qr_start(|| with_ctx(|c| c.vk_qr_start()));
    app.on_vk_qr_submit_otp(|code| with_ctx(|c| c.vk_qr_submit_otp(code.to_string())));
    app.on_open_card_menu(|block, i, x, y| with_ctx(|c| c.open_card_menu(&block, i.max(0) as usize, x, y)));
    app.on_list_open_artist(|i| {
        with_ctx(|c| {
            let Some(data) = c.list() else { return };
            let Data::List(l) = &*data else { return };
            let artist = l.album.as_ref().and_then(|a| a.artist_list.get(i.max(0) as usize)).cloned();
            if let Some(a) = artist {
                c.open_artist(&a);
            }
        })
    });
    app.on_login_open(|| sys::open_url("https://ya.ru/device"));
    app.on_login_copy(|| {
        with_ctx(|c| {
            sys::copy_text(&c.ui().global::<App>().get_login_code());
            c.toast("Код скопирован");
        })
    });
    app.on_menu_playlist(|i| with_ctx(|c| c.menu_playlist(i.max(0) as usize)));
    app.on_menu_new_playlist(|| with_ctx(|c| c.menu_new_playlist()));
    app.on_jump_queue(|i| with_ctx(|c| c.player.send(Cmd::Jump(i.max(0) as usize))));
    app.on_open_current_album(|| {
        with_ctx(|c| {
            // Как у оригинала: страница альбома и справа карточка играющего трека (#188).
            let Some(t) = c.player.state().track else { return };
            if let Some(a) = t.album_id.clone() {
                c.ui().global::<App>().set_fullscreen(false);
                c.navigate(Page::List, Some(format!("album:{a}")), true);
                c.open_track_card(t);
            }
        })
    });
    app.on_open_current_artist(|i| {
        with_ctx(|c| {
            if let Some(a) = c.player.state().track.and_then(|t| t.artist_list.get(i.max(0) as usize).cloned()) {
                c.open_artist(&a);
            }
        })
    });
    app.on_seek_lyric(|i| {
        with_ctx(|c| {
            let t = c.st.borrow().lyrics.get(i.max(0) as usize).map(|l| l.from);
            if let Some(t) = t.filter(|t| *t >= 0.0) {
                c.player.send(Cmd::Seek(t + 0.01));
                c.st.borrow_mut().lyrics_wheel_timer = None;
                c.ui().global::<App>().set_lyrics_scrolled(false);
                c.update_lyric_current(t + 0.01);
            }
        })
    });
    app.on_lyrics_wheel(|| with_ctx(|c| c.lyrics_wheel()));
    app.on_lyrics_mouse(|| with_ctx(|c| c.lyrics_mouse()));

    app.on_search_edited(|text| {
        with_ctx(|c| {
            let text = text.to_string();
            if text.trim().is_empty() {
                c.st.borrow_mut().search_timer = None;
                c.search_now(String::new());
                return;
            }
            let t = Timer::default();
            t.start(TimerMode::SingleShot, Duration::from_millis(350), move || {
                with_ctx(|c| {
                    if c.ui().global::<App>().get_search_text().as_str() == text {
                        c.search_now(text.clone());
                    }
                });
            });
            c.st.borrow_mut().search_timer = Some(t);
        })
    });
    app.on_open_search_tracks(|| with_ctx(|c| c.navigate(Page::Search, Some(SEARCH_TRACK_KIND.into()), true)));
    app.on_open_suggest(|i| {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            if let Some(s) = app.get_search_suggest().row_data(i.max(0) as usize) {
                app.set_search_text(s.clone());
                c.search_now(s.to_string());
            }
        })
    });
    app.on_open_card(|block, i| with_ctx(|c| c.open_card(&block, i.max(0) as usize)));
    app.on_play_chart(|i| {
        with_ctx(|c| {
            let tracks = c.st.borrow().chart.clone();
            c.play_tracks(tracks, i.max(0) as usize, ListKind::Playlist, "414787002:1076", "Чарт");
        })
    });
    app.on_like_chart(|i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().chart.get(i.max(0) as usize).cloned() else { return };
            c.like(t);
        })
    });
    app.on_play_vk_section(|block, i| {
        with_ctx(|c| {
            let Some((title, tracks)) = c.st.borrow().vk_section_tracks.get(block.as_str()).cloned() else { return };
            c.play_tracks(tracks, i.max(0) as usize, ListKind::Tracks, block.as_str(), &title);
        })
    });
    app.on_like_vk_section(|block, i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().vk_section_tracks.get(block.as_str()).and_then(|(_, ts)| ts.get(i.max(0) as usize)).cloned() else { return };
            c.like(t);
        })
    });
    app.on_play_result(|i| {
        with_ctx(|c| {
            let tracks = c.st.borrow().results.clone();
            c.play_tracks(tracks, i.max(0) as usize, ListKind::Tracks, "search", "Поиск");
        })
    });
    app.on_like_result(|i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().results.get(i.max(0) as usize).cloned() else { return };
            c.like(t);
        })
    });

    app.on_artist_play(|| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            if c.ui().global::<App>().get_ar_source() {
                return c.player.send(Cmd::PlayPause);
            }
            if let Some(net) = c.st.borrow().net.clone() {
                net.play_artist(&c.player, &id, &name, None);
            }
            c.start();
        })
    });
    app.on_artist_play_track(|i| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            let Ok(i) = usize::try_from(i) else { return };
            let Some(track_id) = c.st.borrow().artist_tracks.get(i).map(|track| track.id.clone()) else { return };
            let state = c.player.state();
            if matches!(&state.source, Source::List { kind: ListKind::Artist, id: current, .. } if current == &id)
                && state.track.as_ref().is_some_and(|track| track.id == track_id) {
                return c.player.send(Cmd::PlayPause);
            }
            if let Some(net) = c.st.borrow().net.clone() {
                net.play_artist(&c.player, &id, &name, Some(track_id));
            }
            c.start();
        })
    });
    app.on_artist_like_track(|i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().artist_tracks.get(i.max(0) as usize).cloned() else { return };
            c.like(t);
        })
    });
    app.on_artist_like(|| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            let liked = !c.st.borrow().liked_artists.contains(&id);
            if liked {
                c.st.borrow_mut().liked_artists.insert(id.clone());
                if let Some(d) = c.st.borrow_mut().disliked_artists.as_mut() {
                    d.remove(&id);
                }
            } else {
                c.st.borrow_mut().liked_artists.remove(&id);
            }
            c.ui().global::<App>().set_ar_liked(liked);
            let Some(net) = c.st.borrow().net.clone() else { return };
            std::thread::spawn(move || {
                match net.api.like_entity(&net.uid, "artists", &id, !liked) {
                    Ok(()) if liked => net.say(format!("{name} в коллекции")),
                    Ok(()) => net.say(format!("{name} удалён из коллекции")),
                    Err(e) => net.say(format!("Не удалось сохранить: {e}")),
                }
            });
        })
    });
    app.on_artist_pin(|| {
        with_ctx(|c| {
            if let Some((id, _)) = c.current_artist() {
                c.toggle_pin(format!("artist:{id}"));
            }
        })
    });
    app.on_artist_familiar(|| {
        with_ctx(|c| {
            if let Some((id, _)) = c.current_artist() {
                c.navigate(Page::List, Some(format!("familiar:{id}")), true);
            }
        })
    });

    app.on_set_quality(|q| {
        with_ctx(|c| {
            c.st.borrow_mut().cfg.quality = q.clamp(0, 2) as u8;
            c.apply_eq();
        })
    });
    app.on_eq_toggle(|| {
        with_ctx(|c| {
            let on = !c.st.borrow().cfg.eq_on;
            c.st.borrow_mut().cfg.eq_on = on;
            c.apply_eq();
        })
    });
    app.on_eq_set_band(|i, v| {
        with_ctx(|c| {
            let gain = (v * 2.0).round() / 2.0;
            {
                let mut st = c.st.borrow_mut();
                let Some(g) = st.cfg.eq_gains.get_mut(i.max(0) as usize) else { return };
                if *g == gain {
                    return;
                }
                *g = gain;
                st.cfg.eq_preset = 0;
            }
            c.apply_eq();
        })
    });
    app.on_eq_set_preamp(|v| {
        with_ctx(|c| {
            let gain = (v * 20.0).round() / 20.0;
            if c.st.borrow().cfg.eq_preamp == gain {
                return;
            }
            c.st.borrow_mut().cfg.eq_preamp = gain;
            c.apply_eq();
        })
    });
    app.on_eq_select_preset(|i| {
        with_ctx(|c| {
            let i = (i.max(0) as usize).min(crate::eq::PRESETS.len() - 1);
            {
                let mut st = c.st.borrow_mut();
                st.cfg.eq_preset = i;
                if i > 0 {
                    st.cfg.eq_gains = crate::eq::PRESETS[i].1;
                    st.cfg.eq_preamp = 1.0;
                }
            }
            c.apply_eq();
        })
    });
    app.on_stems_download(|| with_ctx(|c| c.player.send(Cmd::StemsDownload)));
    app.on_stems_cancel(|| with_ctx(|c| c.player.send(Cmd::StemsCancel)));
    app.on_stems_extract(|| with_ctx(|c| c.player.send(Cmd::StemsExtract)));
    app.on_stems_set_bypass(|b| with_ctx(|c| c.player.send(Cmd::StemsSetBypass(b))));
    app.on_stems_set_gain(|i, v| {
        if i >= 0 {
            with_ctx(|c| c.player.send(Cmd::StemsSetGain(i as usize, v)));
        }
    });
    app.on_stems_toggle_mute(|i| {
        if i >= 0 {
            with_ctx(|c| c.player.send(Cmd::StemsToggleMute(i as usize)));
        }
    });
    app.on_stems_toggle_solo(|i| {
        if i >= 0 {
            with_ctx(|c| c.player.send(Cmd::StemsToggleSolo(i as usize)));
        }
    });
    app.on_stems_reset_mix(|| with_ctx(|c| c.player.send(Cmd::StemsResetMix)));
    app.on_stems_preset(|p| {
        use yamusic_core::audio::stem_types::StemPreset;
        let preset = match p {
            1 => StemPreset::Karaoke,
            2 => StemPreset::Acapella,
            3 => StemPreset::NoDrums,
            _ => StemPreset::All,
        };
        with_ctx(|c| c.player.send(Cmd::StemsPreset(preset)));
    });
    app.on_stems_export(|i| {
        with_ctx(|c| {
            let base_dir = music_dir(&c.st.borrow().cfg);
            let stem = (i >= 0).then_some(i as usize);
            c.player.send(Cmd::StemsExport {
                base_dir,
                stem,
                on_done: Box::new(move |res| {
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ctx(|c| match res {
                            Ok(path) => c.toast_saved(&path),
                            Err(e) => c.toast(format!("Не удалось сохранить стемы: {e}")),
                        });
                    });
                }),
            });
        })
    });
    app.on_open_wave_settings(|| with_ctx(|c| c.open_wave_settings()));
    app.on_tune_wave(|group, option| {
        with_ctx(|c| {
            let settings = {
                let mut st = c.st.borrow_mut();
                let Some(entry) = st.wave_tune.get_mut(group.max(0) as usize) else { return };
                entry.1 = (option.max(0) as usize).min(entry.0.options.len().saturating_sub(1));
                st.wave_tune
                    .iter()
                    .filter_map(|(g, chosen, _)| g.options.get(*chosen))
                    .filter(|o| !o.any)
                    .map(|o| o.seed.clone())
                    .collect()
            };
            c.show_wave_settings();
            c.st.borrow_mut().trailer = None;
            c.player.send(Cmd::TuneWave(settings));
            c.start();
        })
    });
    app.on_reset_wave(|| {
        with_ctx(|c| {
            c.st.borrow_mut().trailer = None;
            if c.ui().global::<App>().get_vk_mode() {
                c.vk_play_mix();
            } else {
                c.player.send(Cmd::Wave(Source::Wave));
                c.start();
            }
        })
    });
    app.on_open_wave_source(|| with_ctx(|c| c.open_wave_source()));
    app.on_row_open_track(|block, i| {
        with_ctx(|c| {
            if let Some(t) = c.row_track(&block, i.max(0) as usize) {
                c.open_track_card(t);
            }
        })
    });
    app.on_track_card_action(|action| with_ctx(|c| c.track_card_action(&action)));
    app.on_track_card_row(|i, like| with_ctx(|c| c.track_card_row(i.max(0) as usize, like)));
    app.on_track_card_menu(|x, y| {
        with_ctx(|c| {
            if let Some(t) = c.track_card_track() {
                c.open_menu_for(t, x, y, true);
            }
        })
    });
    app.on_row_open_album(|block, i| {
        with_ctx(|c| {
            let Some(t) = c.row_track(&block, i.max(0) as usize) else { return };
            if let Some(a) = t.album_id {
                c.navigate(Page::List, Some(format!("album:{a}")), true);
            }
        })
    });
    app.on_row_open_artist(|block, i, j| {
        with_ctx(|c| {
            let Some(t) = c.row_track(&block, i.max(0) as usize) else { return };
            if let Some(a) = t.artist_list.get(j.max(0) as usize) {
                c.open_artist(a);
            }
        })
    });
    app.on_list_trailer(|| {
        with_ctx(|c| {
            let Some(data) = c.list() else { return };
            let Data::List(l) = &*data else { return };
            let path = match (&l.playlist, &l.album) {
                (Some(p), _) => format!("users/{}/playlists/{}", p.uid, p.kind),
                (_, Some(a)) => format!("albums/{}", a.id),
                _ => return,
            };
            c.play_trailer(path);
        })
    });
    app.on_artist_trailer(|| {
        with_ctx(|c| {
            if let Some((id, _)) = c.current_artist() {
                c.play_trailer(format!("artists/{id}"));
            }
        })
    });
    app.on_list_download(|| {
        with_ctx(|c| {
            let Some(data) = c.list() else { return };
            let Data::List(l) = &*data else { return };
            let (folder, naming) = list_dir(l.album.as_ref().map(|a| a.artists.as_str()), &l.title);
            c.download_tracks(folder, naming, l.tracks.clone());
        })
    });
    app.set_eq_presets(ModelRc::from(Rc::new(VecModel::from(
        crate::eq::PRESETS.iter().map(|p| SharedString::from(p.0)).collect::<Vec<_>>(),
    ))));
    with_ctx(|c| c.apply_eq());
}


#[cfg(test)]
#[test]
fn download_cancellation_belongs_to_the_selected_list() {
    let job = ListDownload { uid: "10".into(), list_key: "playlist:10:7".into(), stop: Arc::default() };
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

#[cfg(test)]
#[test]
fn vk_logo_svg_loads() {
    let img = slint::Image::load_from_svg_data(VK_LOGO_MARK_SVG.as_bytes()).expect("valid VK SVG");
    assert_eq!((img.size().width, img.size().height), (48, 48));
    let mix = slint::Image::load_from_svg_data(NAV_VK_MIX_SVG.as_bytes()).expect("valid VK Mix SVG");
    assert_eq!((mix.size().width, mix.size().height), (24, 24));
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
