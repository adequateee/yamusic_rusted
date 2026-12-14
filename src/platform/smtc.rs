//! Системный плеер Windows (SMTC): карточка с треком и обложкой в панели Windows,
//! медиаклавиши клавиатуры и кнопки Bluetooth-наушников.

use crate::api::Track;
use crate::config::log;
use crate::player::{Player, Shared};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{factory, Interface, GUID, HSTRING, PCWSTR};
use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{
    DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
};
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    STGM_READ,
};
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, PeekMessageW, RegisterClassW,
    TranslateMessage, MSG, PM_REMOVE, WNDCLASSW,
};

const AUMID: &str = "YandexMusic.Rusted";

/// `System.AppUserModel.ID` (`{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}`, pid 5).
const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
    pid: 5,
};

/// Задаёт AppUserModelID процесса, чтобы Windows 11 показывала имя и значок приложения
/// в карточке системного плеера вместо «Unknown app». Вызывать в начале `main()` до создания окон.
pub fn register_app_id() {
    let aumid = crate::sys::wide(AUMID);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(aumid.as_ptr());
    }
}

/// Команда от системного плеера Windows. Время — в секундах.
pub enum Event {
    Play,
    Pause,
    Next,
    Prev,
    Seek(f32),
}

/// Запустить интеграцию с Windows SMTC в отдельном потоке.
pub fn spawn(player: Player, on_event: impl Fn(Event) + Send + Sync + 'static) {
    let started = std::thread::Builder::new().name("smtc".into()).spawn(move || {
        if let Err(e) = run(player, Arc::new(on_event)) {
            log(format!("SMTC: {e}"));
        }
    });
    if let Err(e) = started {
        log(format!("SMTC: поток не запустился: {e}"));
    }
}

/// Создаёт или обновляет ярлык в меню «Пуск» с нашим `AppUserModelID`: по нему Windows 11
/// подставляет имя и значок приложения в карточку системного плеера. Если ярлык уже указывает
/// на этот же exe с нужным `AppUserModelID`, файл не трогаем.
fn ensure_start_menu_shortcut() -> windows::core::Result<()> {
    let Ok(exe) = std::env::current_exe() else {
        return Ok(());
    };
    let programs = crate::sys::config_base().join(r"Microsoft\Windows\Start Menu\Programs");
    if !programs.is_dir() {
        return Ok(());
    }
    let lnk = programs.join(format!("{}.lnk", env!("APP_NAME")));
    if lnk.exists() && shortcut_matches(&lnk, &exe) {
        return Ok(());
    }
    write_shortcut(&lnk, &exe)
}

fn shortcut_matches(lnk: &Path, exe: &Path) -> bool {
    let lnk_w = HSTRING::from(lnk.as_os_str());
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let Ok(file) = link.cast::<IPersistFile>() else {
            return false;
        };
        if file.Load(PCWSTR(lnk_w.as_ptr()), STGM_READ).is_err() {
            return false;
        }
        let mut buf = [0u16; 1024];
        if link.GetPath(&mut buf, null_mut(), 0).is_err() {
            return false;
        }
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let target = String::from_utf16_lossy(&buf[..n]);
        if target.to_lowercase() != exe.to_string_lossy().to_lowercase() {
            return false;
        }
        let Ok(store) = link.cast::<IPropertyStore>() else {
            return false;
        };
        let Ok(val) = store.GetValue(&PKEY_APP_USER_MODEL_ID) else {
            return false;
        };
        val.to_string() == AUMID
    }
}

fn write_shortcut(lnk: &Path, exe: &Path) -> windows::core::Result<()> {
    let exe_w = HSTRING::from(exe.as_os_str());
    let lnk_w = HSTRING::from(lnk.as_os_str());
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(exe_w.as_ptr()))?;
        link.SetIconLocation(PCWSTR(exe_w.as_ptr()), 0)?;
        let store: IPropertyStore = link.cast()?;
        let val = PROPVARIANT::from(AUMID);
        store.SetValue(&PKEY_APP_USER_MODEL_ID, &val)?;
        store.Commit()?;
        let file: IPersistFile = link.cast()?;
        file.Save(PCWSTR(lnk_w.as_ptr()), true)?;
    }
    Ok(())
}

