//! Windows: тонкие обёртки над Win32 — окно, фокус, мониторы, диалоги, автозапуск, один экземпляр.

use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED,
    DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn h(x: isize) -> HWND {
    x as HWND
}

/// HWND окна Slint; 0, пока winit его не создал.
fn handle(w: &slint::Window) -> isize {
    use slint::winit_030::{winit::raw_window_handle::{HasWindowHandle, RawWindowHandle}, WinitWindowAccessor};
    w.with_winit_window(|w| match w.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    })
    .unwrap_or(0)
}

/// Нулевой, пока окна нет.
pub fn raw_handle(w: &slint::Window) -> HWND {
    h(handle(w))
}

/// Окно уже создано: winit делает это не сразу после `show()`.
pub fn created(w: &slint::Window) -> bool {
    handle(w) != 0
}

/// Один раз после создания окна: скруглённые углы, значок, HWND для второго запуска.
pub fn prepare(w: &slint::Window) {
    let hwnd = handle(w);
    install_wndproc(hwnd);
    round_corners(hwnd);
    let _ = std::fs::write(crate::config::dir().join("hwnd"), hwnd.to_string());
    set_icon(hwnd);
}

const WND_SUBCLASS_ID: usize = 2;
static IN_DPI_CHANGE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static IN_PAINT_PUMP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LAST_ANIM_PUMP_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OWN_FRAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn monotonic_ms() -> u64 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// Переключить перехват неклиентской области: при системной рамке отдаём её Windows.
pub fn set_own_frame(own: bool) {
    OWN_FRAME.store(own, std::sync::atomic::Ordering::Relaxed);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match msg {
        WM_NCDESTROY => {
            RemoveWindowSubclass(hwnd, Some(wnd_proc), WND_SUBCLASS_ID);
            return DefSubclassProc(hwnd, msg, wparam, lparam);
        }
        // Защита от рекурсивного WM_DPICHANGED на Windows 11 24H2+ при переносе окна между
        // мониторами с разным DPI: SetWindowPos внутри обработчика winit может снова вызвать
        // WM_DPICHANGED, из-за чего окно начинает циклически раздуваться.
        WM_DPICHANGED => {
            use std::sync::atomic::Ordering;
            if IN_DPI_CHANGE.swap(true, Ordering::AcqRel) {
                return 0;
            }
            let res = DefSubclassProc(hwnd, msg, wparam, lparam);
            IN_DPI_CHANGE.store(false, Ordering::Release);
            return res;
        }
        WM_NCCALCSIZE if wparam != 0 && OWN_FRAME.load(std::sync::atomic::Ordering::Relaxed) => {
            if IsZoomed(hwnd) != 0 {
                use windows_sys::Win32::Graphics::Gdi::{
                    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
                };
                let params = &mut *(lparam as *mut NCCALCSIZE_PARAMS);
                let mut mi: MONITORINFO = std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                    params.rgrc[0] = mi.rcWork;
                }
            }
            return 0;
        }
        WM_NCACTIVATE if OWN_FRAME.load(std::sync::atomic::Ordering::Relaxed) => return 1,
        WM_NCPAINT if OWN_FRAME.load(std::sync::atomic::Ordering::Relaxed) => return 0,
        WM_MOUSEMOVE => {
            // Высокочастотная мышь (500-8000 Гц) забивает очередь Win32 сообщениями WM_MOUSEMOVE:
            // цикл PeekMessageW в winit не выходит к AboutToWait/NewEvents, из-за чего голодают
            // низкоприоритетный WM_PAINT и таймер кадров TimerBasedFrameThrottle в Slint.
            // Периодически обновляем анимации и проталкиваем ждущий WM_PAINT поверх потока мыши
            // (winit после WM_PAINT выставляет interrupt_msg_dispatch и сразу отдаёт цикл в AboutToWait).
            use std::sync::atomic::Ordering;
            if InSendMessage() == 0 && !IN_PAINT_PUMP.swap(true, Ordering::AcqRel) {
                let now = monotonic_ms();
                let last = LAST_ANIM_PUMP_MS.load(Ordering::Relaxed);
                if now.saturating_sub(last) >= 7 {
                    LAST_ANIM_PUMP_MS.store(now, Ordering::Relaxed);
                    slint::platform::update_timers_and_animations();
                    let mut pm: MSG = std::mem::zeroed();
                    if PeekMessageW(&mut pm, hwnd, WM_PAINT, WM_PAINT, PM_REMOVE) != 0 {
                        DispatchMessageW(&pm);
                    }
                }
                IN_PAINT_PUMP.store(false, Ordering::Release);
            }
            // Если кнопки не зажаты и НЕПОСРЕДСТВЕННО следующее сообщение в очереди —
            // ещё один WM_MOUSEMOVE (без кликов/колёсика между ними), промежуточный отбрасываем.
            if wparam == 0 {
                let mut next: MSG = std::mem::zeroed();
                if PeekMessageW(&mut next, hwnd, 0, 0, PM_NOREMOVE) != 0 && next.message == WM_MOUSEMOVE {
                    return 0;
                }
            }
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

fn install_wndproc(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        SetWindowSubclass(h(hwnd), Some(wnd_proc), WND_SUBCLASS_ID, 0);
    }
}

pub fn raise(w: &slint::Window) {
    let hwnd = handle(w);
    show(hwnd);
    force_foreground(hwnd);
}

pub fn is_shown(w: &slint::Window) -> bool {
    let hwnd = handle(w);
    hwnd != 0 && is_visible(hwnd)
}

pub fn minimize(w: &slint::Window) {
    w.set_minimized(true);
}

pub fn is_minimized(w: &slint::Window) -> bool {
    is_iconic(handle(w))
}

/// Настоящее состояние окна, включая Windows Snap и Win+стрелки.
pub fn is_maximized(w: &slint::Window) -> bool {
    unsafe { IsZoomed(h(handle(w))) != 0 }
}

/// Мини-плееру не нужны Snap, разворачивание и системные края изменения размера.
/// Меняем и флаги winit, и уже созданное окно, чтобы следующая смена свойств их не вернула.
pub fn set_mini_mode(w: &slint::Window, mini: bool) {
    use slint::winit_030::{winit::{platform::windows::WindowExtWindows, window::WindowButtons}, WinitWindowAccessor};
    w.with_winit_window(|ww| {
        if mini {
            ww.set_maximized(false);
        }
        ww.set_resizable(!mini);
        ww.set_enabled_buttons(if mini { WindowButtons::CLOSE | WindowButtons::MINIMIZE } else { WindowButtons::all() });
        ww.set_skip_taskbar(mini);
    });
    let hwnd = handle(w);
    if hwnd == 0 {
        return;
    }
    unsafe {
        let style = GetWindowLongPtrW(h(hwnd), GWL_STYLE) as u32;
        let snap = WS_THICKFRAME | WS_MAXIMIZEBOX;
        let wanted = if mini { style & !snap } else { style | snap };
        if wanted != style {
            SetWindowLongPtrW(h(hwnd), GWL_STYLE, wanted as isize);
            SetWindowPos(h(hwnd), null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// Системное перетаскивание без внутреннего флага winit, который застревает после Snap.
/// Развёрнутое окно восстанавливаем под курсором перед началом движения.
pub fn start_move(w: &slint::Window) {
    let hwnd = handle(w);
    if hwnd == 0 {
        return;
    }
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        if IsZoomed(h(hwnd)) != 0 {
            let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
            wp.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            let mut rect: RECT = std::mem::zeroed();
            if GetWindowPlacement(h(hwnd), &mut wp) != 0 && GetWindowRect(h(hwnd), &mut rect) != 0 {
                let normal = wp.rcNormalPosition;
                let (width, height) = (normal.right - normal.left, normal.bottom - normal.top);
                if width > 0 && height > 0 {
                    let ratio = ((pt.x - rect.left) as f64 / (rect.right - rect.left).max(1) as f64).clamp(0.0, 1.0);
                    let x = pt.x - (ratio * width as f64) as i32;
                    let y = pt.y - 16;
                    ShowWindow(h(hwnd), SW_RESTORE);
                    SetWindowPos(h(hwnd), null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
        }
        ReleaseCapture();
        let lp = (((pt.y as u32) & 0xFFFF) << 16) | ((pt.x as u32) & 0xFFFF);
        PostMessageW(h(hwnd), WM_NCLBUTTONDOWN, HTCAPTION as usize, lp as isize);
    }
}

/// Направления 0..7 соответствуют краям и углам в интерфейсе.
pub fn start_resize(w: &slint::Window, dir: i32) {
    let hwnd = handle(w);
    if hwnd == 0 {
        return;
    }
    let code = [HTTOP, HTTOPRIGHT, HTRIGHT, HTBOTTOMRIGHT, HTBOTTOM, HTBOTTOMLEFT, HTLEFT, HTTOPLEFT]
        [dir.clamp(0, 7) as usize];
    unsafe {
        ReleaseCapture();
        PostMessageW(h(hwnd), WM_NCLBUTTONDOWN, code as usize, 0);
    }
}

/// Масштаб монитора, на котором окно.
pub fn scale(w: &slint::Window) -> f32 {
    dpi_scale(handle(w))
}

/// Посылает в winit `WM_SIZE` с актуальным `GetClientRect`, чтобы `WinitWindowAdapter::size`
/// и OpenGL/Skia surface гарантированно синхронизировались с окном (включая максимизированное
/// и после смены DPI) без `SetWindowPos` и без сброса флага `MAXIMIZED`.
pub fn notify_actual_size(w: &slint::Window) {
    let hwnd = handle(w);
    if hwnd == 0 || is_iconic(hwnd) {
        return;
    }
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetClientRect(h(hwnd), &mut r) == 0 {
            return;
        }
        let width = (r.right - r.left).max(0) as u32;
        let height = (r.bottom - r.top).max(0) as u32;
        if width == 0 || height == 0 {
            return;
        }
        let wparam = if IsZoomed(h(hwnd)) != 0 { SIZE_MAXIMIZED } else { SIZE_RESTORED } as usize;
        let lparam = ((height & 0xFFFF) << 16) | (width & 0xFFFF);
        PostMessageW(h(hwnd), WM_SIZE, wparam, lparam as isize);
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn is_visible(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(h(hwnd)) != 0 }
}

fn is_iconic(hwnd: isize) -> bool {
    unsafe { IsIconic(h(hwnd)) != 0 }
}

fn show(hwnd: isize) {
    unsafe {
        if IsIconic(h(hwnd)) != 0 {
            ShowWindow(h(hwnd), SW_RESTORE);
        } else {
            ShowWindow(h(hwnd), SW_SHOW);
        }
    }
}

pub fn hide(w: &slint::Window) {
    unsafe {
        ShowWindow(h(handle(w)), SW_HIDE);
    }
}

fn window_frame_rect(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut r as *mut _ as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        ) == 0
    };
    if !ok && unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
        return None;
    }
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut _ as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        ) == 0
            && cloaked != 0
    }
}

fn subtract_rect(rects: Vec<RECT>, cut: RECT) -> Vec<RECT> {
    let mut out = Vec::with_capacity(rects.len());
    for r in rects {
        if cut.right <= r.left || cut.left >= r.right || cut.bottom <= r.top || cut.top >= r.bottom {
            out.push(r);
            continue;
        }
        if cut.top > r.top {
            out.push(RECT { left: r.left, top: r.top, right: r.right, bottom: cut.top });
        }
        if cut.bottom < r.bottom {
            out.push(RECT { left: r.left, top: cut.bottom, right: r.right, bottom: r.bottom });
        }
        let mid_top = r.top.max(cut.top);
        let mid_bottom = r.bottom.min(cut.bottom);
        if mid_bottom > mid_top {
            if cut.left > r.left {
                out.push(RECT { left: r.left, top: mid_top, right: cut.left, bottom: mid_bottom });
            }
            if cut.right < r.right {
                out.push(RECT { left: cut.right, top: mid_top, right: r.right, bottom: mid_bottom });
            }
        }
    }
    out
}

/// Окно полностью не видно пользователю: скрыто, свёрнуто, на другом виртуальном рабочем столе
/// или целиком перекрыто непрозрачными окнами поверх него в Z-порядке.
pub fn is_occluded(w: &slint::Window) -> bool {
    let raw = handle(w);
    if raw == 0 {
        return false;
    }
    let hwnd = h(raw);
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return true;
        }
    }
    if is_cloaked(hwnd) {
        return true;
    }
    let Some(mut my) = window_frame_rect(hwnd) else {
        return false;
    };
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw > 0 && vh > 0 {
            my.left = my.left.max(vx);
            my.top = my.top.max(vy);
            my.right = my.right.min(vx + vw);
            my.bottom = my.bottom.min(vy + vh);
        }
    }
    if my.right - my.left > 4 && my.bottom - my.top > 4 {
        my.left += 1;
        my.top += 1;
        my.right -= 1;
        my.bottom -= 1;
    }
    if my.right <= my.left || my.bottom <= my.top {
        return true;
    }

    let mut uncovered = vec![my];
    let mut cur = unsafe { GetWindow(hwnd, GW_HWNDPREV) };
    let mut steps = 0usize;
    while !cur.is_null() && steps < 256 {
        steps += 1;
        let skip = unsafe {
            if IsWindowVisible(cur) == 0 || IsIconic(cur) != 0 {
                true
            } else {
                let ex = GetWindowLongW(cur, GWL_EXSTYLE) as u32;
                (ex & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW)) != 0
            }
        };
        if !skip && !is_cloaked(cur) {
            if let Some(other) = window_frame_rect(cur) {
                uncovered = subtract_rect(uncovered, other);
                if uncovered.is_empty() {
                    return true;
                }
                if uncovered.len() > 64 {
                    return false;
                }
            }
        }
        cur = unsafe { GetWindow(cur, GW_HWNDPREV) };
    }
    false
}

