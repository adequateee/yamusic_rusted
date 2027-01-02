//! Каталог: альбомы, исполнители, чарт, поиск, лирика, сведения о треках и подкасты.

use reqwest::Method;
use serde_json::Value;

use super::client::{now, sign, Api};
use super::types::{
    album_card, album_tracks, artist_card, cards, parse_album, parse_artist, parse_credits, parse_lrc, parse_playlist, parse_track,
    plain_text, playlist_card, release_card, results, s, search_history, str_of, Album, Artist, ArtistFull, Card, ChartTrack, Lyrics, Res, Search,
    SearchLanding, Track, TrackInfo,
};

fn collect_artist_tracks(mut fetch: impl FnMut(usize) -> Res<Value>) -> Res<Vec<Track>> {
    let mut tracks = Vec::new();
    let mut received = 0;
    let mut previous = None;
    for page in 0.. {
        let data = fetch(page)?;
        let Some(items) = data.get("tracks").and_then(Value::as_array) else { break };
        if items.is_empty() || previous.as_ref() == Some(items) {
            break;
        }
        received += items.len();
        tracks.extend(items.iter().filter_map(parse_track));
        let total = data.pointer("/pager/total").and_then(Value::as_u64);
        if total.map_or(items.len() < 100, |total| received as u64 >= total) {
            break;
        }
        previous = Some(items.clone());
    }
    Ok(tracks)
}

