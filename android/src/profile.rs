//! Профиль и настройки.

use crate::api::{self, Api};
use crate::config::log;
use crate::player::{Cmd, Player};
use crate::vk_api::VkApi;
use crate::vk_auth::{qr_poll, qr_start, qr_svg, qr_validate_otp, QrPoll, QrSession, VkToken};
use crate::{eq, original, sys, update, App, Now, Prof, T};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedPixelBuffer, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SUPPORT_CHAT: &str =
    "https://yandex.ru/chat?context=%7B%22entrypoint%22%3A%22web_desktop%22%7D#/user/ee219503-b69b-9484-405b-6877a510e13c";

static VK_QR_GEN: AtomicU64 = AtomicU64::new(0);
static VK_ATTACH_GEN: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static API: RefCell<Option<Arc<Api>>> = const { RefCell::new(None) };
    static RELEASE_PAGE: RefCell<String> = const { RefCell::new(String::new()) };
    static VK_QR_SESSION: RefCell<Option<QrSession>> = const { RefCell::new(None) };
    static EQ_SAVE_TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    static EQ_PREAMP: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

fn read_ui_gains(ui: &App) -> [f32; 10] {
    let model = ui.global::<Prof>().get_eq_gains();
    let mut gains = [0.0f32; 10];
    for (idx, slot) in gains.iter_mut().enumerate() {
        *slot = model.row_data(idx).unwrap_or(0.0);
    }
    gains
}

/// Картинки тем из APK оригинала.
pub fn load_pictures(ui: &App) {
    let Some(mut apk) = original::Apk::open_density_split() else {
        log("сплит с картинками оригинала не найден");
        return;
    };
    let mut picture = |name: &str| {
        let img = image::load_from_memory(&apk.raster(name)?).ok()?.into_rgba8();
        Some(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(img.as_raw(), img.width(), img.height())))
    };
    let p = ui.global::<Prof>();
    p.set_theme_system(picture("system_theme").unwrap_or_default());
    p.set_theme_light(picture("light_theme").unwrap_or_default());
    p.set_theme_dark(picture("dark_theme").unwrap_or_default());
}

