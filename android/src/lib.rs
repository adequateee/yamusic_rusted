//! Яндекс Музыка Rusted для Android. Общий с десктопом код (API, вход, плеер волны, VK, анализ) берётся
//! из ../src, здесь только окно, системные вызовы и фон «Моей волны».

pub use yamusic_core::api::{self, auth, client, history, landing, ynison};
pub use yamusic_core::audio::{ahead, analyze, decode, eq, fade, flac, output, stream};
pub use yamusic_core::config;
pub use yamusic_core::data::{assets, covers, net_store as net, palette, save, tags};
pub use yamusic_core::{player, update, vk_api, vk_auth};

mod blob;
mod download;
mod home;
mod images;
mod media;
mod mood;
mod now;
mod original;
mod pages;
mod profile;
mod sys;
mod vector;
mod wave_gl;

use api::{Api, Track};
use config::{log, Config};
use images::Images;
use player::{After, Cmd, ListKind, Player, Repeat, Source, Status};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

slint::include_modules!();

static UI: std::sync::OnceLock<slint::Weak<App>> = std::sync::OnceLock::new();
static LOGIN_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static IN_BACKGROUND: AtomicBool = AtomicBool::new(false);
static PLUS_WARNED: AtomicBool = AtomicBool::new(false);

/// Предупредить один раз за сессию, если нет подписки Яндекс Плюс.
pub(crate) fn warn_no_plus(s: &yamusic_core::player::Shared) {
    if s.status == Status::Ready && !s.has_plus && !PLUS_WARNED.swap(true, Ordering::Relaxed) {
        toast("Нет активной подписки Яндекс Плюс — сервер отдаёт рекламу вместо треков");
    }
}

/// Предупредить об отсутствии Плюса, только если сейчас играет Яндекс, а не VK.
pub(crate) fn warn_no_plus_if_yandex(s: &yamusic_core::player::Shared) {
    let is_vk = matches!(s.source, Source::VkMix | Source::MixedWave)
        || matches!(&s.source, Source::List { id, .. } if id.starts_with("vk:") || id.starts_with("vk-sec-"))
        || s.track.as_ref().is_some_and(|t| vk_api::is_vk_track(&t.id));
    if !is_vk {
        warn_no_plus(s);
    }
}

/// Короткое сообщение над мини-плеером, с любого потока.
pub fn toast(text: impl Into<String>) {
    let text = text.into();
    let Some(weak) = UI.get().cloned() else { return };
    let _ = slint::invoke_from_event_loop(move || {
        let Some(ui) = weak.upgrade() else { return };
        ui.global::<Now>().set_toast(text.as_str().into());
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_secs(3), move || {
            if let Some(ui) = weak.upgrade() {
                if ui.global::<Now>().get_toast() == text.as_str() {
                    ui.global::<Now>().set_toast("".into());
                }
            }
        });
    });
}

thread_local! {
    // Бюджет обложек как у «Лёгкого» режима десктопа: экран телефона меньше.
    static IMAGES: Images = Images::new();
    static CFG_CACHE: RefCell<Option<Config>> = const { RefCell::new(None) };
}

static CFG_WRITER: std::sync::OnceLock<std::sync::mpsc::Sender<Config>> = std::sync::OnceLock::new();

pub(crate) fn cfg_read() -> Config {
    CFG_CACHE.with(|c| {
        let mut slot = c.borrow_mut();
        slot.get_or_insert_with(Config::load).clone()
    })
}

pub(crate) fn cfg_update(f: impl FnOnce(&mut Config)) {
    let snapshot = CFG_CACHE.with(|c| {
        let mut slot = c.borrow_mut();
        let cfg = slot.get_or_insert_with(Config::load);
        f(cfg);
        cfg.clone()
    });
    let tx = CFG_WRITER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Config>();
        let _ = std::thread::Builder::new().name("cfg-writer".into()).spawn(move || {
            while let Ok(mut latest) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    latest = newer;
                }
                latest.save();
            }
        });
        tx
    });
    let _ = tx.send(snapshot);
}

/// Таймер сна: пауза в назначенное время или когда доиграет трек `after_track`.
#[derive(Default)]
struct SleepTimer {
    at: Option<Instant>,
    after_track: Option<String>,
}

#[no_mangle]
fn android_main(app: slint::android::AndroidApp) {
    // Slint ставит платформу раз на процесс: второе окно в живом процессе останется чёрным.
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        std::process::exit(0);
    }
    sys::init(&app);
    config::init(
        config::resolve_app_dir(&sys::config_base()),
        sys::cache_base().join("yamusic_rusted"),
        config::Secrets::noop(),
    );
    // cpal на Android сам берёт 44,1 кГц. Пока выход не на частоте микшера, sinc не запускается,
    // а систему слышно: она пересчитывает поток быстрым ресемплером.
    let rate = match sys::output_sample_rate() {
        Some(rate) => rate,
        None => {
            log("частота устройства не прочиталась, берём 48 кГц");
            48_000
        }
    };
    yamusic_core::audio::output::set_device_rate(rate);
    if let Err(e) = slint::android::init_with_event_listener(app, on_lifecycle) {
        log(format!("slint: {e}"));
        return;
    }
    if let Err(e) = run() {
        log(format!("окно: {e}"));
    }
}

/// При нехватке памяти сбрасываем кэш обложек, а на сворачивание только отдаём пустые страницы аллокатора.
fn on_lifecycle(event: &slint::android::android_activity::PollEvent<'_>) {
    use slint::android::android_activity::{MainEvent, PollEvent};
    match event {
        PollEvent::Main(MainEvent::LowMemory) => {
            IMAGES.with(|i| i.clear());
            pages::clear_cache();
            purge_allocator();
        }
        PollEvent::Main(MainEvent::Stop) => {
            IN_BACKGROUND.store(true, std::sync::atomic::Ordering::Relaxed);
            purge_allocator();
        }
        PollEvent::Main(MainEvent::Start | MainEvent::Resume { .. })
            if IN_BACKGROUND.swap(false, std::sync::atomic::Ordering::Relaxed) =>
        {
            if let Some(weak) = UI.get().cloned() {
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        ui.invoke_refresh();
                    }
                });
            }
        }
        _ => {}
    }
}

fn purge_allocator() {
    // M_PURGE_ALL у scudo, Android 12+. На старых версиях вызов просто ничего не делает.
    const M_PURGE_ALL: i32 = -104;
    unsafe extern "C" {
        fn mallopt(param: i32, value: i32) -> i32;
    }
    unsafe { mallopt(M_PURGE_ALL, 0) };
}

