//! Глобальный перехват колеса и системных клавиш громкости на Windows (`WH_KEYBOARD_LL`).
//!
//! Когда режим выключен (`MODE_OFF`), системный хук не устанавливается вовсе и не вмешивается
//! в ввод. При включении хук живёт в отдельном потоке с Win32-очередью сообщений; колбэк
//! `LowLevelKeyboardProc` работает без блокировок и пробуждает поток доставки через атомики.

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_SHIFT, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT,
    MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Перехват выключен: колесо и клавиши громкости работают как обычно в Windows.
pub const MODE_OFF: u8 = 0;
/// Всегда менять громкость плеера; с зажатым Shift пропускать в Windows.
pub const MODE_ALWAYS: u8 = 1;
/// Перехватывать только во время воспроизведения; на паузе и с зажатым Shift — системная.
pub const MODE_PLAYING: u8 = 2;
/// Обычно системная громкость, а с зажатым Shift — громкость плеера.
pub const MODE_SHIFT: u8 = 3;

/// Событие, доставляемое в цикл интерфейса из глобального перехватчика.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Суммарное число шагов колеса (`+N` вверх, `-N` вниз).
    Step(i32),
    /// Нажатие на колесо / клавишу Mute.
    ToggleMute,
}

const BIT_MUTE: u8 = 1 << 0;
const BIT_DOWN: u8 = 1 << 1;
const BIT_UP: u8 = 1 << 2;

static MODE: AtomicU8 = AtomicU8::new(MODE_OFF);
static PLAYING: AtomicBool = AtomicBool::new(false);
static SWALLOWED: AtomicU8 = AtomicU8::new(0);
static PENDING_STEPS: AtomicI32 = AtomicI32::new(0);
static PENDING_MUTE: AtomicBool = AtomicBool::new(false);
static NOTIFY_QUEUED: AtomicBool = AtomicBool::new(false);

static WAKE_TX: OnceLock<SyncSender<()>> = OnceLock::new();
static HOOK_THREAD: Mutex<Option<HookHandle>> = Mutex::new(None);

struct HookHandle {
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}

/// Зарегистрировать обработчик событий и применить начальный режим перехвата.
/// Возвращает `false`, если перехват был включён, но Windows отказала в установке хука.
pub fn install(mode: u8, on_event: impl Fn(Event) + Send + Sync + 'static) -> bool {
    let _ = WAKE_TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<()>(1);
        let _ = thread::Builder::new().name("vol-keys-dispatch".into()).spawn(move || {
            while rx.recv().is_ok() {
                loop {
                    NOTIFY_QUEUED.store(false, Ordering::SeqCst);
                    let steps = PENDING_STEPS.swap(0, Ordering::SeqCst);
                    let mute = PENDING_MUTE.swap(false, Ordering::SeqCst);
                    if steps == 0 && !mute {
                        break;
                    }
                    if steps != 0 {
                        on_event(Event::Step(steps));
                    }
                    if mute {
                        on_event(Event::ToggleMute);
                    }
                }
            }
        });
        tx
    });
    set_mode(mode)
}

/// Переключить режим перехвата на лету. При `MODE_OFF` хук полностью снимается.
/// Возвращает `false`, если запрошен активный режим, но `SetWindowsHookExW` не сработал.
pub fn set_mode(mode: u8) -> bool {
    let mode = mode.min(MODE_SHIFT);
    if mode == MODE_OFF {
        MODE.store(MODE_OFF, Ordering::Release);
        stop_hook_thread();
        SWALLOWED.store(0, Ordering::Release);
        PENDING_STEPS.store(0, Ordering::Release);
        PENDING_MUTE.store(false, Ordering::Release);
        return true;
    }
    MODE.store(mode, Ordering::Release);
    ensure_hook_thread()
}

/// Обновить признак активного воспроизведения для режима «Только при воспроизведении».
pub fn set_playing(playing: bool) {
    PLAYING.store(playing, Ordering::Relaxed);
}

