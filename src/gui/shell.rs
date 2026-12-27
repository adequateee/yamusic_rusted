//! Окно, масштаб, тема, иконки, трей, медиапанель и обновления.

use super::*;

/// Обновляет `App.dpr` и `App.ui_scale` по реальному масштабу окна.
/// Синтетические `ScaleFactorChanged`/`Resized` не отправляем ни на Linux (#252),
/// ни на Windows: в Slint 1.19 `WinitWindowAdapter::update_window_properties`
/// сравнивает логический размер окна с физическим через системный DPI и начинает
/// циклически вызывать `request_inner_size`, из-за чего при переносе между
/// мониторами с разным DPI (например, 2K и 4K) окно бесконтрольно раздувается.
pub(super) fn apply_ui_scale(ui: &AppWindow) {
    rescale(ui, false);
}

/// Синхронизирует `scale_factor`, `WinitWindowAdapter::size`, геометрию `AppWindow`
/// и OpenGL/Skia surface с реальным клиентским размером `winit_window` (`GetClientRect`).
///
/// В Slint 1.19 + winit 0.30 при смене DPI, выходе из мини-плеера и максимизации
/// `WinitWindowAdapter::size` (из которого `SkiaRenderer` берёт размер OpenGL surface) может
/// отстать от реального `GetClientRect`: тогда сцена рисуется в левом нижнем углу в 2/3 окна.
/// `w.set_size(real_phys)` в таком случае не помогает (Windows не шлёт `WM_SIZE`, если размер
/// окна уже равен `real_phys`), поэтому посылаем в winit актуальный `WM_SIZE` через
/// `sys::notify_actual_size`, не трогая Win32-геометрию и не сбрасывая `MAXIMIZED`.
#[cfg(windows)]
pub(super) fn sync_window_geometry(ui: &AppWindow) {
    thread_local! {
        static LAST_LOGICAL_SYNC: Cell<Option<(slint::PhysicalSize, u32)>> = const { Cell::new(None) };
    }
    let w = ui.window();
    if !sys::created(w) || w.is_minimized() {
        return;
    }
    let Some((real_phys, real_sf)) = w.with_winit_window(|ww| {
        let s = ww.inner_size();
        let sf = ww.scale_factor() as f32;
        (slint::PhysicalSize::new(s.width, s.height), sf)
    }) else {
        return;
    };
    if real_phys.width == 0 || real_phys.height == 0 || !real_sf.is_finite() || real_sf <= 0.1 {
        return;
    }
    let mut sf_changed = false;
    if std::env::var("SLINT_SCALE_FACTOR").is_err() && (w.scale_factor() - real_sf).abs() > 0.005 {
        w.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: real_sf });
        sf_changed = true;
    }
    let sf = w.scale_factor().max(0.5);
    let expected_w = real_phys.width as f32 / sf;
    let expected_h = real_phys.height as f32 / sf;
    let cur_w = ui.get_win_w();
    let cur_h = ui.get_win_h();
    let phys_mismatch = w.size() != real_phys;
    let logical_mismatch = (cur_w - expected_w).abs() > 1.0 || (cur_h - expected_h).abs() > 1.0;
    let sync_key = (real_phys, (sf * 1000.0).round() as u32);
    if phys_mismatch || sf_changed || (logical_mismatch && LAST_LOGICAL_SYNC.get() != Some(sync_key)) {
        LAST_LOGICAL_SYNC.set(Some(sync_key));
        sys::notify_actual_size(w);
    } else if !logical_mismatch {
        LAST_LOGICAL_SYNC.set(None);
    }
}

/// `force` — после переноса на монитор с другим масштабом: выравниваем геометрию/OpenGL,
/// обновляем `dpr` и перерисовываем окно целиком, чтобы не осталась недорисованная область (#16).
pub(super) fn rescale(ui: &AppWindow, force: bool) {
    #[cfg(windows)]
    sync_window_geometry(ui);
    let w = ui.window();
    let dpr = std::env::var("SLINT_SCALE_FACTOR")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or_else(|| {
            let s = sys::scale(w);
            if s > 0.0 { s } else { w.scale_factor() }
        });
    ui.global::<App>().set_ui_scale(1.0);
    ui.global::<App>().set_dpr(dpr);
    if force {
        full_repaint(ui);
    }
}