fn create_hidden_window() -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(null());
        let class = crate::sys::wide("yamusic_rs_smtc");
        let title = crate::sys::wide(env!("APP_NAME"));
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(DefWindowProcW);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if hwnd.is_null() {
            None
        } else {
            Some(HWND(hwnd as *mut _))
        }
    }
}

fn pump_messages() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn run(
    player: Player,
    on_event: Arc<dyn Fn(Event) + Send + Sync>,
) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if let Err(e) = ensure_start_menu_shortcut() {
        log(format!("SMTC: не удалось обновить ярлык в меню Пуск: {e}"));
    }
    let Some(hwnd) = create_hidden_window() else {
        log("SMTC: не удалось создать служебное окно");
        return Ok(());
    };

    let interop: ISystemMediaTransportControlsInterop =
        factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
    let smtc: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd)? };

    smtc.SetIsEnabled(true)?;
    smtc.SetIsPlayEnabled(true)?;
    smtc.SetIsPauseEnabled(true)?;
    smtc.SetIsStopEnabled(true)?;
    smtc.SetIsNextEnabled(false)?;
    smtc.SetIsPreviousEnabled(false)?;
    smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;

    let cb = on_event.clone();
    let _btn_token = smtc.ButtonPressed(&TypedEventHandler::<
        SystemMediaTransportControls,
        SystemMediaTransportControlsButtonPressedEventArgs,
    >::new(move |_, args| {
        if let Some(args) = args.as_ref() {
            if let Ok(btn) = args.Button() {
                match btn {
                    SystemMediaTransportControlsButton::Play => cb(Event::Play),
                    SystemMediaTransportControlsButton::Pause
                    | SystemMediaTransportControlsButton::Stop => cb(Event::Pause),
                    SystemMediaTransportControlsButton::Next => cb(Event::Next),
                    SystemMediaTransportControlsButton::Previous => cb(Event::Prev),
                    _ => {}
                }
            }
        }
        Ok(())
    }))?;

    let cb = on_event;
    let _seek_token = smtc.PlaybackPositionChangeRequested(&TypedEventHandler::<
        SystemMediaTransportControls,
        PlaybackPositionChangeRequestedEventArgs,
    >::new(move |_, args| {
        if let Some(args) = args.as_ref() {
            if let Ok(pos) = args.RequestedPlaybackPosition() {
                let secs = (pos.Duration as f64 / 10_000_000.0).max(0.0) as f32;
                cb(Event::Seek(secs));
            }
        }
        Ok(())
    }))?;

    let mut last_track: Option<String> = None;
    let mut last_cover: Option<String> = None;
    let mut cover_stream_applied: Option<String> = None;
    let mut last_status: Option<MediaPlaybackStatus> = None;
    let mut last_duration: f32 = 0.0;
    let mut last_pos: Option<(Instant, f32)> = None;
    let cover_fetcher = CoverFetcher::new();

    loop {
        pump_messages();
        let s = player.state();
        let id = s.track.as_ref().map(|t| t.id.clone());
        let cover = s.track.as_ref().and_then(smtc_cover_url);
        let track_changed = id != last_track;
        let cover_changed = !track_changed && cover != last_cover;

        if track_changed || cover_changed {
            let has = s.track.is_some();
            if track_changed {
                let _ = smtc.SetIsNextEnabled(has);
                let _ = smtc.SetIsPreviousEnabled(has);
                last_duration = 0.0;
                last_pos = None;
            }
            let cached_bytes = cover.as_deref().and_then(|u| cover_fetcher.get_or_request(u));
            if cached_bytes.is_some() {
                cover_stream_applied = cover.clone();
            } else {
                cover_stream_applied = None;
            }
            update_metadata(&smtc, s.track.as_ref(), cover.as_deref(), cached_bytes.as_deref());
            last_track = id;
            last_cover = cover.clone();
        } else if let Some(ref url) = cover {
            if cover_stream_applied.as_deref() != Some(url.as_str()) {
                if let Some(bytes) = cover_fetcher.take_ready(url) {
                    update_metadata(&smtc, s.track.as_ref(), Some(url.as_str()), Some(&bytes));
                    cover_stream_applied = Some(url.clone());
                }
            }
        }

        let st = playback_status(&s);
        let status_changed = Some(st) != last_status;
        if status_changed {
            let _ = smtc.SetPlaybackStatus(st);
            last_status = Some(st);
        }

        let dur = effective_duration(&s);
        let dur_changed = (dur - last_duration).abs() > 0.5;
        let expected = last_pos
            .map(|(at, pos)| if s.playing { pos + at.elapsed().as_secs_f32() } else { pos });
        let jumped = expected.is_some_and(|e| (e - s.position).abs() > 1.5);

        if s.track.is_some() && dur > 0.0 && (track_changed || status_changed || dur_changed || jumped)
        {
            update_timeline(&smtc, s.position, dur);
            last_duration = dur;
        }
        last_pos = Some((Instant::now(), s.position));

        std::thread::sleep(Duration::from_millis(300));
    }
}