impl Api {
    /// Трейлер исполнителя, альбома или плейлиста: заголовок и несколько треков.
    pub fn trailer(&self, path: &str) -> Res<(String, Vec<Track>)> {
        let v = self.get_raw(&format!("/{path}/trailer"))?;
        let t = v.get("trailer").unwrap_or(&v);
        let title = t.get("title").and_then(|x| x.as_str()).unwrap_or("Трейлер").to_string();
        let tracks: Vec<Track> = t
            .get("tracks")
            .and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(parse_track).collect())
            .or_else(|| v.get("track").and_then(parse_track).map(|t| vec![t]))
            .unwrap_or_default();
        if tracks.is_empty() {
            return Err("трейлер недоступен".into());
        }
        Ok((title, tracks))
    }

    pub fn search_landing(&self) -> Res<SearchLanding> {
        let sug = self.get_raw("/search/suggestions/q2v").unwrap_or_default();
        let chart = self.get_raw("/landing/block/chart").unwrap_or_default();
        Ok(SearchLanding {
            suggestions: sug
                .get("items")
                .and_then(|i| i.as_array())
                .map(|a| a.iter().filter_map(|x| x.get("query")?.as_str().map(String::from)).collect())
                .unwrap_or_default(),
            mixes: cards(&self.get_raw("/landing/block/mixes/mixes_music")?),
            missed: cards(&self.get_raw("/landing/block/editorial/compilation/foreign").unwrap_or_default()),
            new_playlists: cards(&self.get_raw("/landing-blocks/new-playlists").unwrap_or_default()),
            chart: chart
                .pointer("/chart/tracks")
                .and_then(|t| t.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| {
                            Some(ChartTrack {
                                track: parse_track(x.get("track")?)?,
                                position: x.pointer("/chart/position").and_then(|p| p.as_u64()).unwrap_or(0) as u32,
                                progress: x.pointer("/chart/progress").and_then(|p| p.as_str()).unwrap_or("same").to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            history: search_history(&self.get_raw("/landing-blocks/history").unwrap_or_default()),
            sections: Vec::new(),
        })
    }

    /// Очистить историю поиска пользователя.
    pub fn clear_search_history(&self, uid: &str) -> Res<()> {
        let (status, text) = self.send_text(self.desktop_req(Method::GET, &format!("/users/{uid}/search-history/clear")))?;
        if status.is_success() {
            Ok(())
        } else {
            Err(format!("HTTP {status}: {}", text.chars().take(120).collect::<String>()))
        }
    }

    pub fn artist_full(&self, id: &str) -> Res<ArtistFull> {
        let info = self.get_raw(&format!("/artists/{id}/info"))?;
        let a = info.get("artist").and_then(parse_artist).ok_or("нет данных об исполнителе")?;
        let tracks = self.get_raw(&format!("/artists/{id}/tracks")).unwrap_or_default();
        let fam = self.get_raw(&format!("/artists/{id}/familiar-you/info?withWaveInfo=true&withCollectionInfo=true")).unwrap_or_default();
        let block = |b: &str| cards(&self.get_raw(&format!("/artists/{id}/blocks/{b}")).unwrap_or_default());
        // Сервер отдаёт альбомы вперемешку, у оригинала новые идут первыми (#52).
        let by_year = |mut v: Vec<Card>| {
            v.sort_by_key(|c| std::cmp::Reverse(c.year.get(..4).and_then(|y| y.parse::<u32>().ok()).unwrap_or(0)));
            v
        };
        let mut full = ArtistFull {
            id: a.id.clone(),
            name: a.name.clone(),
            cover: a.cover.clone(),
            color: a.color,
            listeners: info.pointer("/stats/lastMonthListeners").and_then(|x| x.as_u64()),
            popular: tracks.get("tracks").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(parse_track).take(5).collect()).unwrap_or_default(),
            familiar_tracks: fam.pointer("/collection/trackCount").and_then(|x| x.as_u64()).unwrap_or(0)
                + fam.pointer("/wave/trackCount").and_then(|x| x.as_u64()).unwrap_or(0),
            familiar_albums: fam.pointer("/collection/albumCount").and_then(|x| x.as_u64()).unwrap_or(0),
            studio: by_year(block("artist-studio-albums")),
            albums: by_year(block("artist-albums")),
            playlists: block("artist-playlists"),
            compilations: block("artist-compilations"),
            similar: block("similar-artists"),
            release: self.get_raw(&format!("/artists/{id}/blocks/artist-release")).ok().and_then(|v| release_card(&v)),
            followed: None,
        };
        let missing_tracks = crate::data::overrides::artist_insertion_track_ids(id, &full.popular);
        let fetched_tracks: std::collections::HashMap<String, Track> = if missing_tracks.is_empty() {
            Default::default()
        } else {
            self.tracks(&missing_tracks)
                .unwrap_or_default()
                .into_iter()
                .map(|t| (t.id.clone(), t))
                .collect()
        };
        let missing_albums = crate::data::overrides::artist_insertion_album_ids(id, &full);
        let fetched_albums: std::collections::HashMap<String, Album> = if missing_albums.is_empty() {
            Default::default()
        } else {
            self.get("/albums", &[("album-ids", &missing_albums.join(","))])
                .ok()
                .and_then(|v| v.as_array().cloned())
                .into_iter()
                .flatten()
                .filter_map(|item| parse_album(&item))
                .map(|a| (a.id.clone(), a))
                .collect()
        };
        crate::data::overrides::apply_artist_insertions(id, &mut full, &fetched_tracks, &fetched_albums);
        Ok(full)
    }

    /// Всё содержимое блока лендинга: первая страница, 100 карточек.
    pub fn block_entities(&self, id: &str) -> Res<Vec<Card>> {
        Ok(cards(&self.get_raw(&format!("/landing/block/{id}/entities?page=0&pageSize=100"))?))
    }

    /// Подкатегория подкастов (`/non-music/category/<id>/albums`): название и подкасты.
    pub fn nonmusic_category(&self, id: &str) -> Res<(String, Vec<Card>)> {
        let v = self.get_raw(&format!("/non-music/category/{id}/albums"))?;
        let ids: Vec<String> = v.get("albums").and_then(|a| a.as_array()).into_iter().flatten().filter_map(|x| s(Some(x))).collect();
        let mut cards = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(100) {
            let v = self.get("/albums", &[("album-ids", &chunk.join(","))])?;
            cards.extend(v.as_array().into_iter().flatten().filter_map(parse_album).map(|a| album_card(&a)));
        }
        Ok((str_of(&v, "title"), cards))
    }

    /// «Моя полка» (`/collection/shelf` оригинала): недавно прослушанное и отложенное.
    pub fn bookshelf(&self) -> Res<Vec<(String, Vec<Card>)>> {
        ["recently-played", "liked"]
            .iter()
            .map(|part| {
                let v = self.get_raw(&format!("/non-music/bookshelf/{part}"))?;
                let cards = v
                    .get("entities")
                    .and_then(|e| e.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|e| parse_album(e.get("album")?))
                    .map(|a| album_card(&a))
                    .collect();
                Ok((str_of(&v, "title"), cards))
            })
            .collect()
    }

    /// «Новые выпуски» с полки: выпуски из блоков `non-music/new-episodes`.
    pub fn new_episodes(&self) -> Res<(String, Vec<Track>)> {
        let v = self.get_raw("/non-music/new-episodes")?;
        let tracks = v
            .get("blocks")
            .and_then(|b| b.as_array())
            .into_iter()
            .flatten()
            .filter_map(|b| b.get("entities")?.as_array())
            .flatten()
            .filter_map(|e| parse_track(e.get("track")?))
            .collect();
        Ok((str_of(&v, "title"), tracks))
    }

    /// Подборка (`/tag/autumn`): название тега и его плейлисты.
    pub fn tag_playlists(&self, id: &str) -> Res<(String, Vec<Card>)> {
        let v = self.get_raw(&format!("/tags/{id}/playlist-ids"))?;
        let title = v.pointer("/tag/name").and_then(|t| t.as_str()).unwrap_or("").to_string();
        let ids: Vec<String> = v
            .get("ids")
            .and_then(|i| i.as_array())
            .into_iter()
            .flatten()
            .filter_map(|x| Some(format!("{}:{}", s(x.get("uid"))?, s(x.get("kind"))?)))
            .collect();
        if ids.is_empty() {
            return Ok((title, Vec::new()));
        }
        let v = self.get_raw(&format!("/playlists?resumeStream=false&playlistIds={}", ids.join(",")))?;
        let cards = v
            .get("playlists")
            .and_then(|p| p.as_array())
            .into_iter()
            .flatten()
            .filter_map(|x| Some(Card { likes: x.get("likesCount").and_then(|l| l.as_u64()), ..playlist_card(&parse_playlist(x)?) }))
            .collect();
        Ok((title, cards))
    }

    /// Пост (`/post/ID`, FeedPromoPage оригинала): заголовок, описание и его плейлисты, альбомы или исполнители.
    pub fn promotion(&self, id: &str) -> Res<(String, String, Vec<Card>)> {
        let v = self.get_raw(&format!("/feed/promotions/{id}"))?;
        let kind = str_of(&v, "promotionType");
        let items = v.get(&kind).and_then(Value::as_array).cloned().unwrap_or_default();
        let cards = items.iter().filter_map(|item| promotion_card(&kind, item)).collect();
        Ok((str_of(&v, "title"), str_of(&v, "description"), cards))
    }
    /// Все альбомы исполнителя: discography-albums, direct-albums или also-albums.
    pub fn artist_albums(&self, id: &str, path: &str) -> Res<Vec<Card>> {
        let v = self.get_raw(&format!("/artists/{id}/{path}?page=0&page-size=200&sort-by=year"))?;
        let mut cards: Vec<Card> = v
            .get("albums")
            .and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(parse_album).map(|a| album_card(&a)).collect())
            .unwrap_or_default();
        if matches!(path, "direct-albums" | "discography-albums") {
            crate::data::overrides::merge_artist_albums(id, &mut cards);
        }
        Ok(cards)
    }

    pub fn label_albums(&self, id: &str, limit: usize, by_popularity: bool) -> Res<Vec<Card>> {
        let page_size = limit.to_string();
        let sort = if by_popularity { "rating" } else { "year" };
        let v = self.get(&format!("/labels/{id}/albums"), &[("page", "0"), ("pageSize", &page_size), ("sortBy", sort), ("sortOrder", "desc")])?;
        Ok(v.get("albums").and_then(Value::as_array).into_iter().flatten().filter_map(parse_album).map(|a| album_card(&a)).collect())
    }

    pub fn label_artists(&self, id: &str, limit: usize) -> Res<Vec<Card>> {
        let page_size = limit.to_string();
        let v = self.get(&format!("/labels/{id}/artists"), &[("page", "0"), ("pageSize", &page_size)])?;
        Ok(v.get("artists").and_then(Value::as_array).into_iter().flatten().filter_map(parse_artist).map(|a| artist_card(&a)).collect())
    }

    pub fn similar_artists(&self, id: &str) -> Res<Vec<Card>> {
        let v = self.get_raw(&format!("/artists/{id}/similar"))?;
        Ok(v.get("similarArtists")
            .and_then(|a| a.as_array())
            .map(|a| a.iter().filter_map(parse_artist).map(|a| artist_card(&a)).collect())
            .unwrap_or_default())
    }

    /// Похожие треки, как в блоке под плеером телефона.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn similar_tracks(&self, track_id: &str) -> Res<Vec<Track>> {
        let v = self.get(&format!("/tracks/{track_id}/similar"), &[])?;
        Ok(v.get("similarTracks").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(parse_track).collect()).unwrap_or_default())
    }

    /// Исполнитель и сколько человек слушали его за месяц.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn artist_brief(&self, id: &str) -> Res<(Artist, Option<u64>)> {
        let info = self.get_raw(&format!("/artists/{id}/brief-info"))?;
        let a = info.get("artist").and_then(parse_artist).ok_or("нет данных об исполнителе")?;
        Ok((a, info.pointer("/stats/lastMonthListeners").and_then(|x| x.as_u64())))
    }

    pub fn tracks(&self, ids: &[String]) -> Res<Vec<Track>> {
        let mut out = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(250) {
            let v = self.send(self.req(Method::POST, "/tracks").form(&[("track-ids", chunk.join(","))]))?;
            if let Some(a) = v.as_array() {
                out.extend(a.iter().filter_map(parse_track));
            }
        }
        Ok(out)
    }

    pub fn search(&self, text: &str, kind: &str) -> Res<Search> {
        let v = self.get("/search", &[("text", text), ("type", kind), ("page", "0"), ("nocorrect", "false")])?;
        let mut res = parse_search(&v);
        let need_covers = crate::data::overrides::merge_search(text, kind, &mut res);
        for aid in need_covers {
            if let Ok(info) = self.get_raw(&format!("/artists/{aid}/info")) {
                if let Some(fetched_artist) = info.get("artist").and_then(parse_artist) {
                    if let Some(slot) = res.artists.iter_mut().find(|a| a.id == aid) {
                        if fetched_artist.cover.is_some() {
                            slot.cover = fetched_artist.cover;
                        }
                        if slot.color.is_none() {
                            slot.color = fetched_artist.color;
                        }
                    }
                }
            }
        }
        Ok(res)
    }

    /// «Знакомое вам» у исполнителя: сначала треки из коллекции, потом слышанные в Моей волне.
    pub fn artist_familiar(&self, id: &str) -> Res<Vec<Track>> {
        let v = self.get_raw(&format!("/artists/{id}/familiar-you?waveTracksLimit=100&collectionTracksLimit=100&collectionAlbumsLimit=20"))?;
        let mut seen = std::collections::HashSet::new();
        let tracks = ["/collection/tracks", "/wave/tracks"]
            .iter()
            .filter_map(|p| v.pointer(p).and_then(|t| t.as_array()))
            .flatten()
            .filter_map(|x| parse_track(x.get("track").unwrap_or(x)))
            .filter(|t| seen.insert(t.id.clone()))
            .collect();
        Ok(tracks)
    }

    pub fn artist_tracks(&self, id: &str) -> Res<Vec<Track>> {
        let mut tracks = collect_artist_tracks(|page| self.get_raw(&format!("/artists/{id}/tracks?page={page}&page-size=100")))?;
        crate::data::overrides::merge_artist_tracks(id, &mut tracks);
        Ok(tracks)
    }

    pub fn album(&self, id: &str) -> Res<(Album, Vec<Track>)> {
        let hydrate = |existing: &[Track]| -> std::collections::HashMap<String, Track> {
            let missing = crate::data::overrides::album_hydration_ids(id, existing);
            if missing.is_empty() {
                return Default::default();
            }
            self.tracks(&missing)
                .unwrap_or_default()
                .into_iter()
                .map(|t| (t.id.clone(), t))
                .collect()
        };
        let v = match self.get(&format!("/albums/{id}/with-tracks"), &[]) {
            Ok(v) => v,
            Err(e) => {
                let fetched = hydrate(&[]);
                return crate::data::overrides::build_override_album(id, &fetched).ok_or(e);
            }
        };
        let Some(mut album) = parse_album(&v) else {
            let fetched = hydrate(&[]);
            return crate::data::overrides::build_override_album(id, &fetched)
                .ok_or_else(|| "нет данных об альбоме".into());
        };
        let mut tracks = album_tracks(&v);
        let fetched = hydrate(&tracks);
        crate::data::overrides::merge_album_tracks(id, &mut album, &mut tracks, &fetched);
        Ok((album, tracks))
    }

    pub fn lyrics(&self, track_id: &str) -> Res<Lyrics> {
        let mut out = Lyrics::default();
        for format in ["LRC", "TEXT"] {
            let ts = now().as_secs().to_string();
            let sg = sign(&format!("{track_id}{ts}"))?;
            let v = match self.get(&format!("/tracks/{track_id}/lyrics"), &[("format", format), ("timeStamp", &ts), ("sign", &sg)]) {
                Ok(v) => v,
                // Синхронного текста нет у многих треков — тогда берётся обычный.
                Err(_) if format == "LRC" => continue,
                // 404 — у трека нет текста вообще: это не ошибка, показываем пустой.
                Err(e) if e.starts_with("HTTP 404") => return Ok(out),
                Err(e) => return Err(e),
            };
            let url = v.get("downloadUrl").and_then(|u| u.as_str()).ok_or("нет ссылки на текст")?;
            let (status, text) = self.send_text(self.http.get(url))?;
            if !status.is_success() {
                return Err(format!("текст: HTTP {status}"));
            }
            out.writers = v
                .get("writers")
                .and_then(|w| w.as_array())
                .map(|w| w.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            out.source = v.pointer("/major/prettyName").and_then(|m| m.as_str()).unwrap_or("").to_string();
            if format == "LRC" {
                out.synced = parse_lrc(&text);
                if !out.synced.is_empty() {
                    return Ok(out);
                }
            } else {
                out.text = text.lines().map(|l| l.trim_end().to_string()).collect();
            }
        }
        Ok(out)
    }

    /// Участники записи для окна «О треке».
    pub fn track_credits(&self, id: &str) -> Res<Vec<(String, String)>> {
        Ok(parse_credits(&self.get(&format!("/tracks/{id}/credits"), &[])?))
    }

    /// `tracks/{id}:{albumId}/full-info`: описание и альбом выпуска или главы.
    pub fn track_full_info(&self, id: &str, album: Option<&str>) -> Res<TrackInfo> {
        let path = match album {
            Some(a) => format!("/tracks/{id}:{a}/full-info"),
            None => format!("/tracks/{id}/full-info"),
        };
        let v = self.get(&path, &[])?;
        let t = v.get("track").unwrap_or(&v);
        let album = t.pointer("/albums/0");
        Ok(TrackInfo {
            short_description: str_of(t, "shortDescription"),
            album_id: album.and_then(|a| s(a.get("id"))),
            album_title: album.map(|a| str_of(a, "title")).unwrap_or_default(),
        })
    }

    /// Описание выпуска (`tracks/{id}/supplement`), текстом.
    pub fn track_supplement(&self, id: &str) -> Res<String> {
        let v = self.get(&format!("/tracks/{id}/supplement"), &[])?;
        Ok(plain_text(&str_of(&v, "description")))
    }
}

