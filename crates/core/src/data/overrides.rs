//! Гибкая система подмены треков и внешних источников манифестов.
//!
//! Поддерживает форматы v2 (`{ "sources": [...] }`) и плоский v1 (`{ "<track_id>": "https://..." }`),
//! а также локальные замены аудиофайлов пользователем. По умолчанию включены стандартные источники
//! `FKCENSOR_S3_URL` и `DEFAULT_SOURCE_URL`, которые можно отключить или заменить в настройках.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::blocking::{Client, Response};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::{album_card, Album, Artist, ArtistFull, Card, Named, Search, Track};
use crate::config::{self, log, Config};

const LOCAL_FILE: &str = "overrides-local.json";
const CACHE_FILE: &str = "overrides-cache.json";
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ALIAS_HOPS: usize = 8;

/// Основной источник `FkCensorData` (SPb S3: FACE + 84 альбома + 3697 треков).
pub const FKCENSOR_S3_URL: &str = "https://s3.spb.sprinthost.ru/s3-1030490/list_v2.json";

/// Резервный/дополнительный источник `Hazzz895/FckCensorData`.
pub const DEFAULT_SOURCE_URL: &str =
    "https://raw.githubusercontent.com/Hazzz895/FckCensorData/main/list_v2.json";

/// Стандартный список источников по умолчанию.
pub fn default_sources() -> Vec<String> {
    vec![FKCENSOR_S3_URL.to_string(), DEFAULT_SOURCE_URL.to_string()]
}

/// Если подмены включены и список источников пуст, добавляет `default_sources()`.
pub fn ensure_default_source(cfg: &mut Config) -> bool {
    if cfg.overrides_enabled && cfg.override_sources.is_empty() {
        cfg.override_sources = default_sources();
        true
    } else {
        false
    }
}

/// Разовая миграция старых `config.json`: добавляет `FKCENSOR_S3_URL` в начало списка,
/// если список пуст или содержит только прежний `DEFAULT_SOURCE_URL` (включая `/blob/`).
pub fn upgrade_default_sources(cfg: &mut Config) -> bool {
    if cfg.override_sources_v >= 1 {
        return false;
    }
    cfg.override_sources_v = 1;
    let normalized: Vec<String> = cfg
        .override_sources
        .iter()
        .filter_map(|raw| validate_https_url(raw))
        .collect();
    let has_s3 = normalized.iter().any(|u| u == FKCENSOR_S3_URL);
    let only_empty_or_old_default =
        normalized.is_empty() || normalized.iter().all(|u| u == DEFAULT_SOURCE_URL);
    if !has_s3 && only_empty_or_old_default {
        let mut updated = vec![FKCENSOR_S3_URL.to_string()];
        for u in normalized {
            if !updated.contains(&u) {
                updated.push(u);
            }
        }
        cfg.override_sources = updated;
    }
    true
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
static SYNC_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static REGISTRY: OnceLock<RwLock<Registry>> = OnceLock::new();
static MANIFEST_HTTP: OnceLock<Client> = OnceLock::new();
static STREAM_HTTP: OnceLock<Client> = OnceLock::new();

#[derive(Clone, Copy, Debug)]
pub struct OverrideFlags {
    pub enabled: bool,
    pub audio: bool,
    pub metadata: bool,
    pub albums: bool,
    pub local: bool,
    pub vk_fallback: bool,
}

impl Default for OverrideFlags {
    fn default() -> Self {
        Self {
            enabled: true,
            audio: true,
            metadata: true,
            albums: true,
            local: true,
            vk_fallback: false,
        }
    }
}

impl OverrideFlags {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            enabled: cfg.overrides_enabled,
            audio: cfg.override_audio,
            metadata: cfg.override_metadata,
            albums: cfg.override_albums,
            local: cfg.override_local,
            vk_fallback: cfg.override_vk_fallback,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OverrideStatus {
    pub sources_loaded: u32,
    pub sources_total: u32,
    pub audio_count: u32,
    pub metadata_count: u32,
    pub album_count: u32,
    pub local_count: u32,
    pub last_sync_unix: u64,
    pub last_error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalOverride {
    pub track_id: String,
    pub audio_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_path: Option<String>,
}

#[derive(Clone, Debug)]
struct RemoteAudioEntry {
    url: String,
    duration_ms: Option<u64>,
}

#[derive(Clone, Debug, Default)]
struct TrackMetaOverride {
    title: Option<String>,
    artists: Option<Vec<Named>>,
    cover_uri: Option<String>,
    duration_ms: Option<u64>,
    audio_source_id: Option<String>,
}

#[derive(Clone, Debug)]
struct AlbumTrackEntry {
    id: String,
    title: Option<String>,
    artists: Option<Vec<Named>>,
    cover_uri: Option<String>,
    duration_ms: Option<u64>,
    volume: usize,
    insertion_index: Option<i64>,
    audio_source_id: Option<String>,
}

#[derive(Clone, Debug, Default)]
struct AlbumOverride {
    id: String,
    title: Option<String>,
    cover_uri: Option<String>,
    year: Option<u32>,
    artists: Option<Vec<Named>>,
    volumes: Vec<Vec<AlbumTrackEntry>>,
    replace_artists_in_volumes: bool,
}

#[derive(Clone, Debug, Default)]
struct ArtistMetaOverride {
    name: Option<String>,
    cover_uri: Option<String>,
    popular: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct ArtistInsertions {
    tracks: Vec<(Option<i64>, String)>,
    albums: Vec<(Option<i64>, String)>,
}

#[derive(Clone, Debug, Default)]
struct ParsedIndex {
    audio: HashMap<String, RemoteAudioEntry>,
    audio_aliases: HashMap<String, String>,
    tracks: HashMap<String, TrackMetaOverride>,
    albums: HashMap<String, AlbumOverride>,
    artists: HashMap<String, ArtistMetaOverride>,
    artist_insertions: HashMap<String, ArtistInsertions>,
    track_to_album: HashMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
struct ManifestCache {
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    raw_manifests: Vec<(String, String)>,
    #[serde(default)]
    last_sync_unix: u64,
}

#[derive(Default)]
struct Registry {
    flags: OverrideFlags,
    sources: Vec<String>,
    local: BTreeMap<String, LocalOverride>,
    remote: ParsedIndex,
    sources_loaded: u32,
    last_sync_unix: u64,
    last_error: String,
}

fn registry() -> &'static RwLock<Registry> {
    REGISTRY.get_or_init(|| RwLock::new(Registry::default()))
}

fn manifest_http() -> &'static Client {
    MANIFEST_HTTP.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .gzip(true)
            .build()
            .expect("overrides manifest http client")
    })
}

fn stream_http() -> &'static Client {
    STREAM_HTTP.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .expect("overrides stream http client")
    })
}

fn local_file_path() -> PathBuf {
    config::dir().join(LOCAL_FILE)
}

fn cache_file_path() -> PathBuf {
    config::cache_dir().join(CACHE_FILE)
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("папка: {e}"))?;
    }
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{seq}"));
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("файл: {e}"))?;
        f.write_all(bytes).map_err(|e| format!("запись: {e}"))?;
        f.sync_all().map_err(|e| format!("sync: {e}"))?;
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("переименование: {e}"));
    }
    Ok(())
}

/// Проверяет, что строка является безопасной `https://` ссылкой без учётных данных.
/// Веб-ссылки GitHub (`.../blob/...` и `.../raw/...`) автоматически преобразуются в `raw.githubusercontent.com`.
pub fn validate_https_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    if parsed.host_str() == Some("github.com") {
        if let Some(raw_url) = rewrite_github_raw_url(&parsed) {
            return Some(raw_url);
        }
    }
    Some(parsed.to_string())
}

fn rewrite_github_raw_url(parsed: &Url) -> Option<String> {
    let segments: Vec<&str> = parsed.path_segments()?.collect();
    if segments.len() < 5 {
        return None;
    }
    let owner = segments[0];
    let repo = segments[1];
    let kind = segments[2];
    let rest = &segments[3..];
    if !matches!(kind, "blob" | "raw") || owner.is_empty() || repo.is_empty() || rest.is_empty() {
        return None;
    }
    if segments.iter().any(|s| s.is_empty() || *s == "." || *s == "..") {
        return None;
    }
    let candidate = format!("https://raw.githubusercontent.com/{owner}/{repo}/{}", rest.join("/"));
    Url::parse(&candidate).ok().map(|u| u.to_string())
}

fn resolve_insert_pos(len: usize, idx: Option<i64>) -> usize {
    match idx {
        None => len,
        Some(i) if i >= 0 => usize::try_from(i).map_or(len, |u| u.min(len)),
        Some(i) => {
            let back = (-i128::from(i)).saturating_sub(1);
            let back = usize::try_from(back).unwrap_or(usize::MAX);
            len.saturating_sub(back)
        }
    }
}

fn normalize_source_list(sources: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in sources {
        if let Some(url) = validate_https_url(raw) {
            if seen.insert(url.clone()) {
                out.push(url);
            }
        }
    }
    out
}

fn normalize_template_url(template: Option<&str>, value: &str) -> Option<String> {
    let val = value.trim();
    if val.is_empty() || val.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let candidate = if let Some(tmpl) = template.map(str::trim).filter(|t| !t.is_empty()) {
        if val.contains("://") {
            val.to_string()
        } else {
            let base = if tmpl.contains("://") {
                tmpl.to_string()
            } else {
                format!("https://{}", tmpl.trim_start_matches("//"))
            };
            base.replace("%%", val)
        }
    } else {
        val.to_string()
    };
    validate_https_url(&candidate)
}

fn sanitize_cover_uri(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
        || trimmed.contains("..")
    {
        return None;
    }
    let candidate = if trimmed.contains("://") {
        if !trimmed.starts_with("https://") {
            return None;
        }
        trimmed.replace("%%", "200x200")
    } else {
        format!("https://{}", trimmed.trim_start_matches("//").replace("%%", "200x200"))
    };
    validate_https_url(&candidate)?;
    Some(trimmed.to_string())
}