/// SetForegroundWindow с обходом ограничений Windows на кражу фокуса.
fn force_foreground(hwnd: isize) {
    unsafe {
        let target = h(hwnd);
        if SetForegroundWindow(target) != 0 && GetForegroundWindow() == target {
            return;
        }
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, null_mut());
        let me = GetCurrentThreadId();
        if fg_thread != 0 && fg_thread != me {
            AttachThreadInput(me, fg_thread, 1);
            BringWindowToTop(target);
            SetForegroundWindow(target);
            AttachThreadInput(me, fg_thread, 0);
        } else {
            BringWindowToTop(target);
        }
    }
}

fn dpi_scale(hwnd: isize) -> f32 {
    let dpi = unsafe { GetDpiForWindow(h(hwnd)) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

/// Значок из ресурсов нашего exe (кладёт build.rs), иначе стандартный.
pub fn app_icon(size: i32) -> HICON {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    unsafe {
        let icon = LoadImageW(GetModuleHandleW(null()), 1 as _, IMAGE_ICON, size, size, LR_DEFAULTCOLOR | LR_SHARED);
        if !icon.is_null() {
            return icon as HICON;
        }
        LoadIconW(null_mut(), IDI_APPLICATION)
    }
}

/// Значок окна в заголовке, на панели задач и в Alt+Tab.
fn set_icon(hwnd: isize) {
    unsafe {
        let big = app_icon(GetSystemMetrics(SM_CXICON));
        let small = app_icon(GetSystemMetrics(SM_CXSMICON));
        SendMessageW(h(hwnd), WM_SETICON, ICON_BIG as usize, big as isize);
        SendMessageW(h(hwnd), WM_SETICON, ICON_SMALL as usize, small as isize);
        SetClassLongPtrW(h(hwnd), GCLP_HICON, big as isize);
        SetClassLongPtrW(h(hwnd), GCLP_HICONSM, small as isize);
    }
}

/// Сообщить Проводнику Windows, что значок exe обновился (после самообновления).
pub fn notify_icon_changed(path: &std::path::Path) {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_IDLIST, SHCNF_PATHW};
    let w = wide(&path.to_string_lossy());
    unsafe {
        SHChangeNotify(SHCNE_UPDATEITEM as i32, SHCNF_PATHW, w.as_ptr().cast(), null());
        SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null());
    }
}