fn parse_search(v: &Value) -> Search {
    Search {
        tracks: results(v, "tracks", parse_track),
        artists: results(v, "artists", parse_artist),
        albums: results(v, "albums", parse_album),
        playlists: results(v, "playlists", parse_playlist),
        podcasts: results(v, "podcasts", parse_album),
        podcast_episodes: results(v, "podcast_episodes", parse_track),
    }
}

/// Карточка из списка поста: `{"playlist": …}`, `{"album": …}` или `{"artist": …}`.
/// Десктопному клиенту элементы приходят без обёртки `{"album": …}`, мобильному — с ней.
fn promotion_card(kind: &str, item: &Value) -> Option<Card> {
    match kind {
        "playlists" => Some(playlist_card(&parse_playlist(item.get("playlist").unwrap_or(item))?)),
        "albums" => Some(album_card(&parse_album(item.get("album").unwrap_or(item))?)),
        _ => Some(artist_card(&parse_artist(item.get("artist").unwrap_or(item))?)),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_catalog_keeps_server_order_beyond_ten_pages() {
        let tracks = collect_artist_tracks(|page| {
            let first = page * 100;
            let tracks: Vec<_> = (first..(first + 100).min(1002))
                .map(|i| serde_json::json!({"id": 2000 - i, "title": "Track"}))
                .collect();
            Ok(serde_json::json!({"tracks": tracks, "pager": {"total": 1002}}))
        })
        .unwrap();
        assert_eq!(tracks.len(), 1002);
        assert!(tracks.iter().enumerate().all(|(i, t)| t.id == (2000 - i).to_string()));
    }

    #[test]
    fn promotion_items_with_and_without_wrapper() {
        let album = serde_json::json!({"id": 45032928, "title": "HYPNOTIZE", "artists": [{"id": 8735506, "name": "Fobos Hailey"}]});
        let flat = promotion_card("albums", &album).unwrap();
        let wrapped = promotion_card("albums", &serde_json::json!({"album": album})).unwrap();
        assert_eq!((flat.title.as_str(), wrapped.title.as_str()), ("HYPNOTIZE", "HYPNOTIZE"));
    }

    #[test]
    fn search_parses_podcasts_and_episodes() {
        let v = serde_json::json!({
            "podcasts": {"results": [{"id": 10, "title": "Подкаст", "type": "podcast"}]},
            "podcast_episodes": {"results": [{"id": 20, "title": "Выпуск", "type": "podcast-episode", "albums": [{"id": 10, "title": "Подкаст"}]}]},
        });
        let r = parse_search(&v);
        assert_eq!(r.podcasts.len(), 1);
        assert_eq!((r.podcasts[0].id.as_str(), r.podcasts[0].kind.as_str()), ("10", "podcast"));
        assert_eq!(r.podcast_episodes.len(), 1);
        assert_eq!((r.podcast_episodes[0].id.as_str(), r.podcast_episodes[0].album_title.as_str()), ("20", "Подкаст"));
    }
}
