//! Офлайн-библиотека: локальное хранение скачанных треков, обложек и коллекций в `config::dir()/offline`.

use std::collections::{BTreeMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::{Api, Track};
use crate::data::save::{self, Naming};
use crate::vk_api::VkApi;

const INDEX_FILE: &str = "index.json";
const TRACKS_DIR: &str = "tracks";
const COVERS_DIR: &str = "covers";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
static INDEX_CACHE: OnceLock<Mutex<Option<(PathBuf, OfflineIndex)>>> = OnceLock::new();

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OfflineTrack {
    pub id: String,
    pub title: String,
    pub version: String,
    pub artists: String,
    pub album_id: Option<String>,
    pub album_title: String,
    pub duration_ms: u64,
    pub explicit: bool,
    pub is_vk: bool,
    pub file_name: String,
    pub format_label: String,
    pub cover_file: Option<String>,
    pub size_bytes: u64,
    pub downloaded_at: u64,
}

impl OfflineTrack {
    /// Преобразует офлайн-запись в `Track` с локальной обложкой `file://`, если она сохранена.
    pub fn to_track(&self) -> Track {
        self.to_track_in(&root_dir())
    }

    fn to_track_in(&self, root: &Path) -> Track {
        let cover = self.cover_file.as_deref().map(|name| {
            let path = root.join(COVERS_DIR).join(name);
            format!("file://{}", path.to_string_lossy())
        });
        let mut t = Track::external(
            self.id.clone(),
            self.title.clone(),
            self.artists.clone(),
            Vec::new(),
            self.duration_ms,
            cover,
            self.explicit,
            false,
            self.album_title.clone(),
        );
        t.version = self.version.clone();
        t.album_id = self.album_id.clone();
        t
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OfflineCollection {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub cover_file: Option<String>,
    pub track_ids: Vec<String>,
    pub created_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct OfflineIndex {
    #[serde(default)]
    tracks: BTreeMap<String, OfflineTrack>,
    #[serde(default)]
    collections: BTreeMap<String, OfflineCollection>,
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Корневая папка офлайн-библиотеки.
pub fn root_dir() -> PathBuf {
    crate::config::dir().join("offline")
}

/// Возвращает `(путь_к_файлу, format_label)`, если трек есть в индексе и файл существует и непустой.
pub fn resolve(track_id: &str) -> Option<(PathBuf, String)> {
    resolve_in(&root_dir(), track_id)
}

pub fn get_track(track_id: &str) -> Option<OfflineTrack> {
    get_track_in(&root_dir(), track_id)
}

pub fn list_tracks() -> Vec<OfflineTrack> {
    list_tracks_in(&root_dir())
}

pub fn list_collections() -> Vec<OfflineCollection> {
    list_collections_in(&root_dir())
}

pub fn is_saved(track_id: &str) -> bool {
    resolve(track_id).is_some()
}

pub fn storage_bytes() -> u64 {
    storage_bytes_in(&root_dir())
}

/// Скачивает трек в офлайн-библиотеку (VK собирает HLS через `save_vk_track`).
/// Если трек уже сохранён и файл непустой, возвращает существующую запись без повторного скачивания.
pub fn download_track(
    api: Option<&Api>,
    vk: Option<&VkApi>,
    t: &Track,
    quality: u8,
    flac: bool,
    stop: &AtomicBool,
) -> Result<OfflineTrack, String> {
    download_track_in(&root_dir(), api, vk, t, quality, flac, stop)
}

pub fn save_collection(
    key: &str,
    title: &str,
    subtitle: &str,
    track_ids: Vec<String>,
    cover_file: Option<String>,
) -> Result<(), String> {
    save_collection_in(&root_dir(), key, title, subtitle, track_ids, cover_file)
}

pub fn delete_track(track_id: &str) -> Result<(), String> {
    delete_track_in(&root_dir(), track_id)
}

pub fn delete_collection(key: &str, remove_exclusive_tracks: bool) -> Result<(), String> {
    delete_collection_in(&root_dir(), key, remove_exclusive_tracks)
}

pub fn clear_all() -> Result<(), String> {
    clear_all_in(&root_dir())
}

fn cache() -> &'static Mutex<Option<(PathBuf, OfflineIndex)>> {
    INDEX_CACHE.get_or_init(|| Mutex::new(None))
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn unique_tag() -> String {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{}-{seq}", std::process::id())
}

fn id_hash(id: &str) -> String {
    let digest = Sha256::digest(id.as_bytes());
    let mut out = String::with_capacity(24);
    for b in &digest[..12] {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn format_label_for_ext(ext: &str) -> String {
    match ext.to_ascii_lowercase().as_str() {
        "flac" => "FLAC".into(),
        "mp3" => "MP3".into(),
        "aac" => "AAC".into(),
        "m4a" => "M4A".into(),
        other if !other.is_empty() => other.to_ascii_uppercase(),
        _ => "OFFLINE".into(),
    }
}

fn read_index_from_disk(root: &Path) -> OfflineIndex {
    let Ok(raw) = std::fs::read_to_string(root.join(INDEX_FILE)) else {
        return OfflineIndex::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_name = format!(
        "{}.{}.tmp",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        unique_tag()
    );
    let tmp = path.with_file_name(tmp_name);
    let write_res = (|| -> Result<(), String> {
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(bytes).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

fn write_index_to_disk(root: &Path, index: &OfflineIndex) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(index).map_err(|e| e.to_string())?;
    write_bytes_atomic(&root.join(INDEX_FILE), &json)
}

fn ensure_loaded<'a>(
    guard: &'a mut Option<(PathBuf, OfflineIndex)>,
    root: &Path,
) -> &'a mut OfflineIndex {
    let reload = guard.as_ref().is_none_or(|(cached_root, _)| cached_root != root);
    if reload {
        *guard = Some((root.to_path_buf(), read_index_from_disk(root)));
    }
    &mut guard.as_mut().unwrap().1
}

fn file_non_empty(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

fn dir_files_bytes(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    rd.flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file().then_some(meta.len())
        })
        .sum()
}

fn cover_is_referenced(index: &OfflineIndex, cover_file: &str) -> bool {
    index.tracks.values().any(|t| t.cover_file.as_deref() == Some(cover_file))
        || index.collections.values().any(|c| c.cover_file.as_deref() == Some(cover_file))
}

fn track_file_is_referenced(index: &OfflineIndex, file_name: &str) -> bool {
    index.tracks.values().any(|t| t.file_name == file_name)
}

fn resolve_in(root: &Path, track_id: &str) -> Option<(PathBuf, String)> {
    let candidate = {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        let index = ensure_loaded(&mut guard, root);
        let entry = index.tracks.get(track_id)?;
        (root.join(TRACKS_DIR).join(&entry.file_name), entry.format_label.clone())
    };
    if file_non_empty(&candidate.0) {
        Some(candidate)
    } else {
        None
    }
}

fn get_track_in(root: &Path, track_id: &str) -> Option<OfflineTrack> {
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    let index = ensure_loaded(&mut guard, root);
    index.tracks.get(track_id).cloned()
}

fn list_tracks_in(root: &Path) -> Vec<OfflineTrack> {
    let mut items: Vec<OfflineTrack> = {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        let index = ensure_loaded(&mut guard, root);
        index.tracks.values().cloned().collect()
    };
    items.sort_by(|a, b| b.downloaded_at.cmp(&a.downloaded_at).then_with(|| a.id.cmp(&b.id)));
    items
}

fn list_collections_in(root: &Path) -> Vec<OfflineCollection> {
    let mut items: Vec<OfflineCollection> = {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        let index = ensure_loaded(&mut guard, root);
        index.collections.values().cloned().collect()
    };
    items.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| a.key.cmp(&b.key)));
    items
}

fn storage_bytes_in(root: &Path) -> u64 {
    dir_files_bytes(&root.join(TRACKS_DIR)) + dir_files_bytes(&root.join(COVERS_DIR))
}

fn download_track_in(
    root: &Path,
    api: Option<&Api>,
    vk: Option<&VkApi>,
    t: &Track,
    quality: u8,
    flac: bool,
    stop: &AtomicBool,
) -> Result<OfflineTrack, String> {
    if resolve_in(root, &t.id).is_some() {
        if let Some(existing) = get_track_in(root, &t.id) {
            return Ok(existing);
        }
    }

    let is_vk = crate::vk_api::is_vk_track(&t.id);
    if is_vk && vk.is_none() {
        return Err("Войдите в VK Музыку".into());
    }
    if !is_vk && api.is_none() {
        return Err("Войдите в Яндекс Музыку".into());
    }

    let hash = id_hash(&t.id);
    let tracks_dir = root.join(TRACKS_DIR);
    let covers_dir = root.join(COVERS_DIR);
    std::fs::create_dir_all(&tracks_dir).map_err(|e| e.to_string())?;

    let tmp_dir = tracks_dir.join(format!(".tmp-{hash}-{}", unique_tag()));
    let _tmp_guard = TempDirGuard(tmp_dir.clone());

    let saved_path = if is_vk {
        save::save_vk_track(vk.unwrap(), &tmp_dir, t, Naming::Plain, stop)?
    } else {
        save::save_track_with_quality(api.unwrap(), &tmp_dir, t, Naming::Plain, quality, flac, stop)?
    };

    let size_bytes = std::fs::metadata(&saved_path).map_err(|e| e.to_string())?.len();
    if size_bytes == 0 {
        return Err("пустой файл".into());
    }
    let ext = saved_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "mp3".into());
    let file_name = format!("{hash}.{ext}");
    let target_path = tracks_dir.join(&file_name);
    std::fs::rename(&saved_path, &target_path).map_err(|e| e.to_string())?;

    let cover_bytes = if is_vk {
        crate::data::covers::track_url(t, 400).and_then(|u| vk.unwrap().fetch_cover(&u, 400))
    } else {
        t.cover_url(400).and_then(|u| api.unwrap().fetch_bytes(&u).ok())
    };
    let cover_file = match cover_bytes {
        Some(bytes) if !bytes.is_empty() => {
            let name = format!("{hash}.jpg");
            match write_bytes_atomic(&covers_dir.join(&name), &bytes) {
                Ok(()) => Some(name),
                Err(_) => None,
            }
        }
        _ => None,
    };

    let entry = OfflineTrack {
        id: t.id.clone(),
        title: t.title.clone(),
        version: t.version.clone(),
        artists: t.artists.clone(),
        album_id: t.album_id.clone(),
        album_title: t.album_title.clone(),
        duration_ms: t.duration_ms,
        explicit: t.explicit,
        is_vk,
        file_name: file_name.clone(),
        format_label: format_label_for_ext(&ext),
        cover_file: cover_file.clone(),
        size_bytes,
        downloaded_at: now_secs(),
    };

    let (old_file, old_cover) = {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        let index = ensure_loaded(&mut guard, root);
        let mut next = index.clone();
        let prev = next.tracks.insert(entry.id.clone(), entry.clone());
        write_index_to_disk(root, &next)?;
        let stale_file = prev
            .as_ref()
            .map(|p| p.file_name.clone())
            .filter(|f| f != &file_name && !track_file_is_referenced(&next, f));
        let stale_cover = prev
            .and_then(|p| p.cover_file)
            .filter(|c| Some(c.as_str()) != cover_file.as_deref() && !cover_is_referenced(&next, c));
        *index = next;
        (stale_file, stale_cover)
    };

    if let Some(f) = old_file {
        let _ = std::fs::remove_file(tracks_dir.join(f));
    }
    if let Some(c) = old_cover {
        let _ = std::fs::remove_file(covers_dir.join(c));
    }
    Ok(entry)
}

fn save_collection_in(
    root: &Path,
    key: &str,
    title: &str,
    subtitle: &str,
    track_ids: Vec<String>,
    cover_file: Option<String>,
) -> Result<(), String> {
    let mut seen = HashSet::new();
    let unique_ids: Vec<String> = track_ids.into_iter().filter(|id| seen.insert(id.clone())).collect();

    let stale_cover = {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        let index = ensure_loaded(&mut guard, root);
        let mut next = index.clone();
        let created_at = next.collections.get(key).map(|c| c.created_at).unwrap_or_else(now_secs);
        let prev = next.collections.insert(
            key.to_string(),
            OfflineCollection {
                key: key.to_string(),
                title: title.to_string(),
                subtitle: subtitle.to_string(),
                cover_file: cover_file.clone(),
                track_ids: unique_ids,
                created_at,
            },
        );
        write_index_to_disk(root, &next)?;
        let stale = prev
            .and_then(|p| p.cover_file)
            .filter(|c| Some(c.as_str()) != cover_file.as_deref() && !cover_is_referenced(&next, c));
        *index = next;
        stale
    };

    if let Some(c) = stale_cover {
        let _ = std::fs::remove_file(root.join(COVERS_DIR).join(c));
    }
    Ok(())
}

fn delete_track_in(root: &Path, track_id: &str) -> Result<(), String> {
    let (remove_file, remove_cover) = {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        let index = ensure_loaded(&mut guard, root);
        let mut next = index.clone();
        let Some(removed) = next.tracks.remove(track_id) else {
            return Ok(());
        };
        for col in next.collections.values_mut() {
            col.track_ids.retain(|id| id != track_id);
        }
        write_index_to_disk(root, &next)?;
        let file = (!track_file_is_referenced(&next, &removed.file_name)).then_some(removed.file_name);
        let cover = removed.cover_file.filter(|c| !cover_is_referenced(&next, c));
        *index = next;
        (file, cover)
    };

    if let Some(f) = remove_file {
        let _ = std::fs::remove_file(root.join(TRACKS_DIR).join(f));
    }
    if let Some(c) = remove_cover {
        let _ = std::fs::remove_file(root.join(COVERS_DIR).join(c));
    }
    Ok(())
}

fn delete_collection_in(root: &Path, key: &str, remove_exclusive_tracks: bool) -> Result<(), String> {
    let (files_to_remove, covers_to_remove) = {
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        let index = ensure_loaded(&mut guard, root);
        let mut next = index.clone();
        let Some(removed_col) = next.collections.remove(key) else {
            return Ok(());
        };
        let mut removed_tracks = Vec::new();
        if remove_exclusive_tracks {
            let still_in_collections: HashSet<&str> = next
                .collections
                .values()
                .flat_map(|c| c.track_ids.iter().map(String::as_str))
                .collect();
            for tid in &removed_col.track_ids {
                if !still_in_collections.contains(tid.as_str()) {
                    if let Some(t) = next.tracks.remove(tid) {
                        removed_tracks.push(t);
                    }
                }
            }
        }
        write_index_to_disk(root, &next)?;

        let mut files = Vec::new();
        let mut covers = Vec::new();
        for t in removed_tracks {
            if !track_file_is_referenced(&next, &t.file_name) && !files.contains(&t.file_name) {
                files.push(t.file_name);
            }
            if let Some(c) = t.cover_file {
                if !cover_is_referenced(&next, &c) && !covers.contains(&c) {
                    covers.push(c);
                }
            }
        }
        if let Some(c) = removed_col.cover_file {
            if !cover_is_referenced(&next, &c) && !covers.contains(&c) {
                covers.push(c);
            }
        }
        *index = next;
        (files, covers)
    };

    for f in files_to_remove {
        let _ = std::fs::remove_file(root.join(TRACKS_DIR).join(f));
    }
    for c in covers_to_remove {
        let _ = std::fs::remove_file(root.join(COVERS_DIR).join(c));
    }
    Ok(())
}

fn clear_all_in(root: &Path) -> Result<(), String> {
    let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
    match std::fs::remove_dir_all(root) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    if guard.as_ref().is_some_and(|(cached_root, _)| cached_root == root) {
        *guard = None;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yamusic-offline-{tag}-{}", unique_tag()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(TRACKS_DIR)).unwrap();
        std::fs::create_dir_all(dir.join(COVERS_DIR)).unwrap();
        dir
    }

    fn insert_fixture(root: &Path, id: &str, file_name: &str, audio: &[u8], cover_file: Option<&str>, cover: &[u8]) -> OfflineTrack {
        std::fs::write(root.join(TRACKS_DIR).join(file_name), audio).unwrap();
        if let Some(cf) = cover_file {
            std::fs::write(root.join(COVERS_DIR).join(cf), cover).unwrap();
        }
        let entry = OfflineTrack {
            id: id.into(),
            title: format!("Title {id}"),
            version: "Remix".into(),
            artists: "Artist".into(),
            album_id: Some("42".into()),
            album_title: "Album".into(),
            duration_ms: 123_000,
            explicit: true,
            is_vk: crate::vk_api::is_vk_track(id),
            file_name: file_name.into(),
            format_label: "FLAC".into(),
            cover_file: cover_file.map(String::from),
            size_bytes: audio.len() as u64,
            downloaded_at: now_secs(),
        };
        let mut guard = cache().lock().unwrap_or_else(|e| e.into_inner());
        let index = ensure_loaded(&mut guard, root);
        index.tracks.insert(entry.id.clone(), entry.clone());
        write_index_to_disk(root, index).unwrap();
        entry
    }

    #[test]
    fn index_roundtrip_resolve_storage_and_to_track() {
        let root = temp_root("roundtrip");
        assert!(resolve_in(&root, "missing").is_none());
        assert_eq!(storage_bytes_in(&root), 0);

        let entry = insert_fixture(&root, "101", "101.flac", b"fLaCdata12", Some("101.jpg"), b"JPEG!");
        assert_eq!(storage_bytes_in(&root), 15);

        let (path, fmt) = resolve_in(&root, "101").unwrap();
        assert_eq!(path, root.join(TRACKS_DIR).join("101.flac"));
        assert_eq!(fmt, "FLAC");
        assert_eq!(get_track_in(&root, "101"), Some(entry.clone()));
        assert_eq!(list_tracks_in(&root).len(), 1);

        // При сбросе кэша индекс корректно перечитывается с диска.
        *cache().lock().unwrap() = None;
        assert_eq!(get_track_in(&root, "101"), Some(entry.clone()));

        let t = entry.to_track_in(&root);
        assert_eq!(t.id, "101");
        assert_eq!(t.title, "Title 101");
        assert_eq!(t.version, "Remix");
        assert_eq!(t.artists, "Artist");
        assert_eq!(t.album_id.as_deref(), Some("42"));
        assert_eq!(t.album_title, "Album");
        assert_eq!(t.duration_ms, 123_000);
        assert!(t.explicit);
        let expected_cover = format!("file://{}", root.join(COVERS_DIR).join("101.jpg").to_string_lossy());
        assert_eq!(t.cover.as_deref(), Some(expected_cover.as_str()));

        // Удалённый на диске файл не должен возвращаться из resolve.
        std::fs::remove_file(root.join(TRACKS_DIR).join("101.flac")).unwrap();
        assert!(resolve_in(&root, "101").is_none());

        clear_all_in(&root).unwrap();
    }

    #[test]
    fn delete_track_and_collection_clean_files_and_shared_covers() {
        let root = temp_root("delete");
        insert_fixture(&root, "1", "a.mp3", b"111111", Some("shared.jpg"), b"IMG");
        insert_fixture(&root, "2", "b.mp3", b"222222", Some("shared.jpg"), b"IMG");
        insert_fixture(&root, "3", "c.mp3", b"333333", Some("only3.jpg"), b"IMG3");

        save_collection_in(&root, "col1", "Col 1", "sub", vec!["1".into(), "2".into(), "1".into()], None).unwrap();
        save_collection_in(&root, "col2", "Col 2", "sub", vec!["2".into(), "3".into()], None).unwrap();
        assert_eq!(list_collections_in(&root).len(), 2);
        assert_eq!(list_collections_in(&root).iter().find(|c| c.key == "col1").unwrap().track_ids, vec!["1", "2"]);

        // Удаление трека 1 оставляет общую обложку shared.jpg, т.к. она нужна треку 2.
        delete_track_in(&root, "1").unwrap();
        assert!(!root.join(TRACKS_DIR).join("a.mp3").exists());
        assert!(root.join(COVERS_DIR).join("shared.jpg").exists());
        assert_eq!(list_collections_in(&root).iter().find(|c| c.key == "col1").unwrap().track_ids, vec!["2"]);

        // Удаление col2 с remove_exclusive_tracks=true удаляет только трек 3 (трек 2 ещё в col1).
        delete_collection_in(&root, "col2", true).unwrap();
        assert!(get_track_in(&root, "2").is_some());
        assert!(get_track_in(&root, "3").is_none());
        assert!(!root.join(TRACKS_DIR).join("c.mp3").exists());
        assert!(!root.join(COVERS_DIR).join("only3.jpg").exists());
        assert!(root.join(COVERS_DIR).join("shared.jpg").exists());

        // Удаление col1 с remove_exclusive_tracks=true удаляет трек 2 и последнюю ссылку на shared.jpg.
        delete_collection_in(&root, "col1", true).unwrap();
        assert!(list_tracks_in(&root).is_empty());
        assert!(!root.join(TRACKS_DIR).join("b.mp3").exists());
        assert!(!root.join(COVERS_DIR).join("shared.jpg").exists());
        assert_eq!(storage_bytes_in(&root), 0);

        clear_all_in(&root).unwrap();
    }

    #[test]
    fn clear_all_removes_root_and_resets_cache() {
        let root = temp_root("clear");
        insert_fixture(&root, "9", "9.mp3", b"abcdef", Some("9.jpg"), b"xy");
        save_collection_in(&root, "k", "Title", "", vec!["9".into()], None).unwrap();
        assert!(root.exists());

        clear_all_in(&root).unwrap();
        assert!(!root.exists());
        assert!(list_tracks_in(&root).is_empty());
        assert!(list_collections_in(&root).is_empty());
        assert_eq!(storage_bytes_in(&root), 0);

        // Повторный вызов на уже удалённой папке должен быть безопасным.
        clear_all_in(&root).unwrap();
    }
}
