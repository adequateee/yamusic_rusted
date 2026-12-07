//! yamusic_rusted — неофициальный клиент Яндекс Музыки и VK Музыки.
//! Точка входа: один экземпляр на пользователя, выбор рендерера, запуск окна.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub use yamusic_core::api::{self, auth, client, history, landing, ynison};
pub use yamusic_core::audio::{ahead, analyze, decode, eq, fade, flac, output, stream};
pub use yamusic_core::config;
pub use yamusic_core::data::{assets, covers, net_store as net, palette, save, tags};
pub use yamusic_core::{player, vk_api, vk_auth};

mod discord;
mod gui;
mod i18n;
mod images;
#[cfg(target_os = "linux")]
mod mpris;
mod secret;
#[cfg(windows)]
mod smtc;
mod sprites;
#[cfg_attr(windows, path = "sys/windows.rs")]
#[cfg_attr(target_os = "linux", path = "sys/linux.rs")]
mod sys;
#[cfg(windows)]
mod thumbbar;
#[cfg(windows)]
mod tray;
mod update;
mod yandex_id;

fn main() -> Result<(), slint::PlatformError> {
    let dir = config::resolve_app_dir(&sys::config_base());
    #[cfg(windows)]
    let cache_dir = dir.clone();
    #[cfg(not(windows))]
    let cache_dir = sys::cache_base().join("yamusic_rusted");
    config::init(dir, cache_dir, config::Secrets { open: secret::open, seal: secret::seal, forget: secret::forget });

    #[cfg(windows)]
    smtc::register_app_id();
    #[cfg(target_os = "linux")]
    sys::audio_identity();
    // После обновления старая версия ещё закрывается: ждём её до 15 секунд.
    let after_update = std::env::args().any(|a| a == update::AFTER_UPDATE);
    let mut claimed = sys::claim_instance();
    for _ in 0..60 {
        if claimed || !after_update {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
        claimed = sys::claim_instance();
    }
    if !claimed {
        // Второй запуск просто показывает уже открытое окно.
        sys::wake_existing();
        return Ok(());
    }
    // Skia без видеокарты: память не зависит от драйвера, и на Windows работает
    // стеклянный фон (Acrylic) через DWM. Режим работы («Плавный» или «Лёгкий»)
    // меняет только анимации и кэши и переключается на лету (gui::apply_mode).
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("skia-software".into())
        .with_winit_window_attributes_hook(|attrs| attrs.with_transparent(true))
        .select()?;
    // По app_id (Wayland) и WM_CLASS (X11) окружение находит .desktop и значок.
    #[cfg(target_os = "linux")]
    slint::set_xdg_app_id("yamusic_rusted")?;
    update::cleanup();
    sys::refresh_autostart();
    // Без трея на Linux спрятанное окно было бы не вернуть.
    let start_hidden = cfg!(windows) && std::env::args().any(|a| a == "--tray");
    gui::run(start_hidden)
}
