//! Фоновая загрузка и декодирование обложек в RGBA без привязки к UI-фреймворку.
//! Последний запрос обслуживается первым — при прокрутке видимые обложки приходят раньше.
//! Включает двухуровневую очередь (быстрый дисковый кэш + сетевой пул), чтобы уже сохранённые
//! на диске обложки открывались мгновенно и не ждали HTTP-запросов.

use crate::config::{cache_dir, log};
use reqwest::blocking::Client;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

const DISK_WORKERS: usize = 2;
const NET_WORKERS: usize = 4;
/// Сколько запросов `Ask::Shown` ждёт в очереди: при быстрой прокрутке старые снимаются.
const QUEUED: usize = 128;

/// Лимит дискового кэша обложек (64 МБ на Android, 128 МБ на десктопе).
#[cfg(target_os = "android")]
const MAX_DISK_BYTES: u64 = 64 << 20;
#[cfg(not(target_os = "android"))]
const MAX_DISK_BYTES: u64 = 128 << 20;
const TRIM_DISK_BYTES: u64 = MAX_DISK_BYTES * 3 / 4;
const TRIM_EVERY_WRITES: usize = 64;

static DISK_CACHE_ENABLED: AtomicBool = AtomicBool::new(true);
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
static WRITES_SINCE_TRIM: AtomicUsize = AtomicUsize::new(0);
static TRIMMING: AtomicBool = AtomicBool::new(false);

/// Включить или выключить дисковый кэш обложек.
pub fn set_disk_cache(on: bool) {
    DISK_CACHE_ENABLED.store(on, Ordering::Relaxed);
}

/// Включён ли дисковый кэш обложек.
pub fn disk_cache_enabled() -> bool {
    DISK_CACHE_ENABLED.load(Ordering::Relaxed)
}

/// Асинхронно удалить все файлы из дискового кэша обложек.
pub fn clear_disk_cache() {
    let dir = covers_cache_dir();
    let _ = std::thread::Builder::new().name("img-clear".into()).spawn(move || {
        let _ = std::fs::remove_dir_all(&dir);
    });
}

fn covers_cache_dir() -> PathBuf {
    cache_dir().join("covers")
}

fn disk_path(url: &str) -> PathBuf {
    let digest = Sha256::digest(url.as_bytes());
    let mut hex = String::with_capacity(32);
    for &b in &digest[..16] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    let shard = &hex[..1];
    covers_cache_dir().join(shard).join(hex)
}