/// Настройки из config.json в интерфейс и плеер, кнопки экранов настроек.
pub fn bind(ui: &App, player: &Player) {
    let c = crate::cfg_read();
    let p = ui.global::<Prof>();
    p.set_theme(match c.theme.as_str() {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    });
    apply_theme(ui);
    p.set_kids(!c.allow_explicit);
    p.set_to_end(c.add_to_end);
    p.set_wave_motion(c.wave_motion);
    p.set_crossfade(c.crossfade_secs > 0);
    p.set_updates(c.check_updates);
    p.set_vk_cover_lookup(c.vk_cover_lookup);
    crate::covers::set_enabled(c.vk_cover_lookup);
    p.set_vk_wave_switch(c.vk_wave_switch.min(2) as i32);
    p.set_show_wave_switch_btn(c.show_wave_switch_btn);
    ui.global::<Now>().set_show_wave_switch_btn(c.show_wave_switch_btn);
    p.set_cover_disk_cache(c.cover_disk_cache);
    yamusic_core::data::images::set_disk_cache(c.cover_disk_cache);
    p.set_eq_on(c.eq_on);
    p.set_eq_preset(c.eq_preset.min(eq::PRESETS.len() - 1) as i32);
    p.set_eq_gains(gains_model(&c.eq_gains));
    let names: Vec<SharedString> = eq::PRESETS.iter().map(|(n, _)| (*n).into()).collect();
    p.set_eq_presets(ModelRc::from(Rc::new(VecModel::from(names))));
    p.set_version(env!("CARGO_PKG_VERSION").into());
    api::ALLOW_EXPLICIT.store(c.allow_explicit, Relaxed);
    api::ADD_TO_END.store(c.add_to_end, Relaxed);
    player.send(Cmd::AllowExplicit(c.allow_explicit));
    player.send(Cmd::Crossfade(c.crossfade()));
    EQ_PREAMP.with(|p| p.set(c.eq_preamp));
    player.eq.set(c.eq_on, c.eq_preamp, &c.eq_gains);
    if c.check_updates {
        check_updates(ui);
    }

    let weak = ui.as_weak();
    let pl = player.clone();
    p.on_changed(move || {
        let Some(ui) = weak.upgrade() else { return };
        let p = ui.global::<Prof>();
        let mut should_check_updates = false;
        crate::cfg_update(|c| {
            c.theme = ["system", "light", "dark"][p.get_theme().clamp(0, 2) as usize].into();
            let allow = !p.get_kids();
            if allow != c.allow_explicit {
                api::ALLOW_EXPLICIT.store(allow, Relaxed);
                pl.send(Cmd::AllowExplicit(allow));
            }
            c.allow_explicit = allow;
            c.add_to_end = p.get_to_end();
            c.wave_motion = p.get_wave_motion();
            let crossfade = if p.get_crossfade() { c.crossfade_len() } else { 0 };
            if crossfade != c.crossfade_secs {
                c.crossfade_secs = crossfade;
                pl.send(Cmd::Crossfade(c.crossfade()));
            }
            api::ADD_TO_END.store(c.add_to_end, Relaxed);
            if p.get_updates() && !c.check_updates {
                should_check_updates = true;
            }
            c.check_updates = p.get_updates();
            if p.get_vk_cover_lookup() != c.vk_cover_lookup {
                c.vk_cover_lookup = p.get_vk_cover_lookup();
                crate::covers::set_enabled(c.vk_cover_lookup);
            }
            c.vk_wave_switch = p.get_vk_wave_switch().clamp(0, 2) as u8;
            c.show_wave_switch_btn = p.get_show_wave_switch_btn();
            if p.get_cover_disk_cache() != c.cover_disk_cache {
                c.cover_disk_cache = p.get_cover_disk_cache();
                yamusic_core::data::images::set_disk_cache(c.cover_disk_cache);
                if !c.cover_disk_cache {
                    yamusic_core::data::images::clear_disk_cache();
                }
            }
        });
        ui.global::<Now>().set_show_wave_switch_btn(p.get_show_wave_switch_btn());
        apply_theme(&ui);
        if should_check_updates {
            check_updates(&ui);
        }
    });

    let weak = ui.as_weak();
    p.on_less_ai_changed(move || {
        let Some(ui) = weak.upgrade() else { return };
        let on = ui.global::<Prof>().get_less_ai();
        api::LESS_AI.store(on, Relaxed);
        let Some(api) = API.with(|a| a.borrow().clone()) else { return };
        std::thread::spawn(move || {
            if let Err(e) = api.set_account_setting("aiContentReductionEnabled", if on { "true" } else { "false" }) {
                log(format!("меньше ИИ: {e}"));
            }
        });
    });

    let (weak, pl) = (ui.as_weak(), player.clone());
    p.on_eq_changed(move || {
        EQ_SAVE_TIMER.with(|t| *t.borrow_mut() = None);
        let Some(ui) = weak.upgrade() else { return };
        let eq_on = ui.global::<Prof>().get_eq_on();
        let eq_gains = read_ui_gains(&ui);
        let eq_preset = ui.global::<Prof>().get_eq_preset().max(0) as usize;
        crate::cfg_update(|c| {
            c.eq_on = eq_on;
            c.eq_gains = eq_gains;
            c.eq_preset = eq_preset;
            EQ_PREAMP.with(|p| p.set(c.eq_preamp));
            pl.eq.set(c.eq_on, c.eq_preamp, &c.eq_gains);
        });
    });

    let (weak, pl) = (ui.as_weak(), player.clone());
    p.on_eq_band(move |i, v| {
        let Some(ui) = weak.upgrade() else { return };
        let idx = i.max(0) as usize;
        if idx >= 10 {
            return;
        }
        let gain = (v * 2.0).round() / 2.0;
        let p = ui.global::<Prof>();
        if p.get_eq_gains().row_data(idx) == Some(gain) && p.get_eq_preset() == 0 {
            return;
        }
        p.get_eq_gains().set_row_data(idx, gain);
        p.set_eq_preset(0);
        let gains = read_ui_gains(&ui);
        let preamp = EQ_PREAMP.with(|p| p.get());
        pl.eq.set(p.get_eq_on(), preamp, &gains);
        // Отложенная запись в config.json, чтобы не переписывать файл на каждом пикселе свайпа.
        let w = weak.clone();
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::SingleShot, Duration::from_millis(300), move || {
            let Some(ui) = w.upgrade() else { return };
            let eq_on = ui.global::<Prof>().get_eq_on();
            let eq_gains = read_ui_gains(&ui);
            let eq_preset = ui.global::<Prof>().get_eq_preset().max(0) as usize;
            crate::cfg_update(|c| {
                c.eq_on = eq_on;
                c.eq_gains = eq_gains;
                c.eq_preset = eq_preset;
            });
        });
        EQ_SAVE_TIMER.with(|t| *t.borrow_mut() = Some(timer));
    });

    let (weak, pl) = (ui.as_weak(), player.clone());
    p.on_eq_pick(move |i| {
        EQ_SAVE_TIMER.with(|t| *t.borrow_mut() = None);
        let Some(ui) = weak.upgrade() else { return };
        let i = (i.max(0) as usize).min(eq::PRESETS.len() - 1);
        let ui_gains = read_ui_gains(&ui);
        let mut final_gains = ui_gains;
        crate::cfg_update(|c| {
            c.eq_preset = i;
            // «Своя настройка» оставляет то, что накручено руками.
            if i > 0 {
                c.eq_gains = eq::PRESETS[i].1;
            } else {
                c.eq_gains = ui_gains;
            }
            final_gains = c.eq_gains;
            EQ_PREAMP.with(|p| p.set(c.eq_preamp));
            pl.eq.set(c.eq_on, c.eq_preamp, &c.eq_gains);
        });
        let p = ui.global::<Prof>();
        p.set_eq_preset(i as i32);
        p.set_eq_gains(gains_model(&final_gains));
    });

    p.on_link(|id| {
        let url = match id.as_str() {
            "plus" => "https://plus.yandex.ru/my".to_string(),
            "support" => SUPPORT_CHAT.into(),
            "account" => "https://id.yandex.ru/personal".into(),
            "help" => "https://yandex.ru/support/music-app-android/".into(),
            "terms" => "https://yandex.ru/legal/music_mobile_agreement/".into(),
            "privacy" => "https://yandex.ru/legal/confidential/".into(),
            "recommendations" => "https://music.yandex.ru/legal/recommendations/ru/#music".into(),
            "components" => env!("CARGO_PKG_REPOSITORY").into(),
            "update" => RELEASE_PAGE.with(|r| r.borrow().clone()),
            _ => return,
        };
        if !url.is_empty() {
            sys::open_url(&url);
        }
    });

    {
        let (weak, pl) = (ui.as_weak(), player.clone());
        p.on_vk_qr_start(move || {
            if let Some(ui) = weak.upgrade() {
                start_vk_qr(&ui, pl.clone());
            }
        });
    }
    p.on_vk_qr_cancel(|| {
        VK_QR_GEN.fetch_add(1, SeqCst);
        VK_QR_SESSION.with(|s| *s.borrow_mut() = None);
    });
    p.on_vk_qr_open_url(|| {
        if let Some(url) = VK_QR_SESSION.with(|s| s.borrow().as_ref().map(|x| x.auth_url.clone())) {
            sys::open_url(&url);
        }
    });
    {
        let (weak, pl) = (ui.as_weak(), player.clone());
        p.on_vk_qr_submit_otp(move |code| {
            submit_vk_otp(&weak, &pl, code.to_string());
        });
    }
    {
        let (weak, pl) = (ui.as_weak(), player.clone());
        p.on_vk_logout(move || {
            if let Some(ui) = weak.upgrade() {
                vk_logout(&ui, &pl);
            }
        });
    }
}

