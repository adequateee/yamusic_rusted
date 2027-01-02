//! Загрузка профилей исполнителей, альбомов, похожих артистов и подписки через VK API.

use std::collections::{HashMap, HashSet};

use crate::api::{Album, Artist, ArtistFull, Card, Track};

use super::types::{
    into_playlist, into_track, into_vk_album, into_vk_artist, is_vk_album, vk_album_card,
    vk_artist_card, vk_playlist_card, vk_val_str, VkArtistDto, VkAudio, VkList, VkPlaylist,
};
use super::{is_restricted, Res, VkApi};

/// Снимает префиксы `vk:artist:` или `vk:`, оставляя сырой идентификатор артиста VK.
pub(super) fn raw_vk_artist_id(id: &str) -> &str {
    id.strip_prefix("vk:artist:")
        .or_else(|| id.strip_prefix("vk:"))
        .unwrap_or(id)
}

fn strip_vk_access_key(key: &str) -> Option<String> {
    let mut parts = key.splitn(3, '_');
    let owner = parts.next()?;
    let id = parts.next()?;
    (!owner.is_empty() && !id.is_empty()).then(|| format!("{owner}_{id}"))
}

fn parse_playlist_value(val: &serde_json::Value) -> Option<VkPlaylist> {
    if let Some(inner) = val.get("playlist") {
        if let Ok(p) = serde_json::from_value::<VkPlaylist>(inner.clone()) {
            return Some(p);
        }
    }
    serde_json::from_value::<VkPlaylist>(val.clone()).ok()
}

fn parse_artist_list_value(val: &serde_json::Value) -> Vec<VkArtistDto> {
    if let Some(arr) = val.get("artists").and_then(|v| v.as_array()) {
        return arr
            .iter()
            .filter_map(|v| serde_json::from_value::<VkArtistDto>(v.clone()).ok())
            .collect();
    }
    if let Some(arr) = val.get("items").and_then(|v| v.as_array()) {
        return arr
            .iter()
            .filter_map(|v| serde_json::from_value::<VkArtistDto>(v.clone()).ok())
            .collect();
    }
    if let Some(arr) = val.as_array() {
        return arr
            .iter()
            .filter_map(|v| serde_json::from_value::<VkArtistDto>(v.clone()).ok())
            .collect();
    }
    Vec::new()
}