fn json_string(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn parse_named_list(v: Option<&Value>) -> Option<Vec<Named>> {
    let arr = v?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(name) = item.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let id = json_string(item.get("id")).unwrap_or_default();
        let cover = item
            .pointer("/cover/uri")
            .or_else(|| item.get("coverUri"))
            .and_then(Value::as_str)
            .and_then(sanitize_cover_uri);
        out.push(Named {
            id,
            name: name.to_string(),
            cover,
            cutout: None,
            various: item.get("various").and_then(Value::as_bool).unwrap_or(false),
            decomposed: Vec::new(),
        });
    }
    (!out.is_empty()).then_some(out)
}

fn join_named(list: &[Named]) -> String {
    list.iter()
        .map(|n| n.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_audio_value(val: &Value, template: Option<&str>) -> Option<RemoteAudioEntry> {
    match val {
        Value::String(s) => Some(RemoteAudioEntry {
            url: normalize_template_url(template, s)?,
            duration_ms: None,
        }),
        Value::Number(n) => Some(RemoteAudioEntry {
            url: normalize_template_url(template, &n.to_string())?,
            duration_ms: None,
        }),
        Value::Object(obj) => {
            let raw_url = json_string(obj.get("url"))?;
            let duration_ms = obj.get("durationMs").and_then(Value::as_u64);
            Some(RemoteAudioEntry {
                url: normalize_template_url(template, &raw_url)?,
                duration_ms,
            })
        }
        _ => None,
    }
}

fn parse_v2_source(src: &Value, out: &mut ParsedIndex) {
    if let Some(storages) = src.get("tracksStorages").and_then(Value::as_array) {
        for storage in storages {
            let template = storage.get("urlTemplate").and_then(Value::as_str);
            if let Some(track_ids) = storage.get("trackIds").and_then(Value::as_array) {
                for item in track_ids {
                    let (id, duration_ms) = match item {
                        Value::Number(n) => (Some(n.to_string()), None),
                        Value::String(s) => {
                            let t = s.trim();
                            ((!t.is_empty()).then(|| t.to_string()), None)
                        }
                        Value::Object(obj) => (
                            json_string(obj.get("id")),
                            obj.get("durationMs").and_then(Value::as_u64),
                        ),
                        _ => (None, None),
                    };
                    let Some(id) = id else {
                        continue;
                    };
                    if let Some(url) = normalize_template_url(template, &id) {
                        out.audio
                            .entry(id)
                            .or_insert(RemoteAudioEntry { url, duration_ms });
                    }
                }
            }
            if let Some(tracks_obj) = storage.get("tracks").and_then(Value::as_object) {
                for (track_id, val) in tracks_obj {
                    let id = track_id.trim();
                    if id.is_empty() {
                        continue;
                    }
                    if let Some(entry) = parse_audio_value(val, template) {
                        out.audio.entry(id.to_string()).or_insert(entry);
                    }
                }
            }
        }
    }

    if let Some(tracks_obj) = src.get("tracks").and_then(Value::as_object) {
        for (track_id, val) in tracks_obj {
            let id = track_id.trim();
            if id.is_empty() {
                continue;
            }
            let meta = parse_track_meta(val);
            if let Some(alias) = &meta.audio_source_id {
                out.audio_aliases
                    .entry(id.to_string())
                    .or_insert_with(|| alias.clone());
            }
            out.tracks.entry(id.to_string()).or_insert(meta);
        }
    }

    if let Some(albums_obj) = src.get("albums").and_then(Value::as_object) {
        for (album_id, val) in albums_obj {
            let id = album_id.trim();
            if id.is_empty() {
                continue;
            }
            let mut album = parse_album_override(id, val);
            for vol in &album.volumes {
                for tr in vol {
                    if let Some(alias) = &tr.audio_source_id {
                        out.audio_aliases
                            .entry(tr.id.clone())
                            .or_insert_with(|| alias.clone());
                    }
                    out.track_to_album
                        .entry(tr.id.clone())
                        .or_insert_with(|| id.to_string());
                    out.tracks
                        .entry(tr.id.clone())
                        .or_insert_with(|| TrackMetaOverride {
                            title: tr.title.clone(),
                            artists: tr.artists.clone(),
                            cover_uri: tr.cover_uri.clone(),
                            duration_ms: tr.duration_ms,
                            audio_source_id: tr.audio_source_id.clone(),
                        });
                }
            }
            out.albums
                .entry(id.to_string())
                .or_insert_with(|| std::mem::take(&mut album));
        }
    }

    if let Some(artists_obj) = src.get("artists").and_then(Value::as_object) {
        for (artist_id, val) in artists_obj {
            let id = artist_id.trim();
            if id.is_empty() {
                continue;
            }
            let popular: Vec<String> = val
                .pointer("/__fckCensor/popular")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|x| json_string(Some(x)))
                .collect();
            let meta = ArtistMetaOverride {
                name: json_string(val.get("name")),
                cover_uri: val
                    .pointer("/cover/uri")
                    .or_else(|| val.get("coverUri"))
                    .and_then(Value::as_str)
                    .and_then(sanitize_cover_uri),
                popular,
            };
            if meta.name.is_some() || meta.cover_uri.is_some() || !meta.popular.is_empty() {
                out.artists
                    .entry(id.to_string())
                    .and_modify(|existing| {
                        if existing.name.is_none() {
                            existing.name = meta.name.clone();
                        }
                        if existing.cover_uri.is_none() {
                            existing.cover_uri = meta.cover_uri.clone();
                        }
                        if existing.popular.is_empty() {
                            existing.popular = meta.popular.clone();
                        }
                    })
                    .or_insert(meta);
            }
        }
    }

    if let Some(ins_obj) = src.get("artistsInsertions").and_then(Value::as_object) {
        for (artist_id, val) in ins_obj {
            let id = artist_id.trim();
            if id.is_empty() {
                continue;
            }
            let entry = out.artist_insertions.entry(id.to_string()).or_default();
            if let Some(items) = val.get("tracks").and_then(Value::as_array) {
                for item in items {
                    if let Some(rid) = json_string(item.get("releaseId")) {
                        let idx = item.get("index").and_then(Value::as_i64);
                        if !entry.tracks.iter().any(|(_, existing)| existing == &rid) {
                            entry.tracks.push((idx, rid));
                        }
                    }
                }
            }
            if let Some(items) = val.get("albums").and_then(Value::as_array) {
                for item in items {
                    if let Some(rid) = json_string(item.get("releaseId")) {
                        let idx = item.get("index").and_then(Value::as_i64);
                        if !entry.albums.iter().any(|(_, existing)| existing == &rid) {
                            entry.albums.push((idx, rid));
                        }
                    }
                }
            }
        }
    }
}

fn parse_track_meta(val: &Value) -> TrackMetaOverride {
    let fc = val.get("__fckCensor");
    TrackMetaOverride {
        title: json_string(val.get("title")),
        artists: parse_named_list(val.get("artists")),
        cover_uri: val
            .get("coverUri")
            .or_else(|| val.pointer("/cover/uri"))
            .and_then(Value::as_str)
            .and_then(sanitize_cover_uri),
        duration_ms: val.get("durationMs").and_then(Value::as_u64),
        audio_source_id: fc.and_then(|o| json_string(o.get("audioSourceId"))),
    }
}

fn parse_album_override(id: &str, val: &Value) -> AlbumOverride {
    let fc = val.get("__fckCensor");
    let replace_artists_in_volumes = fc
        .and_then(|o| o.get("replaceArtistsInAlbumVolumes"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut volumes = Vec::new();
    if let Some(raw_vols) = val.get("volumes").and_then(Value::as_array) {
        for (vol_idx, raw_vol) in raw_vols.iter().enumerate() {
            let Some(arr) = raw_vol.as_array() else {
                continue;
            };
            let mut vol_entries = Vec::new();
            for raw_track in arr {
                let Some(track_id) = json_string(raw_track.get("id")) else {
                    continue;
                };
                let tfc = raw_track.get("__fckCensor");
                vol_entries.push(AlbumTrackEntry {
                    id: track_id,
                    title: json_string(raw_track.get("title")),
                    artists: parse_named_list(raw_track.get("artists")),
                    cover_uri: raw_track
                        .get("coverUri")
                        .or_else(|| raw_track.pointer("/cover/uri"))
                        .and_then(Value::as_str)
                        .and_then(sanitize_cover_uri),
                    duration_ms: raw_track.get("durationMs").and_then(Value::as_u64),
                    volume: vol_idx,
                    insertion_index: tfc
                        .and_then(|o| o.get("insertionIndex"))
                        .and_then(Value::as_i64),
                    audio_source_id: tfc.and_then(|o| json_string(o.get("audioSourceId"))),
                });
            }
            volumes.push(vol_entries);
        }
    }
    AlbumOverride {
        id: id.to_string(),
        title: json_string(val.get("title")),
        cover_uri: val
            .get("coverUri")
            .or_else(|| val.pointer("/cover/uri"))
            .and_then(Value::as_str)
            .and_then(sanitize_cover_uri),
        year: val
            .get("year")
            .and_then(Value::as_u64)
            .and_then(|y| u32::try_from(y).ok())
            .or_else(|| {
                val.get("releaseDate")
                    .and_then(Value::as_str)
                    .and_then(|d| d.get(..4))
                    .and_then(|y| y.parse::<u32>().ok())
            }),
        artists: parse_named_list(val.get("artists")),
        volumes,
        replace_artists_in_volumes,
    }
}

/// Разбирает манифест формата v2 (`sources[]`) или плоского v1 (`{ track_id: url | { url, durationMs } }`).
fn parse_manifest_str(raw: &str, out: &mut ParsedIndex) -> Result<(), String> {
    let val: Value = serde_json::from_str(raw).map_err(|e| format!("JSON: {e}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "ожидался JSON-объект манифеста".to_string())?;
    if let Some(sources) = obj.get("sources").and_then(Value::as_array) {
        for src in sources {
            parse_v2_source(src, out);
        }
        return Ok(());
    }
    // Плоский формат v1.
    for (track_id, entry_val) in obj {
        let id = track_id.trim();
        if id.is_empty() {
            continue;
        }
        if let Some(entry) = parse_audio_value(entry_val, None) {
            out.audio.entry(id.to_string()).or_insert(entry);
        }
    }
    Ok(())
}

fn load_local_from_disk(path: &Path) -> BTreeMap<String, LocalOverride> {
    let Ok(bytes) = std::fs::read(path) else {
        return BTreeMap::new();
    };
    serde_json::from_slice::<BTreeMap<String, LocalOverride>>(&bytes).unwrap_or_default()
}

fn save_local_to_disk(path: &Path, map: &BTreeMap<String, LocalOverride>) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(map).map_err(|e| format!("сериализация: {e}"))?;
    write_atomic(path, &bytes)
}

fn load_cache_from_disk(path: &Path) -> Option<ManifestCache> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice::<ManifestCache>(&bytes).ok()
}

fn save_cache_to_disk(path: &Path, cache: &ManifestCache) {
    if let Ok(bytes) = serde_json::to_vec(cache) {
        if let Err(e) = write_atomic(path, &bytes) {
            log(format!("overrides: не удалось сохранить кэш: {e}"));
        }
    }
}

fn fetch_manifest_text(url: &str) -> Result<String, String> {
    let safe_url = validate_https_url(url).ok_or_else(|| "разрешены только HTTPS-ссылки".to_string())?;
    let resp = manifest_http()
        .get(&safe_url)
        .send()
        .map_err(|e| format!("сеть: {}", config::chain(&e)))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let mut buf = Vec::new();
    resp.take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("чтение: {e}"))?;
    if buf.len() as u64 > MAX_MANIFEST_BYTES {
        return Err("манифест превышает 16 МБ".into());
    }
    let text = String::from_utf8(buf).map_err(|_| "манифест не в кодировке UTF-8".to_string())?;
    let trimmed = text.trim_start();
    if trimmed.starts_with('<') {
        return Err("получена HTML-страница вместо JSON (используйте прямую raw-ссылку)".into());
    }
    Ok(text)
}

fn rebuild_from_raw(raw_manifests: &[(String, String)]) -> (ParsedIndex, u32) {
    let mut parsed = ParsedIndex::default();
    let mut loaded = 0u32;
    for (_, raw) in raw_manifests {
        if parse_manifest_str(raw, &mut parsed).is_ok() {
            loaded += 1;
        }
    }
    (parsed, loaded)
}

fn status_from_registry(reg: &Registry) -> OverrideStatus {
    OverrideStatus {
        sources_loaded: reg.sources_loaded,
        sources_total: reg.sources.len() as u32,
        audio_count: reg.remote.audio.len() as u32,
        metadata_count: reg.remote.tracks.len() as u32,
        album_count: reg.remote.albums.len() as u32,
        local_count: reg.local.len() as u32,
        last_sync_unix: reg.last_sync_unix,
        last_error: reg.last_error.clone(),
    }
}

fn resolve_audio_in(index: &ParsedIndex, track_id: &str) -> Option<RemoteAudioEntry> {
    if let Some(entry) = index.audio.get(track_id) {
        return Some(entry.clone());
    }
    let mut current = track_id;
    let mut visited = HashSet::new();
    visited.insert(current);
    for _ in 0..MAX_ALIAS_HOPS {
        let next = index
            .audio_aliases
            .get(current)
            .map(String::as_str)
            .or_else(|| {
                index
                    .tracks
                    .get(current)
                    .and_then(|m| m.audio_source_id.as_deref())
            })?;
        if !visited.insert(next) {
            return None;
        }
        if let Some(entry) = index.audio.get(next) {
            return Some(entry.clone());
        }
        current = next;
    }
    None
}

fn local_audio_path_if_exists(entry: &LocalOverride) -> Option<PathBuf> {
    let path = PathBuf::from(entry.audio_path.trim());
    if entry.audio_path.trim().is_empty() {
        return None;
    }
    let meta = std::fs::metadata(&path).ok()?;
    (meta.is_file() && meta.len() > 0).then_some(path)
}

/// Инициализирует реестр подмен из конфига, загружает локальные замены и кэш манифестов.
/// При включённых подменах и непустом списке источников запускает фоновую синхронизацию.
pub fn init_from_config(cfg: &Config) {
    let flags = OverrideFlags::from_config(cfg);
    let sources = normalize_source_list(&cfg.override_sources);
    let local = load_local_from_disk(&local_file_path());
    let cached = load_cache_from_disk(&cache_file_path()).filter(|c| c.sources == sources);
    let (remote, sources_loaded, last_sync_unix) = match cached {
        Some(c) if !sources.is_empty() => {
            let (parsed, loaded) = rebuild_from_raw(&c.raw_manifests);
            (parsed, loaded, c.last_sync_unix)
        }
        _ => (ParsedIndex::default(), 0, 0),
    };
    {
        let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
        reg.flags = flags;
        reg.sources = sources.clone();
        reg.local = local;
        reg.remote = remote;
        reg.sources_loaded = sources_loaded;
        reg.last_sync_unix = last_sync_unix;
        reg.last_error.clear();
    }
    if flags.enabled && !sources.is_empty() {
        let _ = std::thread::Builder::new()
            .name("overrides-sync".into())
            .spawn(|| {
                let _ = sync_sources();
            });
    }
}

/// Обновляет флаги и список источников в памяти. Если список источников очищен, сбрасывает удалённый индекс.
pub fn apply_config(cfg: &Config) {
    let flags = OverrideFlags::from_config(cfg);
    let sources = normalize_source_list(&cfg.override_sources);
    let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
    let sources_changed = reg.sources != sources;
    reg.flags = flags;
    reg.sources = sources;
    if reg.sources.is_empty() {
        reg.remote = ParsedIndex::default();
        reg.sources_loaded = 0;
        reg.last_sync_unix = 0;
        reg.last_error.clear();
    } else if sources_changed {
        reg.last_error.clear();
    }
}

/// Скачивает и парсит все настроенные HTTPS-манифесты, обновляет кэш и статус.
pub fn sync_sources() -> OverrideStatus {
    if SYNC_IN_PROGRESS.swap(true, Ordering::AcqRel) {
        return status();
    }
    let result = sync_sources_inner();
    SYNC_IN_PROGRESS.store(false, Ordering::Release);
    result
}

fn sync_sources_inner() -> OverrideStatus {
    let sources = {
        let reg = registry().read().unwrap_or_else(|e| e.into_inner());
        reg.sources.clone()
    };
    if sources.is_empty() {
        let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
        reg.remote = ParsedIndex::default();
        reg.sources_loaded = 0;
        reg.last_sync_unix = 0;
        reg.last_error.clear();
        return status_from_registry(&reg);
    }

    let mut parsed = ParsedIndex::default();
    let mut raw_manifests = Vec::new();
    let mut loaded = 0u32;
    let mut errors = Vec::new();

    for url in &sources {
        match fetch_manifest_text(url) {
            Ok(raw) => match parse_manifest_str(&raw, &mut parsed) {
                Ok(()) => {
                    loaded += 1;
                    raw_manifests.push((url.clone(), raw));
                }
                Err(e) => {
                    let msg = format!("{url}: {e}");
                    log(format!("overrides: {msg}"));
                    errors.push(msg);
                }
            },
            Err(e) => {
                let msg = format!("{url}: {e}");
                log(format!("overrides: {msg}"));
                errors.push(msg);
            }
        }
    }

    let now = now_unix();
    let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
    // Защита от гонки: если список источников успел измениться, пока качали, не затираем новым мусором.
    if reg.sources == sources {
        if loaded > 0 || errors.is_empty() {
            reg.remote = parsed;
            reg.sources_loaded = loaded;
            reg.last_sync_unix = now;
            save_cache_to_disk(
                &cache_file_path(),
                &ManifestCache {
                    sources,
                    raw_manifests,
                    last_sync_unix: now,
                },
            );
        } else {
            reg.sources_loaded = 0;
        }
        reg.last_error = errors.join("; ");
    }
    status_from_registry(&reg)
}

pub fn status() -> OverrideStatus {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    status_from_registry(&reg)
}

/// Открывает удалённый аудиопоток по `https://` без общего таймаута на весь файл.
pub fn open_remote_stream(url: &str, from: u64) -> Result<Response, String> {
    let safe_url = validate_https_url(url).ok_or_else(|| "небезопасный URL аудиоподмены".to_string())?;
    let mut req = stream_http()
        .get(&safe_url)
        .header(reqwest::header::ACCEPT_ENCODING, "identity");
    if from > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={from}-"));
    }
    let resp = req
        .send()
        .map_err(|e| format!("сеть: {}", config::chain(&e)))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    if from > 0 && resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err("сервер не отдаёт файл с середины".into());
    }
    Ok(resp)
}