pub fn disk_read(url: &str) -> Option<Vec<u8>> {
    if !disk_cache_enabled() {
        return None;
    }
    let path = disk_path(url);
    let bytes = std::fs::read(&path).ok()?;
    if bytes.is_empty() {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    Some(bytes)
}

pub fn disk_write(url: &str, bytes: &[u8]) {
    if !disk_cache_enabled() || bytes.is_empty() {
        return;
    }
    let path = disk_path(url);
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp.{seq}"));
    if std::fs::write(&tmp, bytes).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    if WRITES_SINCE_TRIM.fetch_add(1, Ordering::Relaxed) + 1 >= TRIM_EVERY_WRITES {
        WRITES_SINCE_TRIM.store(0, Ordering::Relaxed);
        maybe_trim_disk_cache();
    }
}

fn maybe_trim_disk_cache() {
    if TRIMMING.swap(true, Ordering::AcqRel) {
        return;
    }
    let dir = covers_cache_dir();
    let res = std::thread::Builder::new().name("img-trim".into()).spawn(move || {
        trim_dir(&dir, MAX_DISK_BYTES, TRIM_DISK_BYTES);
        TRIMMING.store(false, Ordering::Release);
    });
    if res.is_err() {
        TRIMMING.store(false, Ordering::Release);
    }
}

fn trim_dir(dir: &std::path::Path, max_bytes: u64, target_bytes: u64) {
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total = 0u64;
    let Ok(shards) = std::fs::read_dir(dir) else { return };
    for shard in shards.flatten() {
        let shard_path = shard.path();
        if !shard_path.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&shard_path) else { continue };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().is_some() {
                // Остаточные .tmp.* файлы старше минуты удаляем.
                if let Ok(meta) = entry.metadata() {
                    if meta.modified().ok().and_then(|m| m.elapsed().ok()).is_some_and(|e| e > Duration::from_secs(60)) {
                        let _ = std::fs::remove_file(&p);
                    }
                }
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    let len = meta.len();
                    let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    total = total.saturating_add(len);
                    files.push((p, len, mtime));
                }
            }
        }
    }
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, mtime)| *mtime);
    for (p, len, _) in files {
        if total <= target_bytes {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Декодированное изображение в RGBA8.
pub struct RgbaImage {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Когда запрос можно снять с очереди.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ask {
    Never,
    /// При уходе со страницы.
    Page,
    /// И при прокрутке: строка спросит обложку снова, когда вернётся на экран.
    Shown,
}

/// (ключ `url#px`, размер, когда снимать)
type Queue = Arc<(Mutex<Vec<(String, u32, Ask)>>, Condvar)>;
type OnDone = Arc<dyn Fn(String, Option<RgbaImage>) + Send + Sync>;

/// Декодировать картинку и уменьшить так, чтобы большая сторона не превышала `px`.
pub fn decode(bytes: &[u8], px: u32) -> Option<RgbaImage> {
    let mut img = image::load_from_memory(bytes).ok()?.to_rgba8();
    if img.width() > px || img.height() > px {
        let (w, h) = if img.width() >= img.height() {
            (px, (px as u64 * img.height() as u64 / img.width() as u64).max(1) as u32)
        } else {
            ((px as u64 * img.width() as u64 / img.height() as u64).max(1) as u32, px)
        };
        img = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
    }
    let (width, height) = (img.width(), img.height());
    Some(RgbaImage { pixels: img.into_raw(), width, height })
}

fn push_queue(queue: &Queue, key: String, px: u32, ask: Ask) -> Option<String> {
    let (lock, cv) = &**queue;
    let mut q = lock.lock().unwrap();
    q.push((key, px, ask));
    let full = q.iter().filter(|e| e.2 == Ask::Shown).count() > QUEUED;
    let old = if full { q.iter().position(|e| e.2 == Ask::Shown).map(|i| q.remove(i).0) } else { None };
    drop(q);
    cv.notify_one();
    old
}

fn pop_queue(queue: &Queue) -> (String, u32, Ask) {
    let (lock, cv) = &**queue;
    let mut q = lock.lock().unwrap();
    while q.is_empty() {
        q = cv.wait(q).unwrap();
    }
    q.pop().unwrap()
}

/// Быстрый воркер: проверяет дисковый кэш и сразу декодирует, промахи отдаёт сетевым воркерам.
fn disk_worker(disk_queue: Queue, net_queue: Queue, on_done: OnDone) {
    loop {
        let (key, px, ask) = pop_queue(&disk_queue);
        let src = key.rsplit_once('#').map_or(key.as_str(), |(u, _)| u);
        if let Some(path) = src.strip_prefix("file://") {
            let img = std::fs::read(path).ok().and_then(|b| decode(&b, px));
            on_done(key, img);
            continue;
        }
        if !src.starts_with(crate::data::covers::LOOKUP_PREFIX) {
            if let Some(bytes) = disk_read(src) {
                if let Some(img) = decode(&bytes, px) {
                    on_done(key, Some(img));
                    continue;
                }
                // Битый файл в кэше — удалим и перекачаем.
                let _ = std::fs::remove_file(disk_path(src));
            }
        }
        if let Some(dropped) = push_queue(&net_queue, key, px, ask) {
            on_done(dropped, None);
        }
    }
}

/// Сетевой воркер: скачивает обложку, сохраняет в дисковый кэш и декодирует.
fn net_worker(http: Client, net_queue: Queue, on_done: OnDone) {
    loop {
        let (key, px, _) = pop_queue(&net_queue);
        let src = key.rsplit_once('#').map_or(key.as_str(), |(u, _)| u);
        let bytes = if src.starts_with(crate::data::covers::LOOKUP_PREFIX) {
            crate::data::covers::fetch_bytes(&http, src, px)
        } else if let Some(cached) = disk_read(src) {
            Some(cached)
        } else {
            let downloaded = http
                .get(src)
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.bytes())
                .map(|b| b.to_vec())
                .map_err(|e| log(format!("обложка {key}: {}", crate::config::chain(&e))))
                .ok();
            if let Some(b) = downloaded.as_deref() {
                disk_write(src, b);
            }
            downloaded
        };
        let img = bytes.and_then(|b| decode(&b, px));
        on_done(key, img);
    }
}

/// Фоновый пул загрузки и декодирования обложек.
#[derive(Clone)]
pub struct Loader {
    disk_queue: Queue,
    net_queue: Queue,
}

impl Loader {
    /// Запустить пул воркеров; `on_done` вызывается из рабочего потока.
    pub fn new(on_done: impl Fn(String, Option<RgbaImage>) + Send + Sync + 'static) -> Loader {
        let http = Client::builder().timeout(Duration::from_secs(30)).build().expect("http client");
        let disk_queue: Queue = Default::default();
        let net_queue: Queue = Default::default();
        let on_done: OnDone = Arc::new(on_done);
        for i in 0..DISK_WORKERS {
            let (dq, nq, on_done) = (disk_queue.clone(), net_queue.clone(), on_done.clone());
            std::thread::Builder::new()
                .name(format!("img-disk{i}"))
                .spawn(move || disk_worker(dq, nq, on_done))
                .expect("img-disk thread");
        }
        for i in 0..NET_WORKERS {
            let (http, nq, on_done) = (http.clone(), net_queue.clone(), on_done.clone());
            std::thread::Builder::new()
                .name(format!("img-net{i}"))
                .spawn(move || net_worker(http, nq, on_done))
                .expect("img-net thread");
        }
        Loader { disk_queue, net_queue }
    }

    /// Поставить запрос в очередь; возвращает снятый ключ `Ask::Shown`, если очередь переполнена.
    pub fn enqueue(&self, key: String, px: u32, ask: Ask) -> Option<String> {
        push_queue(&self.disk_queue, key, px, ask)
    }

    /// Поднять приоритет уже стоящего в очереди запроса.
    pub fn promote(&self, key: &str, ask: Ask) {
        for queue in [&self.disk_queue, &self.net_queue] {
            let (lock, _) = &**queue;
            let mut q = lock.lock().unwrap();
            if let Some(e) = q.iter_mut().find(|e| e.0 == key) {
                e.2 = e.2.min(ask);
            }
        }
    }

    /// Снять из очереди отменяемые запросы и вернуть их ключи.
    pub fn cancel_pending(&self) -> Vec<String> {
        let mut dropped = Vec::new();
        for queue in [&self.disk_queue, &self.net_queue] {
            let (lock, _) = &**queue;
            let mut q = lock.lock().unwrap();
            dropped.extend(q.iter().filter(|e| e.2 != Ask::Never).map(|e| e.0.clone()));
            q.retain(|e| e.2 == Ask::Never);
        }
        dropped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_path_is_deterministic_and_sharded() {
        let a = disk_path("https://avatars.yandex.net/get-music-content/1/200x200");
        let b = disk_path("https://avatars.yandex.net/get-music-content/1/200x200");
        let c = disk_path("https://avatars.yandex.net/get-music-content/2/200x200");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.file_name().unwrap().to_str().unwrap().len(), 32);
    }

    #[test]
    fn trim_dir_evicts_oldest_files_below_target() {
        let root = std::env::temp_dir().join(format!("yamusic_trim_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let shard = root.join("a");
        std::fs::create_dir_all(&shard).unwrap();
        for i in 0..4 {
            let p = shard.join(format!("{i:032x}"));
            std::fs::write(&p, vec![i as u8; 100]).unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }
        trim_dir(&root, 250, 200);
        let remaining: Vec<_> = std::fs::read_dir(&shard).unwrap().flatten().collect();
        assert_eq!(remaining.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