/// Перерисовать окно целиком, а не только изменившиеся места. Кадр выводится в окно через GDI,
/// и часть окна за краем экрана при этом отсекается: если окно потом вернуть на экран, там
/// осталась бы пустота или старый кадр (#16).
pub(super) fn full_repaint(ui: &AppWindow) {
    ui.global::<App>().set_repaint(true);
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(50), move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<App>().set_repaint(false);
        }
    });
}

#[cfg(target_os = "linux")]
thread_local! {
    pub(super) static LAST_CURSOR: std::cell::Cell<slint::LogicalPosition> = const { std::cell::Cell::new(slint::LogicalPosition::new(0.0, 0.0)) };
}

/// Окно двигает и тянет за край сама система, и отпускание кнопки до Slint не доходит.
/// Slint так и считает левую зажатой и отдаёт все клики полосе заголовка, а та снова начинает
/// перетаскивание (#17). То же происходит на Windows после Win32-перетаскивания и Snap.
/// Отпускаем кнопку за него. Не прямо здесь: мы внутри обработки нажатия.
pub(super) fn release_after_system_drag(ui: &AppWindow) {
    let weak = ui.as_weak();
    Timer::single_shot(Duration::ZERO, move || {
        if let Some(ui) = weak.upgrade() {
            #[cfg(target_os = "linux")]
            let position = LAST_CURSOR.get();
            // За пределами заголовка: сброс захвата не должен считаться кликом по нему.
            #[cfg(not(target_os = "linux"))]
            let position = slint::LogicalPosition::new(-1.0, -1.0);
            ui.window().dispatch_event(slint::platform::WindowEvent::PointerReleased {
                position,
                button: slint::platform::PointerEventButton::Left,
            });
        }
    });
}

/// Рамка окружения, когда её включили. Мини-плеер остаётся без неё.
pub(super) fn sync_decorations(ui: &AppWindow) {
    let app = ui.global::<App>();
    let on = app.get_system_frame() && !app.get_mini();
    #[cfg(windows)]
    sys::set_own_frame(!on);
    ui.window().with_winit_window(|w| w.set_decorations(on));
    sync_titlebar(ui);
}

/// Тёмный или светлый заголовок окна на Windows в тон теме приложения.
pub(super) fn sync_titlebar(ui: &AppWindow) {
    #[cfg(windows)]
    if ui.global::<App>().get_system_frame() && !ui.global::<App>().get_mini() {
        sys::set_dark_titlebar(ui.window(), ui.global::<Theme>().get_dark());
    }
    #[cfg(not(windows))]
    let _ = ui;
}

/// После переключения режима ограничения Slint и события Windows применяются не сразу.
/// Повторно согласуем стиль, геометрию и захват мыши после применения этих изменений.
pub(super) fn after_window_mode_change(ui: &AppWindow) {
    #[cfg(windows)]
    for ms in [0, 150] {
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_millis(ms), move || {
            let Some(ui) = weak.upgrade() else { return };
            sys::set_mini_mode(ui.window(), ui.global::<App>().get_mini());
            rescale(&ui, true);
            ui.global::<App>().set_maximized(sys::is_maximized(ui.window()));
            release_after_system_drag(&ui);
        });
    }
    #[cfg(not(windows))]
    let _ = ui;
}

pub(super) fn window_maximized(w: &slint::Window) -> bool {
    #[cfg(windows)]
    { sys::is_maximized(w) }
    #[cfg(not(windows))]
    { w.is_maximized() }
}

thread_local! {
    static MOVED: Timer = Timer::default();
}

/// Окно сдвинули: перерисовать целиком, когда его перестанут двигать.
pub(super) fn after_move() {
    MOVED.with(|t| {
        t.start(TimerMode::SingleShot, Duration::from_millis(150), || with_ctx(|c| full_repaint(&c.ui())));
    });
}

/// Окно перенесли на монитор с другим масштабом. Пока его тащат, Windows может прислать
/// смену масштаба несколько раз, поэтому пересчёт ещё раз — когда всё уляжется.
pub(super) fn after_dpi_change() {
    for ms in [0, 80, 260] {
        Timer::single_shot(Duration::from_millis(ms), || with_ctx(|c| rescale(&c.ui(), true)));
    }
}

