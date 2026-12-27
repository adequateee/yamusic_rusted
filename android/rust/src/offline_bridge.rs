//! Мост офлайн-библиотеки и экспорта треков во временный файл для MediaStore (Веха 5).

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use yamusic_core::api::{Api, Track};
use yamusic_core::config;
use yamusic_core::data::offline::{self, OfflineCollection, OfflineTrack};
use yamusic_core::data::save::{self, Naming};
use yamusic_core::player::{After, Cmd, ListKind, Source};
use yamusic_core::vk_api::{self, VkApi};

use crate::auth_bridge::BridgeError;
use crate::player_bridge;

const TRACKS_DIR: &str = "tracks";
const COVERS_DIR: &str = "covers";
const EXPORT_TMP_DIR: &str = "export_tmp";

static EXPORT_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, uniffi::Record)]
pub struct OfflineTrackDto {
    pub id: String,
    pub title: String,
    pub version: String,
    pub artists: String,
    pub album_id: String,
    pub album_title: String,
    pub duration_ms: u64,
    pub explicit: bool,
    pub is_vk: bool,
    pub file_path: String,
    pub format_label: String,
    pub cover_path: Option<String>,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct OfflineCollectionDto {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub cover_path: Option<String>,
    pub track_ids: Vec<String>,
    pub track_count: u64,
}

fn existing_cover_path(root: &Path, cover_file: Option<&str>) -> Option<String> {
    let name = cover_file?;
    let path = root.join(COVERS_DIR).join(name);
    path.is_file().then(|| path.to_string_lossy().into_owned())
}

fn track_to_dto(root: &Path, t: OfflineTrack) -> OfflineTrackDto {
    let file_path = root
        .join(TRACKS_DIR)
        .join(&t.file_name)
        .to_string_lossy()
        .into_owned();
    let cover_path = existing_cover_path(root, t.cover_file.as_deref());
    OfflineTrackDto {
        id: t.id,
        title: t.title,
        version: t.version,
        artists: t.artists,
        album_id: t.album_id.unwrap_or_default(),
        album_title: t.album_title,
        duration_ms: t.duration_ms,
        explicit: t.explicit,
        is_vk: t.is_vk,
        file_path,
        format_label: t.format_label,
        cover_path,
        size_bytes: t.size_bytes,
    }
}

fn collection_to_dto(root: &Path, c: OfflineCollection) -> OfflineCollectionDto {
    let cover_path = existing_cover_path(root, c.cover_file.as_deref());
    let track_count = c.track_ids.len() as u64;
    OfflineCollectionDto {
        key: c.key,
        title: c.title,
        subtitle: c.subtitle,
        cover_path,
        track_ids: c.track_ids,
        track_count,
    }
}

fn resolve_track(
    track_id: &str,
    api: Option<&Api>,
    vk: Option<&VkApi>,
) -> Result<Track, BridgeError> {
    if let Some(track) = player_bridge::find_track(track_id) {
        return Ok(track);
    }

    let track = if vk_api::is_vk_track(track_id) {
        let vk = vk.ok_or_else(|| BridgeError::msg("Войдите в VK Музыку"))?;
        vk.track_by_id(track_id).map_err(BridgeError::msg)?
    } else {
        let api = api.ok_or_else(|| BridgeError::msg("Войдите в Яндекс Музыку"))?;
        api.tracks(&[track_id.to_string()])
            .map_err(BridgeError::msg)?
            .into_iter()
            .next()
            .ok_or_else(|| BridgeError::msg("Трек не найден"))?
    };

    player_bridge::remember_tracks(std::slice::from_ref(&track));
    Ok(track)
}

/// Возвращает список всех сохранённых офлайн-треков.
#[uniffi::export]
pub fn offline_list_tracks() -> Vec<OfflineTrackDto> {
    let root = offline::root_dir();
    offline::list_tracks()
        .into_iter()
        .map(|t| track_to_dto(&root, t))
        .collect()
}

/// Возвращает список всех сохранённых офлайн-коллекций.
#[uniffi::export]
pub fn offline_list_collections() -> Vec<OfflineCollectionDto> {
    let root = offline::root_dir();
    offline::list_collections()
        .into_iter()
        .map(|c| collection_to_dto(&root, c))
        .collect()
}

/// Проверяет, сохранён ли трек в офлайн-библиотеке.
#[uniffi::export]
pub fn offline_is_saved(track_id: String) -> bool {
    offline::is_saved(&track_id)
}

/// Возвращает суммарный размер офлайн-треков и обложек в байтах.
#[uniffi::export]
pub fn offline_storage_bytes() -> u64 {
    offline::storage_bytes()
}

/// Скачивает трек в офлайн-библиотеку (или возвращает уже сохранённый).
#[uniffi::export]
pub fn offline_download_track(
    track_id: String,
    quality: u8,
    flac: bool,
) -> Result<OfflineTrackDto, BridgeError> {
    let root = offline::root_dir();
    if offline::resolve(&track_id).is_some() {
        if let Some(existing) = offline::get_track(&track_id) {
            return Ok(track_to_dto(&root, existing));
        }
    }

    let api = player_bridge::yandex_api();
    let vk = player_bridge::vk_api();
    let track = resolve_track(&track_id, api.as_ref(), vk.as_ref())?;
    let stop = AtomicBool::new(false);

    let saved = offline::download_track(
        api.as_ref(),
        vk.as_ref(),
        &track,
        quality.min(2),
        flac,
        &stop,
    )
    .map_err(BridgeError::msg)?;
    Ok(track_to_dto(&root, saved))
}

/// Сохраняет метаданные офлайн-коллекции с первой доступной локальной обложкой.
#[uniffi::export]
pub fn offline_save_collection(
    key: String,
    title: String,
    subtitle: String,
    track_ids: Vec<String>,
) -> Result<(), BridgeError> {
    let cover_file = track_ids
        .iter()
        .find_map(|id| offline::get_track(id).and_then(|t| t.cover_file));
    offline::save_collection(&key, &title, &subtitle, track_ids, cover_file)
        .map_err(BridgeError::msg)
}

/// Удаляет трек из офлайн-библиотеки.
#[uniffi::export]
pub fn offline_delete_track(track_id: String) -> Result<(), BridgeError> {
    offline::delete_track(&track_id).map_err(BridgeError::msg)
}

/// Удаляет офлайн-коллекцию (при `remove_exclusive` удаляются треки, не входящие в другие коллекции).
#[uniffi::export]
pub fn offline_delete_collection(key: String, remove_exclusive: bool) -> Result<(), BridgeError> {
    offline::delete_collection(&key, remove_exclusive).map_err(BridgeError::msg)
}

/// Полностью очищает офлайн-библиотеку.
#[uniffi::export]
pub fn offline_clear_all() -> Result<(), BridgeError> {
    offline::clear_all().map_err(BridgeError::msg)
}

/// Запускает воспроизведение офлайн-коллекции (префикс `"offline:"` изолирует сессию от Ynison).
#[uniffi::export]
pub fn offline_play_collection(
    key: String,
    title: String,
    track_ids: Vec<String>,
    start_index: u32,
) {
    let tracks: Vec<Track> = track_ids
        .iter()
        .filter_map(|id| {
            offline::get_track(id)
                .map(|o| o.to_track())
                .or_else(|| player_bridge::find_track(id))
        })
        .collect();
    if tracks.is_empty() {
        return;
    }
    let start = (start_index as usize).min(tracks.len().saturating_sub(1));
    player_bridge::send_cmd(Cmd::PlayList {
        source: Source::List {
            kind: ListKind::Playlist,
            id: format!("offline:{key}"),
            title,
        },
        tracks,
        start,
        after: After::Loop,
    });
}

/// Копирует сохранённый офлайн-трек или скачивает трек во временную папку `export_tmp` для MediaStore.
#[uniffi::export]
pub fn export_track_to_temp(
    track_id: String,
    quality: u8,
    flac: bool,
) -> Result<String, BridgeError> {
    let tmp_dir = config::cache_dir().join(EXPORT_TMP_DIR);
    std::fs::create_dir_all(&tmp_dir).map_err(|e| BridgeError::msg(e.to_string()))?;

    if let Some((src_path, _)) = offline::resolve(&track_id) {
        let ext = src_path
            .extension()
            .and_then(|e| e.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("mp3");
        let seq = EXPORT_SEQ.fetch_add(1, Ordering::Relaxed);
        let dst_path = tmp_dir.join(format!("export-{}-{seq}.{ext}", std::process::id()));
        std::fs::copy(&src_path, &dst_path).map_err(|e| BridgeError::msg(e.to_string()))?;
        return Ok(dst_path.to_string_lossy().into_owned());
    }

    let api = player_bridge::yandex_api();
    let vk = player_bridge::vk_api();
    let track = resolve_track(&track_id, api.as_ref(), vk.as_ref())?;
    let stop = AtomicBool::new(false);

    let saved_path = if vk_api::is_vk_track(&track.id) {
        let vk = vk.ok_or_else(|| BridgeError::msg("Войдите в VK Музыку"))?;
        save::save_vk_track(&vk, &tmp_dir, &track, Naming::Plain, &stop)
            .map_err(BridgeError::msg)?
    } else {
        let api = api.ok_or_else(|| BridgeError::msg("Войдите в Яндекс Музыку"))?;
        save::save_track_with_quality(
            &api,
            &tmp_dir,
            &track,
            Naming::Plain,
            quality.min(2),
            flac,
            &stop,
        )
        .map_err(BridgeError::msg)?
    };
    Ok(saved_path.to_string_lossy().into_owned())
}