/// Подключить сохранённый токен VK Музыки при запуске / после входа.
pub fn attach_vk_from_cfg(ui: &App, player: &Player) {
    let gen = VK_ATTACH_GEN.fetch_add(1, SeqCst) + 1;
    let c = crate::cfg_read();
    let p = ui.global::<Prof>();
    let now = ui.global::<Now>();
    let Some(tok) = c.vk_token else {
        p.set_vk_logged_in(false);
        now.set_vk_logged_in(false);
        crate::pages::set_vk(None);
        crate::now::set_vk(None);
        player.send(Cmd::Vk(None));
        return;
    };
    let uid = c.vk_user_id.unwrap_or_default();
    p.set_vk_logged_in(true);
    now.set_vk_logged_in(true);
    if let Some(name) = c.vk_name {
        p.set_vk_name(name.into());
    }
    let vk = VkApi::new(&tok, &c.vk_client, &uid);
    crate::pages::set_vk(Some(vk.clone()));
    crate::now::set_vk(Some(vk.clone()));
    player.send(Cmd::Vk(Some(vk.clone())));

    let weak = ui.as_weak();
    let pl = player.clone();
    let expected_tok = tok.clone();
    std::thread::spawn(move || {
        let Ok(u) = vk.user_info() else { return };
        let _ = slint::invoke_from_event_loop(move || {
            if VK_ATTACH_GEN.load(SeqCst) != gen {
                return;
            }
            let c = crate::cfg_read();
            if c.vk_token.as_deref() != Some(expected_tok.as_str()) {
                return;
            }
            if c.vk_user_id.as_deref() != Some(u.uid.as_str()) || c.vk_name.as_deref() != Some(u.name.as_str()) {
                crate::cfg_update(|c| {
                    c.vk_user_id = Some(u.uid.clone());
                    c.vk_name = Some(u.name.clone());
                });
            }
            let updated = VkApi::new(&expected_tok, &c.vk_client, &u.uid);
            crate::pages::set_vk(Some(updated.clone()));
            crate::now::set_vk(Some(updated.clone()));
            pl.send(Cmd::Vk(Some(updated)));
            let Some(ui) = weak.upgrade() else { return };
            ui.global::<Prof>().set_vk_name(u.name.into());
            if let Some(url) = u.avatar {
                let w = ui.as_weak();
                crate::IMAGES.with(|imgs| {
                    imgs.get(&url, 120, move |img| {
                        if VK_ATTACH_GEN.load(SeqCst) == gen {
                            if let Some(ui) = w.upgrade() {
                                ui.global::<Prof>().set_vk_avatar(img.clone());
                            }
                        }
                    });
                });
            }
        });
    });
}

