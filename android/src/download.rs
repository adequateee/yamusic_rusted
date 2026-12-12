//! Скачивание треков в «Музыку» телефона (Яндекс и VK), с тегами и обложкой, через MediaStore на Android 10+.

use crate::api::{self, Api, Track};
use crate::config::log;
use crate::save::{save_track, save_vk_track, saved_already, Naming};
use crate::vk_api::VkApi;
use crate::{sys, toast};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

static BUSY: AtomicBool = AtomicBool::new(false);

/// `folder` пустой — файлы ложатся прямо в «Музыка/Яндекс Музыка».
pub fn start(api: Option<Arc<Api>>, vk: Option<VkApi>, folder: &Path, naming: Naming, tracks: Vec<Track>) {
    if tracks.is_empty() {
        return;
    }
    let has_vk = tracks.iter().any(|t| crate::vk_api::is_vk_track(&t.id));
    let has_ym = tracks.iter().any(|t| !crate::vk_api::is_vk_track(&t.id));
    if has_vk && vk.is_none() && !has_ym {
        toast("Войдите в VK Музыку для скачивания");
        return;
    }
    if has_ym && api.is_none() && !has_vk {
        toast("Войдите в Яндекс Музыку для скачивания");
        return;
    }
    let use_mediastore = sys::sdk_int() >= 29;
    if !use_mediastore && !sys::storage_permission() {
        toast("Разрешите доступ к файлам и нажмите ещё раз");
        return;
    }
    let legacy_dir = if use_mediastore {
        sys::music_dir().map(|m| m.join("Яндекс Музыка").join(folder))
    } else {
        let Some(music) = sys::music_dir() else {
            toast("Не нашлась папка «Музыка»");
            return;
        };
        Some(music.join("Яндекс Музыка").join(folder))
    };
    if BUSY.swap(true, Ordering::SeqCst) {
        toast("Скачивание уже идёт");
        return;
    }
    let rel_dir = {
        let sub = folder.to_string_lossy().replace('\\', "/");
        let sub = sub.trim_matches('/');
        if sub.is_empty() {
            "Music/Яндекс Музыка/".to_string()
        } else {
            format!("Music/Яндекс Музыка/{sub}/")
        }
    };
    // Lossless качаем, когда в настройках выбрано «Превосходное».
    let flac = api::QUALITY.load(Ordering::Relaxed) == 0;
    let total = tracks.len();
    toast(if total == 1 { "Скачиваем трек".into() } else { format!("Скачиваем {}", crate::pages::tracks_word(total as u64)) });
    std::thread::spawn(move || {
        let tmp = sys::cache_base().join("downloads");
        let (mut ok, mut failed) = (0, 0);
        for t in &tracks {
            if legacy_dir.as_ref().is_some_and(|dir| saved_already(dir, t, naming)) {
                ok += 1;
                continue;
            }
            let downloaded = if crate::vk_api::is_vk_track(&t.id) {
                match vk.as_ref() {
                    Some(v) => save_vk_track(v, &tmp, t, naming, &AtomicBool::new(false)),
                    None => Err("нет токена VK".into()),
                }
            } else {
                match api.as_ref() {
                    Some(a) => save_track(a, &tmp, t, naming, flac, &AtomicBool::new(false)),
                    None => Err("нет токена Яндекса".into()),
                }
            };
            let res = downloaded.and_then(|file| {
                let publish = if use_mediastore {
                    let name = file
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .ok_or_else(|| "пустое имя файла".to_string())?;
                    let mime = mime_for(&file);
                    let r = sys::save_to_media_store(&file, &rel_dir, &name, mime);
                    let _ = std::fs::remove_file(&file);
                    r
                } else {
                    let dir = legacy_dir.as_deref().ok_or_else(|| "нет папки Музыка".to_string())?;
                    move_to(&file, dir).map(|path| sys::scan_file(&path))
                };
                publish.inspect_err(|_| {
                    let _ = std::fs::remove_file(&file);
                })
            });
            match res {
                Ok(()) => ok += 1,
                Err(e) => {
                    failed += 1;
                    log(format!("скачивание {}: {e}", t.id));
                }
            }
        }
        BUSY.store(false, Ordering::SeqCst);
        toast(match (total, failed) {
            (1, 0) => "Трек сохранён в «Музыку»".into(),
            (1, _) => "Не удалось скачать трек".into(),
            (_, 0) => format!("Скачано {ok} из {total}"),
            _ => format!("Скачано {ok} из {total}, не удалось {failed}"),
        });
    });
}

fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "flac" => "audio/flac",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        _ => "audio/mpeg",
    }
}

/// Перенести готовый трек из кэша в «Музыку» на Android 8–9.
fn move_to(file: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let dst = dir.join(file.file_name().ok_or("пустое имя файла")?);
    if std::fs::rename(file, &dst).is_err() {
        if let Err(e) = std::fs::copy(file, &dst) {
            let _ = std::fs::remove_file(&dst);
            return Err(e.to_string());
        }
        let _ = std::fs::remove_file(file);
    }
    Ok(dst)
}