pub(super) const DONATE_URL: &str = "https://pay.cloudtips.ru/p/befb620d";

/// Чат поддержки, как `createSupportChatUrl` оригинала.
pub(super) const SUPPORT_CHAT: &str =
    "https://yandex.ru/chat?context=%7B%22entrypoint%22%3A%22web_desktop%22%7D#/user/ee219503-b69b-9484-405b-6877a510e13c";

pub(super) fn quit() {
    crate::platform::cleanup_tray();
    let _ = slint::quit_event_loop();
}

/// Обычное окно перед мини-плеером, место плашки и последний размер неразвёрнутого окна.
#[derive(Default)]
pub(super) struct Places {
    pub(super) normal: Cell<Option<(Option<slint::PhysicalPosition>, slint::PhysicalSize, bool)>>,
    pub(super) normal_scale: Cell<Option<f32>>,
    pub(super) mini: Cell<Option<slint::PhysicalPosition>>,
    pub(super) restored: Cell<Option<slint::PhysicalSize>>,
}

/// Место окна на экране; Wayland его приложению не сообщает.
pub(super) fn window_pos(w: &slint::Window) -> Option<slint::PhysicalPosition> {
    w.with_winit_window(|ww| ww.outer_position().ok()).flatten().map(|p| slint::PhysicalPosition::new(p.x, p.y))
}

pub(super) fn save_places(ui: &AppWindow, places: &Places) {
    let w = ui.window();
    if !sys::created(w) || w.is_minimized() {
        return;
    }
    let mini = ui.global::<App>().get_mini();
    if mini {
        places.mini.set(window_pos(w).or(places.mini.get()));
    }
    let normal = if mini { places.normal.get() } else { Some((window_pos(w), w.size(), window_maximized(w))) };
    with_ctx(|c| {
        let mut st = c.st.borrow_mut();
        let cfg = &mut st.cfg;
        if let Some((pos, size, max)) = normal {
            if let Some(p) = pos {
                cfg.window_pos = Some([p.x, p.y]);
            }
            if let Some(s) = if max { places.restored.get() } else { Some(size) } {
                cfg.window_size = Some([s.width, s.height]);
            }
            cfg.window_maximized = max;
        }
        cfg.mini_pos = places.mini.get().map(|p| [p.x, p.y]);
        cfg.save();
    });
}

/// Вернуть окно на экран, если его монитор с прошлого раза отключили.
pub(super) fn keep_on_screen(w: &slint::Window) {
    let fix = w
        .with_winit_window(|ww| {
            let p = ww.outer_position().ok()?;
            let seen = ww.available_monitors().any(|m| {
                let (mp, ms) = (m.position(), m.size());
                (mp.x..mp.x + ms.width as i32).contains(&(p.x + 100)) && (mp.y..mp.y + ms.height as i32).contains(&(p.y + 20))
            });
            if seen {
                return None;
            }
            let m = ww.primary_monitor().or_else(|| ww.available_monitors().next())?;
            let (mp, ms, s) = (m.position(), m.size(), ww.outer_size());
            let x = mp.x + (ms.width as i32 - s.width as i32).max(0) / 2;
            let y = mp.y + (ms.height as i32 - s.height as i32).max(0) / 2;
            Some(slint::PhysicalPosition::new(x, y))
        })
        .flatten();
    if let Some(p) = fix {
        w.set_position(p);
    }
}

/// Показать окно: при запуске в трей оно ещё не создано, после закрытия в трей — спрятано.
pub(super) fn reveal(ui: &AppWindow) {
    let first = !sys::created(ui.window());
    if let Err(e) = ui.show() {
        log(format!("окно не показалось: {e}"));
        return;
    }
    finish_reveal(ui.as_weak(), first, 0);
    #[cfg(target_os = "linux")]
    crate::tray::refresh();
}

/// Режим работы: анимации в интерфейсе и размер кэша глифов Skia.
pub(super) fn apply_mode(ui: &AppWindow, lite: bool) {
    ui.global::<App>().set_motion(!lite);
    // Кэш глифов по умолчанию 2 МБ. В «Плавном» крупный текст песни и анимация масштаба
    // строки его вытесняют, и тогда весь текст растеризуется заново в каждом кадре.
    skia_safe::graphics::set_font_cache_limit(if lite { 2 << 20 } else { 16 << 20 });
}