fn run() -> Result<(), slint::PlatformError> {
    original::register_system_fallbacks();
    let ui = App::new()?;
    let _ = UI.set(ui.as_weak());
    sys::prepare_keyboard();
    {
        let p = ui.global::<Pages>();
        p.on_show_keyboard(sys::show_keyboard);
        p.on_hide_keyboard(sys::hide_keyboard);
    }
    if let Some(top) = sys::status_bar_height() {
        ui.set_fallback_top(top);
        ui.global::<T>().set_top(top);
    }
    let shader = match original::Apk::open_installed() {
        Some(mut apk) => {
            original::register_fonts(&mut apk);
            // Иконки из APK выставляем синхронно; недостающие докачаем из веб-версии в фоне (без ANR).
            let mut missing = Vec::new();
            let icons = load_icons(|name| {
                if let Some(img) = apk.icon(name).and_then(|svg| slint::Image::load_from_svg_data(svg.as_bytes()).ok()) {
                    return Some(img);
                }
                if let Some(img) = own_icon(name) {
                    return Some(img);
                }
                missing.push(name.to_string());
                None
            });
            set_icons(&ui, icons);
            if !missing.is_empty() {
                load_web_assets_async(&ui, false, Some(missing));
            }
            original::wave_shader(&mut apk).unwrap_or_else(|| include_str!("wave.frag").to_string())
        }
        None => {
            log("Яндекс Музыка не установлена: шрифты и иконки с music.yandex.ru, волна своя");
            // Встроенные SVG выставляем сразу синхронно; сеть — в фоновом потоке, чтобы избежать ANR.
            set_icons(&ui, load_icons(own_icon));
            ui.global::<T>().set_display_font("YS Text".into());
            load_web_assets_async(&ui, true, None);
            // Свой фон: три мягких пятна из палитры настроения кружат над заголовком.
            // Комментарии в .frag только латиницей: часть драйверов GLSL ES не берёт остальное.
            include_str!("wave.frag").to_string()
        }
    };
    profile::load_pictures(&ui);

    let wave: Rc<RefCell<Option<wave_gl::Wave>>> = Default::default();
    install_wave(&ui, shader, wave.clone());

    let weak = ui.as_weak();
    let player = Player::spawn(std::sync::Arc::new(move || {
        media::changed();
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.invoke_refresh();
            }
        });
    }));

    let sleep: Rc<RefCell<SleepTimer>> = Default::default();
    let queue_cache: Rc<RefCell<Vec<String>>> = Default::default();
    let analysis_cache: AnalysisCache = Default::default();
    // Громкость на телефоне задают кнопки системы, своего ползунка у оригинала нет.
    player.send(Cmd::Volume(1.0));
    media::start(player.clone());
    profile::bind(&ui, &player);
    {
        let (weak, p, sleep_c, q_c, a_c) = (ui.as_weak(), player.clone(), sleep.clone(), queue_cache.clone(), analysis_cache.clone());
        ui.global::<Prof>().on_logout(move || {
            let Some(ui) = weak.upgrade() else { return };
            *sleep_c.borrow_mut() = SleepTimer::default();
            q_c.borrow_mut().clear();
            *a_c.borrow_mut() = None;
            logout(&ui, &p);
        });
    }
    let cfg = cfg_read();
    api::QUALITY.store(cfg.quality, std::sync::atomic::Ordering::Relaxed);
    ui.global::<Now>().set_quality(quality_index(cfg.quality));
    if let Some(token) = cfg.token {
        logged_in(&ui, &token, &player);
        player.send(Cmd::Login(token));
    } else if cfg.vk_token.is_some() {
        enter_vk_only(&ui, &player);
    } else {
        start_login(&ui, player.clone());
    }

    bind_player(&ui, &player, &sleep);
    {
        let (weak, pl) = (ui.as_weak(), player.clone());
        ui.global::<Now>().on_toggle_vk_mode(move || {
            let Some(ui) = weak.upgrade() else { return };
            let now = ui.global::<Now>();
            let next = !now.get_vk_mode();
            if !next && !ui.get_yandex_logged_in() {
                return_to_login(&ui, &pl);
                return;
            }
            now.set_vk_mode(next);
            pages::set_vk_mode(next);
            if next && !now.get_vk_logged_in() {
                ui.global::<Prof>().set_vk_login_open(true);
                profile::start_vk_qr(&ui, pl.clone());
            } else if ui.get_started() {
                let wave_mode = cfg_read().vk_wave_switch;
                if wave_mode < 2 {
                    let s = pl.state();
                    if next && s.source.station().is_some() {
                        if wave_mode == 1 {
                            pl.send(Cmd::VkMix);
                            pl.send(Cmd::Resume);
                        } else {
                            pl.send(Cmd::QueueWave(Source::VkMix));
                            toast("После этого трека заиграет VK Микс");
                        }
                    } else if !next && s.source == Source::VkMix {
                        if wave_mode == 1 {
                            pl.send(Cmd::Wave(Source::Wave));
                            pl.send(Cmd::Resume);
                        } else {
                            pl.send(Cmd::QueueWave(Source::Wave));
                            toast("После этого трека заиграет Моя волна");
                        }
                    }
                }
            }
            ui.invoke_refresh();
        });
    }
    {
        let (weak, pl) = (ui.as_weak(), player.clone());
        ui.global::<Now>().on_switch_wave_now(move || {
            let Some(ui) = weak.upgrade() else { return };
            let now = ui.global::<Now>();
            if now.get_vk_mode() {
                if !now.get_vk_logged_in() {
                    ui.global::<Prof>().set_vk_login_open(true);
                    profile::start_vk_qr(&ui, pl.clone());
                    return;
                }
                pl.send(Cmd::VkMix);
            } else {
                pl.send(Cmd::Wave(Source::Wave));
            }
            pl.send(Cmd::Resume);
        });
    }
    {
        let (weak, pl) = (ui.as_weak(), player.clone());
        ui.global::<Now>().on_open_vk_login(move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.global::<Prof>().set_vk_login_open(true);
            profile::start_vk_qr(&ui, pl.clone());
        });
    }
    {
        let (weak, pl) = (ui.as_weak(), player.clone());
        ui.global::<Now>().on_play_vk_mix(move || {
            let Some(ui) = weak.upgrade() else { return };
            if !ui.global::<Now>().get_vk_logged_in() {
                ui.global::<Prof>().set_vk_login_open(true);
                profile::start_vk_qr(&ui, pl.clone());
                return;
            }
            pl.send(Cmd::VkMix);
            pl.send(Cmd::Resume);
        });
    }
    {
        let p = player.clone();
        ui.on_play_wheel(move |i| {
            let Some(w) = home::wheel_item(i as usize) else { return };
            let source = match w.station() {
                Some(station) => Source::Seed { station, header: "Моя волна".into(), title: w.name },
                None => Source::Wave,
            };
            p.send(Cmd::Wave(source));
            p.send(Cmd::Resume);
        });
    }
    {
        let weak = ui.as_weak();
        let p = player.clone();
        ui.on_retry_login(move || {
            if let Some(ui) = weak.upgrade() {
                start_login(&ui, p.clone());
            }
        });
    }
    ui.on_open_login(|| sys::open_url("https://ya.ru/device"));

    // Плеер шлёт notify на каждое событие, а позиция трека меняется и без событий.
    let sync_cache = Rc::new(RefCell::new(SyncCache::default()));
    let refresh = {
        let weak = ui.as_weak();
        let player = player.clone();
        let wave = wave.clone();
        let queue = queue_cache.clone();
        let analysis = analysis_cache.clone();
        let sync_cache = sync_cache.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                if !IN_BACKGROUND.load(std::sync::atomic::Ordering::Relaxed) {
                    sync(&ui, &player, &wave, &queue, &analysis, &sync_cache);
                }
                tick_sleep(&ui, &player, &sleep);
            }
        }
    };
    ui.on_refresh(refresh.clone());
    ui.on_move_to_back(sys::move_task_to_back);
    ui.on_light_bars_changed(sys::set_light_bars);
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(200), refresh);

    let res = ui.run();
    crate::covers::flush();
    res
}

