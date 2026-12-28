//! UniFFI-мост гибкой системы подмены треков и внешних источников.

use yamusic_core::config::Config;
use yamusic_core::data::overrides::{self, LocalOverride, OverrideStatus};

use crate::auth_bridge::BridgeError;

#[derive(Clone, Debug, uniffi::Record)]
pub struct OverrideSettingsDto {
    pub enabled: bool,
    pub sources: Vec<String>,
    pub audio: bool,
    pub metadata: bool,
    pub albums: bool,
    pub local: bool,
    pub vk_fallback: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct OverrideStatusDto {
    pub sources_loaded: u32,
    pub sources_total: u32,
    pub audio_count: u32,
    pub metadata_count: u32,
    pub album_count: u32,
    pub local_count: u32,
    pub last_sync_unix: u64,
    pub last_error: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct LocalOverrideDto {
    pub track_id: String,
    pub audio_path: String,
    pub title: Option<String>,
    pub artists: Option<String>,
    pub cover_path: Option<String>,
}

fn status_to_dto(st: OverrideStatus) -> OverrideStatusDto {
    OverrideStatusDto {
        sources_loaded: st.sources_loaded,
        sources_total: st.sources_total,
        audio_count: st.audio_count,
        metadata_count: st.metadata_count,
        album_count: st.album_count,
        local_count: st.local_count,
        last_sync_unix: st.last_sync_unix,
        last_error: st.last_error,
    }
}

fn local_to_dto(item: LocalOverride) -> LocalOverrideDto {
    LocalOverrideDto {
        track_id: item.track_id,
        audio_path: item.audio_path,
        title: item.title,
        artists: item.artists,
        cover_path: item.cover_path,
    }
}

/// Возвращает текущие настройки системы подмен из `config.json`.
#[uniffi::export]
pub fn get_override_settings() -> OverrideSettingsDto {
    let cfg = Config::load();
    OverrideSettingsDto {
        enabled: cfg.overrides_enabled,
        sources: cfg.override_sources,
        audio: cfg.override_audio,
        metadata: cfg.override_metadata,
        albums: cfg.override_albums,
        local: cfg.override_local,
        vk_fallback: cfg.override_vk_fallback,
    }
}

/// Сохраняет настройки подмен, фильтруя источники по `https://`, и применяет их на лету.
#[uniffi::export]
pub fn save_override_settings(settings: OverrideSettingsDto) {
    let mut cfg = Config::load();
    let was_enabled = cfg.overrides_enabled;
    let mut safe_sources = Vec::new();
    for raw in settings.sources {
        if let Some(valid) = overrides::validate_https_url(&raw) {
            if !safe_sources.contains(&valid) {
                safe_sources.push(valid);
            }
        }
    }
    cfg.overrides_enabled = settings.enabled;
    cfg.override_sources = safe_sources;
    cfg.override_audio = settings.audio;
    cfg.override_metadata = settings.metadata;
    cfg.override_albums = settings.albums;
    cfg.override_local = settings.local;
    cfg.override_vk_fallback = settings.vk_fallback;
    if !was_enabled && cfg.overrides_enabled {
        overrides::ensure_default_source(&mut cfg);
    }
    cfg.save();
    overrides::apply_config(&cfg);
}

/// Проверяет, что ссылка источника является безопасным `https://` URL.
#[uniffi::export]
pub fn validate_override_url(url: String) -> Option<String> {
    overrides::validate_https_url(&url)
}

/// Загружает и парсит все настроенные внешние манифесты, возвращая актуальный статус.
#[uniffi::export]
pub fn refresh_override_sources() -> OverrideStatusDto {
    status_to_dto(overrides::sync_sources())
}

/// Возвращает текущий статус подсистем подмен без сетевых запросов.
#[uniffi::export]
pub fn get_override_status() -> OverrideStatusDto {
    status_to_dto(overrides::status())
}

/// Задаёт локальную замену аудиофайла (и опциональные метаданные) для трека.
#[uniffi::export]
pub fn set_local_track_override(
    track_id: String,
    audio_path: String,
    title: Option<String>,
    artists: Option<String>,
    cover_path: Option<String>,
) -> Result<(), BridgeError> {
    overrides::set_local_override(track_id, audio_path, title, artists, cover_path)
        .map_err(BridgeError::msg)
}

/// Удаляет локальную замену аудиофайла для трека.
#[uniffi::export]
pub fn remove_local_track_override(track_id: String) -> Result<(), BridgeError> {
    overrides::remove_local_override(&track_id).map_err(BridgeError::msg)
}

/// Проверяет наличие локальной замены для указанного `track_id`.
#[uniffi::export]
pub fn has_local_track_override(track_id: String) -> bool {
    overrides::has_local_override(&track_id)
}

/// Возвращает список всех локальных замен пользователя.
#[uniffi::export]
pub fn list_local_track_overrides() -> Vec<LocalOverrideDto> {
    overrides::list_local_overrides()
        .into_iter()
        .map(local_to_dto)
        .collect()
}
