//! Linux: окно через winit, пути XDG, один экземпляр через unix-сокет, диалоги zenity/kdialog.

use slint::winit_030::{winit, WinitWindowAccessor};
use std::io::Read;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// Как app_id в main.rs и имя .desktop в пакете.
const APP_ID: &str = "yamusic_rusted";

/// Имя и значок в микшере громкости. Звук идёт через ALSA, и без этого PulseAudio и PipeWire
/// показывают поток как «ALSA plug-in [yamusic_rusted]». PULSE_PROP_* читает модуль pulse из
/// alsa-plugins, PIPEWIRE_PROPS — pipewire-alsa. Заданное пользователем не трогаем.
/// Вызывать первым делом в main: менять окружение, когда есть другие потоки, нельзя.
pub fn audio_identity() {
    let name = env!("APP_NAME");
    let set = |key: &str, value: &str| {
        if std::env::var_os(key).is_none() {
            std::env::set_var(key, value);
        }
    };
    set("PULSE_PROP_application.name", name);
    set("PULSE_PROP_application.icon_name", APP_ID);
    set("PULSE_PROP_media.role", "music");
    set("PIPEWIRE_PROPS", &format!(r#"{{ application.name = "{name}" application.icon-name = {APP_ID} media.role = Music }}"#));
}

pub fn created(w: &slint::Window) -> bool {
    w.with_winit_window(|_| ()).is_some()
}

/// Значок окна для X11 (`_NET_WM_ICON`). На Wayland его берут из .desktop по app_id.
pub fn prepare(w: &slint::Window) {
    let Ok(img) = image::load_from_memory(include_bytes!("../../../packaging/icons/256.png")) else { return };
    let img = img.to_rgba8();
    let (iw, ih) = img.dimensions();
    if let Ok(icon) = winit::window::Icon::from_rgba(img.into_raw(), iw, ih) {
        w.with_winit_window(|w| w.set_window_icon(Some(icon)));
    }
}

pub fn set_glass(_w: &slint::Window, _on: bool, _dark: bool) {}

pub fn is_occluded(w: &slint::Window) -> bool {
    w.is_minimized()
}

/// Wayland не сообщает, что окно развернули из панели, и Slint считает его свёрнутым до сих пор:
/// следующая просьба свернуть до winit уже не доходит. Поэтому сначала сбрасываем это состояние.
pub fn minimize(w: &slint::Window) {
    w.set_minimized(false);
    w.set_minimized(true);
}

/// Wayland не даёт приложению забрать фокус без токена активации, там окно просто покажется.
pub fn raise(w: &slint::Window) {
    w.set_minimized(false);
    w.with_winit_window(|w| w.focus_window());
}

/// Спрятать окно в трей (на Wayland Slint закрывает поверхность, на X11 скрывает окно).
pub fn hide(w: &slint::Window) {
    let _ = w.hide();
}

/// Показано ли сейчас окно.
pub fn is_shown(w: &slint::Window) -> bool {
    w.is_visible()
}

pub fn scale(w: &slint::Window) -> f32 {
    w.with_winit_window(|w| w.scale_factor() as f32).unwrap_or(1.0)
}

/// Монитор с окном целиком: панели окружения winit не знает. На Wayland монитор
/// бывает неизвестен — тогда отсчёт от размера окна.
pub fn work_area(w: &slint::Window) -> (i32, i32, i32, i32) {
    w.with_winit_window(|w| {
        let m = w.current_monitor()?;
        let (p, s) = (m.position(), m.size());
        Some((p.x, p.y, p.x + s.width as i32, p.y + s.height as i32))
    })
    .flatten()
    .unwrap_or_else(|| {
        let s = w.size();
        (0, 0, s.width as i32, s.height as i32)
    })
}

/// Запустить диалог и вернуть выбранный путь. Диалог модальный, как и на Windows.
fn dialog(cmd: &str, args: &[&str]) -> Option<Option<String>> {
    let out = Command::new(cmd).args(args).stderr(Stdio::null()).output().ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string();
    Some((out.status.success() && !path.is_empty()).then_some(path))
}

pub fn pick_image(_: &slint::Window, title: &str) -> Option<String> {
    dialog("zenity", &["--file-selection", "--title", title, "--file-filter", "*.jpg *.jpeg *.png"])
        .or_else(|| dialog("kdialog", &["--title", title, "--getopenfilename", ".", "*.jpg *.jpeg *.png"]))
        .flatten()
}

pub fn pick_audio(_: &slint::Window, title: &str) -> Vec<String> {
    let masks = "*.mp3 *.flac *.wav *.m4a *.aac *.ogg *.opus *.wma";
    dialog("zenity", &["--file-selection", "--multiple", "--separator", "\n", "--title", title, "--file-filter", masks])
        .or_else(|| dialog("kdialog", &["--title", title, "--getopenfilename", ".", masks, "--multiple", "--separate-output"]))
        .flatten()
        .map(|list| list.lines().map(String::from).collect())
        .unwrap_or_default()
}

pub fn pick_folder(_: &slint::Window, title: &str, start: &str) -> Option<String> {
    let trimmed = start.trim();
    let start = if trimmed.is_empty() {
        format!("{}/", home().to_string_lossy().trim_end_matches('/'))
    } else if trimmed == "/" {
        "/".to_string()
    } else {
        format!("{}/", trimmed.trim_end_matches('/'))
    };
    dialog("zenity", &["--file-selection", "--directory", "--title", title, "--filename", &start])
        .or_else(|| dialog("kdialog", &["--title", title, "--getexistingdirectory", &start]))
        .flatten()
}

fn xdg_open(target: &str) {
    if let Ok(mut child) = Command::new("xdg-open").arg(target).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

pub fn open_url(url: &str) {
    let Some(url) = yamusic_core::api::client::browser_url(url) else {
        return;
    };
    xdg_open(&url);
}

/// Открыть папку в файловом менеджере (если передана директория) или папку файла.
pub fn reveal_file(path: &str) {
    let p = std::path::Path::new(path);
    if p.is_dir() {
        xdg_open(&p.to_string_lossy());
    } else if let Some(dir) = p.parent() {
        xdg_open(&dir.to_string_lossy());
    }
}

pub fn trim_memory() {
    #[cfg(target_env = "gnu")]
    unsafe {
        extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        malloc_trim(0);
    }
}

pub fn release_memory() {
    trim_memory();
}

/// Тема из настроек окружения через xdg-desktop-portal: 1 — тёмная, 2 — светлая,
/// 0 — без предпочтения. Портала нет — считаем светлой, как Windows без ключа в реестре.
pub fn system_light_theme() -> bool {
    let out = Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "2",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            "color-scheme",
        ])
        .stderr(Stdio::null())
        .output();
    !matches!(out, Ok(o) if String::from_utf8_lossy(&o.stdout).contains("uint32 1"))
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

pub fn config_base() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}

pub fn cache_base() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache")
}