/// Начать вход в VK по QR-коду (и по прямой ссылке auth_url для входа на том же телефоне).
pub fn start_vk_qr(ui: &App, player: Player) {
    let gen = VK_QR_GEN.fetch_add(1, SeqCst) + 1;
    let p = ui.global::<Prof>();
    p.set_vk_qr_loading(true);
    p.set_vk_qr_need_otp(false);
    p.set_vk_qr_otp_busy(false);
    p.set_vk_qr_image(Image::default());
    p.set_vk_qr_url("".into());
    p.set_vk_qr_error("".into());
    p.set_vk_qr_status("Создаём QR-код…".into());
    VK_QR_SESSION.with(|s| *s.borrow_mut() = None);

    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let alive = || VK_QR_GEN.load(SeqCst) == gen;
        let set_ui = |loading: bool, svg: Option<Vec<u8>>, url: Option<String>, status: String, err: String| {
            let w = weak.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if VK_QR_GEN.load(SeqCst) != gen {
                    return;
                }
                if let Some(ui) = w.upgrade() {
                    let p = ui.global::<Prof>();
                    p.set_vk_qr_loading(loading);
                    if let Some(bytes) = svg {
                        if let Ok(img) = Image::load_from_svg_data(&bytes) {
                            p.set_vk_qr_image(img);
                        }
                    } else if !err.is_empty() {
                        p.set_vk_qr_image(Image::default());
                    }
                    if let Some(u) = url {
                        p.set_vk_qr_url(u.into());
                    }
                    p.set_vk_qr_status(status.into());
                    p.set_vk_qr_error(err.into());
                }
            });
        };

        let sess = match qr_start() {
            Ok(s) => s,
            Err(e) => {
                if alive() {
                    set_ui(false, None, None, String::new(), format!("Не удалось получить QR: {e}"));
                }
                return;
            }
        };
        if !alive() {
            return;
        }
        let sess_store = sess.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if VK_QR_GEN.load(SeqCst) == gen {
                VK_QR_SESSION.with(|s| *s.borrow_mut() = Some(sess_store));
            }
        });
        let svg = match qr_svg(&sess.auth_url) {
            Ok(v) => v,
            Err(e) => {
                if alive() {
                    set_ui(false, None, None, String::new(), e);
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
            Some(sess.auth_url.clone()),
            "Откройте ссылку в приложении VK или отсканируйте QR".into(),
            String::new(),
        );
        let deadline = Instant::now() + Duration::from_secs(sess.expires_in);
        let mut otp_shown = false;
        while alive() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2500));
            if !alive() {
                return;
            }
            match qr_poll(&sess) {
                QrPoll::Pending => continue,
                QrPoll::Scanned => {
                    if alive() && !otp_shown {
                        set_ui(false, None, None, "Подтвердите вход в приложении VK".into(), String::new());
                    }
                }
                QrPoll::NeedOtp => {
                    if alive() && !otp_shown {
                        otp_shown = true;
                        let w = weak.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if VK_QR_GEN.load(SeqCst) != gen {
                                return;
                            }
                            if let Some(ui) = w.upgrade() {
                                let p = ui.global::<Prof>();
                                p.set_vk_qr_need_otp(true);
                                p.set_vk_qr_status("Введите 6-значный код".into());
                                p.set_vk_qr_error("".into());
                            }
                        });
                    }
                }
                QrPoll::Done(tok) => {
                    if alive() {
                        let (w, pl) = (weak.clone(), player.clone());
                        let _ = slint::invoke_from_event_loop(move || {
                            if VK_QR_GEN.load(SeqCst) != gen {
                                return;
                            }
                            if let Some(ui) = w.upgrade() {
                                vk_login_done(&ui, &pl, tok);
                            }
                        });
                    }
                    return;
                }
                QrPoll::Expired => {
                    if alive() {
                        set_ui(false, None, None, String::new(), "QR-код устарел — нажмите «Обновить QR»".into());
                    }
                    return;
                }
                QrPoll::Failed(e) => {
                    if alive() {
                        set_ui(false, None, None, String::new(), e);
                    }
                    return;
                }
            }
        }
        if alive() {
            set_ui(false, None, None, String::new(), "QR-код устарел — нажмите «Обновить QR»".into());
        }
    });
}