/// Окно winit создаётся не сразу после `show()` (до запуска цикла событий и с OpenGL),
/// поэтому масштаб и прочее применяются, когда окно появится.
pub(super) fn finish_reveal(weak: slint::Weak<AppWindow>, first: bool, tries: u32) {
    let Some(ui) = weak.upgrade() else { return };
    if !sys::created(ui.window()) {
        if tries < 100 {
            Timer::single_shot(Duration::from_millis(20), move || finish_reveal(weak, first, tries + 1));
        }
        return;
    }
    if first {
        apply_ui_scale(&ui);
        sys::prepare(ui.window());
        sync_decorations(&ui);
        sys::set_glass(ui.window(), ui.global::<App>().get_glass(), ui.global::<Theme>().get_dark());
        keep_on_screen(ui.window());
    }
    sys::raise(ui.window());
    Timer::single_shot(Duration::from_millis(150), || with_ctx(|c| rescale(&c.ui(), true)));
}

pub(super) fn notifier() -> Arc<dyn Fn() + Send + Sync> {
    let pending = Arc::new(AtomicBool::new(false));
    Arc::new(move || {
        if pending.swap(true, Ordering::AcqRel) {
            return;
        }
        let pending = pending.clone();
        let _ = slint::invoke_from_event_loop(move || {
            pending.store(false, Ordering::Release);
            with_ctx(|c| {
                c.sync_player();
                c.refresh();
            });
        });
    })
}

pub(super) fn load_assets() -> Option<Sprite> {
    let mut src = crate::assets::Source::open();
    if matches!(src, crate::assets::Source::Web(_)) {
        log("официальное приложение не найдено — шрифты и иконки из веб-версии");
    }
    if !crate::sprites::register_fonts(&mut src) {
        log("шрифты YS Text не найдены — будет системный шрифт");
    }
    Sprite::load(&mut src)
}

/// Сеть до music.yandex.ru бывает медленной, и при запуске шрифты с иконками не успевают
/// скачаться. Тогда пробуем ещё раз в 20 с и подставляем их без перезапуска (#48).
pub(super) fn retry_assets(ui: &AppWindow) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_secs(20));
            let Some(sprite) = load_assets() else { continue };
            log("шрифты и иконки догрузились");
            let _ = weak.upgrade_in_event_loop(move |ui| set_icons(&ui, &sprite));
            return;
        }
    });
}

thread_local! {
    /// Найденный новый релиз — для кнопки «Обновить».
    pub(super) static UPDATE: RefCell<Option<crate::update::Release>> = const { RefCell::new(None) };
}

/// Проверка обновлений в фоне (первая — через 10 с после запуска) и кнопка «Обновить» в тосте.
pub(super) fn start_updates(ui: &AppWindow) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        loop {
            if !crate::update::ENABLED.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(60));
                continue;
            }
            match crate::update::check() {
                Ok(Some(r)) => {
                    let weak = weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<App>().set_update_version(r.version.clone().into());
                            UPDATE.with(|u| *u.borrow_mut() = Some(r));
                        }
                    });
                }
                Ok(None) => {}
                Err(e) => log(format!("обновления: {e}")),
            }
            std::thread::sleep(crate::update::POLL);
        }
    });
    ui.global::<App>().on_update_changes(|| {
        if let Some(r) = UPDATE.with(|u| u.borrow().clone()) {
            sys::open_url(&crate::update::changes_url(&r.version));
        }
    });
    ui.global::<App>().on_update_install(|| {
        let Some(r) = UPDATE.with(|u| u.borrow().clone()) else { return };
        // В релизе нет exe — обновить можно только руками, ведём на страницу.
        if r.exe.is_none() {
            sys::open_url(&r.page);
            return;
        }
        with_ctx(|c| c.ui().global::<App>().set_update_busy(true));
        std::thread::spawn(move || {
            let res = crate::update::install(&r).and_then(|exe| crate::update::relaunch(&exe));
            let _ = slint::invoke_from_event_loop(move || match res {
                // Новая версия ждёт, пока мы закроемся.
                Ok(()) => quit(),
                Err(e) => {
                    log(format!("обновление: {e}"));
                    with_ctx(|c| {
                        c.ui().global::<App>().set_update_busy(false);
                        c.toast(format!("Не удалось обновить: {e}"));
                    });
                    sys::open_url(&r.page);
                }
            });
        });
    });
}