/// Снять системный хук перед выходом из приложения.
pub fn stop() {
    let _ = set_mode(MODE_OFF);
}

/// Вычислить новую громкость `0.0..=1.0` после `steps` щелчков с шагом `step_pct` процентов.
pub fn step_volume(current: f32, steps: i32, step_pct: u8) -> f32 {
    let step = f64::from(step_pct.clamp(1, 10)) / 100.0;
    let next = (f64::from(current) + f64::from(steps) * step).clamp(0.0, 1.0);
    ((next * 1000.0).round() / 1000.0) as f32
}

fn should_intercept(mode: u8, playing: bool, shift: bool) -> bool {
    match mode {
        MODE_ALWAYS => !shift,
        MODE_PLAYING => playing && !shift,
        MODE_SHIFT => shift,
        _ => false,
    }
}

fn key_bit(vk: u16) -> u8 {
    match vk {
        VK_VOLUME_MUTE => BIT_MUTE,
        VK_VOLUME_DOWN => BIT_DOWN,
        VK_VOLUME_UP => BIT_UP,
        _ => 0,
    }
}

fn is_shift_down() -> bool {
    unsafe { GetAsyncKeyState(i32::from(VK_SHIFT)) < 0 }
}

fn wake_dispatcher() {
    if !NOTIFY_QUEUED.swap(true, Ordering::SeqCst) {
        if let Some(tx) = WAKE_TX.get() {
            let _ = tx.try_send(());
        }
    }
}

fn ensure_hook_thread() -> bool {
    let mut guard = HOOK_THREAD.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_some() {
        return true;
    }
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, &'static str>>(1);
    let spawned = thread::Builder::new().name("vol-keys-hook".into()).spawn(move || {
        unsafe {
            // Создаём очередь сообщений потока заранее, чтобы PostThreadMessageW(WM_QUIT) не терялся.
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
            let tid = GetCurrentThreadId();
            let hmod = GetModuleHandleW(null());
            let hook: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), hmod, 0);
            if hook.is_null() {
                let _ = ready_tx.send(Err("SetWindowsHookExW вернул NULL"));
                return;
            }
            let _ = ready_tx.send(Ok(tid));
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = UnhookWindowsHookEx(hook);
        }
    });
    let Ok(join) = spawned else {
        MODE.store(MODE_OFF, Ordering::Release);
        crate::config::log("volume_keys: не удалось создать поток хука");
        return false;
    };
    match ready_rx.recv() {
        Ok(Ok(thread_id)) => {
            *guard = Some(HookHandle { thread_id, join: Some(join) });
            true
        }
        Ok(Err(err)) => {
            MODE.store(MODE_OFF, Ordering::Release);
            crate::config::log(format!("volume_keys: {err}"));
            let _ = join.join();
            false
        }
        Err(_) => {
            MODE.store(MODE_OFF, Ordering::Release);
            crate::config::log("volume_keys: поток хука завершился до инициализации");
            let _ = join.join();
            false
        }
    }
}

fn stop_hook_thread() {
    let handle = HOOK_THREAD.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(mut h) = handle {
        unsafe {
            PostThreadMessageW(h.thread_id, WM_QUIT, 0, 0);
        }
        if let Some(join) = h.join.take() {
            let _ = join.join();
        }
    }
}

