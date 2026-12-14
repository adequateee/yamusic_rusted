//! Поиск недостающих обложек для треков VK на сторонних ресурсах (Яндекс Музыка → Deezer → iTunes)
//! с лёгким дисковым кэшем найденных ссылок (до 5000 записей, ~0.5 МБ на диске).

use crate::api::{pic, Api, Track};
use crate::config::{cache_dir, log};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const LOOKUP_PREFIX: &str = "cover-lookup://";

const MAX_CACHE_ENTRIES: usize = 5000;
const TRIM_TO_ENTRIES: usize = 4500;
const NEGATIVE_TTL_SECS: u64 = 7 * 86_400;
const SAVE_BATCH: usize = 12;
const SAVE_INTERVAL: Duration = Duration::from_secs(4);
const ITUNES_MIN_GAP: Duration = Duration::from_secs(3);

static ENABLED: AtomicBool = AtomicBool::new(true);
static YANDEX_API: Mutex<Option<Api>> = Mutex::new(None);
static CACHE: Mutex<Option<CacheState>> = Mutex::new(None);
static IN_FLIGHT: Mutex<Option<HashMap<String, Arc<InFlight>>>> = Mutex::new(None);
static COOLDOWNS: Mutex<Option<Cooldowns>> = Mutex::new(None);

#[derive(Default)]
struct InFlight {
    done: Mutex<Option<Option<String>>>,
    cv: Condvar,
}

#[derive(Default)]
struct Cooldowns {
    yandex_until: Option<Instant>,
    deezer_until: Option<Instant>,
    itunes_until: Option<Instant>,
    itunes_last: Option<Instant>,
}

#[derive(Clone, Serialize, Deserialize)]
struct CacheEntry {
    url: String,
    ts: u64,
}