/// Иконки меню профиля: из кэша сразу, иначе скачиваются в фоне и подставляются, когда готовы.
pub(super) fn load_id_icons(ui: &AppWindow) {
    fn apply(ui: &AppWindow, svgs: &crate::yandex_id::Svgs) {
        let icons = ui.global::<Icons>();
        let img = |name: &str| {
            svgs.get(name).and_then(|s| Image::load_from_svg_data(s.as_bytes()).ok()).unwrap_or_default()
        };
        icons.set_id_logo(img("logo"));
        icons.set_id_logo_dark(img("logo-dark"));
        icons.set_id_check(img("check"));
        icons.set_id_close(img("close"));
        icons.set_id_account(img("id"));
        icons.set_id_settings(img("settings"));
        icons.set_id_support(img("support"));
        icons.set_id_language(img("language"));
        icons.set_id_appearance(img("appearance"));
        icons.set_id_dark(img("dark"));
        icons.set_id_system(img("system"));
    }
    if let Some(svgs) = crate::yandex_id::cached() {
        apply(ui, &svgs);
        return;
    }
    let weak = ui.as_weak();
    std::thread::spawn(move || match crate::yandex_id::download() {
        Ok(svgs) => {
            crate::yandex_id::save(&svgs);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply(&ui, &svgs);
                }
            });
        }
        Err(e) => log(format!("Яндекс ID: {e}")),
    });
}

pub(super) const VK_LOGO_MARK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">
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

pub(super) const NAV_VK_MIX_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <path fill="#ffffff" fill-rule="evenodd" d="M7.5 2.5 H16.5 A5 5 0 0 1 21.5 7.5 V16.5 A5 5 0 0 1 16.5 21.5 H7.5 A5 5 0 0 1 2.5 16.5 V7.5 A5 5 0 0 1 7.5 2.5 Z M5.3 10.8 A0.9 0.9 0 0 1 7.1 10.8 V13.2 A0.9 0.9 0 0 1 5.3 13.2 Z M8.2 8.9 A0.9 0.9 0 0 1 10.0 8.9 V15.1 A0.9 0.9 0 0 1 8.2 15.1 Z M11.1 7.0 A0.9 0.9 0 0 1 12.9 7.0 V17.0 A0.9 0.9 0 0 1 11.1 17.0 Z M14.0 5.5 A0.9 0.9 0 0 1 15.8 5.5 V18.5 A0.9 0.9 0 0 1 14.0 18.5 Z M16.9 8.3 A0.9 0.9 0 0 1 18.7 8.3 V15.7 A0.9 0.9 0 0 1 16.9 15.7 Z"/>
</svg>"##;

