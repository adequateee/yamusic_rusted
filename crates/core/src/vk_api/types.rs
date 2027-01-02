//! Внутренние JSON-модели ответов VK API и преобразование в общие типы `yamusic-core`.

use serde::Deserialize;

use crate::api::{Album, Artist, Card, ExploreSection, Lyrics, Named, Playlist, SyncLine, Track};

use super::is_restricted;

#[derive(Deserialize)]
pub(super) struct VkResp<T> {
    pub(super) response: Option<T>,
    pub(super) error: Option<VkApiErr>,
}

#[derive(Deserialize)]
pub(super) struct VkApiErr {
    pub(super) error_code: Option<i32>,
    pub(super) error_msg: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct VkList<T> {
    pub(super) count: Option<u64>,
    pub(super) items: Option<Vec<T>>,
}

pub(super) fn vk_val_str(v: Option<&serde_json::Value>) -> Option<String> {
    match v? {
        serde_json::Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

#[derive(Deserialize, Clone, Debug)]
pub(super) struct VkArtistObj {
    pub(super) id: Option<serde_json::Value>,
    pub(super) name: Option<String>,
    #[allow(dead_code)]
    pub(super) domain: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub(super) struct VkPhotoSize {
    pub(super) url: Option<String>,
    pub(super) width: Option<u32>,
    #[allow(dead_code)]
    pub(super) height: Option<u32>,
}

#[derive(Deserialize, Clone, Debug)]
pub(super) struct VkArtistPhotoGroup {
    #[serde(rename = "type")]
    pub(super) kind: Option<String>,
    pub(super) photo: Option<Vec<VkPhotoSize>>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub(super) struct VkArtistDto {
    pub(super) id: Option<serde_json::Value>,
    pub(super) name: Option<String>,
    #[allow(dead_code)]
    pub(super) domain: Option<String>,
    #[allow(dead_code)]
    pub(super) bio: Option<String>,
    pub(super) photo: Option<Vec<VkPhotoSize>>,
    pub(super) photos: Option<Vec<VkArtistPhotoGroup>>,
    pub(super) is_followed: Option<bool>,
    #[allow(dead_code)]
    pub(super) can_follow: Option<bool>,
}

impl VkArtistDto {
    fn best_from_sizes(sizes: &[VkPhotoSize]) -> Option<String> {
        sizes
            .iter()
            .filter_map(|p| {
                let url = p.url.as_deref()?.trim();
                (!url.is_empty()).then_some((p.width.unwrap_or(0), url))
            })
            .max_by_key(|(w, _)| *w)
            .map(|(_, url)| url.to_string())
    }

    pub(super) fn best_photo(&self) -> Option<String> {
        if let Some(sizes) = &self.photo {
            if let Some(url) = Self::best_from_sizes(sizes) {
                return Some(url);
            }
        }
        if let Some(groups) = &self.photos {
            if let Some(url) = groups
                .iter()
                .filter(|g| !g.kind.as_deref().unwrap_or("").to_lowercase().contains("cover"))
                .find_map(|g| g.photo.as_deref().and_then(Self::best_from_sizes))
            {
                return Some(url);
            }
            if let Some(url) = groups
                .iter()
                .find_map(|g| g.photo.as_deref().and_then(Self::best_from_sizes))
            {
                return Some(url);
            }
        }
        None
    }
}

#[derive(Deserialize, Clone)]
pub(super) struct VkAudio {
    pub(super) id: i64,
    pub(super) owner_id: i64,
    pub(super) artist: Option<String>,
    pub(super) title: Option<String>,
    pub(super) duration: Option<u64>,
    pub(super) url: Option<String>,
    pub(super) lyrics_id: Option<i64>,
    pub(super) has_lyrics: Option<bool>,
    pub(super) access_key: Option<String>,
    pub(super) content_restricted: Option<serde_json::Value>,
    #[serde(rename = "is_explicit")]
    pub(super) is_explicit: Option<bool>,
    pub(super) main_artists: Option<Vec<VkArtistObj>>,
    pub(super) featured_artists: Option<Vec<VkArtistObj>>,
    pub(super) thumb: Option<VkThumb>,
    pub(super) album: Option<VkAudioAlbum>,
}

#[derive(Deserialize, Clone)]
pub(super) struct VkAudioAlbum {
    pub(super) id: Option<i64>,
    pub(super) owner_id: Option<i64>,
    pub(super) access_key: Option<String>,
    pub(super) title: Option<String>,
    pub(super) thumb: Option<VkThumb>,
}

#[derive(Deserialize, Clone)]
pub(super) struct VkThumb {
    pub(super) photo_300: Option<String>,
    pub(super) photo_600: Option<String>,
    pub(super) photo_270: Option<String>,
    pub(super) photo_135: Option<String>,
}

impl VkThumb {
    pub(super) fn best(&self) -> Option<String> {
        self.photo_600
            .as_ref()
            .or(self.photo_300.as_ref())
            .or(self.photo_270.as_ref())
            .or(self.photo_135.as_ref())
            .cloned()
    }
}

#[derive(Deserialize, Clone, Debug)]
pub(super) struct VkPlaylistAlbumMeta {
    #[serde(rename = "type")]
    pub(super) kind: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub(super) struct VkGenre {
    #[allow(dead_code)]
    pub(super) name: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct VkPlaylist {
    pub(super) id: i64,
    pub(super) owner_id: i64,
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) subtitle: Option<String>,
    pub(super) description: Option<String>,
    pub(super) count: Option<u64>,
    pub(super) access_key: Option<String>,
    pub(super) photo: Option<VkThumb>,
    pub(super) thumbs: Option<Vec<VkThumb>>,
    #[serde(default)]
    pub(super) year: Option<u32>,
    #[serde(default)]
    pub(super) album_type: Option<String>,
    #[serde(default, rename = "type")]
    pub(super) pl_type: Option<serde_json::Value>,
    #[serde(default)]
    pub(super) album: Option<VkPlaylistAlbumMeta>,
    #[serde(default)]
    #[allow(dead_code)]
    pub(super) genres: Option<Vec<VkGenre>>,
    #[serde(default)]
    pub(super) main_artists: Option<Vec<VkArtistObj>>,
    #[serde(default)]
    pub(super) featured_artists: Option<Vec<VkArtistObj>>,
    #[serde(default)]
    pub(super) artists: Option<Vec<VkArtistObj>>,
    #[serde(default)]
    pub(super) followers: Option<u64>,
    #[serde(default)]
    #[allow(dead_code)]
    pub(super) plays: Option<u64>,
    #[serde(default)]
    pub(super) audios: Option<Vec<VkAudio>>,
    #[serde(default)]
    pub(super) is_explicit: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct VkUserObj {
    pub(super) id: i64,
    pub(super) first_name: Option<String>,
    pub(super) last_name: Option<String>,
    pub(super) photo_100: Option<String>,
    pub(super) photo_200: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct VkLyricsLine {
    pub(super) begin: Option<f32>,
    pub(super) end: Option<f32>,
    pub(super) line: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct VkLyricsData {
    pub(super) text: Option<Vec<String>>,
    pub(super) timestamps: Option<Vec<VkLyricsLine>>,
}

#[derive(Deserialize)]
pub(super) struct VkLyrics {
    pub(super) text: Option<String>,
    pub(super) credits: Option<String>,
    pub(super) lyrics: Option<VkLyricsData>,
}


pub(super) fn parse_vk_lyrics(v: VkLyrics) -> Lyrics {
    let writers = v.credits.map(|s| s.trim().to_string()).unwrap_or_default();
    let mut synced = Vec::new();
    let mut text = Vec::new();
    if let Some(data) = v.lyrics {
        if let Some(ts) = data.timestamps {
            for item in ts {
                let Some(begin) = item.begin else { continue };
                let from = (begin / 1000.0).max(0.0);
                let to = item.end.map(|e| (e / 1000.0).max(from));
                synced.push(SyncLine {
                    from,
                    to,
                    text: item.line.unwrap_or_default().trim().to_string(),
                });
            }
        }
        if let Some(lines) = data.text {
            text = lines.into_iter().map(|s| s.trim_end().to_string()).collect();
        }
    }
    if synced.is_empty() && text.is_empty() {
        if let Some(raw) = v.text {
            text = raw.lines().map(|s| s.trim_end().to_string()).collect();
        }
    }
    let source = if !synced.is_empty() || !text.is_empty() {
        "VK Музыка".into()
    } else {
        String::new()
    };
    Lyrics { synced, source, text, writers }
}

pub(super) fn push_vk_artist(list: &mut Vec<Named>, name: &str, raw_id: Option<&str>) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    let full_id = raw_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("vk:{s}"));
    if let Some(existing) = list.iter_mut().find(|x| x.name.eq_ignore_ascii_case(name)) {
        if existing.id.is_empty() {
            if let Some(fid) = full_id {
                existing.id = fid;
            }
        }
        return;
    }
    list.push(Named {
        id: full_id.unwrap_or_default(),
        name: name.to_string(),
        cover: None,
        cutout: None,
        decomposed: Vec::new(),
        various: false,
    });
}

pub(super) fn into_track(a: VkAudio) -> Track {
    let id = match a.access_key.as_deref() {
        Some(ak) if !ak.is_empty() => format!("vk:{}_{}_{}", a.owner_id, a.id, ak),
        _ => format!("vk:{}_{}", a.owner_id, a.id),
    };
    let artist = a.artist.unwrap_or_default();
    let mut artists_vec: Vec<Named> = Vec::new();
    if let Some(main) = a.main_artists {
        for ar in main {
            if let Some(n) = ar.name {
                let raw_id = vk_val_str(ar.id.as_ref());
                push_vk_artist(&mut artists_vec, &n, raw_id.as_deref());
            }
        }
    }
    if let Some(feat) = a.featured_artists {
        for ar in feat {
            if let Some(n) = ar.name {
                let raw_id = vk_val_str(ar.id.as_ref());
                push_vk_artist(&mut artists_vec, &n, raw_id.as_deref());
            }
        }
    }
    if artists_vec.is_empty() && !artist.is_empty() {
        push_vk_artist(&mut artists_vec, &artist, None);
    }
    let has_lyrics = a.has_lyrics.unwrap_or(false) || a.lyrics_id.is_some();
    let direct_thumb = a.thumb.and_then(|t| t.best());
    let (album_id, album_title, cover) = match a.album {
        Some(alb) => {
            let aid = match (alb.owner_id, alb.id) {
                (Some(o), Some(num)) if num != 0 => Some(match alb.access_key.as_deref() {
                    Some(ak) if !ak.is_empty() => format!("vk:{o}_{num}_{ak}"),
                    _ => format!("vk:{o}_{num}"),
                }),
                _ => None,
            };
            (aid, alb.title.unwrap_or_default(), alb.thumb.and_then(|t| t.best()).or(direct_thumb))
        }
        None => (None, String::new(), direct_thumb),
    };
    Track::external(
        id,
        a.title.unwrap_or_else(|| "Без названия".into()),
        artist,
        artists_vec,
        a.duration.unwrap_or(0) * 1000,
        cover,
        a.is_explicit.unwrap_or(false),
        has_lyrics,
        album_title,
    )
    .with_album_id(album_id)
}

pub(super) fn into_playlist(p: VkPlaylist) -> Playlist {
    let kind = match p.access_key.as_deref() {
        Some(ak) if !ak.is_empty() => format!("{}:{ak}", p.id),
        _ => p.id.to_string(),
    };
    let mut covers = Vec::new();
    if let Some(c) = p.photo.and_then(|t| t.best()) {
        covers.push(c);
    } else if let Some(list) = p.thumbs {
        for t in list.into_iter().take(3) {
            if let Some(c) = t.best() {
                covers.push(c);
            }
        }
    }
    Playlist {
        uid: format!("vk_{}", p.owner_id),
        kind,
        title: p.title.unwrap_or_else(|| "Плейлист VK".into()),
        owner: String::new(),
        covers,
        description: p.description.unwrap_or_default(),
        modified: String::new(),
        color: None,
        likes: 0,
        login: String::new(),
        track_count: p.count.unwrap_or(0),
        private: false,
    }
}

pub(super) fn is_vk_album(p: &VkPlaylist) -> bool {
    if let Some(at) = p.album_type.as_deref() {
        if at.eq_ignore_ascii_case("playlist") {
            return false;
        }
        if matches!(
            at.to_ascii_lowercase().as_str(),
            "main_only" | "main_feat" | "album" | "single" | "ep" | "collection"
        ) {
            return true;
        }
    }
    if p.album.is_some() {
        return true;
    }
    match p.pl_type.as_ref() {
        Some(serde_json::Value::Number(n)) => n.as_i64() == Some(1),
        Some(serde_json::Value::String(s)) => s.eq_ignore_ascii_case("album") || s == "1",
        _ => false,
    }
}

pub(super) fn vk_playlist_artists(p: &VkPlaylist) -> Vec<Named> {
    let mut list = Vec::new();
    for items in [&p.main_artists, &p.featured_artists, &p.artists].into_iter().flatten() {
        for ar in items {
            if let Some(name) = ar.name.as_deref() {
                let raw_id = vk_val_str(ar.id.as_ref());
                push_vk_artist(&mut list, name, raw_id.as_deref());
            }
        }
    }
    list
}

fn vk_playlist_best_cover(p: &VkPlaylist) -> Option<String> {
    p.photo
        .as_ref()
        .and_then(VkThumb::best)
        .or_else(|| p.thumbs.as_ref().and_then(|list| list.iter().find_map(VkThumb::best)))
}

pub(super) fn into_vk_album(p: &VkPlaylist) -> Album {
    let id = match p.access_key.as_deref() {
        Some(ak) if !ak.is_empty() => format!("vk:{}_{}_{}", p.owner_id, p.id, ak),
        _ => format!("vk:{}_{}", p.owner_id, p.id),
    };
    let artist_list = vk_playlist_artists(p);
    let artists = if !artist_list.is_empty() {
        artist_list.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
    } else {
        p.subtitle.clone().unwrap_or_default()
    };
    let raw_kind = p
        .album
        .as_ref()
        .and_then(|a| a.kind.as_deref())
        .or(p.album_type.as_deref())
        .unwrap_or("album")
        .to_ascii_lowercase();
    let kind = match raw_kind.as_str() {
        "single" => "single",
        "ep" => "ep",
        "collection" => "compilation",
        _ => "album",
    }
    .to_string();
    Album {
        id,
        title: p.title.clone().unwrap_or_else(|| "Альбом VK".into()),
        artists,
        year: p.year,
        kind,
        cover: vk_playlist_best_cover(p),
        likes: p.followers.unwrap_or(0),
        label: String::new(),
        label_id: None,
        artist_cover: None,
        artist_list,
        about: None,
    }
}

pub(super) fn vk_album_card(p: &VkPlaylist) -> Card {
    let target = match p.access_key.as_deref() {
        Some(ak) if !ak.is_empty() => format!("vk:album:{}:{}:{ak}", p.owner_id, p.id),
        _ => format!("vk:album:{}:{}", p.owner_id, p.id),
    };
    let artist_list = vk_playlist_artists(p);
    let subtitle = if !artist_list.is_empty() {
        artist_list.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
    } else {
        p.subtitle.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| "VK Музыка".into())
    };
    Card {
        title: p.title.clone().unwrap_or_else(|| "Альбом VK".into()),
        subtitle,
        year: p.year.map(|y| y.to_string()).unwrap_or_default(),
        likes: None,
        covers: vk_playlist_best_cover(p).into_iter().collect(),
        round: false,
        explicit: p.is_explicit.unwrap_or(false),
        target,
        kind: p
            .album
            .as_ref()
            .and_then(|a| a.kind.clone())
            .unwrap_or_else(|| "album".into()),
    }
}

pub(super) fn into_vk_artist(a: &VkArtistDto) -> Option<Artist> {
    let raw_id = vk_val_str(a.id.as_ref())?;
    let name = a.name.as_deref()?.trim();
    if name.is_empty() {
        return None;
    }
    Some(Artist {
        id: format!("vk:{raw_id}"),
        name: name.to_string(),
        cover: a.best_photo(),
        color: None,
    })
}

pub(super) fn vk_artist_card(a: &VkArtistDto) -> Option<Card> {
    let ar = into_vk_artist(a)?;
    let raw = ar.id.strip_prefix("vk:").unwrap_or(&ar.id);
    Some(Card {
        title: ar.name,
        subtitle: String::new(),
        year: String::new(),
        likes: None,
        covers: ar.cover.into_iter().collect(),
        round: true,
        explicit: false,
        target: format!("vk:artist:{raw}"),
        kind: String::new(),
    })
}

pub(super) fn vk_playlist_card(p: &Playlist) -> Card {
    Card {
        title: p.title.clone(),
        subtitle: if p.owner.is_empty() { "VK Музыка".into() } else { p.owner.clone() },
        year: String::new(),
        likes: None,
        covers: p.covers.clone(),
        round: false,
        explicit: false,
        target: format!("playlist:{}:{}", p.uid, p.kind),
        kind: String::new(),
    }
}

/// Разбирает блоки `catalog.getAudio` / `catalog.getSection` в список полок с треками и плейлистами.
pub(super) fn parse_catalog_sections(resp: &serde_json::Value, section: &serde_json::Value) -> Vec<ExploreSection> {
    use std::collections::HashMap;
    let mut audio_map: HashMap<String, Track> = HashMap::new();
    if let Some(arr) = resp.get("audios").and_then(|v| v.as_array()) {
        for item in arr {
            if let Ok(a) = serde_json::from_value::<VkAudio>(item.clone()) {
                if !is_restricted(&a.content_restricted) {
                    let key = format!("{}_{}", a.owner_id, a.id);
                    audio_map.insert(key, into_track(a));
                }
            }
        }
    }
    let mut playlist_map: HashMap<String, Card> = HashMap::new();
    if let Some(arr) = resp.get("playlists").and_then(|v| v.as_array()) {
        for item in arr {
            if let Ok(p) = serde_json::from_value::<VkPlaylist>(item.clone()) {
                let base_key = format!("{}_{}", p.owner_id, p.id);
                let full_key = p.access_key.as_deref().filter(|s| !s.is_empty()).map(|ak| format!("{base_key}_{ak}"));
                let card = if is_vk_album(&p) {
                    vk_album_card(&p)
                } else {
                    vk_playlist_card(&into_playlist(p))
                };
                if let Some(fk) = full_key {
                    playlist_map.insert(fk, card.clone());
                }
                playlist_map.insert(base_key, card);
            }
        }
    }

    let Some(blocks) = section.get("blocks").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut pending_title = String::new();
    for b in blocks {
        let layout_title = b
            .get("layout")
            .and_then(|l| l.get("title").or_else(|| l.get("top_title")))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(t) = layout_title.as_ref() {
            pending_title = t.clone();
        }
        let mut tracks = Vec::new();
        if let Some(ids) = b.get("audios_ids").and_then(|v| v.as_array()) {
            for id in ids {
                if let Some(s) = id.as_str() {
                    if let Some(t) = audio_map.get(s) {
                        tracks.push(t.clone());
                        if tracks.len() >= 12 {
                            break;
                        }
                    }
                }
            }
        }
        if !tracks.is_empty() {
            let title = if pending_title.is_empty() { "Сегодня в плеере".into() } else { std::mem::take(&mut pending_title) };
            out.push(ExploreSection { title, tracks, cards: Vec::new() });
            if out.len() >= 12 {
                break;
            }
            continue;
        }
        let mut cards = Vec::new();
        if let Some(ids) = b.get("playlists_ids").and_then(|v| v.as_array()) {
            for id in ids {
                if let Some(s) = id.as_str() {
                    if let Some(c) = playlist_map.get(s).or_else(|| {
                        let mut parts = s.splitn(3, '_');
                        let base = format!("{}_{}", parts.next()?, parts.next()?);
                        playlist_map.get(&base)
                    }) {
                        cards.push(c.clone());
                        if cards.len() >= 18 {
                            break;
                        }
                    }
                }
            }
        }
        if !cards.is_empty() {
            let title = if pending_title.is_empty() { "Подборки VK Музыки".into() } else { std::mem::take(&mut pending_title) };
            out.push(ExploreSection { title, cards, tracks: Vec::new() });
            if out.len() >= 12 {
                break;
            }
        }
    }
    out
}