/// Папка «Музыка» из user-dirs.dirs: в русской локали это ~/Музыка.
pub fn music_dir() -> PathBuf {
    let dirs = std::fs::read_to_string(config_base().join("user-dirs.dirs")).unwrap_or_default();
    dirs.lines()
        .find_map(|l| l.strip_prefix("XDG_MUSIC_DIR="))
        .map(|v| v.trim().trim_matches('"').replace("$HOME", &home().to_string_lossy()))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join("Music"))
}

pub fn hostname() -> Option<String> {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").ok()?;
    Some(name.trim().to_string()).filter(|n| !n.is_empty())
}

thread_local! {
    /// На X11 текст живёт в буфере, пока жив его владелец, поэтому буфер держим всё время.
    static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) };
}

pub fn copy_text(text: &str) {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        if let Some(c) = c.as_mut() {
            let _ = c.set_text(text);
        }
    });
}

/// Положить в буфер обмена картинку RGBA.
pub fn copy_image(width: u32, height: u32, rgba: &[u8]) {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        if let Some(c) = c.as_mut() {
            let image = arboard::ImageData { width: width as usize, height: height as usize, bytes: rgba.into() };
            let _ = c.set_image(image);
        }
    });
}

fn autostart_file() -> PathBuf {
    config_base().join("autostart").join(format!("{APP_ID}.desktop"))
}