pub(super) fn set_icons(ui: &AppWindow, sprite: &Sprite) {
    let icons = ui.global::<Icons>();
    let none = HashMap::new();
    let get = |id: &str| sprite.image(id, &none);
    let light_vars = HashMap::from([("--ym-logo-color-primary-back", "#000"), ("--ym-logo-text-color", "#000"), ("currentColor", "#fe0")]);
    let dark_vars = HashMap::from([("--ym-logo-color-primary-back", "transparent"), ("--ym-logo-text-color", "#ff0"), ("currentColor", "#ff0")]);
    icons.set_logo(sprite.image("musicLogoLeftRu", &light_vars));
    icons.set_logo_dark(sprite.image("musicLogoLeftRu", &dark_vars));
    icons.set_logo_mark(sprite.image("musicLogo", &light_vars));
    icons.set_logo_mark_dark(sprite.image("musicLogo", &dark_vars));
    icons.set_nav_search(get("navigationSearch_xs"));
    icons.set_nav_wave(get("navigationMyVibe_xs"));
    icons.set_nav_trends(get("navigationForYouAndTrends_xs"));
    icons.set_nav_trends_selected(get("navigationForYouAndTrends_selected_xs"));
    icons.set_nav_concerts(get("navigationConcerts_xs"));
    icons.set_nav_concerts_selected(get("navigationConcerts_selected_xs"));
    icons.set_nav_nonmusic(get("navigationNonMusic_xs"));
    icons.set_nav_nonmusic_selected(get("navigationNonMusic_selected_xs"));
    icons.set_nav_collection(get("navigationCollection_xs"));
    icons.set_nav_collection_selected(get("navigationCollection_selected_xs"));
    icons.set_play(get("play_xs"));
    icons.set_pause(get("pause_xs"));
    icons.set_next(get("next_xs"));
    icons.set_prev(get("previous_xs"));
    icons.set_like(get("like_xs"));
    icons.set_liked(get("liked_xs"));
    icons.set_dislike(get("dislike_xs"));
    icons.set_disliked(get("disliked_xs"));
    icons.set_shuffle(get("shuffle_xs"));
    icons.set_repeat(get("repeat_xs"));
    icons.set_repeat_one(get("repeat_one_xs"));
    icons.set_lyrics(get("syncLyrics_xs"));
    icons.set_queue(get("playQueue_xs"));
    icons.set_settings(get("settings_xs"));
    icons.set_volume(get("volume_xs"));
    icons.set_volume_off(get("volumeOff_xs"));
    icons.set_more(get("more_xs"));
    icons.set_search(get("search_xs"));
    icons.set_arrow_left(get("arrowLeft_xs"));
    icons.set_arrow_right(get("arrowRight_xs"));
    icons.set_pin(get("pin_xs"));
    icons.set_trailer(get("trailer_xs"));
    icons.set_explicit(get("explicit_xs"));
    icons.set_plus_badge(get("plus"));
    icons.set_add(get("add_xxs"));
    icons.set_note(get("note_xs"));
    icons.set_more_small(get("more_xxs"));
    icons.set_prev_small(get("previous_xxs"));
    icons.set_next_small(get("next_xxs"));
    icons.set_play_filled(get("play_filled_l"));
    icons.set_pause_filled(get("pause_filled_l"));
    icons.set_play_small(get("play_xxs"));
    icons.set_pause_small(get("pause_xxs"));
    icons.set_trailer_small(get("trailer_xxs"));
    icons.set_like_small(get("like_xxs"));
    icons.set_best(get("lightning_xxs"));
    icons.set_liked_small(get("liked_xxs"));
    icons.set_pin_small(get("pin_xxs"));
    icons.set_pin_filled_small(get("pin_filled_xxs"));
    icons.set_arrow_left_small(get("arrowLeft_xxs"));
    icons.set_arrow_right_small(get("arrowRight_xxs"));
    icons.set_exclamation(get("exclamation_xxxs"));
    icons.set_close_small(get("close_xxs"));
    icons.set_bucket_small(get("bucket_xxs"));
    icons.set_more_xs(get("more_xs"));
    icons.set_play_big(get("play"));
    icons.set_pause_big(get("pause"));
    icons.set_pause_filled_xs(get("pause_filled_xs"));
    icons.set_play_filled_xs(get("play_filled_xs"));
    icons.set_crown(get("crown_xxs"));
    icons.set_chart_up(get("chartUp_xxs"));
    icons.set_chart_down(get("chartDown_xxs"));
    icons.set_chart_new(get("chartNew_xxs"));
    icons.set_chart_same(get("chartSame_xxs"));
    icons.set_add_large(get("add_l"));
    icons.set_pencil(get("pencil_xxs"));
    icons.set_download_small(get("download_xxs"));
    icons.set_fullscreen(get("fullscreen_xs"));
    icons.set_arrow_down(get("arrowDown_xs"));
    icons.set_queue_m(get("playQueue_m"));
    icons.set_lyrics_m(get("syncLyrics_m"));
    icons.set_more_m(get("more_m"));
    icons.set_like_m(get("like_m"));
    icons.set_liked_m(get("liked_m"));
    icons.set_play_m(get("play_m"));
    icons.set_pause_m(get("pause_m"));
    icons.set_rewind_back_small(get("rewindBackwards_xxs"));
    icons.set_rewind_forward_small(get("rewindForward_xxs"));
    icons.set_repeat_small(get("repeat_xxs"));
    icons.set_repeat_one_small(get("repeat_one_xxs"));
    icons.set_users(get("users_xxxs"));
    icons.set_m_like(get("like_xxs"));
    icons.set_m_liked(get("liked_xxs"));
    icons.set_m_trailer(get("trailer_xxs"));
    icons.set_m_vibe(get("vibe_xxs"));
    icons.set_m_download(get("download_xxs"));
    icons.set_m_play_next(get("playNext_xxs"));
    icons.set_m_play_last(get("playLast_xxs"));
    icons.set_m_dislike(get("dislike_xxs"));
    icons.set_m_disliked(get("disliked_xxs"));
    icons.set_m_add_playlist(get("addToPlaylist_xxs"));
    icons.set_m_add(get("add_xxs"));
    icons.set_m_lyrics(get("lyrics_xxs"));
    icons.set_m_share(get("share_xxs"));
    icons.set_m_pin(get("pin_xxs"));
    icons.set_m_pin_filled(get("pin_filled_xxs"));
    icons.set_m_repeat(get("repeat_xxs"));
    icons.set_m_repeat_one(get("repeat_one_xxs"));
    icons.set_m_sync_lyrics(get("syncLyrics_xxs"));
    icons.set_m_settings(get("settings_xxs"));
    icons.set_m_unpin(get("unpin_xxs"));
    icons.set_m_link(get("link_xxs"));
    icons.set_m_code(get("code_xxs"));
    icons.set_m_album(get("album_xxs"));
    icons.set_m_artist(get("artist_xxs"));
    icons.set_m_info(get("info_xxs"));
    icons.set_m_complain(get("complain_xxs"));
    icons.set_m_bucket(get("bucket_xxs"));
    icons.set_link(get("link_rounded_xxs"));
    icons.set_check(get("check_xxs"));
    icons.set_history_m(get("history_m"));
    icons.set_ruble(get("ruble_xxxs"));
    icons.set_arrow_down_tiny(get("arrowDown_xxxs"));
    icons.set_play_xxs(get("play_xxs"));
    icons.set_play_filled_m(get("play_filled_m"));
    icons.set_like_variant(get("likeVariant_xxs"));
    icons.set_play_filled_xl(get("play_filled_xl"));
    icons.set_edit(get("edit_xxs"));
    icons.set_close_xs(get("close_xs"));
    icons.set_close_xxxs(get("close_xxxs"));
    icons.set_downloaded_small(get("downloaded_xxs"));
    icons.set_m_private(get("eye_crossed_xxs"));
    icons.set_upload(get("upload_xxs"));
    if sprite.needs_web_fallback() {
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let Some(web) = yamusic_core::data::assets::Sprite::load(&mut crate::assets::Source::web()) else {
                return;
            };
            let mut src = crate::assets::Source::open();
            let Some(merged) = Sprite::load(&mut src).map(|s| s.with_fallback(web)) else {
                return;
            };
            let _ = weak.upgrade_in_event_loop(move |ui| set_icons(&ui, &merged));
        });
    }
}