fn logged_in(ui: &App, token: &str, player: &Player) {
    LOGIN_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let api = Arc::new(Api::new(token));
    crate::covers::set_yandex_api(Some((*api).clone()));
    let images = IMAGES.with(|i| i.clone());
    home::start(ui, api.clone(), images.clone());
    pages::start(ui, Some(api.clone()), player.clone());
    now::start(ui, Some(api.clone()), images);
    profile::start(ui, api);
    profile::attach_vk_from_cfg(ui, player);
    ui.set_yandex_logged_in(true);
    ui.set_logged_in(true);
}

/// Вход в приложение только через VK Музыку (без аккаунта Яндекса).
pub(crate) fn enter_vk_only(ui: &App, player: &Player) {
    LOGIN_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    crate::covers::set_yandex_api(None);
    let images = IMAGES.with(|i| i.clone());
    home::clear(ui);
    pages::start(ui, None, player.clone());
    now::start(ui, None, images);
    ui.global::<Now>().set_vk_mode(true);
    pages::set_vk_mode(true);
    profile::attach_vk_from_cfg(ui, player);
    ui.set_yandex_logged_in(false);
    ui.set_logged_in(true);
}

/// Возврат на экран входа (например, после выхода из VK в VK-only режиме).
pub(crate) fn return_to_login(ui: &App, player: &Player) {
    ui.set_started(false);
    ui.set_yandex_logged_in(false);
    ui.global::<Now>().set_vk_mode(false);
    now::clear(ui);
    pages::clear(ui);
    home::clear(ui);
    profile::clear(ui);
    IMAGES.with(|i| i.clear());
    ui.set_tab(0);
    start_login(ui, player.clone());
}

fn logout(ui: &App, player: &Player) {
    PLUS_WARNED.store(false, Ordering::Relaxed);
    LOGIN_GEN.fetch_add(1, Ordering::SeqCst);
    crate::covers::set_yandex_api(None);
    player.send(Cmd::Logout);
    let mut token_to_revoke = None;
    cfg_update(|c| {
        token_to_revoke = c.token.clone();
        c.forget_token();
        c.forget_refresh();
        c.token_expires = None;
    });
    if let Some(token) = token_to_revoke {
        std::thread::spawn(move || {
            if let Err(e) = auth::revoke(&token) {
                log(format!("выход: токен не отозван: {e}"));
            }
        });
    }
    ui.set_started(false);
    ui.set_yandex_logged_in(false);
    ui.global::<Now>().set_vk_mode(false);
    now::clear(ui);
    pages::clear(ui);
    home::clear(ui);
    profile::clear(ui);
    IMAGES.with(|i| i.clear());
    ui.set_tab(0);
    start_login(ui, player.clone());
}