fn playback_status(s: &Shared) -> MediaPlaybackStatus {
    match (&s.track, s.playing) {
        (None, _) => MediaPlaybackStatus::Closed,
        (Some(_), true) => MediaPlaybackStatus::Playing,
        (Some(_), false) => MediaPlaybackStatus::Paused,
    }
}

fn effective_duration(s: &Shared) -> f32 {
    if s.duration > 0.0 {
        s.duration
    } else if let Some(t) = &s.track {
        if t.duration_ms > 0 {
            t.duration_ms as f32 / 1000.0
        } else {
            0.0
        }
    } else {
        0.0
    }
}

fn smtc_cover_url(t: &Track) -> Option<String> {
    yamusic_core::data::covers::track_url(t, 400)
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
}

fn update_metadata(
    smtc: &SystemMediaTransportControls,
    track: Option<&Track>,
    cover_url: Option<&str>,
    cover_bytes: Option<&[u8]>,
) {
    let Ok(updater) = smtc.DisplayUpdater() else { return };
    let _ = updater.ClearAll();
    let Some(t) = track else {
        let _ = updater.Update();
        return;
    };
    let _ = updater.SetType(MediaPlaybackType::Music);
    if let Ok(music) = updater.MusicProperties() {
        let title = if t.version.is_empty() {
            t.title.clone()
        } else {
            format!("{} ({})", t.title, t.version)
        };
        let _ = music.SetTitle(&HSTRING::from(&title));
        let _ = music.SetArtist(&HSTRING::from(&t.artists));
        if !t.album_title.is_empty() {
            let _ = music.SetAlbumTitle(&HSTRING::from(&t.album_title));
        }
    }
    let mut thumb_set = false;
    if let Some(bytes) = cover_bytes {
        if let Ok(thumb) = thumbnail_from_bytes(bytes) {
            if updater.SetThumbnail(&thumb).is_ok() {
                thumb_set = true;
            }
        }
    }
    if !thumb_set {
        if let Some(url) = cover_url {
            if let Ok(uri) = Uri::CreateUri(&HSTRING::from(url)) {
                if let Ok(thumb) = RandomAccessStreamReference::CreateFromUri(&uri) {
                    let _ = updater.SetThumbnail(&thumb);
                }
            }
        }
    }
    let _ = updater.Update();
}

fn thumbnail_from_bytes(bytes: &[u8]) -> windows::core::Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.FlushAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

