//! Поиск синхронных текстов песен через публичный API LRCLIB (`lrclib.net`).
//! Используется как запасной источник, когда Яндекс Музыка или VK не отдали синхронный текст.

use std::sync::OnceLock;
use std::time::Duration;

use reqwest::blocking::Client;
use serde::Deserialize;

use super::types::{parse_lrc, Lyrics};

const LRCLIB_BASE: &str = "https://lrclib.net/api";

fn client() -> &'static Client {
    static HTTP: OnceLock<Client> = OnceLock::new();
    HTTP.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(8))
            .connect_timeout(Duration::from_secs(5))
            .user_agent(concat!("yamusic_rusted/", env!("CARGO_PKG_VERSION"), " (https://github.com/adequateee/yamusic_rusted)"))
            .build()
            .expect("lrclib http client")
    })
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct LrcEntry {
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    instrumental: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Убирает из названия мусор вроде `(feat. X)`, `[Remastered 2020]` для более точного поиска.
fn clean_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut depth = 0usize;
    for ch in title.chars() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let t = out.trim();
    if t.is_empty() { title.trim().to_string() } else { t.to_string() }
}

fn primary_artist(artist: &str) -> String {
    artist
        .split([',', '&', '×'])
        .next()
        .unwrap_or(artist)
        .trim()
        .to_string()
}

fn entry_to_lyrics(e: &LrcEntry) -> Option<Lyrics> {
    if e.instrumental {
        return None;
    }
    if let Some(raw) = e.synced_lyrics.as_deref().filter(|s| !s.trim().is_empty()) {
        let synced = parse_lrc(raw);
        if !synced.is_empty() {
            return Some(Lyrics {
                synced,
                source: "LRCLIB".into(),
                text: Vec::new(),
                writers: String::new(),
            });
        }
    }
    if let Some(raw) = e.plain_lyrics.as_deref().filter(|s| !s.trim().is_empty()) {
        let text: Vec<String> = raw.lines().map(|l| l.trim().to_string()).collect();
        if text.iter().any(|l| !l.is_empty()) {
            return Some(Lyrics {
                synced: Vec::new(),
                source: "LRCLIB".into(),
                text,
                writers: String::new(),
            });
        }
    }
    None
}

fn score_candidate(e: &LrcEntry, target_artist: &str, target_title: &str, dur_secs: f64) -> Option<i32> {
    if e.instrumental {
        return None;
    }
    let has_synced = e.synced_lyrics.as_deref().is_some_and(|s| !s.trim().is_empty());
    let has_plain = e.plain_lyrics.as_deref().is_some_and(|s| !s.trim().is_empty());
    if !has_synced && !has_plain {
        return None;
    }
    let tt = norm(&e.track_name);
    let ta = norm(&e.artist_name);
    let title_ok = !target_title.is_empty()
        && !tt.is_empty()
        && (tt == target_title || tt.contains(target_title) || target_title.contains(&tt));
    if !title_ok {
        return None;
    }
    let artist_ok = target_artist.is_empty()
        || (!ta.is_empty()
            && (ta == target_artist
                || ta.contains(target_artist)
                || target_artist.contains(&ta)
                || target_artist.split(' ').any(|w| w.chars().count() >= 3 && ta.contains(w))));
    if !artist_ok {
        return None;
    }
    let mut score = 0i32;
    if has_synced {
        score += 100;
    }
    if tt == target_title {
        score += 30;
    }
    if ta == target_artist {
        score += 25;
    }
    if dur_secs > 1.0 && e.duration > 1.0 {
        let diff = (e.duration - dur_secs).abs();
        if diff <= 2.0 {
            score += 40;
        } else if diff <= 5.0 {
            score += 20;
        } else if diff > 15.0 {
            score -= 60;
        }
    }
    Some(score)
}

fn pick_best(entries: &[LrcEntry], artist: &str, title: &str, duration_ms: u64) -> Option<Lyrics> {
    let target_title = norm(&clean_title(title));
    let target_artist = norm(&primary_artist(artist));
    let dur_secs = duration_ms as f64 / 1000.0;
    entries
        .iter()
        .filter_map(|e| score_candidate(e, &target_artist, &target_title, dur_secs).map(|s| (s, e)))
        .max_by_key(|(s, _)| *s)
        .and_then(|(_, e)| entry_to_lyrics(e))
}