/// Скруглённые углы окна на Windows 11 (на 10 просто ничего не делает).
fn round_corners(hwnd: isize) {
    let pref = DWMWCP_ROUND;
    unsafe {
        DwmSetWindowAttribute(
            h(hwnd),
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &pref as *const _ as *const c_void,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// Тёмный системный заголовок окна на Windows 10 и 11.
pub fn set_dark_titlebar(w: &slint::Window, dark: bool) {
    let hwnd = handle(w);
    if hwnd == 0 {
        return;
    }
    let on: i32 = i32::from(dark);
    unsafe {
        DwmSetWindowAttribute(
            h(hwnd),
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &on as *const _ as *const c_void,
            std::mem::size_of_val(&on) as u32,
        );
    }
}

/// Прозрачное размытое стекло (Acrylic) на Windows 11 через DWM.
pub fn set_glass(w: &slint::Window, on: bool, dark: bool) {
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMSBT_NONE: i32 = 1;
    const DWMSBT_TRANSIENTWINDOW: i32 = 3; // Acrylic

    let hwnd = handle(w);
    if hwnd == 0 {
        return;
    }
    let own_frame = OWN_FRAME.load(std::sync::atomic::Ordering::Relaxed);
    let margins = if on {
        MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        }
    } else {
        MARGINS {
            cxLeftWidth: 0,
            cxRightWidth: 0,
            cyTopHeight: 0,
            cyBottomHeight: 0,
        }
    };
    let dark_val: i32 = if dark { 1 } else { 0 };
    let backdrop: i32 = if on { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE };
    unsafe {
        // При своей рамке убираем WS_CAPTION и WS_SYSMENU, чтобы DWM не рисовал системные кнопки
        // [—][□][X] поверх прозрачного окна при DwmExtendFrameIntoClientArea(-1).
        if own_frame {
            let style = GetWindowLongPtrW(h(hwnd), GWL_STYLE);
            let clean = style & !((WS_CAPTION | WS_SYSMENU) as isize);
            if clean != style {
                SetWindowLongPtrW(h(hwnd), GWL_STYLE, clean);
                SetWindowPos(
                    h(hwnd),
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
        let _ = DwmExtendFrameIntoClientArea(h(hwnd), &margins);
        let _ = DwmSetWindowAttribute(
            h(hwnd),
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark_val as *const _ as *const c_void,
            std::mem::size_of_val(&dark_val) as u32,
        );
        let _ = DwmSetWindowAttribute(
            h(hwnd),
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const c_void,
            std::mem::size_of_val(&backdrop) as u32,
        );
    }
}

/// Системный диалог выбора картинки (JPEG, PNG). `None` — пользователь отказался.
pub fn pick_image(owner: &slint::Window, title: &str) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let filter: Vec<u16> = "Изображения (*.jpg, *.png)\0*.jpg;*.jpeg;*.png\0\0".encode_utf16().collect();
    let title = wide(title);
    let mut buf = vec![0u16; 1024];
    unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = h(handle(owner));
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut ofn) == 0 {
            return None;
        }
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// Системный диалог выбора аудиофайлов, можно несколько. Пусто — пользователь отказался.
pub fn pick_audio(owner: &slint::Window, title: &str) -> Vec<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
    };
    let filter: Vec<u16> = format!("{}\0{AUDIO}\0\0", crate::i18n::tr("Аудиофайлы")).encode_utf16().collect();
    let title = wide(title);
    let mut buf = vec![0u16; 64 * 1024];
    unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = h(handle(owner));
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_ALLOWMULTISELECT | OFN_EXPLORER | OFN_NOCHANGEDIR;
        if GetOpenFileNameW(&mut ofn) == 0 {
            return Vec::new();
        }
    }
    // Один файл — полный путь; несколько — папка, затем имена, всё через \0.
    let parts: Vec<String> = buf.split(|&c| c == 0).take_while(|p| !p.is_empty()).map(String::from_utf16_lossy).collect();
    match parts.split_first() {
        Some((dir, names)) if !names.is_empty() => names.iter().map(|n| format!("{}\\{n}", dir.trim_end_matches('\\'))).collect(),
        _ => parts,
    }
}

/// Маски аудиофайлов для диалога, как `accept="audio/*"` у оригинала.
const AUDIO: &str = "*.mp3;*.flac;*.wav;*.m4a;*.aac;*.ogg;*.opus;*.wma";

/// Системный диалог выбора папки, открывается на `start`. `None` — пользователь отказался.
pub fn pick_folder(owner: &slint::Window, title: &str, start: &str) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };
    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }
    unsafe {
        // Объявляем _com до COM-объектов, чтобы они освободились раньше CoUninitialize.
        let _com = ComGuard(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        dialog.SetTitle(&HSTRING::from(title)).ok()?;
        if let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start), None) {
            let _ = dialog.SetFolder(&folder);
        }
        dialog.Show(Some(HWND(handle(owner) as *mut c_void))).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const c_void));
        path
    }
}