/// Нужно ли сохранить трек со статусом `available: false` при разборе ответа API.
pub fn should_keep_unavailable(track_id: &str) -> bool {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || !reg.flags.albums {
        return false;
    }
    if reg.flags.local && reg.local.get(track_id).and_then(local_audio_path_if_exists).is_some() {
        return true;
    }
    if reg.flags.audio && resolve_audio_in(&reg.remote, track_id).is_some() {
        return true;
    }
    reg.flags.vk_fallback
}

/// Нужно ли распаковывать вложенный объект `substituted` в ответе `/tracks` Яндекса.
/// Возвращает `true` только если трек действительно можно восстановить или переопределить.
pub fn should_unwrap_substituted(track_id: &str) -> bool {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || (!reg.flags.metadata && !reg.flags.albums) {
        return false;
    }
    if reg.flags.local && reg.local.get(track_id).and_then(local_audio_path_if_exists).is_some() {
        return true;
    }
    if reg.flags.audio && resolve_audio_in(&reg.remote, track_id).is_some() {
        return true;
    }
    if reg.flags.metadata && reg.remote.tracks.contains_key(track_id) {
        return true;
    }
    reg.flags.vk_fallback
}

/// Возвращает `true`, если для трека активна локальная, аудио- или мета-подмена.
pub fn is_track_overridden(track_id: &str) -> bool {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled {
        return false;
    }
    if reg.flags.local && reg.local.get(track_id).and_then(local_audio_path_if_exists).is_some() {
        return true;
    }
    if reg.flags.audio && resolve_audio_in(&reg.remote, track_id).is_some() {
        return true;
    }
    reg.flags.metadata && reg.remote.tracks.contains_key(track_id)
}