pub fn autostart_enabled() -> bool {
    autostart_file().exists()
}

fn escape_desktop_exec(path: &str) -> Option<String> {
    if path.is_empty() || path.contains('\n') || path.contains('\r') {
        return None;
    }
    let mut out = String::with_capacity(path.len() + 4);
    for ch in path.chars() {
        match ch {
            '\\' | '"' | '`' | '$' => {
                out.push('\\');
                out.push(ch);
            }
            '%' => out.push_str("%%"),
            _ => out.push(ch),
        }
    }
    Some(out)
}

/// Запись в ~/.config/autostart. Без трея запускаемся с окном, а не скрытыми.
pub fn set_autostart(on: bool) -> bool {
    let file = autostart_file();
    if !on {
        return std::fs::remove_file(&file).is_ok() || !file.exists();
    }
    // Из AppImage current_exe указывает внутрь временного монтирования, а сам файл
    // рантайм AppImage кладёт в $APPIMAGE.
    let Some(exe) = std::env::var_os("APPIMAGE")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
    else {
        return false;
    };
    let Some(escaped) = escape_desktop_exec(&exe.to_string_lossy()) else {
        return false;
    };
    let entry = format!("[Desktop Entry]\nType=Application\nName={}\nExec=\"{escaped}\"\nIcon={APP_ID}\n", env!("APP_NAME"));
    file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&file, entry).is_ok()
}

pub fn refresh_autostart() {
    if autostart_enabled() {
        set_autostart(true);
    }
}

fn socket_path() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty() && p.is_absolute()) {
        Some(dir) => dir.join(format!("{APP_ID}.sock")),
        None => std::env::temp_dir().join(format!("{APP_ID}-{}.sock", std::env::var("USER").unwrap_or_default())),
    }
}

fn lock_path() -> PathBuf {
    socket_path().with_extension("lock")
}

static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);
static LOCK_FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);
static OWNED_SOCKET: AtomicBool = AtomicBool::new(false);

/// Занять сокет единственного экземпляра. Файловая блокировка `.lock` исключает гонку TOCTOU
/// между двумя одновременными запусками и защищает сокет работающего экземпляра.
pub fn claim_instance() -> bool {
    let lock = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(lock_path())
    {
        Ok(f) => f,
        Err(_) => return true,
    };
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return false,
        Err(_) => return true,
    }
    let path = socket_path();
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else {
        return true;
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    *LOCK_FILE.lock().unwrap() = Some(lock);
    *LISTENER.lock().unwrap() = Some(listener);
    OWNED_SOCKET.store(true, Ordering::Release);
    true
}

/// Второй запуск: попросить работающий экземпляр показать окно.
pub fn wake_existing() {
    use std::io::Write;
    if let Ok(mut s) = UnixStream::connect(socket_path()) {
        let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
        let _ = s.write_all(b"show");
    }
}

/// Звать `f` из фонового потока, когда второй запуск просит показать окно.
/// Пустое соединение — это проверка, на неё не реагируем.
pub fn on_wake(f: impl Fn() + Send + 'static) {
    let Some(listener) = LISTENER.lock().unwrap().take() else { return };
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4];
            if s.read(&mut buf).is_ok_and(|n| n > 0) {
                f();
            }
        }
    });
}

pub fn cleanup() {
    super::tray::remove();
    if OWNED_SOCKET.swap(false, Ordering::AcqRel) {
        let _ = std::fs::remove_file(socket_path());
        let _ = std::fs::remove_file(lock_path());
        *LOCK_FILE.lock().unwrap() = None;
    }
}