fn submit_vk_otp(weak: &slint::Weak<App>, player: &Player, code: String) {
    let Some(sess) = VK_QR_SESSION.with(|s| s.borrow().clone()) else {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Prof>().set_vk_qr_error("QR-сессия не найдена — обновите QR".into());
        }
        return;
    };
    let gen = VK_QR_GEN.load(SeqCst);
    if let Some(ui) = weak.upgrade() {
        let p = ui.global::<Prof>();
        p.set_vk_qr_otp_busy(true);
        p.set_vk_qr_error("".into());
    }
    let (w, pl) = (weak.clone(), player.clone());
    std::thread::spawn(move || {
        let res = qr_validate_otp(&sess, &code);
        let immediate_tok = if res.is_ok() && VK_QR_GEN.load(SeqCst) == gen {
            match qr_poll(&sess) {
                QrPoll::Done(t) => Some(t),
                _ => None,
            }
        } else {
            None
        };
        let _ = slint::invoke_from_event_loop(move || {
            if VK_QR_GEN.load(SeqCst) != gen {
                return;
            }
            let Some(ui) = w.upgrade() else { return };
            let p = ui.global::<Prof>();
            p.set_vk_qr_otp_busy(false);
            match res {
                Ok(()) => {
                    if let Some(tok) = immediate_tok {
                        vk_login_done(&ui, &pl, tok);
                    } else {
                        p.set_vk_qr_status("Код принят — завершаем вход…".into());
                    }
                }
                Err(e) => p.set_vk_qr_error(e.into()),
            }
        });
    });
}

fn vk_login_done(ui: &App, player: &Player, tok: VkToken) {
    VK_QR_GEN.fetch_add(1, SeqCst);
    crate::cfg_update(|c| {
        c.vk_token = Some(tok.access);
        c.vk_client = tok.client;
        if tok.user_id.is_some() {
            c.vk_user_id = tok.user_id;
        }
    });
    VK_QR_SESSION.with(|s| *s.borrow_mut() = None);
    let p = ui.global::<Prof>();
    p.set_vk_login_open(false);
    p.set_vk_qr_need_otp(false);
    p.set_vk_qr_otp_busy(false);
    p.set_vk_qr_image(Image::default());
    p.set_vk_qr_url("".into());
    p.set_vk_qr_status("".into());
    p.set_vk_qr_error("".into());
    if !ui.get_logged_in() {
        crate::enter_vk_only(ui, player);
    } else {
        attach_vk_from_cfg(ui, player);
        crate::pages::refresh_vk();
    }
}