/// Применяет метаданные локальной и/или внешней подмены к треку (не меняя `track.id`).
pub fn apply_track_override(track: &mut Track) {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled {
        return;
    }
    if reg.flags.metadata {
        if let Some(meta) = reg.remote.tracks.get(&track.id) {
            if let Some(title) = &meta.title {
                track.title = title.clone();
            }
            if let Some(artists) = &meta.artists {
                track.artists = join_named(artists);
                track.artist_list = artists.clone();
            }
            if let Some(cover) = &meta.cover_uri {
                track.cover = Some(cover.clone());
            }
            if let Some(dur) = meta.duration_ms.filter(|&d| d > 0) {
                track.duration_ms = dur;
            }
        }
        if track.duration_ms == 0 {
            if let Some(entry) = resolve_audio_in(&reg.remote, &track.id) {
                if let Some(dur) = entry.duration_ms.filter(|&d| d > 0) {
                    track.duration_ms = dur;
                }
            }
        }
        if let Some(aid) = reg.remote.track_to_album.get(&track.id) {
            if let Some(al) = reg.remote.albums.get(aid) {
                if track.album_id.is_none() {
                    track.album_id = Some(al.id.clone());
                }
                if track.album_title.is_empty() {
                    if let Some(title) = &al.title {
                        track.album_title = title.clone();
                    }
                }
                if track.cover.is_none() {
                    track.cover = al.cover_uri.clone();
                }
                if track.year.is_none() {
                    track.year = al.year;
                }
            }
        }
    }
    if reg.flags.local {
        if let Some(loc) = reg.local.get(&track.id) {
            if let Some(title) = loc.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                track.title = title.to_string();
            }
            if let Some(artists) = loc.artists.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                track.artists = artists.to_string();
                track.artist_list = vec![Named {
                    id: String::new(),
                    name: artists.to_string(),
                    cover: None,
                    cutout: None,
                    various: false,
                    decomposed: Vec::new(),
                }];
            }
            if let Some(cover) = loc.cover_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                track.cover = Some(if cover.starts_with("file://") {
                    cover.to_string()
                } else {
                    format!("file://{cover}")
                });
            }
        }
    }
}

pub fn apply_album_meta_override(album: &mut Album) {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || !reg.flags.metadata {
        return;
    }
    if let Some(ov) = reg.remote.albums.get(&album.id) {
        apply_album_ov_fields(album, ov);
    }
}

fn apply_album_ov_fields(album: &mut Album, ov: &AlbumOverride) {
    if let Some(title) = &ov.title {
        album.title = title.clone();
    }
    if let Some(cover) = &ov.cover_uri {
        album.cover = Some(cover.clone());
    }
    if let Some(year) = ov.year {
        album.year = Some(year);
    }
    if let Some(artists) = &ov.artists {
        album.artists = join_named(artists);
        album.artist_list = artists.clone();
    }
}

pub fn apply_artist_meta_override(artist: &mut Artist) {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || !reg.flags.metadata {
        return;
    }
    if let Some(ov) = reg.remote.artists.get(&artist.id) {
        if let Some(name) = &ov.name {
            artist.name = name.clone();
        }
        if let Some(cover) = &ov.cover_uri {
            artist.cover = Some(cover.clone());
        }
    }
}

fn track_from_album_entry(entry: &AlbumTrackEntry, album: &Album) -> Track {
    let artist_list = entry
        .artists
        .clone()
        .unwrap_or_else(|| album.artist_list.clone());
    let artists = join_named(&artist_list);
    let mut t = Track::external(
        entry.id.clone(),
        entry.title.clone().unwrap_or_else(|| entry.id.clone()),
        artists,
        artist_list,
        entry.duration_ms.unwrap_or(0),
        entry.cover_uri.clone().or_else(|| album.cover.clone()),
        false,
        false,
        album.title.clone(),
    );
    t.album_id = Some(album.id.clone());
    t.year = album.year;
    if entry.volume > 0 {
        t.disk = Some(entry.volume as u32 + 1);
    }
    t
}

/// Возвращает ID треков из `albums[album_id].volumes`, которых ещё нет в `existing`,
/// чтобы догрузить их реальные названия, длительности и `explicit` через `POST /tracks`.
pub fn album_hydration_ids(album_id: &str, existing: &[Track]) -> Vec<String> {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || !reg.flags.albums {
        return Vec::new();
    }
    let Some(ov) = reg.remote.albums.get(album_id) else {
        return Vec::new();
    };
    let have: HashSet<&str> = existing.iter().map(|t| t.id.as_str()).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for vol in &ov.volumes {
        for entry in vol {
            if !have.contains(entry.id.as_str()) && seen.insert(entry.id.clone()) {
                out.push(entry.id.clone());
            }
        }
    }
    out
}

/// Возвращает ID треков из `artistsInsertions[artist_id].tracks`, которых нет в `existing`.
pub fn artist_insertion_track_ids(artist_id: &str, existing: &[Track]) -> Vec<String> {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || !reg.flags.albums {
        return Vec::new();
    }
    let Some(ins) = reg.remote.artist_insertions.get(artist_id) else {
        return Vec::new();
    };
    let have: HashSet<&str> = existing.iter().map(|t| t.id.as_str()).collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_, id) in &ins.tracks {
        if !have.contains(id.as_str()) && seen.insert(id.clone()) {
            out.push(id.clone());
        }
    }
    out
}

/// Возвращает ID альбомов из `artistsInsertions[artist_id].albums`, у которых в манифесте нет `title`.
pub fn artist_insertion_album_ids(artist_id: &str, full: &ArtistFull) -> Vec<String> {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || !reg.flags.albums {
        return Vec::new();
    }
    let Some(ins) = reg.remote.artist_insertions.get(artist_id) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_, album_id) in &ins.albums {
        let target = format!("album:{album_id}");
        if full.albums.iter().any(|c| c.target == target)
            || full.studio.iter().any(|c| c.target == target)
        {
            continue;
        }
        let needs_fetch = reg
            .remote
            .albums
            .get(album_id)
            .is_some_and(|ov| ov.title.is_none());
        if needs_fetch && seen.insert(album_id.clone()) {
            out.push(album_id.clone());
        }
    }
    out
}

/// Встраивает отсутствующие треки альбома из манифеста (при `overrides_enabled && override_albums`),
/// дозаполняя метаданные из `fetched` (ответ `POST /tracks`) и сохраняя порядок томов.
pub fn merge_album_tracks(
    album_id: &str,
    album: &mut Album,
    tracks: &mut Vec<Track>,
    fetched: &HashMap<String, Track>,
) {
    let (ov, track_metas) = {
        let reg = registry().read().unwrap_or_else(|e| e.into_inner());
        if !reg.flags.enabled || !reg.flags.albums {
            return;
        }
        let Some(ov) = reg.remote.albums.get(album_id).cloned() else {
            return;
        };
        let mut metas = HashMap::new();
        for vol in &ov.volumes {
            for entry in vol {
                if let Some(meta) = reg.remote.tracks.get(&entry.id) {
                    metas.insert(entry.id.clone(), meta.clone());
                }
            }
        }
        (ov, metas)
    };
    apply_album_ov_fields(album, &ov);

    let build_entry_track = |entry: &AlbumTrackEntry, existing_opt: Option<Track>, album: &Album| -> Track {
        let mut tr = if let Some(existing_tr) = existing_opt {
            existing_tr
        } else if let Some(ft) = fetched.get(&entry.id) {
            let mut tr = ft.clone();
            tr.album_id = Some(album.id.clone());
            tr.album_title = album.title.clone();
            tr.year = tr.year.or(album.year);
            if tr.cover.is_none() {
                tr.cover = album.cover.clone();
            }
            if tr.artist_list.is_empty() && !album.artist_list.is_empty() {
                tr.artist_list = album.artist_list.clone();
                tr.artists = join_named(&album.artist_list);
            }
            tr
        } else {
            let enriched = match track_metas.get(&entry.id) {
                Some(meta) => AlbumTrackEntry {
                    id: entry.id.clone(),
                    title: entry.title.clone().or_else(|| meta.title.clone()),
                    artists: entry.artists.clone().or_else(|| meta.artists.clone()),
                    cover_uri: entry.cover_uri.clone().or_else(|| meta.cover_uri.clone()),
                    duration_ms: entry.duration_ms.or(meta.duration_ms),
                    volume: entry.volume,
                    insertion_index: entry.insertion_index,
                    audio_source_id: entry.audio_source_id.clone(),
                },
                None => entry.clone(),
            };
            track_from_album_entry(&enriched, album)
        };
        if ov.replace_artists_in_volumes {
            let artists = entry
                .artists
                .as_ref()
                .filter(|a| !a.is_empty())
                .or_else(|| (!album.artist_list.is_empty()).then_some(&album.artist_list));
            if let Some(artists) = artists {
                tr.artists = join_named(artists);
                tr.artist_list = artists.clone();
            }
        }
        apply_track_override(&mut tr);
        tr
    };

    let has_any_entries = ov.volumes.iter().any(|v| !v.is_empty());
    let has_insertion_indices = ov
        .volumes
        .iter()
        .flatten()
        .any(|e| e.insertion_index.is_some());

    if has_any_entries && !has_insertion_indices {
        let mut existing_map: HashMap<String, Track> = tracks
            .drain(..)
            .map(|t| (t.id.clone(), t))
            .collect();
        let multi_vol = ov.volumes.iter().filter(|v| !v.is_empty()).count() > 1;
        let mut seen = HashSet::new();
        let mut merged = Vec::new();
        for (vol_idx, vol) in ov.volumes.iter().enumerate() {
            let vol_start = merged.len();
            for entry in vol {
                if !seen.insert(entry.id.clone()) {
                    continue;
                }
                let existing_opt = existing_map.remove(&entry.id);
                let mut tr = build_entry_track(entry, existing_opt, album);
                tr.disk = None;
                merged.push(tr);
            }
            if multi_vol {
                if let Some(first) = merged.get_mut(vol_start) {
                    first.disk = Some(vol_idx as u32 + 1);
                }
            }
        }
        for (_, leftover) in existing_map {
            merged.push(leftover);
        }
        *tracks = merged;
        return;
    }

    let mut existing: HashSet<String> = tracks.iter().map(|t| t.id.clone()).collect();
    for vol in &ov.volumes {
        for entry in vol {
            if let Some(pos) = tracks.iter().position(|t| t.id == entry.id) {
                if ov.replace_artists_in_volumes {
                    let artists = entry
                        .artists
                        .as_ref()
                        .filter(|a| !a.is_empty())
                        .or_else(|| (!album.artist_list.is_empty()).then_some(&album.artist_list));
                    if let Some(artists) = artists {
                        tracks[pos].artists = join_named(artists);
                        tracks[pos].artist_list = artists.clone();
                    }
                }
                continue;
            }
            if !existing.insert(entry.id.clone()) {
                continue;
            }
            let tr = build_entry_track(entry, None, album);
            let pos = resolve_insert_pos(tracks.len(), entry.insertion_index);
            tracks.insert(pos, tr);
        }
    }
}