/// Кнопки плеера, шторок и плашки волны.
fn bind_player(ui: &App, player: &Player, sleep: &Rc<RefCell<SleepTimer>>) {
    let now = ui.global::<Now>();
    let p = player.clone();
    now.on_play_pause(move || {
        let s = p.state();
        if s.source == Source::VkMix && s.track.is_none() {
            p.send(Cmd::VkMix);
            p.send(Cmd::Resume);
        } else {
            p.send(Cmd::PlayPause);
        }
    });
    let p = player.clone();
    now.on_next(move || p.send(Cmd::Next));
    let p = player.clone();
    now.on_prev(move || p.send(Cmd::Prev));
    let p = player.clone();
    now.on_like(move || {
        if let Some(t) = p.state().track {
            p.send(Cmd::LikeTrack(t, None));
        }
    });
    let p = player.clone();
    now.on_dislike(move || p.send(Cmd::Dislike(None)));
    let p = player.clone();
    now.on_seek(move |f| {
        let s = p.state();
        if s.duration > 0.0 {
            p.send(Cmd::Seek(f * s.duration));
        }
    });
    let p = player.clone();
    now.on_toggle_repeat(move || {
        let next = match p.state().repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        p.send(Cmd::Repeat(next));
    });
    let p = player.clone();
    now.on_track_wave(move || {
        let Some(t) = p.state().track else { return };
        if vk_api::is_vk_track(&t.id) {
            p.send(Cmd::VkMix);
        } else {
            p.send(Cmd::Wave(Source::Seed { station: format!("track:{}", t.id), header: "Моя волна по треку".into(), title: t.title }));
        }
        p.send(Cmd::Resume);
    });
    let p = player.clone();
    now.on_share(move || {
        if let Some(t) = p.state().track {
            sys::share(&track_link(&t));
        }
    });
    let p = player.clone();
    now.on_download(move || {
        let s = p.state();
        let Some(t) = s.track.clone() else { return };
        let is_vk = vk_api::is_vk_track(&t.id);
        download::start(now::api(), now::vk(), std::path::Path::new(""), crate::save::Naming::Plain, vec![t]);
        if !is_vk {
            warn_no_plus(&s);
        }
    });
    let p = player.clone();
    now.on_trailer(move || {
        let (Some(t), Some(api)) = (p.state().track, now::api()) else { return };
        let Some(album) = t.album_id else { return };
        let p = p.clone();
        std::thread::spawn(move || match api.trailer(&format!("albums/{album}")) {
            Ok((title, tracks)) => p.send(Cmd::PlayList {
                source: Source::List { kind: ListKind::Album, id: album, title },
                tracks,
                start: 0,
                after: After::Wave(Source::Wave),
            }),
            Err(e) => log(format!("трейлер: {e}")),
        });
    });
    let p = player.clone();
    now.on_play_similar(move |i| {
        let tracks = now::similar();
        if (i as usize) < tracks.len() {
            p.send(Cmd::PlayList {
                source: Source::List { kind: ListKind::Tracks, id: String::new(), title: "Похожие треки".into() },
                tracks,
                start: i as usize,
                after: After::Wave(Source::Wave),
            });
        }
    });
    let p = player.clone();
    now.on_add_to_playlist(move |i| {
        let Some(t) = p.state().track else { return };
        if vk_api::is_vk_track(&t.id) {
            toast("Добавление треков VK в плейлисты Яндекса недоступно");
            return;
        }
        let (Some((uid, list)), Some(api)) = (now::playlist(i as usize), now::api()) else { return };
        std::thread::spawn(move || match api.add_to_playlist(&uid, &list.kind, &[t]) {
            Ok(()) => {
                toast(format!("Добавлено в «{}»", list.title));
                let _ = slint::invoke_from_event_loop(now::reload_playlists);
            }
            Err(e) => log(format!("добавить в плейлист: {e}")),
        });
    });
    now.on_like_artist(|i| now::toggle_artist_like(i as usize));
    let p = player.clone();
    now.on_open_artist(move |i| {
        if i < 0 {
            if let Some(t) = p.state().track {
                pages::open_artists(&t.artist_list, vk_api::is_vk_track(&t.id));
            }
        } else if let Some(id) = now::artist_id(i) {
            pages::open(&format!("artist:{id}"));
        } else if let Some(t) = p.state().track {
            pages::open_artists(&t.artist_list, vk_api::is_vk_track(&t.id));
        }
    });
    let p = player.clone();
    now.on_open_album(move || {
        if let Some(a) = p.state().track.and_then(|t| t.album_id) {
            pages::open(&format!("album:{a}"));
        }
    });
    let (p, weak) = (player.clone(), ui.as_weak());
    now.on_back_to_wave(move || {
        let vk = weak.upgrade().is_some_and(|ui| ui.global::<Now>().get_vk_mode() || !ui.get_yandex_logged_in());
        if vk {
            p.send(Cmd::VkMix);
        } else {
            p.send(Cmd::Wave(Source::Wave));
        }
        p.send(Cmd::Resume);
    });
    let p = player.clone();
    now.on_jump(move |i| p.send(Cmd::Jump(i as usize)));
    let weak = ui.as_weak();
    now.on_set_quality(move |i| {
        let q = [3, 0, 1, 2][i.clamp(0, 3) as usize];
        api::QUALITY.store(q, std::sync::atomic::Ordering::Relaxed);
        cfg_update(|c| c.quality = q);
        if let Some(ui) = weak.upgrade() {
            ui.global::<Now>().set_quality(i);
        }
    });
    let (s, p) = (sleep.clone(), player.clone());
    now.on_start_timer(move |minutes, end_of_track| {
        *s.borrow_mut() = if end_of_track {
            SleepTimer { at: None, after_track: p.state().track.map(|t| t.id) }
        } else {
            SleepTimer { at: Some(Instant::now() + Duration::from_secs(minutes.max(1) as u64 * 60)), after_track: None }
        };
    });
    let s = sleep.clone();
    now.on_stop_timer(move || *s.borrow_mut() = SleepTimer::default());
    now.on_load_devices(now::load_devices);
    let p = player.clone();
    now.on_select_device(move |i| {
        if i < 0 {
            p.send(Cmd::TransferDevice(
                None,
                Box::new(|res| match res {
                    Ok(()) => {
                        let _ = slint::invoke_from_event_loop(|| now::mark_active_device(None));
                    }
                    Err(e) => toast(format!("Не удалось переключить: {e}")),
                }),
            ));
            return;
        }
        let Some(dev) = now::device(i as usize) else { return };
        let (id, title) = (dev.id, dev.title);
        p.send(Cmd::TransferDevice(
            Some(id.clone()),
            Box::new(move |res| match res {
                Ok(()) => {
                    toast(format!("Воспроизведение переведено на «{title}»"));
                    let _ = slint::invoke_from_event_loop(move || now::mark_active_device(Some(&id)));
                }
                Err(e) => toast(format!("Не удалось переключить: {e}")),
            }),
        ));
    });
}

/// Качество из настроек → пункт шторки. «Автоматическое» хранится как 3, на десктопе его нет.
fn quality_index(q: u8) -> i32 {
    match q {
        3 => 0,
        0 => 1,
        1 => 2,
        _ => 3,
    }
}

pub(crate) fn track_link(t: &Track) -> String {
    yamusic_core::api::links::track_link(t)
}

fn tick_sleep(ui: &App, player: &Player, sleep: &Rc<RefCell<SleepTimer>>) {
    let mut t = sleep.borrow_mut();
    let s = player.state();
    let now = ui.global::<Now>();
    let left = match (&t.at, &t.after_track) {
        (Some(at), _) => at.saturating_duration_since(Instant::now()).as_secs_f32(),
        (None, Some(id)) if s.track.as_ref().is_some_and(|t| &t.id == id) => (s.duration - s.position).max(0.1),
        // Заиграл следующий трек: тот, на котором ставили таймер, доиграл.
        (None, Some(_)) => 0.0,
        (None, None) => {
            if now.get_timer_on() {
                now.set_timer_on(false);
            }
            return;
        }
    };
    if left <= 0.0 {
        player.send(Cmd::Pause);
        *t = SleepTimer::default();
    }
    now.set_timer_on(left > 0.0);
    now.set_timer_left(timer_text(left.ceil()).into());
}

