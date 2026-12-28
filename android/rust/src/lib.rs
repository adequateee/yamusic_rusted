//! UniFFI-мост между `yamusic-core` и Kotlin/Compose-клиентом Android.

use jni::objects::{JClass, JObject, JValueOwned};
use jni::JNIEnv;
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Once, OnceLock};
use yamusic_core::config::{self, Config, Secrets};

mod auth_bridge;
mod catalog_bridge;
mod kinetic_bridge;
mod offline_bridge;
mod overrides_bridge;
mod player_bridge;
mod recognize_bridge;
mod settings_bridge;

pub use auth_bridge::BridgeError;

uniffi::setup_scaffolding!();

const DEFAULT_SAMPLE_RATE: u32 = 48_000;
const MIN_SAMPLE_RATE: u32 = 8_000;
const MAX_SAMPLE_RATE: u32 = 384_000;

static ANDROID_CTX_INIT: Once = Once::new();
static KEYSTORE: OnceLock<Box<dyn KeystoreBridge>> = OnceLock::new();
static DEVICE_SAMPLE_RATE: AtomicU32 = AtomicU32::new(DEFAULT_SAMPLE_RATE);

/// Инициализирует `ndk-context` до создания потоков `cpal`/`oboe`.
///
/// Должна вызываться из Kotlin (`NativeBridge.initAndroidContext`) один раз
/// при старте процесса; повторные вызовы безопасно игнорируются.
#[no_mangle]
#[allow(non_snake_case)]
pub extern "system" fn Java_io_github_adequateee_yamusicrusted_core_NativeBridge_initAndroidContext(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    context: JObject<'_>,
) {
    if context.is_null() {
        return;
    }

    ANDROID_CTX_INIT.call_once(|| {
        let target = match env
            .call_method(
                &context,
                "getApplicationContext",
                "()Landroid/content/Context;",
                &[],
            )
            .and_then(JValueOwned::l)
        {
            Ok(app) if !app.is_null() => app,
            Ok(_) => context,
            Err(_) => {
                let _ = env.exception_clear();
                context
            }
        };

        let Ok(global) = env.new_global_ref(&target) else {
            return;
        };
        let Ok(vm) = env.get_java_vm() else {
            return;
        };

        let vm_ptr = vm.get_java_vm_pointer().cast::<c_void>();
        let ctx_ptr = global.as_raw().cast::<c_void>();

        // SAFETY: `vm_ptr` валиден на весь жизненный цикл процесса JVM, `global`
        // удерживает ссылку на Application Context и передаётся в `std::mem::forget`,
        // а `ANDROID_CTX_INIT` гарантирует однократный вызов `initialize_android_context`.
        unsafe {
            ndk_context::initialize_android_context(vm_ptr, ctx_ptr);
        }
        std::mem::forget(global);
    });
}

/// Адаптер Android Keystore для безопасного хранения токенов.
///
/// Семантика аргументов соответствует `yamusic_core::config::Secrets`:
/// - `open(name)`: получает **строку `*_sealed`**, ранее возвращённую `seal`
///   и сохранённую в `config.json` (не имя слота).
/// - `seal(name, value)`: получает имя слота (`"token"`, `"refresh"`, `"vk_token"`)
///   и открытый секрет; возвращает строку для `*_sealed` либо `None` при сбое.
/// - `forget(name)`: получает имя слота при выходе или отзыве токена.
#[uniffi::export(callback_interface)]
pub trait KeystoreBridge: Send + Sync {
    fn open(&self, name: String) -> Option<String>;
    fn seal(&self, name: String, value: String) -> Option<String>;
    fn forget(&self, name: String);
}

fn keystore_open(sealed: &str) -> Option<String> {
    KEYSTORE.get()?.open(sealed.to_string())
}

fn keystore_seal(name: &str, plain: &str) -> Option<String> {
    KEYSTORE.get()?.seal(name.to_string(), plain.to_string())
}

fn keystore_forget(name: &str) {
    if let Some(ks) = KEYSTORE.get() {
        ks.forget(name.to_string());
    }
}

fn normalize_sample_rate(rate: u32) -> u32 {
    if (MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&rate) {
        rate
    } else {
        DEFAULT_SAMPLE_RATE
    }
}

/// Базовые сведения, возвращаемые в Kotlin после первичной инициализации ядра.
#[derive(uniffi::Record)]
pub struct AppBootstrapInfo {
    pub version: String,
    pub config_dir: String,
    pub has_yandex_token: bool,
    pub has_vk_token: bool,
    pub theme: String,
    pub lang: String,
    pub sample_rate: u32,
}

/// Инициализирует папки данных/кэша, Keystore-мост, частоту аудиовыхода и загружает конфиг.
#[uniffi::export]
pub fn init_app(
    files_dir: String,
    cache_dir: String,
    sample_rate: u32,
    keystore: Box<dyn KeystoreBridge>,
) -> AppBootstrapInfo {
    let _ = KEYSTORE.set(keystore);

    let config_dir = config::resolve_app_dir(Path::new(&files_dir));
    let resolved_cache_dir = Path::new(&cache_dir).join("yamusic_rusted");
    config::init(
        config_dir,
        resolved_cache_dir,
        Secrets {
            open: keystore_open,
            seal: keystore_seal,
            forget: keystore_forget,
        },
    );

    let effective_rate = normalize_sample_rate(sample_rate);
    DEVICE_SAMPLE_RATE.store(effective_rate, Ordering::Relaxed);
    yamusic_core::audio::output::set_device_rate(effective_rate);

    let mut cfg = Config::load();
    if yamusic_core::data::overrides::upgrade_default_sources(&mut cfg) {
        cfg.save();
    }
    yamusic_core::data::overrides::init_from_config(&cfg);
    player_bridge::init_player(&cfg);

    AppBootstrapInfo {
        version: core_version(),
        config_dir: config::dir().to_string_lossy().into_owned(),
        has_yandex_token: cfg.token.as_deref().is_some_and(|t| !t.trim().is_empty()),
        has_vk_token: cfg.vk_token.as_deref().is_some_and(|t| !t.trim().is_empty()),
        theme: cfg.theme,
        lang: cfg.lang,
        sample_rate: effective_rate,
    }
}

/// Возвращает версию пакета Rust-моста.
#[uniffi::export]
pub fn core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Обновляет целевую частоту дискретизации аудиовыхода при смене устройства.
#[uniffi::export]
pub fn update_device_sample_rate(rate: u32) {
    if (MIN_SAMPLE_RATE..=MAX_SAMPLE_RATE).contains(&rate) {
        DEVICE_SAMPLE_RATE.store(rate, Ordering::Relaxed);
        yamusic_core::audio::output::set_device_rate(rate);
    }
}