/// Собирает альбом целиком из манифеста (и догруженных `fetched`), если запрос к API Яндекса не удался.
pub fn build_override_album(
    album_id: &str,
    fetched: &HashMap<String, Track>,
) -> Option<(Album, Vec<Track>)> {
    let ov = {
        let reg = registry().read().unwrap_or_else(|e| e.into_inner());
        if !reg.flags.enabled || !reg.flags.albums {
            return None;
        }
        reg.remote.albums.get(album_id).cloned()?
    };
    let artist_list = ov.artists.clone().unwrap_or_default();
    let mut album = Album {
        id: ov.id.clone(),
        title: ov.title.clone().unwrap_or_else(|| ov.id.clone()),
        artists: join_named(&artist_list),
        year: ov.year,
        kind: "album".into(),
        cover: ov.cover_uri.clone(),
        likes: 0,
        label: String::new(),
        label_id: None,
        artist_cover: None,
        artist_list,
        about: None,
    };
    let mut tracks = Vec::new();
    merge_album_tracks(album_id, &mut album, &mut tracks, fetched);
    if tracks.is_empty() && ov.title.is_none() {
        return None;
    }
    Some((album, tracks))
}

fn album_from_override(ov: &AlbumOverride) -> Album {
    let artist_list = ov.artists.clone().unwrap_or_default();
    Album {
        id: ov.id.clone(),
        title: ov.title.clone().unwrap_or_else(|| ov.id.clone()),
        artists: join_named(&artist_list),
        year: ov.year,
        kind: "album".into(),
        cover: ov.cover_uri.clone(),
        likes: 0,
        label: String::new(),
        label_id: None,
        artist_cover: None,
        artist_list,
        about: None,
    }
}

fn build_override_track_from_index(reg: &Registry, track_id: &str) -> Option<Track> {
    let meta = reg.remote.tracks.get(track_id)?;
    let title = meta.title.clone()?;
    let album = reg
        .remote
        .track_to_album
        .get(track_id)
        .and_then(|aid| reg.remote.albums.get(aid));
    let artist_list = meta
        .artists
        .clone()
        .or_else(|| album.and_then(|a| a.artists.clone()))
        .unwrap_or_default();
    let duration_ms = meta
        .duration_ms
        .filter(|&d| d > 0)
        .or_else(|| resolve_audio_in(&reg.remote, track_id).and_then(|e| e.duration_ms))
        .unwrap_or(0);
    let cover = meta
        .cover_uri
        .clone()
        .or_else(|| album.and_then(|a| a.cover_uri.clone()));
    let mut tr = Track::external(
        track_id.to_string(),
        title,
        join_named(&artist_list),
        artist_list,
        duration_ms,
        cover,
        false,
        false,
        album.and_then(|a| a.title.clone()).unwrap_or_default(),
    );
    if let Some(al) = album {
        tr.album_id = Some(al.id.clone());
        tr.year = al.year;
    }
    Some(tr)
}

fn album_has_artist(ov: &AlbumOverride, artist_id: &str) -> bool {
    ov.artists
        .as_ref()
        .is_some_and(|list| list.iter().any(|n| n.id == artist_id))
}

/// Добавляет популярные треки (`__fckCensor.popular` / `artistsInsertions`) и альбомы исполнителя из манифеста.
pub fn apply_artist_insertions(
    artist_id: &str,
    full: &mut ArtistFull,
    fetched_tracks: &HashMap<String, Track>,
    fetched_albums: &HashMap<String, Album>,
) {
    let (artist_ov, ins, albums_to_add, tracks_to_add, owned_albums, popular_tracks) = {
        let reg = registry().read().unwrap_or_else(|e| e.into_inner());
        if !reg.flags.enabled {
            return;
        }
        let artist_ov = reg.remote.artists.get(artist_id).cloned();
        if !reg.flags.albums {
            let meta_ov = reg.flags.metadata.then_some(artist_ov).flatten();
            (meta_ov, None, HashMap::new(), HashMap::new(), Vec::new(), Vec::new())
        } else {
            let ins = reg.remote.artist_insertions.get(artist_id).cloned();
            let mut albums_map = HashMap::new();
            let mut tracks_map = HashMap::new();
            if let Some(ref ins_data) = ins {
                for (_, id) in &ins_data.albums {
                    if let Some(a) = reg.remote.albums.get(id) {
                        albums_map.insert(id.clone(), a.clone());
                    }
                }
                for (_, id) in &ins_data.tracks {
                    if let Some(t) = reg.remote.tracks.get(id) {
                        tracks_map.insert(id.clone(), t.clone());
                    }
                }
            }
            let owned_albums: Vec<AlbumOverride> = reg
                .remote
                .albums
                .values()
                .filter(|ov| album_has_artist(ov, artist_id))
                .cloned()
                .collect();
            let popular_tracks: Vec<Track> = artist_ov
                .as_ref()
                .map(|ov| {
                    ov.popular
                        .iter()
                        .filter_map(|tid| build_override_track_from_index(&reg, tid))
                        .collect()
                })
                .unwrap_or_default();
            let meta_ov = reg.flags.metadata.then_some(artist_ov).flatten();
            (meta_ov, ins, albums_map, tracks_map, owned_albums, popular_tracks)
        }
    };

    if let Some(ov) = artist_ov {
        if let Some(name) = ov.name {
            full.name = name;
        }
        if let Some(cover) = ov.cover_uri {
            full.cover = Some(cover);
        }
    }

    if let Some(ins) = ins {
        for (idx, album_id) in ins.albums {
            let target = format!("album:{album_id}");
            if full.albums.iter().any(|c| c.target == target)
                || full.studio.iter().any(|c| c.target == target)
            {
                continue;
            }
            let album = if let Some(ov) = albums_to_add.get(&album_id) {
                if let Some(fetched_album) = fetched_albums.get(&album_id) {
                    let mut a = fetched_album.clone();
                    apply_album_ov_fields(&mut a, ov);
                    a
                } else {
                    album_from_override(ov)
                }
            } else if let Some(fetched_album) = fetched_albums.get(&album_id) {
                fetched_album.clone()
            } else {
                continue;
            };
            let card = album_card(&album);
            let pos = resolve_insert_pos(full.albums.len(), idx);
            full.albums.insert(pos, card);
        }

        for (idx, track_id) in ins.tracks {
            if full.popular.iter().any(|t| t.id == track_id) {
                continue;
            }
            let mut tr = if let Some(ft) = fetched_tracks.get(&track_id) {
                ft.clone()
            } else if let Some(meta) = tracks_to_add.get(&track_id) {
                let Some(title) = meta.title.clone() else {
                    continue;
                };
                let artist_list = meta.artists.clone().unwrap_or_else(|| {
                    vec![Named {
                        id: artist_id.to_string(),
                        name: full.name.clone(),
                        cover: full.cover.clone(),
                        cutout: None,
                        various: false,
                        decomposed: Vec::new(),
                    }]
                });
                Track::external(
                    track_id,
                    title,
                    join_named(&artist_list),
                    artist_list,
                    meta.duration_ms.unwrap_or(0),
                    meta.cover_uri.clone(),
                    false,
                    false,
                    String::new(),
                )
            } else {
                continue;
            };
            apply_track_override(&mut tr);
            let pos = resolve_insert_pos(full.popular.len(), idx);
            full.popular.insert(pos, tr);
        }
    }

    // Популярные треки из `artists[id].__fckCensor.popular` (формат `FkCensorData`).
    if !popular_tracks.is_empty() {
        let mut added = 0usize;
        let max_popular = if full.popular.is_empty() { 10 } else { 15 };
        for mut tr in popular_tracks {
            if full.popular.iter().any(|t| t.id == tr.id) {
                continue;
            }
            if let Some(ft) = fetched_tracks.get(&tr.id) {
                tr = ft.clone();
            }
            apply_track_override(&mut tr);
            full.popular.push(tr);
            added += 1;
            if added >= max_popular {
                break;
            }
        }
    }

    // Все альбомы из манифеста, где указан этот исполнитель.
    if !owned_albums.is_empty() {
        let mut added_cards = Vec::new();
        for ov in &owned_albums {
            let target = format!("album:{}", ov.id);
            if full.albums.iter().any(|c| c.target == target)
                || full.studio.iter().any(|c| c.target == target)
            {
                continue;
            }
            added_cards.push(album_card(&album_from_override(ov)));
        }
        if !added_cards.is_empty() {
            let sort_by_year = |cards: &mut Vec<Card>| {
                cards.sort_by_key(|c| {
                    std::cmp::Reverse(c.year.get(..4).and_then(|y| y.parse::<u32>().ok()).unwrap_or(0))
                });
            };
            let fill_studio = full.studio.is_empty();
            for card in added_cards {
                if fill_studio {
                    full.studio.push(card.clone());
                }
                full.albums.push(card);
            }
            if fill_studio {
                sort_by_year(&mut full.studio);
            }
            sort_by_year(&mut full.albums);
        }
    }
}