/// Ищет текст песни на `lrclib.net`: сначала точный `/api/get`, затем `/api/search` с ранжированием.
pub fn fetch(artist: &str, title: &str, duration_ms: u64) -> Option<Lyrics> {
    fetch_from(LRCLIB_BASE, artist, title, duration_ms)
}

fn fetch_from(base: &str, artist: &str, title: &str, duration_ms: u64) -> Option<Lyrics> {
    let clean_t = clean_title(title);
    let first_a = primary_artist(artist);
    if clean_t.is_empty() {
        return None;
    }
    let http = client();
    let mut plain_from_get: Option<Lyrics> = None;
    // 1. Точный запрос `/api/get` — самый быстрый и точный при известной длительности.
    if !first_a.is_empty() && duration_ms >= 10_000 {
        let dur_str = ((duration_ms + 500) / 1000).to_string();
        if let Ok(resp) = http
            .get(format!("{base}/get"))
            .query(&[
                ("artist_name", first_a.as_str()),
                ("track_name", clean_t.as_str()),
                ("duration", dur_str.as_str()),
            ])
            .send()
        {
            if resp.status().is_success() {
                if let Ok(entry) = resp.json::<LrcEntry>() {
                    if let Some(l) = entry_to_lyrics(&entry) {
                        if !l.synced.is_empty() {
                            return Some(l);
                        }
                        plain_from_get = Some(l);
                    }
                }
            }
        }
    }
    // 2. Поиск `/api/search` по артисту + названию с ранжированием (отдаём приоритет syncedLyrics).
    let q = if first_a.is_empty() { clean_t.clone() } else { format!("{first_a} {clean_t}") };
    let search_res = http
        .get(format!("{base}/search"))
        .query(&[("q", q.as_str())])
        .send()
        .ok()
        .filter(|r| r.status().is_success())
        .and_then(|r| r.json::<Vec<LrcEntry>>().ok())
        .and_then(|entries| pick_best(&entries, artist, title, duration_ms));
    match search_res {
        Some(l) if !l.synced.is_empty() => Some(l),
        other => plain_from_get.or(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_best_prefers_synced_and_matching_duration() {
        let entries = vec![
            LrcEntry {
                track_name: "Starboy".into(),
                artist_name: "The Weeknd".into(),
                duration: 230.0,
                instrumental: false,
                synced_lyrics: None,
                plain_lyrics: Some("Plain line".into()),
            },
            LrcEntry {
                track_name: "Starboy".into(),
                artist_name: "The Weeknd".into(),
                duration: 231.0,
                instrumental: false,
                synced_lyrics: Some("[00:10.00] I'm tryna put you\n[00:13.50] In the worst mood".into()),
                plain_lyrics: None,
            },
            LrcEntry {
                track_name: "Starboy (Slowed)".into(),
                artist_name: "The Weeknd".into(),
                duration: 290.0,
                instrumental: false,
                synced_lyrics: Some("[00:15.00] Slowed".into()),
                plain_lyrics: None,
            },
        ];
        let got = pick_best(&entries, "The Weeknd, Daft Punk", "Starboy (feat. Daft Punk)", 230_000).expect("lyrics");
        assert_eq!(got.source, "LRCLIB");
        assert_eq!(got.synced.len(), 2);
        assert_eq!(got.synced[0].text, "I'm tryna put you");
    }

    #[test]
    fn clean_title_strips_parenthetical_tags() {
        assert_eq!(clean_title("Song Name (feat. Someone) [Remaster]"), "Song Name");
        assert_eq!(clean_title("(Intro)"), "(Intro)");
    }

    #[test]
    fn score_candidate_rejects_empty_normalized_title_or_artist() {
        let empty_title = LrcEntry {
            track_name: "???".into(),
            artist_name: "The Weeknd".into(),
            duration: 200.0,
            instrumental: false,
            synced_lyrics: Some("[00:01.00] Line".into()),
            plain_lyrics: None,
        };
        let empty_artist = LrcEntry {
            track_name: "Starboy".into(),
            artist_name: "---".into(),
            duration: 200.0,
            instrumental: false,
            synced_lyrics: Some("[00:01.00] Line".into()),
            plain_lyrics: None,
        };
        assert!(pick_best(&[empty_title, empty_artist], "The Weeknd", "Starboy", 200_000).is_none());
    }
}