/// Разбирает ответ `catalog.getAudioArtist` в `ArtistFull` (без сетевых вызовов, для удобства тестов).
pub(super) fn parse_catalog_artist(raw_id: &str, root: &serde_json::Value) -> ArtistFull {
    let mut artist_map: HashMap<String, VkArtistDto> = HashMap::new();
    if let Some(arr) = root.get("artists").and_then(|v| v.as_array()) {
        for item in arr {
            if let Ok(dto) = serde_json::from_value::<VkArtistDto>(item.clone()) {
                if let Some(id) = vk_val_str(dto.id.as_ref()) {
                    artist_map.insert(id, dto);
                }
            }
        }
    }

    let mut audio_map: HashMap<String, Track> = HashMap::new();
    if let Some(arr) = root.get("audios").and_then(|v| v.as_array()) {
        for item in arr {
            if let Ok(a) = serde_json::from_value::<VkAudio>(item.clone()) {
                if is_restricted(&a.content_restricted) {
                    continue;
                }
                let base_key = format!("{}_{}", a.owner_id, a.id);
                let full_key = a
                    .access_key
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(|ak| format!("{base_key}_{ak}"));
                let track = into_track(a);
                if let Some(fk) = full_key {
                    audio_map.insert(fk, track.clone());
                }
                audio_map.insert(base_key, track);
            }
        }
    }

    let mut playlist_map: HashMap<String, VkPlaylist> = HashMap::new();
    for pool_name in ["playlists", "recommended_playlists"] {
        if let Some(arr) = root.get(pool_name).and_then(|v| v.as_array()) {
            for item in arr {
                if let Ok(p) = serde_json::from_value::<VkPlaylist>(item.clone()) {
                    let base_key = format!("{}_{}", p.owner_id, p.id);
                    let full_key = p
                        .access_key
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .map(|ak| format!("{base_key}_{ak}"));
                    if let Some(fk) = full_key {
                        if let Ok(p2) = serde_json::from_value::<VkPlaylist>(item.clone()) {
                            playlist_map.insert(fk, p2);
                        }
                    }
                    playlist_map.insert(base_key, p);
                }
            }
        }
    }

    let target = artist_map.get(raw_id).or_else(|| {
        artist_map
            .values()
            .find(|a| a.domain.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(raw_id)))
    });

    let mut full = ArtistFull {
        id: format!("vk:{raw_id}"),
        name: target.and_then(|a| a.name.clone()).unwrap_or_default(),
        cover: target.and_then(VkArtistDto::best_photo),
        followed: target.and_then(|a| a.is_followed),
        ..ArtistFull::default()
    };

    let Some(blocks) = root
        .pointer("/catalog/sections/0/blocks")
        .and_then(|v| v.as_array())
    else {
        return full;
    };

    let mut seen_tracks = HashSet::new();
    let mut seen_cards = HashSet::new();
    let mut seen_similar = HashSet::new();
    let mut pending_title = String::new();

    for b in blocks {
        let layout_name = b
            .pointer("/layout/name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let block_title = b
            .pointer("/layout/title")
            .or_else(|| b.pointer("/layout/top_title"))
            .or_else(|| b.get("title"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(t) = block_title.as_ref() {
            pending_title = t.clone();
        }
        if layout_name.contains("header") {
            continue;
        }

        let heading = block_title.as_deref().unwrap_or(&pending_title).to_lowercase();

        if let Some(ids) = b.get("audios_ids").and_then(|v| v.as_array()) {
            if full.popular.len() < 10 {
                for id_val in ids {
                    let Some(k) = id_val.as_str() else { continue };
                    let track = audio_map
                        .get(k)
                        .or_else(|| strip_vk_access_key(k).and_then(|b| audio_map.get(&b)));
                    if let Some(t) = track {
                        if seen_tracks.insert(t.id.clone()) {
                            full.popular.push(t.clone());
                            if full.popular.len() >= 10 {
                                break;
                            }
                        }
                    }
                }
            }
        }

        if let Some(ids) = b.get("playlists_ids").and_then(|v| v.as_array()) {
            let mut block_cards: Vec<(Card, bool)> = Vec::new();
            for id_val in ids {
                let Some(k) = id_val.as_str() else { continue };
                let pl = playlist_map
                    .get(k)
                    .or_else(|| strip_vk_access_key(k).and_then(|b| playlist_map.get(&b)));
                let Some(p) = pl else { continue };
                let is_alb = is_vk_album(p);
                let card = if is_alb {
                    vk_album_card(p)
                } else {
                    vk_playlist_card(&into_playlist_ref(p))
                };
                if seen_cards.insert(card.target.clone()) {
                    block_cards.push((card, is_alb));
                }
            }
            if !block_cards.is_empty() {
                if heading.contains("плейлист") || heading.contains("playlist") {
                    full.playlists.extend(block_cards.into_iter().map(|(c, _)| c));
                } else if heading.contains("сборник")
                    || heading.contains("участи")
                    || heading.contains("feat")
                    || heading.contains("compil")
                {
                    full.compilations.extend(block_cards.into_iter().map(|(c, _)| c));
                } else if (heading.contains("релиз")
                    || heading.contains("новинк")
                    || heading.contains("latest")
                    || heading.contains("new"))
                    && full.release.is_none()
                {
                    let mut iter = block_cards.into_iter();
                    if let Some((first, _)) = iter.next() {
                        full.release = Some(first);
                    }
                    for (c, is_alb) in iter {
                        if is_alb {
                            full.albums.push(c);
                        } else {
                            full.playlists.push(c);
                        }
                    }
                } else if heading.contains("альбом")
                    || heading.contains("album")
                    || heading.contains("дискограф")
                {
                    let target_shelf = if full.studio.is_empty() {
                        &mut full.studio
                    } else {
                        &mut full.albums
                    };
                    for (c, is_alb) in block_cards {
                        if is_alb {
                            target_shelf.push(c);
                        } else {
                            full.playlists.push(c);
                        }
                    }
                } else {
                    for (c, is_alb) in block_cards {
                        if is_alb {
                            full.albums.push(c);
                        } else {
                            full.playlists.push(c);
                        }
                    }
                }
            }
        }

        if let Some(ids) = b.get("artists_ids").and_then(|v| v.as_array()) {
            for id_val in ids {
                let Some(aid) = vk_val_str(Some(id_val)) else { continue };
                if aid == raw_id {
                    continue;
                }
                if let Some(dto) = artist_map.get(&aid) {
                    if let Some(card) = vk_artist_card(dto) {
                        if seen_similar.insert(card.target.clone()) {
                            full.similar.push(card);
                        }
                    }
                }
            }
        }
    }

    if full.release.is_none() {
        full.release = full.studio.first().or_else(|| full.albums.first()).cloned();
    }

    full
}

fn into_playlist_ref(p: &VkPlaylist) -> crate::api::Playlist {
    let fake = VkPlaylist {
        id: p.id,
        owner_id: p.owner_id,
        title: p.title.clone(),
        subtitle: p.subtitle.clone(),
        description: p.description.clone(),
        count: p.count,
        access_key: p.access_key.clone(),
        photo: None,
        thumbs: None,
        year: p.year,
        album_type: p.album_type.clone(),
        pl_type: p.pl_type.clone(),
        album: p.album.clone(),
        genres: p.genres.clone(),
        main_artists: p.main_artists.clone(),
        featured_artists: p.featured_artists.clone(),
        artists: p.artists.clone(),
        followers: p.followers,
        plays: p.plays,
        audios: None,
        is_explicit: p.is_explicit,
    };
    let mut pl = into_playlist(fake);
    if let Some(c) = p
        .photo
        .as_ref()
        .and_then(|t| t.best())
        .or_else(|| p.thumbs.as_ref().and_then(|ts| ts.iter().find_map(|t| t.best())))
    {
        pl.covers = vec![c];
    }
    pl
}

fn norm_artist_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Извлекает уникальных артистов с непустым `id` из выдачи `audio.search` и ранжирует их по совпадению с `query`.
pub(super) fn extract_artists_from_audios(audios: &[VkAudio], query: &str, count: usize) -> Vec<Artist> {
    let q_low = query.trim().to_lowercase();
    let q_norm = norm_artist_name(query);
    let mut by_id: HashMap<String, (u8, Artist)> = HashMap::new();

    for a in audios {
        let cover = a
            .album
            .as_ref()
            .and_then(|alb| alb.thumb.as_ref())
            .and_then(|t| t.best())
            .or_else(|| a.thumb.as_ref().and_then(|t| t.best()));
        for ar in [&a.main_artists, &a.featured_artists]
            .into_iter()
            .flatten()
            .flatten()
        {
            let Some(raw_id) = vk_val_str(ar.id.as_ref()) else { continue };
            let Some(name) = ar.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let name_low = name.to_lowercase();
            let name_norm = norm_artist_name(name);
            let dom_low = ar.domain.as_deref().map(|d| d.trim().to_lowercase()).unwrap_or_default();
            let rank = if (!q_low.is_empty() && (name_low == q_low || dom_low == q_low))
                || (!q_norm.is_empty() && name_norm == q_norm)
            {
                0
            } else if (!q_low.is_empty() && (name_low.contains(&q_low) || dom_low.contains(&q_low)))
                || (!q_norm.is_empty() && name_norm.contains(&q_norm))
            {
                1
            } else {
                2
            };
            by_id
                .entry(raw_id.clone())
                .and_modify(|(r, existing)| {
                    if rank < *r {
                        *r = rank;
                    }
                    if existing.cover.is_none() {
                        existing.cover = cover.clone();
                    }
                })
                .or_insert_with(|| {
                    (
                        rank,
                        Artist {
                            id: format!("vk:{raw_id}"),
                            name: name.to_string(),
                            cover: cover.clone(),
                            color: None,
                        },
                    )
                });
        }
    }

    let mut ranked: Vec<(u8, Artist)> = by_id.into_values().collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
    ranked.into_iter().map(|(_, a)| a).take(count).collect()
}

impl VkApi {
    /// Загружает метаданные и треки альбома/сингла VK (`audio.getPlaylistById` + `audio.get`).
    pub fn album_full(&self, owner_id: &str, album_id: &str, access_key: Option<&str>) -> Res<(Album, Vec<Track>)> {
        let mut params = vec![
            ("owner_id", owner_id),
            ("playlist_id", album_id),
            ("extended", "1"),
        ];
        if let Some(ak) = access_key.filter(|s| !s.is_empty()) {
            params.push(("access_key", ak));
        }
        let pl_res = self
            .call::<serde_json::Value>("audio.getPlaylistById", &params)
            .ok()
            .and_then(|val| parse_playlist_value(&val));

        let tracks_res = self.playlist_tracks(owner_id, album_id, access_key);
        let mut tracks = tracks_res.unwrap_or_default();

        if tracks.is_empty() {
            if let Some(embedded) = pl_res.as_ref().and_then(|p| p.audios.as_ref()) {
                tracks = embedded
                    .iter()
                    .filter(|a| !is_restricted(&a.content_restricted))
                    .cloned()
                    .map(into_track)
                    .collect();
            }
        }

        let mut album = match pl_res {
            Some(ref p) => into_vk_album(p),
            None => {
                if tracks.is_empty() {
                    return Err("Не удалось загрузить альбом VK".into());
                }
                let first = &tracks[0];
                let id = match access_key.filter(|s| !s.is_empty()) {
                    Some(ak) => format!("vk:{owner_id}_{album_id}_{ak}"),
                    None => format!("vk:{owner_id}_{album_id}"),
                };
                Album {
                    id,
                    title: if first.album_title.is_empty() {
                        "Альбом VK".into()
                    } else {
                        first.album_title.clone()
                    },
                    artists: first.artists.clone(),
                    year: None,
                    kind: "album".into(),
                    cover: first.cover.clone(),
                    likes: 0,
                    label: String::new(),
                    label_id: None,
                    artist_cover: None,
                    artist_list: first.artist_list.clone(),
                    about: None,
                }
            }
        };

        if album.cover.is_none() {
            album.cover = tracks.first().and_then(|t| t.cover.clone());
        }
        if album.artist_list.is_empty() {
            if let Some(first) = tracks.first() {
                album.artist_list = first.artist_list.clone();
                if album.artists.is_empty() {
                    album.artists = first.artists.clone();
                }
            }
        }
        Ok((album, tracks))
    }

    /// Загружает профиль исполнителя VK (`catalog.getAudioArtist` с догрузкой/запасным путём через прямые методы).
    pub fn artist_full(&self, artist_id: &str) -> Res<ArtistFull> {
        let raw_id = raw_vk_artist_id(artist_id);
        if raw_id.is_empty() {
            return Err("Пустой ID исполнителя VK".into());
        }

        let catalog_res = self
            .call::<serde_json::Value>(
                "catalog.getAudioArtist",
                &[("artist_id", raw_id), ("need_blocks", "1")],
            )
            .map(|val| parse_catalog_artist(raw_id, &val));

        let mut full = match catalog_res {
            Ok(f) => f,
            Err(_) => ArtistFull {
                id: format!("vk:{raw_id}"),
                ..ArtistFull::default()
            },
        };

        if full.name.is_empty() || full.cover.is_none() || full.followed.is_none() {
            if let Ok(val) = self.call::<serde_json::Value>("audio.getArtistsById", &[("artist_ids", raw_id)]) {
                if let Some(dto) = parse_artist_list_value(&val).into_iter().next() {
                    if full.name.is_empty() {
                        full.name = dto.name.clone().unwrap_or_default();
                    }
                    if full.cover.is_none() {
                        full.cover = dto.best_photo();
                    }
                    if full.followed.is_none() {
                        full.followed = dto.is_followed;
                    }
                }
            }
        }

        if full.popular.is_empty() {
            if let Ok(tracks) = self.artist_audios(raw_id, 10, 0) {
                full.popular = tracks;
            }
        }

        if full.studio.is_empty() && full.albums.is_empty() {
            if let Ok(cards) = self.artist_albums(raw_id, 30, 0) {
                for c in cards {
                    if c.target.starts_with("vk:album:") {
                        full.albums.push(c);
                    } else {
                        full.playlists.push(c);
                    }
                }
            }
        }

        if full.similar.is_empty() {
            if let Ok(sim) = self.related_artists(raw_id, 20) {
                full.similar = sim;
            }
        }

        if full.release.is_none() {
            full.release = full.studio.first().or_else(|| full.albums.first()).cloned();
        }

        if full.name.is_empty() {
            if let Some(t) = full.popular.first() {
                full.name = t
                    .artist_list
                    .iter()
                    .find(|a| a.id == format!("vk:{raw_id}"))
                    .map(|a| a.name.clone())
                    .unwrap_or_else(|| t.artists.clone());
            }
        }

        if full.name.is_empty() && full.popular.is_empty() && full.albums.is_empty() && full.studio.is_empty() {
            return Err("Не удалось загрузить профиль исполнителя VK".into());
        }

        Ok(full)
    }

    /// Загружает треки исполнителя VK (`audio.getAudiosByArtist`).
    pub fn artist_audios(&self, artist_id: &str, count: usize, offset: usize) -> Res<Vec<Track>> {
        let raw_id = raw_vk_artist_id(artist_id);
        let c = count.to_string();
        let o = offset.to_string();
        let mut last_err = None;
        for kind in [Some("top"), None, Some("main")] {
            let mut params = vec![
                ("artist_id", raw_id),
                ("count", c.as_str()),
                ("offset", o.as_str()),
            ];
            if let Some(k) = kind {
                params.push(("type", k));
            }
            match self.call::<VkList<VkAudio>>("audio.getAudiosByArtist", &params) {
                Ok(list) => {
                    let tracks: Vec<Track> = list
                        .items
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|a| !is_restricted(&a.content_restricted))
                        .map(into_track)
                        .collect();
                    if !tracks.is_empty() {
                        return Ok(tracks);
                    }
                }
                Err(e) => last_err = Some(e),
            }
        }
        match last_err {
            Some(e) => Err(e),
            None => Ok(Vec::new()),
        }
    }

    /// Загружает альбомы и синглы исполнителя VK (`audio.getAlbumsByArtist`).
    pub fn artist_albums(&self, artist_id: &str, count: usize, offset: usize) -> Res<Vec<Card>> {
        let raw_id = raw_vk_artist_id(artist_id);
        let c = count.to_string();
        let o = offset.to_string();
        let list: VkList<VkPlaylist> = self.call(
            "audio.getAlbumsByArtist",
            &[("artist_id", raw_id), ("count", c.as_str()), ("offset", o.as_str())],
        )?;
        Ok(list
            .items
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                if is_vk_album(&p) {
                    vk_album_card(&p)
                } else {
                    vk_playlist_card(&into_playlist(p))
                }
            })
            .collect())
    }

    /// Загружает похожих исполнителей VK (`audio.getRelatedArtistsById`).
    pub fn related_artists(&self, artist_id: &str, count: usize) -> Res<Vec<Card>> {
        let raw_id = raw_vk_artist_id(artist_id);
        let c = count.to_string();
        let val: serde_json::Value = self.call(
            "audio.getRelatedArtistsById",
            &[("artist_id", raw_id), ("count", c.as_str()), ("offset", "0")],
        )?;
        Ok(parse_artist_list_value(&val)
            .into_iter()
            .filter_map(|a| vk_artist_card(&a))
            .collect())
    }

    /// Ищет исполнителей VK: сначала прямой `audio.searchArtists`, затем `catalog.getAudioSearch`
    /// и запасной разбор `main_artists` из `audio.search` (`performer_only=1`).
    pub fn search_artists(&self, query: &str, count: usize) -> Res<Vec<Artist>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let c = count.max(1).to_string();
        let mut any_ok = false;
        let mut last_err = None;

        match self.call::<serde_json::Value>(
            "audio.searchArtists",
            &[("q", q), ("offset", "0"), ("count", c.as_str())],
        ) {
            Ok(val) => {
                any_ok = true;
                let artists: Vec<Artist> = parse_artist_list_value(&val)
                    .into_iter()
                    .filter_map(|a| into_vk_artist(&a))
                    .take(count)
                    .collect();
                if !artists.is_empty() {
                    return Ok(artists);
                }
            }
            Err(e) => last_err = Some(e),
        }

        match self.call::<serde_json::Value>("catalog.getAudioSearch", &[("query", q), ("need_blocks", "1")]) {
            Ok(val) => {
                any_ok = true;
                let artists: Vec<Artist> = parse_artist_list_value(&val)
                    .into_iter()
                    .filter_map(|a| into_vk_artist(&a))
                    .take(count)
                    .collect();
                if !artists.is_empty() {
                    return Ok(artists);
                }
            }
            Err(e) => last_err = Some(e),
        }

        match self.call::<VkList<VkAudio>>(
            "audio.search",
            &[("q", q), ("count", "30"), ("performer_only", "1"), ("auto_complete", "1")],
        ) {
            Ok(list) => {
                any_ok = true;
                let items = list.items.unwrap_or_default();
                let artists = extract_artists_from_audios(&items, q, count);
                if !artists.is_empty() {
                    return Ok(artists);
                }
            }
            Err(e) => last_err = Some(e),
        }

        if any_ok {
            Ok(Vec::new())
        } else {
            Err(last_err.unwrap_or_else(|| "Не удалось выполнить поиск исполнителей VK".into()))
        }
    }

    /// Ищет сырой ID исполнителя VK по имени.
    pub fn search_artist_id(&self, name: &str) -> Res<Option<String>> {
        let q = name.trim();
        if q.is_empty() {
            return Ok(None);
        }
        let artists = self.search_artists(q, 10)?;
        let q_low = q.to_lowercase();
        let q_norm = norm_artist_name(q);
        let picked = artists
            .iter()
            .find(|a| a.name.to_lowercase() == q_low)
            .or_else(|| (!q_norm.is_empty()).then(|| artists.iter().find(|a| norm_artist_name(&a.name) == q_norm)).flatten())
            .or_else(|| {
                artists.iter().find(|a| {
                    let n_low = a.name.to_lowercase();
                    let n_norm = norm_artist_name(&a.name);
                    n_low.starts_with(&q_low)
                        || n_low.contains(&q_low)
                        || (!q_norm.is_empty() && n_norm.contains(&q_norm))
                })
            })
            .or_else(|| artists.first());
        Ok(picked.map(|a| raw_vk_artist_id(&a.id).to_string()))
    }

    /// Подписывается на исполнителя VK (`audio.followArtist`).
    pub fn follow_artist(&self, artist_id: &str) -> Res<()> {
        let raw_id = raw_vk_artist_id(artist_id);
        let _: serde_json::Value = self.call("audio.followArtist", &[("artist_id", raw_id)])?;
        Ok(())
    }

    /// Отписывается от исполнителя VK (`audio.unfollowArtist`).
    pub fn unfollow_artist(&self, artist_id: &str) -> Res<()> {
        let raw_id = raw_vk_artist_id(artist_id);
        let _: serde_json::Value = self.call("audio.unfollowArtist", &[("artist_id", raw_id)])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vk_api::types::into_vk_album;

    #[test]
    fn vk_audio_preserves_artist_and_album_ids_and_guards_full_id() {
        let raw = serde_json::json!({
            "id": 456240267,
            "owner_id": -2000123456,
            "artist": "DVRST, safetypleace",
            "title": "Rays of Serenity",
            "duration": 180,
            "main_artists": [
                { "id": "4832764552647843647", "name": "DVRST", "domain": "dvrst" },
                { "id": 99887766, "name": "safetypleace" }
            ],
            "featured_artists": [
                { "id": "112233", "name": "Nia.wave" }
            ],
            "album": {
                "id": 777,
                "owner_id": -2000555,
                "access_key": "ak99",
                "title": "Rays of Serenity",
                "thumb": { "photo_600": "https://example.com/alb.jpg" }
            }
        });
        let audio: VkAudio = serde_json::from_value(raw).unwrap();
        let track = into_track(audio);
        assert_eq!(track.id, "vk:-2000123456_456240267");
        assert_eq!(track.album_id.as_deref(), Some("vk:-2000555_777_ak99"));
        assert_eq!(track.full_id(), track.id);
        assert_eq!(track.artist_list.len(), 3);
        assert_eq!(track.artist_list[0].id, "vk:4832764552647843647");
        assert_eq!(track.artist_list[1].id, "vk:99887766");
        assert_eq!(track.artist_list[2].id, "vk:112233");
    }

    #[test]
    fn parse_catalog_artist_extracts_sections_and_followed() {
        let root = serde_json::json!({
            "artists": [
                {
                    "id": "42",
                    "name": "DVRST",
                    "is_followed": true,
                    "photo": [
                        { "url": "https://example.com/s.jpg", "width": 100, "height": 100 },
                        { "url": "https://example.com/l.jpg", "width": 1000, "height": 1000 }
                    ]
                },
                {
                    "id": "99",
                    "name": "KSLV Noh",
                    "photo": [{ "url": "https://example.com/sim.jpg", "width": 400, "height": 400 }]
                }
            ],
            "audios": [
                {
                    "id": 10,
                    "owner_id": -2000,
                    "access_key": "k1",
                    "artist": "DVRST",
                    "title": "Close Eyes",
                    "duration": 132
                }
            ],
            "playlists": [
                {
                    "id": 500,
                    "owner_id": -2000,
                    "access_key": "pa",
                    "title": "Phonk Vol. 1",
                    "type": 1,
                    "year": 2024,
                    "main_artists": [{ "id": "42", "name": "DVRST" }],
                    "photo": { "photo_600": "https://example.com/alb1.jpg" }
                },
                {
                    "id": 501,
                    "owner_id": -2000,
                    "title": "Best of DVRST",
                    "album_type": "playlist"
                }
            ],
            "catalog": {
                "sections": [{
                    "blocks": [
                        { "layout": { "name": "header", "title": "Популярные треки" } },
                        { "data_type": "music_audios", "audios_ids": ["-2000_10_k1"] },
                        { "layout": { "name": "header", "title": "Альбомы" } },
                        { "data_type": "music_playlists", "playlists_ids": ["-2000_500_pa"] },
                        { "layout": { "name": "header", "title": "Плейлисты" } },
                        { "data_type": "music_playlists", "playlists_ids": ["-2000_501"] },
                        { "layout": { "name": "header", "title": "Похожие исполнители" } },
                        { "data_type": "music_artists", "artists_ids": ["42", "99"] }
                    ]
                }]
            }
        });
        let full = parse_catalog_artist("42", &root);
        assert_eq!(full.id, "vk:42");
        assert_eq!(full.name, "DVRST");
        assert_eq!(full.cover.as_deref(), Some("https://example.com/l.jpg"));
        assert_eq!(full.followed, Some(true));
        assert_eq!(full.popular.len(), 1);
        assert_eq!(full.popular[0].title, "Close Eyes");
        assert_eq!(full.studio.len(), 1);
        assert_eq!(full.studio[0].target, "vk:album:-2000:500:pa");
        assert_eq!(full.playlists.len(), 1);
        assert_eq!(full.similar.len(), 1);
        assert_eq!(full.similar[0].target, "vk:artist:99");
        assert_eq!(full.release.as_ref().map(|r| r.target.as_str()), Some("vk:album:-2000:500:pa"));
    }

    #[test]
    fn parse_playlist_value_handles_direct_and_wrapped_shapes() {
        let direct = serde_json::json!({
            "id": 7,
            "owner_id": -20001,
            "access_key": "abc",
            "title": "Single",
            "year": 2025,
            "type": 1,
            "album": { "type": "single" },
            "main_artists": [{ "id": "42", "name": "DVRST" }],
            "photo": { "photo_300": "https://example.com/300.jpg" }
        });
        let p1 = parse_playlist_value(&direct).unwrap();
        let alb = into_vk_album(&p1);
        assert_eq!(alb.id, "vk:-20001_7_abc");
        assert_eq!(alb.kind, "single");
        assert_eq!(alb.year, Some(2025));
        assert_eq!(alb.artist_list[0].id, "vk:42");
        assert_eq!(vk_album_card(&p1).target, "vk:album:-20001:7:abc");

        let wrapped = serde_json::json!({ "playlist": direct });
        let p2 = parse_playlist_value(&wrapped).unwrap();
        assert_eq!(p2.id, 7);
        assert_eq!(p2.owner_id, -20001);
    }

    #[test]
    fn extract_artists_from_audios_ranks_exact_match_and_deduplicates() {
        let raw = serde_json::json!([
            {
                "id": 1,
                "owner_id": -2000,
                "title": "Track A",
                "main_artists": [
                    { "id": "100", "name": "ONIMXRU Remix Club" },
                    { "id": "200", "name": "ONIMXRU", "domain": "onimxru" }
                ],
                "featured_artists": [
                    { "id": "300", "name": "scxrd" }
                ],
                "album": { "thumb": { "photo_300": "https://example.com/a.jpg" } }
            },
            {
                "id": 2,
                "owner_id": -2000,
                "title": "Track B",
                "main_artists": [
                    { "id": "200", "name": "ONIMXRU" }
                ],
                "featured_artists": [
                    { "id": "400", "name": "Other" }
                ]
            }
        ]);
        let audios: Vec<VkAudio> = serde_json::from_value(raw).unwrap();
        let found = extract_artists_from_audios(&audios, "ONIMXRU", 5);
        assert_eq!(found.len(), 4);
        assert_eq!(found[0].id, "vk:200");
        assert_eq!(found[0].name, "ONIMXRU");
        assert_eq!(found[0].cover.as_deref(), Some("https://example.com/a.jpg"));
        assert_eq!(found[1].id, "vk:100");
    }

    #[test]
    fn parse_artist_list_value_handles_search_artists_items() {
        let resp = serde_json::json!({
            "count": 1,
            "items": [
                {
                    "id": "555",
                    "name": "ONIMXRU",
                    "domain": "onimxru",
                    "photo": [{ "url": "https://example.com/on.jpg", "width": 600, "height": 600 }]
                }
            ]
        });
        let parsed = parse_artist_list_value(&resp);
        assert_eq!(parsed.len(), 1);
        let artist = into_vk_artist(&parsed[0]).unwrap();
        assert_eq!(artist.id, "vk:555");
        assert_eq!(artist.name, "ONIMXRU");
        assert_eq!(artist.cover.as_deref(), Some("https://example.com/on.jpg"));
    }
}