fn timer_text(sec: f32) -> String {
    let s = sec.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

type AnalysisCache = Rc<RefCell<Option<(Option<crate::analyze::TrackAnalysis>, String)>>>;

#[derive(Default)]
struct SyncCache {
    track_id: Option<String>,
    playing: Option<bool>,
    loading: Option<bool>,
    liked: Option<bool>,
    progress: Option<f32>,
    pos_sec: Option<u64>,
    dur_sec: Option<u64>,
    lyric: Option<i32>,
    repeat: Option<i32>,
    source: Option<String>,
    pill: Option<String>,
    status: Option<String>,
    wave_switch: Option<(bool, String)>,
}

/// Состояние плеера → свойства окна и сцена волны.
fn sync(
    ui: &App,
    player: &Player,
    wave: &Rc<RefCell<Option<wave_gl::Wave>>>,
    queue: &Rc<RefCell<Vec<String>>>,
    analysis_cache: &AnalysisCache,
    cache: &Rc<RefCell<SyncCache>>,
) {
    let s = player.state();
    now::set_uid(&s.uid);
    now::track_changed(s.track.as_ref());
    let now = ui.global::<Now>();
    let mut c = cache.borrow_mut();

    let track_id = s.track.as_ref().map(|t| t.id.as_str()).unwrap_or("");
    let track_changed = c.track_id.as_deref() != Some(track_id);
    if track_changed {
        now.set_track_id(track_id.into());
        c.track_id = Some(track_id.to_string());
    }
    if c.playing != Some(s.playing) {
        now.set_playing(s.playing);
        c.playing = Some(s.playing);
    }
    if c.loading != Some(s.loading) {
        now.set_loading(s.loading);
        c.loading = Some(s.loading);
    }
    if s.playing {
        if !ui.get_started() {
            ui.set_started(true);
        }
        warn_no_plus_if_yandex(&s);
    }
    let liked = s.track.as_ref().is_some_and(|t| player.is_liked(&t.id));
    if c.liked != Some(liked) {
        now.set_liked(liked);
        c.liked = Some(liked);
    }
    let pos_sec = s.position.max(0.0) as u64;
    let dur_sec = s.duration.max(0.0) as u64;
    let progress = if s.duration > 0.0 { s.position / s.duration } else { 0.0 };
    if s.playing || s.loading || track_changed || c.pos_sec != Some(pos_sec) || c.dur_sec != Some(dur_sec) {
        if c.progress.is_none_or(|prev| (prev - progress).abs() > 0.0005 || (progress == 0.0 && prev != 0.0)) {
            now.set_progress(progress);
            c.progress = Some(progress);
        }
        if c.pos_sec != Some(pos_sec) {
            now.set_position_text(now::time(s.position).into());
            c.pos_sec = Some(pos_sec);
        }
        if s.duration > 0.0 && c.dur_sec != Some(dur_sec) {
            now.set_duration_text(now::time(s.duration).into());
            c.dur_sec = Some(dur_sec);
        }
        let lyric = now::lyric_at(s.position);
        if c.lyric != Some(lyric) {
            now.set_lyric(lyric);
            c.lyric = Some(lyric);
        }
    }
    let repeat = match s.repeat {
        Repeat::Off => 0,
        Repeat::All => 1,
        Repeat::One => 2,
    };
    if c.repeat != Some(repeat) {
        now.set_repeat(repeat);
        c.repeat = Some(repeat);
    }
    let list_fallback = |kind: ListKind| match kind {
        ListKind::Likes => "Мне нравится",
        ListKind::Playlist => "Плейлист",
        ListKind::Album => "Альбом",
        ListKind::Artist => "Исполнитель",
        ListKind::Tracks => "Очередь",
    };
    let source = match &s.source {
        Source::Wave => "Моя волна",
        Source::VkMix => "VK Микс",
        Source::MixedWave => "Микс волн",
        Source::Seed { header, .. } => header.as_str(),
        Source::List { kind, title, .. } if title.is_empty() => list_fallback(*kind),
        Source::List { title, .. } => title.as_str(),
    };
    if c.source.as_deref() != Some(source) {
        now.set_source(source.into());
        c.source = Some(source.to_string());
    }
    let pill = match &s.source {
        Source::Wave | Source::VkMix | Source::MixedWave => "",
        Source::Seed { title, .. } if !title.is_empty() => title.as_str(),
        Source::Seed { header, .. } => header.as_str(),
        Source::List { kind, title, .. } if title.is_empty() => list_fallback(*kind),
        Source::List { title, .. } => title.as_str(),
    };
    if c.pill.as_deref() != Some(pill) {
        now.set_pill(pill.into());
        c.pill = Some(pill.to_string());
    }
    let status = match &s.status {
        Status::LoggedOut => "",
        Status::Connecting => "Подключаемся…",
        Status::Ready if s.track.is_none() => {
            if s.source == Source::VkMix {
                "Загружаем VK Микс…"
            } else {
                "Загружаем волну…"
            }
        }
        Status::Ready => "",
        Status::Failed(e) => e.as_str(),
    };
    let status = s.error.as_ref().map(|(e, _)| e.as_str()).unwrap_or(status);
    if c.status.as_deref() != Some(status) {
        now.set_status(status.into());
        c.status = Some(status.to_string());
    }
    let has_track = ui.get_started() && s.track.is_some();
    let cur_is_vk = s.track.as_ref().is_some_and(|t| vk_api::is_vk_track(&t.id));
    let vk_mode = now.get_vk_mode();
    let (switch_needed, switch_label) = if !has_track {
        (false, "")
    } else if vk_mode {
        if !now.get_vk_logged_in() {
            (false, "")
        } else if s.source == Source::VkMix && !cur_is_vk {
            (true, "Включить VK Микс сейчас")
        } else if s.source != Source::VkMix {
            (true, "Перейти на VK Микс")
        } else {
            (false, "")
        }
    } else if !ui.get_yandex_logged_in() {
        (false, "")
    } else if s.source.station().is_some() && cur_is_vk {
        (true, "Включить Мою волну сейчас")
    } else if s.source == Source::VkMix || cur_is_vk {
        (true, "Перейти на Мою волну")
    } else {
        (false, "")
    };
    if c.wave_switch.as_ref().is_none_or(|(n, l)| *n != switch_needed || l != switch_label) {
        now.set_wave_switch_needed(switch_needed);
        now.set_wave_switch_label(switch_label.into());
        c.wave_switch = Some((switch_needed, switch_label.to_string()));
    }
    drop(c);

    let cur_analysis = if s.track.is_some() {
        (s.analysis.clone(), s.format.clone())
    } else {
        (None, String::new())
    };
    if analysis_cache.borrow().as_ref() != Some(&cur_analysis) {
        let (a, fmt) = &cur_analysis;
        let analyzing = a.as_ref().is_some_and(|x| x.analyzing);
        let bpm = a.as_ref().and_then(|x| x.bpm).map(i32::from).unwrap_or(0);
        let key_full = a.as_ref().map(|x| x.key_label()).unwrap_or_default();
        let detail = a.as_ref().map(|x| x.format_detail(fmt)).unwrap_or_else(|| fmt.clone());
        let mut badge = Vec::new();
        if !fmt.is_empty() {
            badge.push(fmt.clone());
        }
        if bpm > 0 {
            badge.push(format!("{bpm} BPM"));
        }
        if !key_full.is_empty() {
            let short = key_full
                .split('(')
                .nth(1)
                .and_then(|x| x.strip_suffix(')'))
                .unwrap_or(key_full.as_str());
            badge.push(short.to_string());
        }
        now.set_format_label(badge.join(" · ").into());
        now.set_audio_analyzing(analyzing);
        now.set_audio_format_detail(detail.into());
        now.set_audio_bpm(bpm);
        now.set_audio_key(key_full.into());
        now.set_audio_tonic(a.as_ref().and_then(|x| x.key_index).map(|i| i as i32).unwrap_or(-1));
        let chroma: Vec<f32> = a.as_ref().map(|x| x.chroma.to_vec()).unwrap_or_else(|| vec![0.0; 12]);
        now.set_audio_chroma(ModelRc::from(Rc::new(VecModel::from(chroma))));
        *analysis_cache.borrow_mut() = Some(cur_analysis);
    }

    let ids: Vec<String> = s.upcoming.iter().map(|t| t.id.clone()).collect();
    if *queue.borrow() != ids {
        set_queue(ui, &s.upcoming);
        *queue.borrow_mut() = ids;
    }
    if wave.borrow_mut().as_mut().is_some_and(|w| w.set_mood(s.track.as_ref().and_then(|t| t.mood))) {
        ui.window().request_redraw();
    }
}

fn set_queue(ui: &App, tracks: &[Track]) {
    let model = Rc::new(VecModel::from(tracks.iter().map(now::track_row).collect::<Vec<_>>()));
    let px = (52.0 * ui.window().scale_factor()).round() as u32;
    IMAGES.with(|images| {
        for (i, t) in tracks.iter().enumerate() {
            let Some(url) = crate::covers::track_url(t, px) else { continue };
            let m = model.clone();
            images.get(&url, px, move |img| {
                if let Some(mut row) = m.row_data(i) {
                    row.cover = img.clone();
                    m.set_row_data(i, row);
                }
            });
        }
    });
    ui.global::<Now>().set_queue(ModelRc::from(model));
}

/// Вход по коду: показать код, открыть ya.ru/device, ждать подтверждения в фоне.
fn start_login(ui: &App, player: Player) {
    let gen = LOGIN_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    ui.set_logged_in(false);
    ui.set_login_code("".into());
    ui.set_login_hint("Получаем код…".into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let alive = || LOGIN_GEN.load(std::sync::atomic::Ordering::SeqCst) == gen;
        let set = |code: String, hint: String| {
            let weak = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if LOGIN_GEN.load(std::sync::atomic::Ordering::SeqCst) != gen {
                    return;
                }
                if let Some(ui) = weak.upgrade() {
                    ui.set_login_code(code.into());
                    ui.set_login_hint(hint.into());
                }
            });
        };
        let code = match auth::device_code(env!("APP_NAME"), sys::hostname().as_deref()) {
            Ok(c) => c,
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
        set(code.user_code.clone(), "Откройте ya.ru/device и введите этот код. Можно на этом же телефоне.".into());
        let deadline = std::time::Instant::now() + Duration::from_secs(code.expires_in);
        while alive() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_secs(code.interval));
            if !alive() {
                return;
            }
            match auth::poll(&code.device_code) {
                auth::Poll::Pending => continue,
                auth::Poll::Failed(e) => {
                    if alive() {
                        set(String::new(), e);
                    }
                    return;
                }
                auth::Poll::Done(token) => {
                    if !alive() {
                        return;
                    }
                    let weak = weak.clone();
                    let player = player.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if LOGIN_GEN.load(std::sync::atomic::Ordering::SeqCst) != gen {
                            return;
                        }
                        cfg_update(|c| {
                            c.token = Some(token.access.clone());
                            c.refresh_token = token.refresh;
                            c.token_expires = token.expires_in.map(|s| config::now_secs() + s);
                        });
                        player.send(Cmd::Login(token.access.clone()));
                        if let Some(ui) = weak.upgrade() {
                            logged_in(&ui, &token.access, &player);
                        }
                    });
                    return;
                }
            }
        }
        if alive() {
            set(String::new(), "Код истёк. Нажмите «Получить новый код».".into());
        }
    });
}

