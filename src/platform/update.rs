//! Самообновление exe на Windows поверх `yamusic_core::update`.

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;
pub use yamusic_core::update::{http_client, AppInfo, Release, ENABLED, POLL};

/// Аргумент, с которым обновлённый exe ждёт, пока закроется старый.
pub const AFTER_UPDATE: &str = "--after-update";

/// Сведения о десктопном пакете для проверки релизов и загрузки обновлений.
pub const APP: AppInfo<'static> = AppInfo {
    name: env!("CARGO_PKG_NAME"),
    version: env!("CARGO_PKG_VERSION"),
    repository: env!("CARGO_PKG_REPOSITORY"),
};

pub fn check() -> Result<Option<Release>, String> {
    yamusic_core::update::check(APP)
}

pub fn changes_url(version: &str) -> String {
    yamusic_core::update::changes_url(APP, version)
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}

/// Максимальный размер скачиваемого exe (256 МиБ).
const MAX_EXE_SIZE: u64 = 256 * 1024 * 1024;

/// Скачать новый exe, проверить SHA-256 и подменить запущенный файл.
pub fn install(r: &Release) -> Result<PathBuf, String> {
    use std::io::Read as _;
    let (url, size, sha) = r.exe.as_ref().ok_or("у релиза нет exe")?;
    if !url.starts_with("https://") {
        return Err("небезопасный адрес обновления".into());
    }
    if *size == 0 || *size > MAX_EXE_SIZE {
        return Err("недопустимый размер файла обновления".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let resp = http_client(APP)?
        .get(url)
        .timeout(Duration::from_secs(600))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("загрузка: {}", yamusic_core::config::chain(&e)))?;
    if resp.url().scheme() != "https" {
        return Err("редирект обновления на небезопасный адрес".into());
    }
    let mut bytes = Vec::with_capacity((*size as usize).min(16 * 1024 * 1024));
    resp.take(*size + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("загрузка: {e}"))?;
    if bytes.len() as u64 != *size {
        return Err("файл скачался не целиком".into());
    }
    let got: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if &got != sha {
        return Err("контрольная сумма не совпала".into());
    }
    let new = exe.with_extension("new.exe");
    std::fs::write(&new, &bytes).map_err(|e| format!("нет доступа к папке {}: {e}", exe.parent().unwrap_or(&exe).display()))?;
    let old = old_path(&exe);
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(&exe, &old) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("не удалось заменить exe: {e}"));
    }
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        let _ = std::fs::remove_file(&new);
        return Err(format!("не удалось заменить exe: {e}"));
    }
    #[cfg(windows)]
    crate::platform::sys::notify_icon_changed(&exe);
    Ok(exe)
}

/// Запустить обновлённый exe. При ошибке запуска откатывает подмену `old -> exe`.
pub fn relaunch(exe: &Path) -> Result<(), String> {
    match std::process::Command::new(exe).arg(AFTER_UPDATE).spawn() {
        Ok(_) => Ok(()),
        Err(e) => {
            let old = old_path(exe);
            if old.exists() {
                let broken = exe.with_extension("failed.exe");
                let _ = std::fs::remove_file(&broken);
                if std::fs::rename(exe, &broken).is_ok() {
                    if std::fs::rename(&old, exe).is_ok() {
                        let _ = std::fs::remove_file(&broken);
                    } else {
                        let _ = std::fs::rename(&broken, exe);
                    }
                }
            }
            Err(format!("новая версия не запустилась: {e}"))
        }
    }
}

/// Убрать exe прошлой версии, оставшийся после обновления.
pub fn cleanup() {
    let Ok(exe) = std::env::current_exe() else { return };
    let old = old_path(&exe);
    if !old.exists() {
        return;
    }
    #[cfg(windows)]
    crate::platform::sys::notify_icon_changed(&exe);
    std::thread::spawn(move || {
        for _ in 0..10 {
            if std::fs::remove_file(&old).is_ok() || !old.exists() {
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(old_path(Path::new(r"C:\a\yamusic_rusted.exe")), Path::new(r"C:\a\yamusic_rusted.old.exe"));
        assert_eq!(APP.name, "yamusic_rusted");
    }
}