struct CacheState {
    entries: HashMap<String, CacheEntry>,
    dirty: usize,
    last_save: Instant,
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn set_yandex_api(api: Option<Api>) {
    *YANDEX_API.lock().unwrap() = api;
}

/// URL обложки трека с учётом добора недостающих обложек VK.
pub fn track_url(t: &Track, size: u32) -> Option<String> {
    if let Some(url) = t.cover_url(size) {
        return Some(url);
    }
    if !enabled() || !crate::vk_api::is_vk_track(&t.id) {
        return None;
    }
    let key = cache_key(&t.artists, &t.title)?;
    if let Some(cached) = cached_template(&key) {
        return cached.map(|tmpl| expand_template(&tmpl, size));
    }
    Some(lookup_uri(&t.artists, &t.title))
}

/// Внутренний URI трека (с `%%` или `cover-lookup://`) для `Gui::load_cover`.
pub fn track_uri(t: &Track) -> Option<String> {
    if t.cover.is_some() {
        return t.cover.clone();
    }
    if !enabled() || !crate::vk_api::is_vk_track(&t.id) {
        return None;
    }
    let key = cache_key(&t.artists, &t.title)?;
    if let Some(cached) = cached_template(&key) {
        return cached;
    }
    Some(lookup_uri(&t.artists, &t.title))
}

pub fn lookup_uri(artist: &str, title: &str) -> String {
    format!("{LOOKUP_PREFIX}{}\t{}", encode_part(artist), encode_part(title))
}

fn encode_part(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '#' => out.push_str("%23"),
            '\t' => out.push_str("%09"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            _ => out.push(ch),
        }
    }
    out
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_part(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_lookup_uri(src: &str) -> Option<(String, String)> {
    let rest = src.strip_prefix(LOOKUP_PREFIX)?;
    let (a, t) = rest.split_once('\t')?;
    Some((decode_part(a), decode_part(t)))
}

/// Вызывается из `Images::worker` для адресов `cover-lookup://...`.
pub fn fetch_bytes(http: &Client, src: &str, px: u32) -> Option<Vec<u8>> {
    if !enabled() {
        return None;
    }
    let (artist, title) = parse_lookup_uri(src)?;
    let key = cache_key(&artist, &title)?;
    let high_priority = px >= 80;
    let template = resolve_cached_or_fetch(http, &key, &artist, &title, high_priority)?;
    let url = expand_template(&template, px);
    if let Some(cached) = crate::data::images::disk_read(&url) {
        return Some(cached);
    }
    let bytes = http
        .get(&url)
        .timeout(Duration::from_secs(12))
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.bytes())
        .map_err(|e| log(format!("обложка fallback {url}: {}", crate::config::chain(&e))))
        .ok()
        .map(|b| b.to_vec());
    if let Some(b) = bytes.as_deref() {
        crate::data::images::disk_write(&url, b);
    }
    bytes
}

static DISK_SAVE_LOCK: Mutex<()> = Mutex::new(());

pub fn flush() {
    let snapshot = {
        let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(st) = guard.as_mut() else { return };
        if st.dirty == 0 {
            return;
        }
        st.dirty = 0;
        st.last_save = Instant::now();
        st.entries.clone()
    };
    save_disk(&snapshot);
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn cache_path() -> PathBuf {
    cache_dir().join("vk-covers.json")
}

fn load_disk() -> HashMap<String, CacheEntry> {
    let Ok(raw) = std::fs::read_to_string(cache_path()) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_disk(entries: &HashMap<String, CacheEntry>) {
    let _guard = DISK_SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = cache_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string(entries) else { return };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn ensure_cache(guard: &mut Option<CacheState>) -> &mut CacheState {
    guard.get_or_insert_with(|| CacheState {
        entries: load_disk(),
        dirty: 0,
        last_save: Instant::now(),
    })
}

/// Возвращает `None`, если записи нет или она протухла; `Some(None)` для кэшированного промаха; `Some(Some(template))` для попадания.
fn cached_template(key: &str) -> Option<Option<String>> {
    let mut guard = CACHE.lock().unwrap();
    let st = ensure_cache(&mut guard);
    let e = st.entries.get(key)?;
    if e.url.is_empty() {
        if now_secs().saturating_sub(e.ts) > NEGATIVE_TTL_SECS {
            return None;
        }
        return Some(None);
    }
    Some(Some(e.url.clone()))
}

fn store_cache(key: &str, url: Option<&str>) {
    let mut guard = CACHE.lock().unwrap();
    let st = ensure_cache(&mut guard);
    st.entries.insert(
        key.to_string(),
        CacheEntry { url: url.unwrap_or("").to_string(), ts: now_secs() },
    );
    if st.entries.len() > MAX_CACHE_ENTRIES {
        let mut by_ts: Vec<(String, u64)> = st.entries.iter().map(|(k, v)| (k.clone(), v.ts)).collect();
        by_ts.sort_by_key(|(_, ts)| *ts);
        let remove_n = st.entries.len().saturating_sub(TRIM_TO_ENTRIES);
        for (k, _) in by_ts.into_iter().take(remove_n) {
            st.entries.remove(&k);
        }
    }
    st.dirty += 1;
    let snapshot = if st.dirty >= SAVE_BATCH || st.last_save.elapsed() >= SAVE_INTERVAL {
        st.dirty = 0;
        st.last_save = Instant::now();
        Some(st.entries.clone())
    } else {
        None
    };
    drop(guard);
    if let Some(entries) = snapshot {
        save_disk(&entries);
    }
}

fn resolve_cached_or_fetch(
    http: &Client,
    key: &str,
    artist: &str,
    title: &str,
    high_priority: bool,
) -> Option<String> {
    if let Some(hit) = cached_template(key) {
        return hit;
    }

    // Дедупликация одновременного поиска для одного и того же трека.
    let (flight, is_leader) = {
        let mut map = IN_FLIGHT.lock().unwrap();
        let map = map.get_or_insert_with(HashMap::new);
        if let Some(existing) = map.get(key) {
            (existing.clone(), false)
        } else {
            let f = Arc::new(InFlight::default());
            map.insert(key.to_string(), f.clone());
            (f, true)
        }
    };

    if !is_leader {
        let mut res = flight.done.lock().unwrap();
        while res.is_none() {
            res = flight.cv.wait(res).unwrap();
        }
        return res.clone().flatten();
    }

    struct FlightGuard {
        key: String,
        flight: Arc<InFlight>,
    }

    impl Drop for FlightGuard {
        fn drop(&mut self) {
            {
                let mut map = IN_FLIGHT.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(m) = map.as_mut() {
                    m.remove(&self.key);
                }
            }
            let mut done = self.flight.done.lock().unwrap_or_else(|e| e.into_inner());
            if done.is_none() {
                *done = Some(None);
            }
            drop(done);
            self.flight.cv.notify_all();
        }
    }

    let guard = FlightGuard { key: key.to_string(), flight: flight.clone() };
    let (found, cacheable) = search_providers(http, artist, title, high_priority);
    if found.is_some() || cacheable {
        store_cache(key, found.as_deref());
    }
    *flight.done.lock().unwrap() = Some(found.clone());
    drop(guard);
    found
}

fn search_providers(http: &Client, artist: &str, title: &str, high_priority: bool) -> (Option<String>, bool) {
    let clean_a = primary_artist(artist);
    let clean_t = strip_tags(title);
    if clean_a.is_empty() || clean_t.is_empty() {
        return (None, true);
    }
    let query = format!("{clean_a} {clean_t}");
    let mut all_clean = true;

    // 1. Яндекс Музыка (если залогинен).
    if let Some(api) = YANDEX_API.lock().unwrap().clone() {
        let skip = {
            let mut cd = COOLDOWNS.lock().unwrap();
            let c = cd.get_or_insert_with(Cooldowns::default);
            c.yandex_until.is_some_and(|t| Instant::now() < t)
        };
        if !skip {
            match search_yandex(&api, &clean_a, &clean_t, &query) {
                ProviderOut::Hit(u) => return (Some(u), true),
                ProviderOut::Miss => {}
                ProviderOut::Transient => {
                    all_clean = false;
                    let mut cd = COOLDOWNS.lock().unwrap();
                    cd.get_or_insert_with(Cooldowns::default).yandex_until = Some(Instant::now() + Duration::from_secs(10));
                }
            }
        } else {
            all_clean = false;
        }
    }

    // 2. Deezer Public API (без ключа, хорошо ищет artist + track).
    let skip_deezer = {
        let mut cd = COOLDOWNS.lock().unwrap();
        cd.get_or_insert_with(Cooldowns::default).deezer_until.is_some_and(|t| Instant::now() < t)
    };
    if !skip_deezer {
        match search_deezer(http, &clean_a, &clean_t) {
            ProviderOut::Hit(u) => return (Some(u), true),
            ProviderOut::Miss => {}
            ProviderOut::Transient => {
                all_clean = false;
                let mut cd = COOLDOWNS.lock().unwrap();
                cd.get_or_insert_with(Cooldowns::default).deezer_until = Some(Instant::now() + Duration::from_secs(15));
            }
        }
    } else {
        all_clean = false;
    }

    // 3. iTunes Search API (с паузой >= 3с между запросами, чтобы не словить 429).
    let can_itunes = {
        let mut cd = COOLDOWNS.lock().unwrap();
        let c = cd.get_or_insert_with(Cooldowns::default);
        if c.itunes_until.is_some_and(|t| Instant::now() < t)
            || (!high_priority && c.itunes_last.is_some_and(|t| t.elapsed() < ITUNES_MIN_GAP))
        {
            false
        } else {
            c.itunes_last = Some(Instant::now());
            true
        }
    };
    if can_itunes {
        match search_itunes(http, &clean_a, &clean_t, &query) {
            ProviderOut::Hit(u) => return (Some(u), true),
            ProviderOut::Miss => {}
            ProviderOut::Transient => {
                all_clean = false;
                let mut cd = COOLDOWNS.lock().unwrap();
                cd.get_or_insert_with(Cooldowns::default).itunes_until = Some(Instant::now() + Duration::from_secs(45));
            }
        }
    } else {
        all_clean = false;
    }

    (None, all_clean)
}

enum ProviderOut {
    Hit(String),
    Miss,
    Transient,
}

fn search_yandex(api: &Api, target_artist: &str, target_title: &str, query: &str) -> ProviderOut {
    let Ok(res) = api.search(query, "track") else {
        return ProviderOut::Transient;
    };
    for t in res.tracks.into_iter().take(6) {
        if t.cover.is_some() && matches_track(target_artist, target_title, &t.artists, &t.title) {
            if let Some(c) = t.cover {
                return ProviderOut::Hit(c);
            }
        }
    }
    ProviderOut::Miss
}

fn search_deezer(http: &Client, target_artist: &str, target_title: &str) -> ProviderOut {
    let structured = format!(
        "artist:\"{}\" track:\"{}\"",
        target_artist.replace('"', " "),
        target_title.replace('"', " ")
    );
    match query_deezer(http, &structured, target_artist, target_title) {
        ProviderOut::Miss => query_deezer(http, &format!("{target_artist} {target_title}"), target_artist, target_title),
        other => other,
    }
}

fn query_deezer(http: &Client, q: &str, target_artist: &str, target_title: &str) -> ProviderOut {
    let Ok(resp) = http
        .get("https://api.deezer.com/search")
        .query(&[("q", q), ("limit", "5")])
        .timeout(Duration::from_secs(6))
        .send()
    else {
        return ProviderOut::Transient;
    };
    if resp.status().as_u16() == 429 || !resp.status().is_success() {
        return ProviderOut::Transient;
    }
    let Ok(v) = resp.json::<Value>() else {
        return ProviderOut::Transient;
    };
    if v.get("error").is_some() {
        return ProviderOut::Transient;
    }
    let Some(arr) = v.get("data").and_then(|d| d.as_array()) else {
        return ProviderOut::Miss;
    };
    for item in arr {
        let c_title = item.get("title").and_then(|x| x.as_str()).unwrap_or("");
        let c_artist = item.pointer("/artist/name").and_then(|x| x.as_str()).unwrap_or("");
        if !matches_track(target_artist, target_title, c_artist, c_title) {
            continue;
        }
        let raw = item
            .pointer("/album/cover_xl")
            .or_else(|| item.pointer("/album/cover_big"))
            .or_else(|| item.pointer("/album/cover_medium"))
            .and_then(|x| x.as_str())
            .unwrap_or("");
        if raw.is_empty() || raw.contains("cover//") {
            continue;
        }
        let tmpl = raw
            .replace("/1000x1000-", "/%%-")
            .replace("/500x500-", "/%%-")
            .replace("/250x250-", "/%%-");
        return ProviderOut::Hit(tmpl);
    }
    ProviderOut::Miss
}

fn search_itunes(http: &Client, target_artist: &str, target_title: &str, query: &str) -> ProviderOut {
    let Ok(resp) = http
        .get("https://itunes.apple.com/search")
        .query(&[("term", query), ("entity", "song"), ("limit", "5"), ("country", "RU")])
        .timeout(Duration::from_secs(6))
        .send()
    else {
        return ProviderOut::Transient;
    };
    if resp.status().as_u16() == 429 || resp.status().as_u16() == 403 || !resp.status().is_success() {
        return ProviderOut::Transient;
    }
    let Ok(v) = resp.json::<Value>() else {
        return ProviderOut::Transient;
    };
    let Some(arr) = v.get("results").and_then(|r| r.as_array()) else {
        return ProviderOut::Miss;
    };
    for item in arr {
        let c_title = item.get("trackName").and_then(|x| x.as_str()).unwrap_or("");
        let c_artist = item.get("artistName").and_then(|x| x.as_str()).unwrap_or("");
        if !matches_track(target_artist, target_title, c_artist, c_title) {
            continue;
        }
        if let Some(art) = item.get("artworkUrl100").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
            let tmpl = art.replace("100x100bb", "%%bb");
            return ProviderOut::Hit(tmpl);
        }
    }
    ProviderOut::Miss
}

pub fn expand_template(tmpl: &str, size: u32) -> String {
    if tmpl.contains("dzcdn.net") && tmpl.contains("%%") {
        let sz = [56u32, 250, 500, 1000].into_iter().find(|&s| s >= size).unwrap_or(1000);
        return tmpl.replace("%%", &format!("{sz}x{sz}"));
    }
    if tmpl.contains("%%bb") {
        let sz = [100u32, 200, 400, 600, 1000].into_iter().find(|&s| s >= size).unwrap_or(1000);
        return tmpl.replace("%%", &format!("{sz}x{sz}"));
    }
    if tmpl.starts_with("http://") || tmpl.starts_with("https://") {
        if tmpl.contains("%%") {
            let sz = [100u32, 200, 400, 600, 1000].into_iter().find(|&s| s >= size).unwrap_or(1000);
            return tmpl.replace("%%", &format!("{sz}x{sz}"));
        }
        return tmpl.to_string();
    }
    pic(tmpl, size)
}

fn cache_key(artist: &str, title: &str) -> Option<String> {
    let a = primary_artist(artist).to_lowercase();
    let t = strip_tags(title).to_lowercase();
    let a: String = a.split_whitespace().collect::<Vec<_>>().join(" ");
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if a.is_empty() || t.is_empty() {
        None
    } else {
        Some(format!("{a}\t{t}"))
    }
}

/// Регистронезависимый поиск `needle_lower` с возвратом валидного байтового индекса в `haystack`.
fn find_case_insensitive(haystack: &str, needle_lower: &str) -> Option<usize> {
    let needle: Vec<char> = needle_lower.chars().collect();
    if needle.is_empty() {
        return Some(0);
    }
    for (byte_idx, _) in haystack.char_indices() {
        let mut hc = haystack[byte_idx..].chars().flat_map(char::to_lowercase);
        if needle.iter().all(|&nc| hc.next() == Some(nc)) {
            return Some(byte_idx);
        }
    }
    None
}

/// Убирает `(feat. ...)`, `[Slowed + Reverb]`, `(Remix)`, `(prod. ...)`, `vk.com/...` и лишние пробелы.
pub fn strip_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut round = 0usize;
    let mut square = 0usize;
    for ch in raw.chars() {
        match ch {
            '(' => round += 1,
            ')' => {
                round = round.saturating_sub(1);
            }
            '[' => square += 1,
            ']' => {
                square = square.saturating_sub(1);
            }
            _ if round == 0 && square == 0 => out.push(ch),
            _ => {}
        }
    }
    // Если после вырезания скобок осталась пустота (название целиком в скобках), возвращаем исходное без скобок.
    let trimmed = out.trim();
    let base = if trimmed.is_empty() {
        raw.trim()
    } else {
        trimmed
    };
    let mut s = base.to_string();
    for cut in [" feat.", " ft.", " prod.", " vk.com/"] {
        if let Some(idx) = find_case_insensitive(&s, cut) {
            s.truncate(idx);
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn primary_artist(raw: &str) -> String {
    let s = strip_tags(raw);
    let mut best_cut = s.len();
    for sep in [",", " feat.", " ft.", " & ", " x ", " × ", ";"] {
        if let Some(idx) = find_case_insensitive(&s, sep) {
            best_cut = best_cut.min(idx);
        }
    }
    s[..best_cut].trim().to_string()
}

fn norm_tokens(s: &str) -> Vec<String> {
    let clean = strip_tags(s).to_lowercase();
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in clean.chars() {
        if ch.is_alphanumeric() {
            cur.push(ch);
        } else if !cur.is_empty() {
            let token = std::mem::take(&mut cur);
            if !matches!(token.as_str(), "feat" | "ft" | "and" | "the" | "vs" | "x" | "with" | "prod" | "by") {
                out.push(token);
            }
        }
    }
    if !cur.is_empty() && !matches!(cur.as_str(), "feat" | "ft" | "and" | "the" | "vs" | "x" | "with" | "prod" | "by") {
        out.push(cur);
    }
    out
}

fn token_overlap(a: &[String], b: &[String]) -> f32 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let hits = a.iter().filter(|t| b.contains(t)).count();
    hits as f32 / a.len().min(b.len()) as f32
}

pub fn matches_track(t_artist: &str, t_title: &str, c_artist: &str, c_title: &str) -> bool {
    let ta_tok = norm_tokens(&primary_artist(t_artist));
    let ca_tok = norm_tokens(c_artist);
    let tt_tok = norm_tokens(t_title);
    let ct_tok = norm_tokens(c_title);

    if ta_tok.is_empty() || tt_tok.is_empty() || ca_tok.is_empty() || ct_tok.is_empty() {
        return false;
    }

    let ta_str = ta_tok.join(" ");
    let ca_str = ca_tok.join(" ");
    let artist_ok = ta_str == ca_str
        || ca_str.contains(&ta_str)
        || ta_str.contains(&ca_str)
        || token_overlap(&ta_tok, &ca_tok) >= 0.5;

    let tt_str = tt_tok.join(" ");
    let ct_str = ct_tok.join(" ");
    let title_ok = tt_str == ct_str
        || ct_str.contains(&tt_str)
        || tt_str.contains(&ct_str)
        || token_overlap(&tt_tok, &ct_tok) >= 0.65;

    artist_ok && title_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_vk_tags_and_verifies_matches() {
        assert_eq!(strip_tags("Song Name (Slowed + Reverb) [vk.com/music]"), "Song Name");
        assert_eq!(primary_artist("Artist One, Artist Two feat. Three"), "Artist One");
        assert!(matches_track(
            "Miyagi & Эндшпиль",
            "Kosandra (Remix)",
            "Miyagi",
            "Kosandra"
        ));
        assert!(!matches_track("Pharaoh", "5 минут назад", "Другой Артист", "Совсем другое"));
    }

    #[test]
    fn lookup_uri_roundtrips_hash_and_unicode() {
        let uri = lookup_uri("A#1 & Тест", "Track #2 (Slowed)");
        assert!(!uri.contains('#'));
        let (a, t) = parse_lookup_uri(&uri).unwrap();
        assert_eq!(a, "A#1 & Тест");
        assert_eq!(t, "Track #2 (Slowed)");
    }

    #[test]
    fn expands_size_templates_for_all_sources() {
        assert_eq!(
            expand_template("avatars.yandex.net/get-music-content/1/%%", 96),
            "https://avatars.yandex.net/get-music-content/1/100x100"
        );
        assert_eq!(
            expand_template("https://cdn-images.dzcdn.net/images/cover/abc/%%-000000-80-0-0.jpg", 400),
            "https://cdn-images.dzcdn.net/images/cover/abc/500x500-000000-80-0-0.jpg"
        );
        assert_eq!(
            expand_template("https://is1-ssl.mzstatic.com/image/thumb/1/%%bb.jpg", 96),
            "https://is1-ssl.mzstatic.com/image/thumb/1/100x100bb.jpg"
        );
    }

    #[test]
    fn unicode_case_expansion_and_invalid_percent_never_panic() {
        assert_eq!(strip_tags("İstanbul FEAT. Guest"), "İstanbul");
        assert_eq!(strip_tags("Straße prod. Beatmaker"), "Straße");
        assert_eq!(primary_artist("İstanbul × Боб"), "İstanbul");
        assert_eq!(primary_artist("Straße & Другой"), "Straße");
        assert_eq!(decode_part("100%Ж%25ok%"), "100%Ж%ok%");
    }
}