fn set_icons(ui: &App, icons: Icons) {
    ui.set_icons(icons.clone());
    ui.global::<Now>().set_icons(icons);
}

fn own_icon(name: &str) -> Option<slint::Image> {
    let (_, svg) = OWN_ICONS.iter().find(|(android, _)| *android == name)?;
    slint::Image::load_from_svg_data(svg.as_bytes()).ok()
}

/// Скачивание шрифтов и спрайта иконок веб-версии в фоне: сеть не блокирует UI-поток (без ANR),
/// а регистрация шрифтов и сборка `slint::Image` идут уже в `invoke_from_event_loop`.
fn load_web_assets_async(ui: &App, load_fonts: bool, only_missing: Option<Vec<String>>) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let mut src = crate::assets::Source::open();
        let fonts: Vec<Vec<u8>> = if load_fonts {
            crate::assets::FONTS
                .iter()
                .filter_map(|name| src.read(&format!("app/fonts/{name}.woff")).and_then(|w| crate::assets::woff_to_sfnt(&w)))
                .collect()
        } else {
            Vec::new()
        };
        let sprite = crate::assets::Sprite::load(&mut src);
        if sprite.is_none() {
            log("спрайт иконок music.yandex.ru не скачался");
        }
        let _ = slint::invoke_from_event_loop(move || {
            if !fonts.is_empty() {
                use slint::fontique_012::fontique;
                let mut collection = slint::fontique_012::shared_collection();
                for sfnt in fonts {
                    collection.register_fonts(fontique::Blob::new(std::sync::Arc::new(sfnt)), None);
                }
            }
            let Some(ui) = weak.upgrade() else { return };
            let Some(sprite) = sprite else { return };
            match only_missing {
                None => set_icons(&ui, load_icons(|name| web_icon(&sprite, name))),
                Some(missing) => {
                    let mut icons = ui.get_icons();
                    for name in &missing {
                        if let Some(img) = web_icon(&sprite, name) {
                            set_icon_field(&mut icons, name, img);
                        }
                    }
                    set_icons(&ui, icons);
                }
            }
        });
    });
}