/// Рабочая область монитора с окном (без панели задач), в физических пикселях: лево, верх, право, низ.
pub fn work_area(w: &slint::Window) -> (i32, i32, i32, i32) {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(h(handle(w)), MONITOR_DEFAULTTONEAREST), &mut mi);
        let r = mi.rcWork;
        (r.left, r.top, r.right, r.bottom)
    }
}

/// Рабочая область монитора под курсором (нужна в `WM_DPICHANGED`, когда HWND ещё числится на старом мониторе).
pub fn work_area_at_cursor(w: &slint::Window) -> (i32, i32, i32, i32) {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) != 0 {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                let r = mi.rcWork;
                if r.right > r.left && r.bottom > r.top {
                    return (r.left, r.top, r.right, r.bottom);
                }
            }
        }
    }
    work_area(w)
}

pub fn open_url(url: &str) {
    let Some(url) = yamusic_core::api::client::browser_url(url) else {
        return;
    };
    let op = wide("open");
    let u = wide(&url);
    unsafe {
        ShellExecuteW(null_mut(), op.as_ptr(), u.as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

/// Открыть папку в проводнике (если передана директория) или выделить файл в его папке.
pub fn reveal_file(path: &str) {
    use std::os::windows::process::CommandExt;
    let clean = path.replace('"', "");
    if std::path::Path::new(&clean).is_dir() {
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("\"{clean}\"")).spawn();
    } else {
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{clean}\"")).spawn();
    }
}