/// Медиаклавиши и плеер в панели Linux. Команды выполняются так же, как кнопки в окне.
#[cfg(target_os = "linux")]
pub(super) fn install_mpris(ui: &AppWindow, player: &Player) {
    let weak = ui.as_weak();
    let p = player.clone();
    crate::mpris::spawn(player.clone(), move |e| {
        let p = p.clone();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            use crate::mpris::Event;
            let app = ui.global::<App>();
            let s = p.state();
            match e {
                Event::PlayPause => app.invoke_play_pause(),
                Event::Play if !s.playing => app.invoke_play_pause(),
                Event::Pause => p.send(Cmd::Pause),
                Event::Play => {}
                Event::Next => p.send(Cmd::Next),
                Event::Prev => p.send(Cmd::Prev),
                Event::Seek(sec) => p.send(Cmd::Seek(sec)),
                Event::SeekBy(sec) => p.send(Cmd::Seek((s.position + sec).max(0.0))),
                Event::Volume(v) => app.invoke_set_volume(v),
                Event::Repeat(repeat) => p.send(Cmd::Repeat(repeat)),
                Event::Shuffle(on) => p.send(Cmd::Shuffle(on)),
                Event::Raise => reveal(&ui),
                Event::Quit => quit(),
            }
        });
    });
}

