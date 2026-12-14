//! Кнопки «Назад», «Воспроизведение» и «Вперёд» под миниатюрой окна на панели задач.

use crate::config::log;
use crate::sys::wide;
use crate::tray::{emit, Event};
use std::cell::RefCell;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{
    ITaskbarList3, TaskbarList, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THUMBBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::HICON;
use windows_sys::Win32::Foundation::{HWND as RawHwnd, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetSystemMetrics, RegisterWindowMessageW, ICONINFO, SM_CXSMICON, WM_COMMAND,
    WM_NCDESTROY,
};

const PREV: u32 = 1;
const PLAY: u32 = 2;
const NEXT: u32 = 3;

#[derive(Clone, Copy, PartialEq)]
struct State {
    has_track: bool,
    playing: bool,
}

#[derive(Clone, Copy)]
enum Glyph {
    Prev,
    Play,
    Pause,
    Next,
}

struct Bar {
    list: ITaskbarList3,
    hwnd: RawHwnd,
    /// Windows шлёт его, когда у окна появляется кнопка на панели задач: и после трея тоже.
    button_created: u32,
    /// В порядке `Glyph`.
    icons: [HICON; 4],
    state: State,
}

impl Drop for Bar {
    fn drop(&mut self) {
        for icon in self.icons {
            if !icon.0.is_null() {
                unsafe {
                    DestroyIcon(icon.0 as _);
                }
            }
        }
    }
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
    static LAST_INSTALL_FAIL: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

const INSTALL_RETRY_BACKOFF: std::time::Duration = std::time::Duration::from_secs(30);

impl Glyph {
    /// Закрашена ли точка: координаты от 0 до 1.
    fn covers(self, x: f32, y: f32) -> bool {
        let triangle = |left: f32, right: f32| x >= left && (y - 0.5).abs() <= 0.34 * (right - x) / (right - left);
        let bar = |left: f32, right: f32| x >= left && x <= right && (y - 0.5).abs() <= 0.32;
        match self {
            Glyph::Play => triangle(0.26, 0.84),
            Glyph::Pause => bar(0.24, 0.41) || bar(0.59, 0.76),
            Glyph::Next => triangle(0.18, 0.7) || bar(0.7, 0.82),
            Glyph::Prev => Glyph::Next.covers(1.0 - x, y),
        }
    }

    fn icon(self, size: i32, ink: u8) -> HICON {
        if size <= 0 {
            return HICON(std::ptr::null_mut());
        }
        const SUB: i32 = 4;
        let at = |p: i32, s: i32| (p as f32 + (s as f32 + 0.5) / SUB as f32) / size as f32;
        let mut bgra = Vec::with_capacity((size as usize) * (size as usize) * 4);
        for y in 0..size {
            for x in 0..size {
                let hits = (0..SUB * SUB).filter(|s| self.covers(at(x, s % SUB), at(y, s / SUB))).count();
                bgra.extend([ink, ink, ink, (hits * 255 / (SUB * SUB) as usize) as u8]);
            }
        }
        // 1-bpp маска с WORD-выравниванием строк.
        let stride = (size as usize).div_ceil(16) * 2;
        let mask_bits = vec![0u8; stride * size as usize];
        unsafe {
            let color = CreateBitmap(size, size, 1, 32, bgra.as_ptr() as _);
            let mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr() as _);
            let icon = if !color.is_null() && !mask.is_null() {
                CreateIconIndirect(&ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color })
            } else {
                std::ptr::null_mut()
            };
            if !color.is_null() {
                DeleteObject(color);
            }
            if !mask.is_null() {
                DeleteObject(mask);
            }
            HICON(icon)
        }
    }
}

impl Bar {
    fn buttons(&self) -> [THUMBBUTTON; 3] {
        let State { has_track, playing } = self.state;
        let play = if playing { (Glyph::Pause, "Пауза") } else { (Glyph::Play, "Воспроизведение") };
        [(PREV, (Glyph::Prev, "Предыдущая песня")), (PLAY, play), (NEXT, (Glyph::Next, "Следующая песня"))].map(|(id, (glyph, tip))| {
            let mut b = THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: id,
                hIcon: self.icons[glyph as usize],
                dwFlags: if has_track { THBF_ENABLED } else { THBF_DISABLED },
                ..Default::default()
            };
            for (d, s) in b.szTip.iter_mut().zip(wide(&crate::i18n::tr(tip)).into_iter().take(259)) {
                *d = s;
            }
            b
        })
    }
}