/// Отдать системе память, которую процесс сейчас не трогает (в основном —
/// буферы драйвера видеокарты). Вызываем, когда окно спрятано в трей.
pub fn trim_memory() {
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Отдать системе свободные блоки кучи (после выброса обложек) и ужать рабочий набор.
pub fn release_memory() {
    use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapCompact};
    unsafe {
        HeapCompact(GetProcessHeap(), 0);
    }
    trim_memory();
}

/// Светлая ли тема Windows для приложений.
pub fn system_light_theme() -> bool {
    light_theme("AppsUseLightTheme")
}

/// Тема панели задач и её миниатюр, она бывает не такой, как у окон.
pub fn taskbar_light_theme() -> bool {
    light_theme("SystemUsesLightTheme")
}

fn light_theme(name: &str) -> bool {
    let path = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide(name);
    let mut value: u32 = 1;
    let mut size = 4u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut value as *mut u32 as *mut c_void, &mut size);
    }
    value != 0
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "yamusic_rusted";

/// Команда автозапуска: этот exe, сразу в трее.
fn autostart_command() -> Option<String> {
    Some(format!("\"{}\" --tray", std::env::current_exe().ok()?.display()))
}

/// Записан ли автозапуск вместе с Windows.
pub fn autostart_enabled() -> bool {
    let (key, name) = (wide(RUN_KEY), wide(RUN_NAME));
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == 0 }
}