fn vk_logout(ui: &App, player: &Player) {
    VK_QR_GEN.fetch_add(1, SeqCst);
    VK_ATTACH_GEN.fetch_add(1, SeqCst);
    crate::cfg_update(|c| c.forget_vk_token());
    VK_QR_SESSION.with(|s| *s.borrow_mut() = None);
    player.send(Cmd::Vk(None));
    crate::pages::set_vk(None);
    crate::now::set_vk(None);
    let p = ui.global::<Prof>();
    p.set_vk_logged_in(false);
    p.set_vk_name("".into());
    p.set_vk_avatar(Image::default());
    ui.global::<Now>().set_vk_logged_in(false);
    if !ui.get_yandex_logged_in() {
        crate::return_to_login(ui, player);
    } else {
        ui.global::<Now>().set_vk_mode(false);
        crate::pages::set_vk_mode(false);
        crate::pages::refresh_vk();
    }
}

/// Имя, логин, аватар и «Меньше ИИ» вошедшего аккаунта.
pub fn start(ui: &App, api: Arc<Api>) {
    let expected = api.clone();
    API.with(|a| *a.borrow_mut() = Some(api.clone()));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let about = api.about();
        let login = api.account().map(|a| a.login).unwrap_or_default();
        let less_ai = api.account_settings().ok().and_then(|v| v.get("aiContentReductionEnabled").and_then(|b| b.as_bool()));
        let _ = slint::invoke_from_event_loop(move || {
            if !API.with(|a| a.borrow().as_ref().is_some_and(|cur| Arc::ptr_eq(cur, &expected))) {
                return;
            }
            let Some(ui) = weak.upgrade() else { return };
            let p = ui.global::<Prof>();
            p.set_login(login.into());
            if let Some(on) = less_ai {
                api::LESS_AI.store(on, Relaxed);
                p.set_less_ai(on);
            }
            match about {
                Ok((name, avatar)) => {
                    p.set_name(name.into());
                    if let Some(url) = avatar {
                        let url = url.replace("islands-retina-50", "islands-200");
                        let weak = ui.as_weak();
                        let expected_avatar = expected.clone();
                        crate::IMAGES.with(|i| {
                            i.get(&url, 160, move |img| {
                                if API.with(|a| a.borrow().as_ref().is_some_and(|cur| Arc::ptr_eq(cur, &expected_avatar))) {
                                    if let Some(ui) = weak.upgrade() {
                                        ui.global::<Prof>().set_avatar(img.clone());
                                    }
                                }
                            })
                        });
                    }
                }
                Err(e) => log(format!("профиль: {e}")),
            }
        });
    });
}

/// Забыть аккаунт: профиль пустой до следующего входа.
pub fn clear(ui: &App) {
    VK_QR_GEN.fetch_add(1, SeqCst);
    VK_ATTACH_GEN.fetch_add(1, SeqCst);
    VK_QR_SESSION.with(|s| *s.borrow_mut() = None);
    API.with(|a| *a.borrow_mut() = None);
    let p = ui.global::<Prof>();
    p.set_screen(0);
    p.set_name("".into());
    p.set_login("".into());
    p.set_avatar(Image::default());
    p.set_vk_login_open(false);
    p.set_vk_qr_need_otp(false);
    p.set_vk_qr_otp_busy(false);
    p.set_vk_qr_image(Image::default());
    p.set_vk_qr_url("".into());
    p.set_vk_qr_status("".into());
    p.set_vk_qr_error("".into());
}

fn apply_theme(ui: &App) {
    let dark = match ui.global::<Prof>().get_theme() {
        1 => false,
        2 => true,
        _ => sys::night_mode(),
    };
    ui.global::<T>().set_dark(dark);
}

fn check_updates(ui: &App) {
    let weak = ui.as_weak();
    const APP: update::AppInfo<'static> = update::AppInfo {
        name: "yamusic_rusted",
        version: env!("CARGO_PKG_VERSION"),
        repository: env!("CARGO_PKG_REPOSITORY"),
    };
    std::thread::spawn(move || match update::check(APP) {
        Ok(Some(r)) => {
            let _ = slint::invoke_from_event_loop(move || {
                RELEASE_PAGE.with(|p| *p.borrow_mut() = r.page);
                if let Some(ui) = weak.upgrade() {
                    ui.global::<Prof>().set_update(r.version.into());
                }
            });
        }
        Ok(None) => {}
        Err(e) => log(format!("обновления: {e}")),
    });
}

fn gains_model(g: &[f32; 10]) -> ModelRc<f32> {
    ModelRc::from(Rc::new(VecModel::from(g.to_vec())))
}