/// Добавляет все треки исполнителя из манифеста (popular, альбомы, треки по `artist_id`).
pub fn merge_artist_tracks(artist_id: &str, tracks: &mut Vec<Track>) {
    let extras = {
        let reg = registry().read().unwrap_or_else(|e| e.into_inner());
        if !reg.flags.enabled || !reg.flags.albums {
            return;
        }
        let mut seen: HashSet<String> = tracks.iter().map(|t| t.id.clone()).collect();
        let mut out = Vec::new();
        let mut push_id = |tid: &str| {
            if seen.insert(tid.to_string()) {
                if let Some(tr) = build_override_track_from_index(&reg, tid) {
                    out.push(tr);
                }
            }
        };
        if let Some(ov) = reg.remote.artists.get(artist_id) {
            for tid in &ov.popular {
                push_id(tid);
            }
        }
        for al in reg.remote.albums.values() {
            if album_has_artist(al, artist_id) {
                for vol in &al.volumes {
                    for entry in vol {
                        push_id(&entry.id);
                    }
                }
            }
        }
        for (tid, meta) in &reg.remote.tracks {
            if meta
                .artists
                .as_ref()
                .is_some_and(|list| list.iter().any(|n| n.id == artist_id))
            {
                push_id(tid);
            }
        }
        out
    };
    tracks.extend(extras);
}

/// Добавляет альбомы исполнителя из манифеста на страницу дискографии.
pub fn merge_artist_albums(artist_id: &str, cards: &mut Vec<Card>) {
    let extras = {
        let reg = registry().read().unwrap_or_else(|e| e.into_inner());
        if !reg.flags.enabled || !reg.flags.albums {
            return;
        }
        let existing: HashSet<String> = cards.iter().map(|c| c.target.clone()).collect();
        let mut out = Vec::new();
        for ov in reg.remote.albums.values() {
            if !album_has_artist(ov, artist_id) {
                continue;
            }
            let target = format!("album:{}", ov.id);
            if !existing.contains(&target) {
                out.push(album_card(&album_from_override(ov)));
            }
        }
        out
    };
    if !extras.is_empty() {
        cards.extend(extras);
        cards.sort_by_key(|c| {
            std::cmp::Reverse(c.year.get(..4).and_then(|y| y.parse::<u32>().ok()).unwrap_or(0))
        });
    }
}

/// Подмешивает скрытых артистов, альбомы и треки из манифеста в результаты поиска Яндекса.
/// Возвращает до 3 `artist_id` без собственной обложки, чтобы `Api::search` мог догрузить их аватар.
pub fn merge_search(query: &str, kind: &str, res: &mut Search) -> Vec<String> {
    let q = normalize_text(query);
    if q.chars().count() < 2 {
        return Vec::new();
    }
    let want_artist = matches!(kind, "all" | "artist");
    let want_album = matches!(kind, "all" | "album");
    let want_track = matches!(kind, "all" | "track");

    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || (!reg.flags.metadata && !reg.flags.albums) {
        return Vec::new();
    }

    let mut need_artist_covers = Vec::new();

    if want_artist {
        let mut artist_map: HashMap<String, (String, Option<String>, bool)> = HashMap::new();
        let mut album_cover_by_artist: HashMap<String, String> = HashMap::new();
        let mut popular_artists: HashSet<String> = HashSet::new();

        for (aid, ov) in &reg.remote.artists {
            if !ov.popular.is_empty() {
                popular_artists.insert(aid.clone());
            }
            if let Some(name) = &ov.name {
                artist_map.insert(aid.clone(), (name.clone(), ov.cover_uri.clone(), ov.cover_uri.is_some()));
            }
        }
        for al in reg.remote.albums.values() {
            if let Some(list) = &al.artists {
                for n in list {
                    if n.id.is_empty() {
                        continue;
                    }
                    if let Some(cov) = &al.cover_uri {
                        album_cover_by_artist.entry(n.id.clone()).or_insert_with(|| cov.clone());
                    }
                    artist_map.entry(n.id.clone()).or_insert_with(|| (n.name.clone(), None, false));
                }
            }
        }
        for meta in reg.remote.tracks.values() {
            if let Some(list) = &meta.artists {
                for n in list {
                    if !n.id.is_empty() {
                        artist_map.entry(n.id.clone()).or_insert_with(|| (n.name.clone(), None, false));
                    }
                }
            }
        }

        let existing_ids: HashSet<String> = res.artists.iter().map(|a| a.id.clone()).collect();
        let mut matched: Vec<(u8, Artist, bool)> = Vec::new();
        for (aid, (name, cover, has_own_cover)) in artist_map {
            if existing_ids.contains(&aid) {
                continue;
            }
            let norm_name = normalize_text(&name);
            let rank = if norm_name == q {
                0
            } else if norm_name.starts_with(&q) {
                1
            } else if norm_name.contains(&q) {
                2
            } else {
                continue;
            };
            let cover = cover.or_else(|| album_cover_by_artist.get(&aid).cloned());
            let boost = u8::from(!popular_artists.contains(&aid));
            matched.push((
                rank * 2 + boost,
                Artist { id: aid, name, cover, color: None },
                has_own_cover,
            ));
        }
        matched.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
        for (_, ar, has_own_cover) in matched.into_iter().take(5).rev() {
            if !has_own_cover && need_artist_covers.len() < 3 {
                need_artist_covers.push(ar.id.clone());
            }
            res.artists.insert(0, ar);
        }
    }

    if want_album {
        let existing_ids: HashSet<String> = res.albums.iter().map(|a| a.id.clone()).collect();
        let mut matched: Vec<(u8, u32, Album)> = Vec::new();
        for ov in reg.remote.albums.values() {
            if existing_ids.contains(&ov.id) {
                continue;
            }
            let Some(title) = &ov.title else {
                continue;
            };
            let norm_title = normalize_text(title);
            let norm_artists = ov
                .artists
                .as_ref()
                .map(|l| normalize_text(&join_named(l)))
                .unwrap_or_default();
            let rank = if norm_title == q || norm_artists == q {
                0
            } else if norm_title.contains(&q) || norm_artists.contains(&q) {
                1
            } else {
                continue;
            };
            matched.push((rank, ov.year.unwrap_or(0), album_from_override(ov)));
        }
        matched.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        for (_, _, al) in matched.into_iter().take(20).rev() {
            res.albums.insert(0, al);
        }
    }

    if want_track {
        let popular_set: HashSet<&str> = reg
            .remote
            .artists
            .values()
            .flat_map(|ov| ov.popular.iter().map(String::as_str))
            .collect();
        let existing_ids: HashSet<String> = res.tracks.iter().map(|t| t.id.clone()).collect();
        let mut matched: Vec<(u8, Track)> = Vec::new();
        for tid in reg.remote.tracks.keys() {
            if existing_ids.contains(tid) {
                continue;
            }
            let Some(tr) = build_override_track_from_index(&reg, tid) else {
                continue;
            };
            let norm_title = normalize_text(&tr.title);
            let norm_artists = normalize_text(&tr.artists);
            let rank = if norm_title == q || norm_artists == q {
                0
            } else if norm_title.contains(&q) || norm_artists.contains(&q) {
                1
            } else {
                continue;
            };
            let pop_pen = u8::from(!popular_set.contains(tid.as_str()));
            matched.push((rank * 2 + pop_pen, tr));
        }
        matched.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.title.cmp(&b.1.title)));
        for (_, tr) in matched.into_iter().take(25).rev() {
            res.tracks.insert(0, tr);
        }
    }

    need_artist_covers
}

/// Возвращает локальный аудиофайл подмены, если фича включена и файл существует и непустой.
pub fn resolve_local_audio(track_id: &str) -> Option<PathBuf> {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || !reg.flags.local {
        return None;
    }
    reg.local.get(track_id).and_then(local_audio_path_if_exists)
}

/// Возвращает `(https_url, duration_ms)` из удалённого манифеста с учётом `audioSourceId`.
pub fn resolve_remote_audio(track_id: &str) -> Option<(String, Option<u64>)> {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    if !reg.flags.enabled || !reg.flags.audio {
        return None;
    }
    let entry = resolve_audio_in(&reg.remote, track_id)?;
    Some((entry.url, entry.duration_ms))
}

pub fn vk_fallback_enabled() -> bool {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    reg.flags.enabled && reg.flags.vk_fallback
}

fn normalize_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

/// Выбирает наиболее подходящего кандидата VK Музыки для недоступного трека Яндекса.
pub fn pick_vk_fallback_match(target: &Track, candidates: &[Track]) -> Option<Track> {
    let target_title = normalize_text(&target.title);
    if target_title.is_empty() {
        return None;
    }
    let target_title_tokens: HashSet<&str> = target_title.split_whitespace().collect();
    let target_artist = normalize_text(&target.artists);
    let target_artist_tokens: HashSet<&str> = target_artist.split_whitespace().collect();

    let mut best: Option<(i32, &Track)> = None;
    for cand in candidates {
        let cand_title = normalize_text(&cand.title);
        if cand_title.is_empty() {
            continue;
        }
        let cand_artist = normalize_text(&cand.artists);
        let mut score = 0i32;

        if cand_title == target_title {
            score += 50;
        } else if cand_title.contains(&target_title) || target_title.contains(&cand_title) {
            score += 32;
        } else {
            let cand_tokens: HashSet<&str> = cand_title.split_whitespace().collect();
            let overlap = target_title_tokens.intersection(&cand_tokens).count();
            if overlap == 0 {
                continue;
            }
            let ratio = (overlap * 100) / target_title_tokens.len().max(1);
            if ratio < 60 {
                continue;
            }
            score += (ratio as i32) / 3;
        }

        if !target_artist_tokens.is_empty() {
            if cand_artist == target_artist {
                score += 35;
            } else {
                let cand_a_tokens: HashSet<&str> = cand_artist.split_whitespace().collect();
                let overlap = target_artist_tokens.intersection(&cand_a_tokens).count();
                if overlap > 0 {
                    score += ((overlap * 30) / target_artist_tokens.len().max(1)) as i32;
                } else {
                    score -= 15;
                }
            }
        }

        if target.duration_ms > 0 && cand.duration_ms > 0 {
            let diff_ms = target.duration_ms.abs_diff(cand.duration_ms);
            if diff_ms <= 3_000 {
                score += 20;
            } else if diff_ms <= 10_000 {
                score += 12;
            } else if diff_ms <= 15_000 {
                score += 5;
            } else if diff_ms > 45_000 {
                score -= 25;
            }
        }

        if score >= 55 && best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, cand));
        }
    }
    best.map(|(_, c)| c.clone())
}