/// Проверяет, что обложка в формате JPEG или PNG (которые гарантированно декодирует Windows WIC).
/// Если пришёл WebP или другой формат — перекодирует в PNG.
fn ensure_wic_compatible(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.len() < 8 {
        return None;
    }
    let is_jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let is_png = bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    if is_jpeg || is_png {
        return Some(bytes);
    }
    let img = image::load_from_memory(&bytes).ok()?;
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

type ReadyCover = Arc<Mutex<Option<(String, Vec<u8>)>>>;

struct CoverFetcher {
    http: Option<reqwest::blocking::Client>,
    in_flight: Arc<Mutex<Option<String>>>,
    ready: ReadyCover,
}

impl CoverFetcher {
    fn new() -> Self {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .ok();
        Self {
            http,
            in_flight: Arc::new(Mutex::new(None)),
            ready: Arc::new(Mutex::new(None)),
        }
    }

    /// Берёт обложку из дискового кэша мгновенно, иначе ставит фоновую загрузку без блокировки SMTC.
    fn get_or_request(&self, url: &str) -> Option<Vec<u8>> {
        if let Some(bytes) = yamusic_core::data::images::disk_read(url) {
            if let Some(norm) = ensure_wic_compatible(bytes) {
                return Some(norm);
            }
        }
        let http = self.http.clone()?;
        {
            let mut cur = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
            if cur.as_deref() == Some(url) {
                return None;
            }
            *cur = Some(url.to_string());
        }
        let url_owned = url.to_string();
        let in_flight = self.in_flight.clone();
        let ready = self.ready.clone();
        let _ = std::thread::Builder::new().name("smtc-cover".into()).spawn(move || {
            let downloaded = http
                .get(&url_owned)
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.bytes())
                .ok()
                .map(|b| b.to_vec());
            if let Some(raw) = downloaded {
                yamusic_core::data::images::disk_write(&url_owned, &raw);
                if let Some(norm) = ensure_wic_compatible(raw) {
                    let still_wanted = in_flight
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_deref()
                        == Some(url_owned.as_str());
                    if still_wanted {
                        *ready.lock().unwrap_or_else(|e| e.into_inner()) = Some((url_owned, norm));
                    }
                }
            }
        });
        None
    }

    fn take_ready(&self, url: &str) -> Option<Vec<u8>> {
        let mut guard = self.ready.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|(u, _)| u == url) {
            guard.take().map(|(_, b)| b)
        } else {
            None
        }
    }
}

fn update_timeline(smtc: &SystemMediaTransportControls, position: f32, duration: f32) {
    let Ok(tl) = SystemMediaTransportControlsTimelineProperties::new() else { return };
    let end = ticks(duration);
    let pos = ticks(position.clamp(0.0, duration));
    let _ = tl.SetStartTime(ticks(0.0));
    let _ = tl.SetMinSeekTime(ticks(0.0));
    let _ = tl.SetEndTime(end);
    let _ = tl.SetMaxSeekTime(end);
    let _ = tl.SetPosition(pos);
    let _ = smtc.UpdateTimelineProperties(&tl);
}

fn ticks(secs: f32) -> TimeSpan {
    TimeSpan { Duration: (secs.max(0.0) as f64 * 10_000_000.0) as i64 }
}

#[cfg(test)]
mod tests {
    use super::ensure_wic_compatible;

    #[test]
    fn jpeg_and_png_pass_through_unchanged() {
        let jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F'];
        assert_eq!(ensure_wic_compatible(jpg.clone()), Some(jpg));
        let png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0];
        assert_eq!(ensure_wic_compatible(png.clone()), Some(png));
    }

    #[test]
    fn rejects_empty_or_garbage_bytes() {
        assert_eq!(ensure_wic_compatible(vec![]), None);
        assert_eq!(ensure_wic_compatible(b"not an image at all".to_vec()), None);
    }
}