/// Включить или выключить автозапуск (HKCU\…\Run, права администратора не нужны).
pub fn set_autostart(on: bool) -> bool {
    let (key, name) = (wide(RUN_KEY), wide(RUN_NAME));
    unsafe {
        if !on {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
            return r == 0 || r == ERROR_FILE_NOT_FOUND;
        }
        let Some(cmd) = autostart_command() else { return false };
        let data = wide(&cmd);
        RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32) == 0
    }
}

/// Exe перенесли в другую папку — поправить путь в автозапуске, если он включён.
pub fn refresh_autostart() {
    if autostart_enabled() {
        set_autostart(true);
    }
}

fn is_window(hwnd: isize) -> bool {
    unsafe { IsWindow(h(hwnd)) != 0 }
}

/// Занять мьютекс единственного экземпляра. Если он уже чей-то — отпустить свою ссылку,
/// чтобы мьютекс исчез вместе с тем процессом.
pub fn claim_instance() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name = wide(r"Local\yamusic_rs_single_instance");
    unsafe {
        let m = CreateMutexW(null(), 0, name.as_ptr());
        if m.is_null() {
            return false;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(m);
            return false;
        }
        true
    }
}

fn is_our_window(hwnd: isize) -> bool {
    if hwnd == 0 || !is_window(hwnd) {
        return false;
    }
    let mut title = [0u16; 256];
    let n = unsafe { GetWindowTextW(h(hwnd), title.as_mut_ptr(), title.len() as i32) };
    if n <= 0 {
        return false;
    }
    let text = String::from_utf16_lossy(&title[..n as usize]);
    text == env!("APP_NAME") || text.starts_with(env!("APP_NAME"))
}