fn set_icon_field(icons: &mut Icons, name: &str, img: slint::Image) {
    match name {
        "ic_yandex_music_logo_ru" => icons.logo = img,
        "ic_search_24" => icons.search = img,
        "ic_play_32" => icons.play = img,
        "ic_pause_32" => icons.pause = img,
        "ic_like_unactive_24" => icons.like = img,
        "ic_like_active_24" => icons.liked = img,
        "ic_android_my_wibe" => icons.tab_wave = img,
        "ic_landing_default" => icons.tab_home = img,
        "ic_android_concerts_light_theme_default" => icons.tab_concerts = img,
        "ic_android_my_music_test_default" => icons.tab_collection = img,
        "ic_arrow_mid_down_24" => icons.chevron_down = img,
        "ui_kit_ic_list_24" => icons.queue = img,
        "ic_share_new_24" => icons.share = img,
        "ic_more_24" => icons.more = img,
        "ic_dislike_24" => icons.dislike = img,
        "ic_repeat_default_40" => icons.repeat = img,
        "ic_repeat_active_1_40" => icons.repeat_one = img,
        "ic_lyrics_default_40" => icons.lyrics = img,
        "ui_kit_ic_download_24" => icons.download = img,
        "ic_timer_24" => icons.timer = img,
        "ui_kit_ic_filter_24" => icons.sound = img,
        "ic_listeners_16" => icons.listeners = img,
        "ui_kit_ic_circle_attention_outline_16" => icons.explicit = img,
        "ui_kit_ic_add_24" => icons.add = img,
        "ui_kit_ic_full_screen_24" => icons.fullscreen = img,
        "ic_arrow_right_small" => icons.arrow_right = img,
        "ui_kit_ic_done_24" => icons.check = img,
        "ic_tracklyrics_24" => icons.text = img,
        "ic_trailer_24" => icons.trailer = img,
        "ui_kit_ic_play_24" => icons.play_small = img,
        "ic_chart_crown_20" => icons.chart = img,
        "ic_book_24" => icons.book = img,
        "ui_kit_ic_kids_24" => icons.kids = img,
        "ic_podcast_24" => icons.podcast = img,
        "ic_clip_24" => icons.clip = img,
        "ic_playlist_24" => icons.playlist = img,
        "ic_album_24" => icons.album = img,
        "ui_kit_ic_profile_24" => icons.profile = img,
        "ic_logout_24" => icons.logout = img,
        "ui_kit_ic_open_new_24" => icons.open = img,
        _ => {}
    }
}

/// Иконка по имени из оригинала: своя или из спрайта веб-версии.
fn web_icon(sprite: &crate::assets::Sprite, name: &str) -> Option<slint::Image> {
    if let Some((_, svg)) = OWN_ICONS.iter().find(|(android, _)| *android == name) {
        return slint::Image::load_from_svg_data(svg.as_bytes()).ok();
    }
    let id = WEB_ICONS.iter().find(|(android, _)| *android == name)?.1;
    let vars = std::collections::HashMap::from([
        ("--ym-logo-color-primary-back", "transparent"),
        ("--ym-logo-text-color", "#fff"),
        ("currentColor", "#fff"),
    ]);
    let svg = sprite.svg(id, &vars)?;
    slint::Image::load_from_svg_data(svg.as_bytes()).ok()
}

/// Иконки, для которых в спрайте веб-версии нет похожих.
const OWN_ICONS: &[(&str, &str)] = &[
    (
        "ui_kit_ic_profile_24",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="8" r="4"/><path d="M4.5 20c1.4-3.3 4.2-5 7.5-5s6.1 1.7 7.5 5"/></svg>"##,
    ),
    (
        "ic_logout_24",
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 4H6.5A2.5 2.5 0 0 0 4 6.5v11A2.5 2.5 0 0 0 6.5 20H10"/><path d="M15 8l4 4-4 4M19 12H9"/></svg>"##,
    ),
];

/// Иконки Android и ближайшие к ним символы спрайта веб-версии.
const WEB_ICONS: &[(&str, &str)] = &[
    ("ic_yandex_music_logo_ru", "musicLogoLeftRu"),
    ("ic_search_24", "search_xs"),
    ("ic_play_32", "play_m"),
    ("ic_pause_32", "pause_m"),
    ("ic_like_unactive_24", "like_xs"),
    ("ic_like_active_24", "liked_xs"),
    ("ic_android_my_wibe", "navigationMyVibe_xs"),
    ("ic_landing_default", "home_m"),
    ("ic_android_concerts_light_theme_default", "navigationConcerts_xs"),
    ("ic_android_my_music_test_default", "navigationCollection_xs"),
    ("ic_arrow_mid_down_24", "arrowDown_xs"),
    ("ui_kit_ic_list_24", "playQueue_xs"),
    ("ic_share_new_24", "share_m"),
    ("ic_more_24", "more_xs"),
    ("ic_dislike_24", "dislike_xs"),
    ("ic_repeat_default_40", "repeat_xs"),
    ("ic_repeat_active_1_40", "repeat_one_xs"),
    ("ic_lyrics_default_40", "syncLyrics_m"),
    ("ui_kit_ic_download_24", "download_xxs"),
    ("ic_timer_24", "history_m"),
    ("ui_kit_ic_filter_24", "filter_xs"),
    ("ic_listeners_16", "users_xxxs"),
    ("ui_kit_ic_circle_attention_outline_16", "info_xxs"),
    ("ui_kit_ic_add_24", "add_xxs"),
    ("ui_kit_ic_full_screen_24", "fullscreen_xs"),
    ("ic_arrow_right_small", "arrowRight_xxs"),
    ("ui_kit_ic_done_24", "check_xs"),
    ("ic_tracklyrics_24", "lyrics_xxs"),
    ("ic_trailer_24", "trailer_xs"),
    ("ui_kit_ic_play_24", "play_xs"),
    ("ic_chart_crown_20", "crown_xxs"),
    ("ic_book_24", "note_xs"),
    ("ui_kit_ic_kids_24", "kids_m"),
    ("ic_podcast_24", "podcasts_xxs"),
    ("ic_clip_24", "clip_xxs"),
    ("ic_playlist_24", "playlist_xs"),
    ("ic_album_24", "album_xs"),
    ("ui_kit_ic_open_new_24", "link_xxs"),
];