pub fn set_local_override(
    track_id: String,
    audio_path: String,
    title: Option<String>,
    artists: Option<String>,
    cover_path: Option<String>,
) -> Result<(), String> {
    let tid = track_id.trim().to_string();
    let path = audio_path.trim().to_string();
    if tid.is_empty() {
        return Err("пустой id трека".into());
    }
    let meta = std::fs::metadata(&path).map_err(|e| format!("файл недоступен: {e}"))?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("выбран пустой или некорректный файл".into());
    }
    let clean = |s: Option<String>| {
        s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    };
    let entry = LocalOverride {
        track_id: tid.clone(),
        audio_path: path,
        title: clean(title),
        artists: clean(artists),
        cover_path: clean(cover_path),
    };
    let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
    reg.local.insert(tid, entry);
    save_local_to_disk(&local_file_path(), &reg.local)
}

pub fn remove_local_override(track_id: &str) -> Result<(), String> {
    let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
    reg.local.remove(track_id.trim());
    save_local_to_disk(&local_file_path(), &reg.local)
}

pub fn has_local_override(track_id: &str) -> bool {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    reg.local.contains_key(track_id.trim())
}

pub fn list_local_overrides() -> Vec<LocalOverride> {
    let reg = registry().read().unwrap_or_else(|e| e.into_inner());
    reg.local.values().cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Mutex, MutexGuard};

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock_registry() -> MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn validates_https_urls_only() {
        assert_eq!(
            validate_https_url("https://example.com/list_v2.json").as_deref(),
            Some("https://example.com/list_v2.json")
        );
        assert!(validate_https_url("http://example.com/list.json").is_none());
        assert!(validate_https_url("file:///tmp/a.json").is_none());
        assert!(validate_https_url("javascript:alert(1)").is_none());
        assert!(validate_https_url("https://user:pass@example.com/a.json").is_none());
        assert!(validate_https_url("https://example.com/with space.json").is_none());
        assert!(validate_https_url("").is_none());
    }

    #[test]
    fn parses_v2_manifest_with_template_direct_album_and_insertions() {
        let raw = json!({
            "sources": [
                {
                    "tracksStorages": [
                        {
                            "urlTemplate": "cdn.example.org/tracks/%%",
                            "tracks": {
                                "100": "100.mp3",
                                "101": { "url": "101.flac", "durationMs": 215000 },
                                "102": "http://insecure.example.org/102.mp3"
                            }
                        },
                        {
                            "tracks": {
                                "200": "https://audio.example.org/direct.mp3",
                                "201": { "url": "https://audio.example.org/d2.mp3", "durationMs": 180000 }
                            }
                        }
                    ],
                    "tracks": {
                        "300": {
                            "title": "Restored Track",
                            "coverUri": "avatars.example.org/get/%%/orig",
                            "artists": [{ "id": "42", "name": "Test Artist" }],
                            "durationMs": 199000,
                            "__fckCensor": { "audioSourceId": "100", "insertionIndex": 1 }
                        }
                    },
                    "albums": {
                        "900": {
                            "title": "Hidden Album",
                            "year": 2024,
                            "coverUri": "avatars.example.org/album/%%",
                            "artists": [{ "id": "42", "name": "Test Artist" }],
                            "__fckCensor": { "replaceArtistsInAlbumVolumes": true },
                            "volumes": [[
                                {
                                    "id": "300",
                                    "title": "Restored Track",
                                    "durationMs": 199000,
                                    "__fckCensor": { "insertionIndex": 0 }
                                }
                            ]]
                        }
                    },
                    "artists": {
                        "42": { "name": "Updated Artist", "coverUri": "avatars.example.org/ar/%%" }
                    },
                    "artistsInsertions": {
                        "42": {
                            "tracks": [{ "index": 0, "releaseId": "300" }],
                            "albums": [{ "index": 0, "releaseId": "900" }]
                        }
                    }
                }
            ]
        })
        .to_string();

        let mut parsed = ParsedIndex::default();
        parse_manifest_str(&raw, &mut parsed).unwrap();

        assert_eq!(
            parsed.audio.get("100").unwrap().url,
            "https://cdn.example.org/tracks/100.mp3"
        );
        assert_eq!(parsed.audio.get("101").unwrap().duration_ms, Some(215000));
        assert!(!parsed.audio.contains_key("102"));
        assert_eq!(
            parsed.audio.get("200").unwrap().url,
            "https://audio.example.org/direct.mp3"
        );
        assert_eq!(parsed.audio.get("201").unwrap().duration_ms, Some(180000));
        assert_eq!(
            resolve_audio_in(&parsed, "300").unwrap().url,
            "https://cdn.example.org/tracks/100.mp3"
        );
        assert!(parsed.albums.contains_key("900"));
        assert_eq!(parsed.artists.get("42").unwrap().name.as_deref(), Some("Updated Artist"));
        assert_eq!(parsed.artist_insertions.get("42").unwrap().albums.len(), 1);
        assert_eq!(parsed.artist_insertions.get("42").unwrap().tracks.len(), 1);
    }

    #[test]
    fn parses_v1_flat_manifest() {
        let raw = json!({
            "10": "https://cdn.example.org/10.mp3",
            "11": { "url": "https://cdn.example.org/11.mp3", "durationMs": 123000 },
            "12": "http://bad.example.org/12.mp3"
        })
        .to_string();
        let mut parsed = ParsedIndex::default();
        parse_manifest_str(&raw, &mut parsed).unwrap();
        assert_eq!(parsed.audio.len(), 2);
        assert_eq!(parsed.audio["10"].url, "https://cdn.example.org/10.mp3");
        assert_eq!(parsed.audio["11"].duration_ms, Some(123000));
    }

    #[test]
    fn alias_chain_handles_cycles_safely() {
        let mut parsed = ParsedIndex::default();
        parsed.audio_aliases.insert("A".into(), "B".into());
        parsed.audio_aliases.insert("B".into(), "A".into());
        assert!(resolve_audio_in(&parsed, "A").is_none());

        parsed.audio_aliases.insert("C".into(), "D".into());
        parsed.audio.insert(
            "D".into(),
            RemoteAudioEntry {
                url: "https://cdn.example.org/d.mp3".into(),
                duration_ms: None,
            },
        );
        assert_eq!(
            resolve_audio_in(&parsed, "C").unwrap().url,
            "https://cdn.example.org/d.mp3"
        );
    }

    #[test]
    fn vk_fallback_scoring_picks_best_match_and_rejects_noise() {
        let target = Track::external(
            "999".into(),
            "Midnight City".into(),
            "M83".into(),
            Vec::new(),
            244_000,
            None,
            false,
            false,
            String::new(),
        );
        let noise = Track::external(
            "vk:1_1".into(),
            "Completely Different Song".into(),
            "Other Band".into(),
            Vec::new(),
            244_000,
            None,
            false,
            false,
            String::new(),
        );
        let exact = Track::external(
            "vk:1_2".into(),
            "Midnight City".into(),
            "M83".into(),
            Vec::new(),
            245_000,
            None,
            false,
            false,
            String::new(),
        );
        assert!(pick_vk_fallback_match(&target, std::slice::from_ref(&noise)).is_none());
        assert_eq!(
            pick_vk_fallback_match(&target, &[noise, exact]).unwrap().id,
            "vk:1_2"
        );
    }

    #[test]
    fn local_override_takes_priority_and_restores_unavailable() {
        let _guard = lock_registry();
        let dir = std::env::temp_dir().join(format!("ym-ov-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("song.mp3");
        std::fs::write(&file, b"fake audio bytes").unwrap();

        let prev = {
            let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
            let old = std::mem::replace(
                &mut *reg,
                Registry {
                    flags: OverrideFlags {
                        enabled: true,
                        audio: true,
                        metadata: true,
                        albums: true,
                        local: true,
                        vk_fallback: false,
                    },
                    ..Registry::default()
                },
            );
            reg.remote.tracks.insert(
                "777".into(),
                TrackMetaOverride {
                    title: Some("Remote Title".into()),
                    artists: None,
                    cover_uri: None,
                    duration_ms: Some(150_000),
                    audio_source_id: None,
                },
            );
            reg.local.insert(
                "777".into(),
                LocalOverride {
                    track_id: "777".into(),
                    audio_path: file.to_string_lossy().into_owned(),
                    title: Some("Local Title".into()),
                    artists: Some("Local Artist".into()),
                    cover_path: None,
                },
            );
            old
        };

        assert!(should_keep_unavailable("777"));
        assert_eq!(resolve_local_audio("777").as_deref(), Some(file.as_path()));
        let mut t = Track::external(
            "777".into(),
            "Original".into(),
            "Orig Artist".into(),
            Vec::new(),
            100_000,
            None,
            false,
            false,
            String::new(),
        );
        apply_track_override(&mut t);
        assert_eq!(t.title, "Local Title");
        assert_eq!(t.artists, "Local Artist");
        assert_eq!(t.duration_ms, 150_000);

        *registry().write().unwrap_or_else(|e| e.into_inner()) = prev;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rewrites_github_blob_and_raw_urls_to_raw_host() {
        assert_eq!(
            validate_https_url("https://github.com/org/repo/blob/main/list_v2.json").as_deref(),
            Some("https://raw.githubusercontent.com/org/repo/main/list_v2.json")
        );
        assert_eq!(
            validate_https_url("https://github.com/org/repo/raw/refs/heads/main/list_v2.json").as_deref(),
            Some("https://raw.githubusercontent.com/org/repo/refs/heads/main/list_v2.json")
        );
        assert!(validate_https_url("http://github.com/org/repo/blob/main/list_v2.json").is_none());
    }

    #[test]
    fn parses_track_ids_array_and_negative_insertion_indices() {
        let _guard = lock_registry();
        let raw = json!({
            "sources": [
                {
                    "tracksStorages": [
                        {
                            "urlTemplate": "raw.githubusercontent.com/org/repo/main/tracks/%%",
                            "trackIds": [
                                136272297,
                                { "id": 138629224, "durationMs": 134034 }
                            ],
                            "tracks": {
                                "149360077": 149665384
                            }
                        }
                    ],
                    "tracks": {
                        "110945082": {
                            "title": "Restored From Tracks",
                            "artists": [{ "id": "42", "name": "Artist" }],
                            "durationMs": 180000
                        }
                    },
                    "albums": {
                        "24720439": {
                            "coverUri": "avatars.yandex.net/get-music-content/1/2/%%",
                            "volumes": [[{ "id": 110945082 }]]
                        }
                    },
                    "artistsInsertions": {
                        "42": {
                            "tracks": [{ "releaseId": "110945082", "index": -1 }]
                        }
                    }
                }
            ]
        })
        .to_string();

        let mut parsed = ParsedIndex::default();
        parse_manifest_str(&raw, &mut parsed).unwrap();
        assert_eq!(
            parsed.audio["136272297"].url,
            "https://raw.githubusercontent.com/org/repo/main/tracks/136272297"
        );
        assert_eq!(parsed.audio["138629224"].duration_ms, Some(134034));
        assert_eq!(
            parsed.audio["149360077"].url,
            "https://raw.githubusercontent.com/org/repo/main/tracks/149665384"
        );
        assert_eq!(parsed.artist_insertions["42"].tracks[0].0, Some(-1));

        assert_eq!(resolve_insert_pos(3, None), 3);
        assert_eq!(resolve_insert_pos(3, Some(0)), 0);
        assert_eq!(resolve_insert_pos(3, Some(-1)), 3);
        assert_eq!(resolve_insert_pos(3, Some(-2)), 2);

        let prev = {
            let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(
                &mut *reg,
                Registry {
                    flags: OverrideFlags {
                        enabled: true,
                        audio: true,
                        metadata: false,
                        albums: true,
                        local: true,
                        vk_fallback: false,
                    },
                    remote: parsed,
                    ..Registry::default()
                },
            )
        };

        let mut album = Album {
            id: "24720439".into(),
            title: "Album".into(),
            artists: "Artist".into(),
            year: Some(2024),
            kind: "album".into(),
            cover: None,
            likes: 0,
            label: String::new(),
            label_id: None,
            artist_cover: None,
            artist_list: Vec::new(),
            about: None,
        };
        let mut tracks = Vec::new();
        merge_album_tracks("24720439", &mut album, &mut tracks, &HashMap::new());
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "110945082");
        assert_eq!(tracks[0].title, "Restored From Tracks");
        assert_eq!(tracks[0].duration_ms, 180000);

        *registry().write().unwrap_or_else(|e| e.into_inner()) = prev;
    }

    #[test]
    fn unwraps_substituted_and_orders_album_by_volumes() {
        let _guard = lock_registry();
        let raw_manifest = json!({
            "sources": [
                {
                    "tracksStorages": [
                        {
                            "urlTemplate": "raw.githubusercontent.com/org/repo/main/tracks/%%",
                            "trackIds": [110945082, 142464338]
                        }
                    ],
                    "tracks": {
                        "142464338": {
                            "title": "лиза, настя",
                            "artists": [{ "id": "10946087", "name": "CUPSIZE" }]
                        }
                    },
                    "albums": {
                        "24720439": {
                            "volumes": [[
                                { "id": 110945082 },
                                { "id": 142464338 },
                                { "id": 110945089 }
                            ]]
                        }
                    }
                }
            ]
        })
        .to_string();
        let mut parsed = ParsedIndex::default();
        parse_manifest_str(&raw_manifest, &mut parsed).unwrap();

        let prev = {
            let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(
                &mut *reg,
                Registry {
                    flags: OverrideFlags {
                        enabled: true,
                        audio: true,
                        metadata: true,
                        albums: true,
                        local: true,
                        vk_fallback: false,
                    },
                    remote: parsed,
                    ..Registry::default()
                },
            )
        };

        let track_json = json!({
            "id": "110945082",
            "title": "Перезалив",
            "available": true,
            "substituted": {
                "id": "110945082",
                "title": "ДАВАЙ ТРАХАТЬСЯ В МАШИНЕ",
                "contentWarning": "explicit",
                "available": false,
                "durationMs": 114580,
                "artists": [{ "id": "10946087", "name": "CUPSIZE" }]
            }
        });
        let hydrated_1 = crate::api::parse_track(&track_json).expect("unwrapped substituted track");
        assert_eq!(hydrated_1.title, "ДАВАЙ ТРАХАТЬСЯ В МАШИНЕ");
        assert_eq!(hydrated_1.artists, "CUPSIZE");
        assert!(hydrated_1.explicit);
        assert_eq!(hydrated_1.duration_ms, 114580);

        let hydrated_2 = Track::external(
            "142464338".into(),
            "Перезалив 2".into(),
            "Other".into(),
            Vec::new(),
            107450,
            None,
            true,
            false,
            String::new(),
        );
        let virus = Track::external(
            "110945089".into(),
            "Вирус".into(),
            "CUPSIZE".into(),
            Vec::new(),
            149000,
            None,
            true,
            false,
            String::new(),
        );
        let mut fetched = HashMap::new();
        fetched.insert(hydrated_1.id.clone(), hydrated_1);
        fetched.insert(hydrated_2.id.clone(), hydrated_2);

        let mut album = Album {
            id: "24720439".into(),
            title: "Альбом".into(),
            artists: "CUPSIZE".into(),
            year: Some(2023),
            kind: "album".into(),
            cover: None,
            likes: 0,
            label: String::new(),
            label_id: None,
            artist_cover: None,
            artist_list: Vec::new(),
            about: None,
        };
        let mut tracks = vec![virus];
        let missing = album_hydration_ids("24720439", &tracks);
        assert_eq!(missing, vec!["110945082", "142464338"]);
        merge_album_tracks("24720439", &mut album, &mut tracks, &fetched);

        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].title, "ДАВАЙ ТРАХАТЬСЯ В МАШИНЕ");
        assert_eq!(tracks[0].duration_ms, 114580);
        assert_eq!(tracks[1].title, "лиза, настя");
        assert_eq!(tracks[1].duration_ms, 107450);
        assert_eq!(tracks[2].title, "Вирус");

        *registry().write().unwrap_or_else(|e| e.into_inner()) = prev;
    }

    #[test]
    fn ensure_default_source_adds_only_when_enabled_and_empty() {
        let mut cfg = Config::default();
        assert!(cfg.overrides_enabled);
        assert_eq!(cfg.override_sources, default_sources());

        cfg.overrides_enabled = false;
        cfg.override_sources.clear();
        assert!(!ensure_default_source(&mut cfg));
        assert!(cfg.override_sources.is_empty());

        cfg.overrides_enabled = true;
        assert!(ensure_default_source(&mut cfg));
        assert_eq!(cfg.override_sources, default_sources());

        let custom = "https://example.org/custom.json".to_string();
        cfg.override_sources = vec![custom.clone()];
        assert!(!ensure_default_source(&mut cfg));
        assert_eq!(cfg.override_sources, vec![custom]);

        // Миграция с одного старого DEFAULT_SOURCE_URL добавляет FKCENSOR_S3_URL ровно один раз.
        let mut old_cfg = Config::default();
        old_cfg.override_sources_v = 0;
        old_cfg.override_sources = vec![DEFAULT_SOURCE_URL.to_string()];
        assert!(upgrade_default_sources(&mut old_cfg));
        assert_eq!(old_cfg.override_sources_v, 1);
        assert_eq!(old_cfg.override_sources, default_sources());
        old_cfg.override_sources.clear();
        assert!(!upgrade_default_sources(&mut old_cfg));
        assert!(old_cfg.override_sources.is_empty());
    }

    #[test]
    fn fkcensordata_face_search_and_artist_page() {
        let _guard = lock_registry();
        let raw = json!({
            "sources": [
                {
                    "tracksStorages": [
                        {
                            "urlTemplate": "https://s3.spb.sprinthost.ru/s3-1030490/tracks/%%",
                            "trackIds": [{ "id": "600000001000087", "durationMs": 195000 }]
                        }
                    ],
                    "artists": {
                        "5330511": {
                            "__fckCensor": { "popular": ["600000001000087"] }
                        }
                    },
                    "tracks": {
                        "600000001000087": {
                            "title": "Гоша рубчинский",
                            "artists": [{ "id": 5330511, "name": "FACE" }]
                        }
                    },
                    "albums": {
                        "2000000004": {
                            "title": "SLIME",
                            "artists": [{ "id": 5330511, "name": "FACE" }],
                            "coverUri": "raw.githubusercontent.com/fcensor-data/FkCensorData/refs/heads/main/covers/2000000004.jpg",
                            "releaseDate": "2019-02-01T00:00:00+03:00",
                            "volumes": [[{ "id": "600000001000087" }]]
                        }
                    }
                }
            ]
        })
        .to_string();

        let mut parsed = ParsedIndex::default();
        parse_manifest_str(&raw, &mut parsed).unwrap();

        let prev = {
            let mut reg = registry().write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(
                &mut *reg,
                Registry {
                    flags: OverrideFlags {
                        enabled: true,
                        audio: true,
                        metadata: true,
                        albums: true,
                        local: true,
                        vk_fallback: false,
                    },
                    remote: parsed,
                    ..Registry::default()
                },
            )
        };

        let mut search = Search::default();
        let need = merge_search("face", "all", &mut search);
        assert_eq!(need, vec!["5330511"]);
        assert_eq!(search.artists.len(), 1);
        assert_eq!(search.artists[0].id, "5330511");
        assert_eq!(search.artists[0].name, "FACE");
        assert_eq!(search.albums.len(), 1);
        assert_eq!(search.albums[0].title, "SLIME");
        assert_eq!(search.albums[0].year, Some(2019));
        assert_eq!(search.tracks.len(), 1);
        assert_eq!(search.tracks[0].title, "Гоша рубчинский");
        assert_eq!(search.tracks[0].album_id.as_deref(), Some("2000000004"));
        assert_eq!(search.tracks[0].duration_ms, 195000);
        assert!(search.tracks[0].cover.is_some());

        let mut full = ArtistFull {
            id: "5330511".into(),
            name: "FACE".into(),
            ..ArtistFull::default()
        };
        apply_artist_insertions("5330511", &mut full, &HashMap::new(), &HashMap::new());
        assert_eq!(full.popular.len(), 1);
        assert_eq!(full.popular[0].title, "Гоша рубчинский");
        assert_eq!(full.albums.len(), 1);
        assert_eq!(full.albums[0].title, "SLIME");
        assert_eq!(full.studio.len(), 1);
        assert!(is_track_overridden("600000001000087"));
        assert!(!is_track_overridden("999999999"));

        *registry().write().unwrap_or_else(|e| e.into_inner()) = prev;
    }
}