unsafe extern "system" fn hook_proc(n_code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if n_code != HC_ACTION as i32 || lparam == 0 {
        return CallNextHookEx(null_mut(), n_code, wparam, lparam);
    }
    let kb = &*(lparam as *const KBDLLHOOKSTRUCT);
    let vk = kb.vkCode as u16;
    let bit = key_bit(vk);
    if bit == 0 {
        return CallNextHookEx(null_mut(), n_code, wparam, lparam);
    }

    let msg = wparam as u32;
    let is_down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
    let is_up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);

    if is_up {
        if (SWALLOWED.fetch_and(!bit, Ordering::AcqRel) & bit) != 0 {
            return 1;
        }
        return CallNextHookEx(null_mut(), n_code, wparam, lparam);
    }

    if is_down {
        let mode = MODE.load(Ordering::Relaxed);
        let playing = PLAYING.load(Ordering::Relaxed);
        let shift = is_shift_down();
        if !should_intercept(mode, playing, shift) {
            SWALLOWED.fetch_and(!bit, Ordering::Relaxed);
            return CallNextHookEx(null_mut(), n_code, wparam, lparam);
        }
        let prev = SWALLOWED.fetch_or(bit, Ordering::AcqRel);
        match vk {
            VK_VOLUME_UP => {
                PENDING_STEPS.fetch_add(1, Ordering::SeqCst);
                wake_dispatcher();
            }
            VK_VOLUME_DOWN => {
                PENDING_STEPS.fetch_sub(1, Ordering::SeqCst);
                wake_dispatcher();
            }
            VK_VOLUME_MUTE => {
                // Игнорируем автоповтор при удержании нажатия колеса.
                if (prev & BIT_MUTE) == 0 {
                    PENDING_MUTE.store(true, Ordering::SeqCst);
                    wake_dispatcher();
                }
            }
            _ => {}
        }
        return 1;
    }

    CallNextHookEx(null_mut(), n_code, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_matrix_matches_rules() {
        // Выключено: никогда не перехватываем.
        for playing in [false, true] {
            for shift in [false, true] {
                assert!(!should_intercept(MODE_OFF, playing, shift));
            }
        }
        // Всегда: без Shift перехватываем, с Shift — системная громкость.
        assert!(should_intercept(MODE_ALWAYS, false, false));
        assert!(should_intercept(MODE_ALWAYS, true, false));
        assert!(!should_intercept(MODE_ALWAYS, false, true));
        assert!(!should_intercept(MODE_ALWAYS, true, true));

        // Только при воспроизведении: перехватываем, только если играет и не зажат Shift.
        assert!(!should_intercept(MODE_PLAYING, false, false));
        assert!(should_intercept(MODE_PLAYING, true, false));
        assert!(!should_intercept(MODE_PLAYING, false, true));
        assert!(!should_intercept(MODE_PLAYING, true, true));

        // Только с зажатым Shift: перехватываем только при зажатом Shift.
        assert!(!should_intercept(MODE_SHIFT, false, false));
        assert!(!should_intercept(MODE_SHIFT, true, false));
        assert!(should_intercept(MODE_SHIFT, false, true));
        assert!(should_intercept(MODE_SHIFT, true, true));
    }

    #[test]
    fn step_volume_clamps_and_accumulates_cleanly() {
        assert_eq!(step_volume(0.6, 1, 5), 0.65);
        assert_eq!(step_volume(0.6, -1, 5), 0.55);
        assert_eq!(step_volume(0.6, 3, 2), 0.66);
        assert_eq!(step_volume(0.98, 1, 5), 1.0);
        assert_eq!(step_volume(0.02, -1, 5), 0.0);
        // 50 шагов по 2% проходят ровно всю шкалу без дрейфа.
        let mut v = 0.0;
        for _ in 0..50 {
            v = step_volume(v, 1, 2);
        }
        assert_eq!(v, 1.0);
        for _ in 0..50 {
            v = step_volume(v, -1, 2);
        }
        assert_eq!(v, 0.0);
    }

    #[test]
    fn key_bit_maps_only_volume_keys() {
        assert_eq!(key_bit(VK_VOLUME_MUTE), BIT_MUTE);
        assert_eq!(key_bit(VK_VOLUME_DOWN), BIT_DOWN);
        assert_eq!(key_bit(VK_VOLUME_UP), BIT_UP);
        assert_eq!(key_bit(VK_SHIFT), 0);
        assert_eq!(key_bit(0), 0);
    }
}