fn load_icons(mut icon: impl FnMut(&str) -> Option<slint::Image>) -> Icons {
    let mut icon = |name: &str| icon(name).unwrap_or_default();
    Icons {
        logo: icon("ic_yandex_music_logo_ru"),
        search: icon("ic_search_24"),
        play: icon("ic_play_32"),
        pause: icon("ic_pause_32"),
        like: icon("ic_like_unactive_24"),
        liked: icon("ic_like_active_24"),
        tab_wave: icon("ic_android_my_wibe"),
        tab_home: icon("ic_landing_default"),
        tab_concerts: icon("ic_android_concerts_light_theme_default"),
        tab_collection: icon("ic_android_my_music_test_default"),
        chevron_down: icon("ic_arrow_mid_down_24"),
        queue: icon("ui_kit_ic_list_24"),
        share: icon("ic_share_new_24"),
        more: icon("ic_more_24"),
        dislike: icon("ic_dislike_24"),
        repeat: icon("ic_repeat_default_40"),
        repeat_one: icon("ic_repeat_active_1_40"),
        lyrics: icon("ic_lyrics_default_40"),
        download: icon("ui_kit_ic_download_24"),
        timer: icon("ic_timer_24"),
        sound: icon("ui_kit_ic_filter_24"),
        listeners: icon("ic_listeners_16"),
        explicit: icon("ui_kit_ic_circle_attention_outline_16"),
        add: icon("ui_kit_ic_add_24"),
        fullscreen: icon("ui_kit_ic_full_screen_24"),
        arrow_right: icon("ic_arrow_right_small"),
        check: icon("ui_kit_ic_done_24"),
        text: icon("ic_tracklyrics_24"),
        trailer: icon("ic_trailer_24"),
        play_small: icon("ui_kit_ic_play_24"),
        chart: icon("ic_chart_crown_20"),
        book: icon("ic_book_24"),
        kids: icon("ui_kit_ic_kids_24"),
        podcast: icon("ic_podcast_24"),
        clip: icon("ic_clip_24"),
        playlist: icon("ic_playlist_24"),
        album: icon("ic_album_24"),
        profile: icon("ui_kit_ic_profile_24"),
        logout: icon("ic_logout_24"),
        open: icon("ui_kit_ic_open_new_24"),
        vk_logo: slint::Image::load_from_svg_data(VK_LOGO_MARK_SVG.as_bytes()).unwrap_or_default(),
        vk_mix: slint::Image::load_from_svg_data(NAV_VK_MIX_SVG.as_bytes()).unwrap_or_default(),
    }
}

const VK_LOGO_MARK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">
  <defs>
    <linearGradient id="vk-bg" x1="0" y1="0" x2="48" y2="48" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#0077ff"/>
      <stop offset="100%" stop-color="#2756ff"/>
    </linearGradient>
    <linearGradient id="vk-wave" x1="0" y1="14" x2="48" y2="48" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#7c3aed"/>
      <stop offset="50%" stop-color="#e040fb"/>
      <stop offset="100%" stop-color="#ff3d9a"/>
    </linearGradient>
    <clipPath id="vk-sq">
      <rect x="0" y="0" width="48" height="48" rx="12"/>
    </clipPath>
  </defs>
  <g clip-path="url(#vk-sq)">
    <rect x="0" y="0" width="48" height="48" fill="url(#vk-bg)"/>
    <path d="M0 24 C10 26 16 12 28 11 C38 10 42 15 48 13 L48 48 L0 48 Z" fill="url(#vk-wave)"/>
    <rect x="9.2" y="24.3" width="3.6" height="4.4" rx="1.8" fill="#ffffff"/>
    <rect x="15.7" y="20.0" width="3.6" height="13.0" rx="1.8" fill="#ffffff"/>
    <rect x="22.2" y="16.0" width="3.6" height="21.0" rx="1.8" fill="#ffffff"/>
    <rect x="28.7" y="12.0" width="3.6" height="29.0" rx="1.8" fill="#ffffff"/>
    <rect x="35.2" y="18.0" width="3.6" height="17.0" rx="1.8" fill="#ffffff"/>
  </g>
</svg>"##;

const NAV_VK_MIX_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <path fill="#ffffff" fill-rule="evenodd" d="M7.5 2.5 H16.5 A5 5 0 0 1 21.5 7.5 V16.5 A5 5 0 0 1 16.5 21.5 H7.5 A5 5 0 0 1 2.5 16.5 V7.5 A5 5 0 0 1 7.5 2.5 Z M5.3 10.8 A0.9 0.9 0 0 1 7.1 10.8 V13.2 A0.9 0.9 0 0 1 5.3 13.2 Z M8.2 8.9 A0.9 0.9 0 0 1 10.0 8.9 V15.1 A0.9 0.9 0 0 1 8.2 15.1 Z M11.1 7.0 A0.9 0.9 0 0 1 12.9 7.0 V17.0 A0.9 0.9 0 0 1 11.1 17.0 Z M14.0 5.5 A0.9 0.9 0 0 1 15.8 5.5 V18.5 A0.9 0.9 0 0 1 14.0 18.5 Z M16.9 8.3 A0.9 0.9 0 0 1 18.7 8.3 V15.7 A0.9 0.9 0 0 1 16.9 15.7 Z"/>
</svg>"##;

/// Шейдер волны рисуется перед интерфейсом в каждом кадре, пока окно на экране.
fn install_wave(ui: &App, fragment: String, wave: Rc<RefCell<Option<wave_gl::Wave>>>) {
    let weak = ui.as_weak();
    let res = ui.window().set_rendering_notifier(move |state, api| match state {
        slint::RenderingState::RenderingSetup => {
            let slint::GraphicsAPI::NativeOpenGL { get_proc_address } = api else {
                log("волна: рендерер не на OpenGL");
                return;
            };
            // SAFETY: Slint вызывает колбэк с текущим контекстом GL своего окна.
            let gl = unsafe { glow::Context::from_loader_function_cstr(|name| get_proc_address(name)) };
            let fns = unsafe { wave_gl::Attrib0Fns::load(|name| get_proc_address(name)) };
            let fallback = include_str!("wave.frag");
            match unsafe { wave_gl::Wave::new(gl, fns, &fragment) } {
                Ok(w) => *wave.borrow_mut() = Some(w),
                Err(err) => {
                    let (gl, e) = *err;
                    log(format!("волна: {e}"));
                    if fragment != fallback {
                        match unsafe { wave_gl::Wave::new(gl, fns, fallback) } {
                            Ok(w) => *wave.borrow_mut() = Some(w),
                            Err(err2) => log(format!("волна (fallback): {}", err2.1)),
                        }
                    }
                }
            }
        }
        slint::RenderingState::BeforeRendering => {
            let Some(ui) = weak.upgrade() else { return };
            if !ui.get_wave_visible() {
                return;
            }
            if let Some(w) = wave.borrow_mut().as_mut() {
                let size = ui.window().size();
                let shift = (ui.get_wave_shift() * ui.window().scale_factor()).round() as i32;
                let motion = if ui.get_wave_moving() { wave_gl::Motion::Moving } else { wave_gl::Motion::Still };
                unsafe { w.draw(size.width, size.height, shift, motion) };
                if w.animating() || motion == wave_gl::Motion::Moving {
                    ui.window().request_redraw();
                }
            }
        }
        slint::RenderingState::RenderingTeardown => *wave.borrow_mut() = None,
        _ => {}
    });
    if let Err(e) = res {
        log(format!("волна: {e:?}"));
    }
}