/// Второй запуск: показать окно работающего экземпляра.
pub fn wake_existing() {
    if crate::tray::wake_existing() {
        return;
    }
    let hwnd: isize = std::fs::read_to_string(crate::config::dir().join("hwnd")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    if is_our_window(hwnd) {
        show(hwnd);
        force_foreground(hwnd);
    }
}

/// Перед выходом: убрать значок из трея, снять хук клавиш громкости и HWND для второго запуска.
pub fn cleanup() {
    crate::volume_keys::stop();
    crate::tray::remove();
    let _ = std::fs::remove_file(crate::config::dir().join("hwnd"));
}

pub fn config_base() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into()))
}

pub fn music_dir() -> PathBuf {
    PathBuf::from(std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into())).join("Music")
}

pub fn hostname() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

/// Скопировать текст в буфер обмена.
pub fn copy_text(text: &str) {
    const CF_UNICODETEXT: u32 = 13;
    let data: Vec<u8> = wide(text).iter().flat_map(|c| c.to_le_bytes()).collect();
    set_clipboard(CF_UNICODETEXT, &data);
}

/// Положить в буфер обмена картинку RGBA.
pub fn copy_image(width: u32, height: u32, rgba: &[u8]) {
    const CF_DIB: u32 = 8;
    // BITMAPINFOHEADER: 32 бита BGRA, отрицательная высота — строки сверху вниз.
    let mut data = Vec::with_capacity(40 + rgba.len());
    for v in [40u32, width, height.wrapping_neg()] {
        data.extend_from_slice(&v.to_le_bytes());
    }
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&32u16.to_le_bytes());
    data.extend_from_slice(&[0; 24]);
    data.extend(rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]));
    set_clipboard(CF_DIB, &data);
}

fn set_clipboard(format: u32, data: &[u8]) {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    unsafe {
        // Буфер может быть на миг занят другой программой.
        let opened = (0..10).any(|_| {
            let ok = OpenClipboard(null_mut()) != 0;
            if !ok {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            ok
        });
        if !opened {
            return;
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if !mem.is_null() {
            let dst = GlobalLock(mem);
            // После удачного SetClipboardData памятью владеет система.
            if dst.is_null() {
                GlobalFree(mem);
            } else {
                std::ptr::copy_nonoverlapping(data.as_ptr(), dst.cast::<u8>(), data.len());
                GlobalUnlock(mem);
                if SetClipboardData(format, mem).is_null() {
                    GlobalFree(mem);
                }
            }
        }
        CloseClipboard();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn subtract_rect_detects_single_and_split_full_occlusion() {
        let base = vec![r(100, 100, 500, 400)];
        // Один развёрнутый браузер перекрывает окно целиком.
        assert!(subtract_rect(base.clone(), r(0, 0, 1920, 1080)).is_empty());
        // Два соседних окна рядом перекрывают окно целиком.
        let half = subtract_rect(base.clone(), r(0, 0, 300, 1080));
        assert!(!half.is_empty());
        assert!(subtract_rect(half, r(300, 0, 1920, 1080)).is_empty());
        // Частичное перекрытие оставляет видимую область.
        let partial = subtract_rect(base, r(0, 0, 490, 400));
        assert_eq!(partial.len(), 1);
        assert_eq!((partial[0].left, partial[0].right), (490, 500));
    }
}