/// Медиаклавиши, наушники и карточка трека в системном плеере Windows (SMTC).
#[cfg(windows)]
pub(super) fn install_smtc(ui: &AppWindow, player: &Player) {
    let weak = ui.as_weak();
    let p = player.clone();
    crate::smtc::spawn(player.clone(), move |e| {
        let p = p.clone();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            use crate::smtc::Event;
            let app = ui.global::<App>();
            let s = p.state();
            match e {
                Event::Play if !s.playing => app.invoke_play_pause(),
                Event::Pause => p.send(Cmd::Pause),
                Event::Play => {}
                Event::Next => p.send(Cmd::Next),
                Event::Prev => p.send(Cmd::Prev),
                Event::Seek(sec) => p.send(Cmd::Seek(sec)),
            }
        });
    });
}

/// Глобальный перехват колеса и клавиш громкости на Windows.
#[cfg(windows)]
pub(super) fn install_volume_keys(ui: &AppWindow, mode: u8) {
    let weak = ui.as_weak();
    let ok = crate::volume_keys::install(mode, move |e| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            let app = ui.global::<App>();
            match e {
                crate::volume_keys::Event::Step(steps) => {
                    let step_pct = app.get_volume_keys_step().clamp(1, 10) as u8;
                    let next = crate::volume_keys::step_volume(app.get_volume(), steps, step_pct);
                    app.set_volume(next);
                    app.invoke_set_volume(next);
                }
                crate::volume_keys::Event::ToggleMute => {
                    let cur = app.get_volume();
                    let next = if cur > 0.001 {
                        app.set_unmuted_volume(cur);
                        0.0
                    } else {
                        let prev = app.get_unmuted_volume();
                        if prev > 0.01 { prev } else { 0.6 }
                    };
                    app.set_volume(next);
                    app.invoke_set_volume(next);
                }
            }
        });
    });
    if !ok && mode != crate::volume_keys::MODE_OFF {
        ui.global::<App>().set_volume_keys_mode(0);
    }
}

#[cfg(any(windows, target_os = "linux"))]
pub(super) fn install_tray(ui: &AppWindow, player: &Player) {
    let weak = ui.as_weak();
    let p = player.clone();
    crate::tray::install(
        move |e| {
            use crate::tray::Event;
            let Some(ui) = weak.upgrade() else { return };
            match e {
                Event::Toggle => {
                    if !sys::is_shown(ui.window()) {
                        reveal(&ui);
                    } else {
                        #[cfg(windows)]
                        if sys::is_minimized(ui.window()) {
                            sys::raise(ui.window());
                        } else {
                            ui.window().set_minimized(true);
                        }
                        #[cfg(target_os = "linux")]
                        {
                            sys::hide(ui.window());
                            sys::trim_memory();
                            crate::tray::refresh();
                        }
                    }
                }
                Event::Show => reveal(&ui),
                Event::PlayPause => ui.global::<App>().invoke_play_pause(),
                Event::Prev => p.send(Cmd::Prev),
                Event::Next => p.send(Cmd::Next),
                Event::Updates => sys::open_url(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases")),
                Event::Terms => sys::open_url("https://yandex.ru/legal/music_mobile_agreement/"),
                Event::Recommendations => sys::open_url("https://music.yandex.ru/legal/recommendations/ru/#music"),
                Event::Support => sys::open_url(SUPPORT_CHAT),
                Event::Quit => quit(),
            }
        },
        {
            let weak = ui.as_weak();
            let p = player.clone();
            move || {
                let minimized = weak.upgrade().is_none_or(|ui| {
                    #[cfg(windows)]
                    { !sys::is_shown(ui.window()) || sys::is_minimized(ui.window()) }
                    #[cfg(not(windows))]
                    { !sys::is_shown(ui.window()) }
                });
                let s = p.state();
                crate::tray::MenuState {
                    minimized,
                    playing: s.playing,
                    can_prev: s.track.is_some(),
                    can_next: s.track.is_some(),
                }
            }
        },
    );
}

// ---------- цвета волны и плеера ----------


