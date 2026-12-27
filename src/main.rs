//! yamusic_rusted — неофициальный клиент Яндекс Музыки и VK Музыки.
//! Точка входа: один экземпляр на пользователя, выбор рендерера, запуск окна.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub use yamusic_core::api::{self, auth, client, history, landing, ynison};
pub use yamusic_core::audio::{ahead, analyze, decode, eq, fade, flac, output, stream};
pub use yamusic_core::config;
pub use yamusic_core::data::{assets, covers, net_store as net, palette, save, tags};
pub use yamusic_core::{player, vk_api, vk_auth};

mod gui;
mod i18n;
mod platform;
mod sprites;
mod yandex_id;

pub use platform::{audio_capture, discord, secret, sys, update};
#[cfg(windows)]
pub use platform::{smtc, thumbbar, volume_keys};
#[cfg(any(windows, target_os = "linux"))]
pub use platform::tray;
#[cfg(target_os = "linux")]
pub use platform::mpris;

fn main() -> Result<(), slint::PlatformError> {
    platform::init_config();
    platform::init_process();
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
    // Аппаратный Skia (с приоритетом OpenGL, чтобы на Windows работал прозрачный
    // стеклянный фон Acrylic через DWM; при отсутствии GPU Slint сам откатится
    // на программный Skia). Режим работы («Плавный» или «Лёгкий») меняет только
    // анимации и кэши и переключается на лету (gui::apply_mode).
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("skia".into())
        .with_winit_window_attributes_hook(|attrs| attrs.with_transparent(true))
        .select()?;
    // По app_id (Wayland) и WM_CLASS (X11) окружение находит .desktop и значок.
    #[cfg(target_os = "linux")]
    slint::set_xdg_app_id("yamusic_rusted")?;
    update::cleanup();
    sys::refresh_autostart();
    let start_hidden = std::env::args().any(|a| a == "--tray");
    gui::run(start_hidden)
}