fn install(hwnd: RawHwnd, state: State) -> windows::core::Result<Bar> {
    unsafe {
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        list.HrInit()?;
        let size = GetSystemMetrics(SM_CXSMICON);
        let ink = if crate::sys::taskbar_light_theme() { 0x1a } else { 0xff };
        let icons = [Glyph::Prev, Glyph::Play, Glyph::Pause, Glyph::Next].map(|g| g.icon(size, ink));
        let button_created = RegisterWindowMessageW(wide("TaskbarButtonCreated").as_ptr());
        SetWindowSubclass(hwnd, Some(proc), 1, 0);
        Ok(Bar { list, hwnd, button_created, icons, state })
    }
}

/// Показать состояние плеера на кнопках. Первый вызов с готовым окном их создаёт.
pub fn update(window: &slint::Window, has_track: bool, playing: bool) {
    let hwnd = crate::sys::raw_handle(window);
    if hwnd.is_null() {
        return;
    }
    let state = State { has_track, playing };
    enum Action {
        None,
        Update(ITaskbarList3, Box<[THUMBBUTTON; 3]>),
        Install,
    }
    let action = BAR.with(|b| {
        let mut b = b.borrow_mut();
        match b.as_mut().filter(|b| b.hwnd == hwnd) {
            Some(bar) if bar.state != state => {
                bar.state = state;
                Action::Update(bar.list.clone(), Box::new(bar.buttons()))
            }
            Some(_) => Action::None,
            None => Action::Install,
        }
    });
    match action {
        Action::None => {}
        Action::Update(list, buttons) => {
            let _ = unsafe { list.ThumbBarUpdateButtons(HWND(hwnd), &*buttons) };
        }
        Action::Install => {
            let throttled = LAST_INSTALL_FAIL
                .with(|t| t.get().is_some_and(|at| at.elapsed() < INSTALL_RETRY_BACKOFF));
            if throttled {
                return;
            }
            match install(hwnd, state) {
                Ok(bar) => {
                    LAST_INSTALL_FAIL.with(|t| t.set(None));
                    let list = bar.list.clone();
                    let buttons = bar.buttons();
                    BAR.with(|b| *b.borrow_mut() = Some(bar));
                    if let Err(e) = unsafe { list.ThumbBarAddButtons(HWND(hwnd), &buttons) } {
                        log(format!("кнопки на панели задач: {e}"));
                    }
                }
                Err(e) => {
                    LAST_INSTALL_FAIL.with(|t| t.set(Some(std::time::Instant::now())));
                    log(format!("кнопки на панели задач: {e}"));
                }
            }
        }
    }
}

unsafe extern "system" fn proc(hwnd: RawHwnd, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    if msg == WM_NCDESTROY {
        let bar = BAR.with(|b| b.try_borrow_mut().ok().and_then(|mut b| b.take()));
        RemoveWindowSubclass(hwnd, Some(proc), 1);
        drop(bar);
        return DefSubclassProc(hwnd, msg, wp, lp);
    }
    if msg == WM_COMMAND && (wp >> 16) as u32 & 0xffff == THBN_CLICKED {
        match wp as u32 & 0xffff {
            PREV => emit(Event::Prev),
            PLAY => emit(Event::PlayPause),
            NEXT => emit(Event::Next),
            _ => {}
        }
        return 0;
    }
    // Не держим borrow BAR во время COM-вызова, чтобы избежать реентерабельного конфликта.
    let readd = BAR.with(|b| {
        b.try_borrow()
            .ok()
            .and_then(|b| b.as_ref().filter(|bar| msg != 0 && bar.button_created == msg).map(|bar| (bar.list.clone(), bar.hwnd, bar.buttons())))
    });
    if let Some((list, bar_hwnd, buttons)) = readd {
        if let Err(e) = list.ThumbBarAddButtons(HWND(bar_hwnd), &buttons) {
            log(format!("кнопки на панели задач: {e}"));
        }
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}
