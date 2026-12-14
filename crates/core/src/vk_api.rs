//! Клиент VK Music API (`api.vk.ru`) + стриминг MP3 и HLS (`.m3u8` с AES-128 и MPEG-TS).

use std::sync::Arc;
use std::time::Duration;

use aes::Aes128;
use cbc::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use reqwest::blocking::Client;
use serde::Deserialize;

use crate::api::{Card, ExploreSection, Lyrics, Named, Playlist, SyncLine, Track};
use crate::audio::stream::Buf;
use crate::vk_auth::VK_ANDROID_UA;

const VK_WEB_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

const VK_API_BASE: &str = "https://api.vk.ru/method/";
const VK_API_V: &str = "5.131";

type Res<T> = Result<T, String>;

#[derive(Clone)]
pub struct VkApi {
    http: Client,
    token: String,
    is_web: bool,
    pub uid: String,
}

#[derive(Clone, Debug)]
pub struct VkUser {
    pub uid: String,
    pub name: String,
    pub avatar: Option<String>,
}

#[derive(Deserialize)]
struct VkResp<T> {
    response: Option<T>,
    error: Option<VkApiErr>,
}

#[derive(Deserialize)]
struct VkApiErr {
    error_code: Option<i32>,
    error_msg: Option<String>,
}

#[derive(Deserialize)]
struct VkList<T> {
    count: Option<u64>,
    items: Option<Vec<T>>,
}

#[derive(Deserialize)]
struct VkArtistObj {
    name: Option<String>,
}

#[derive(Deserialize)]
struct VkAudio {
    id: i64,
    owner_id: i64,
    artist: Option<String>,
    title: Option<String>,
    duration: Option<u64>,
    url: Option<String>,
    lyrics_id: Option<i64>,
    has_lyrics: Option<bool>,
    access_key: Option<String>,
    content_restricted: Option<serde_json::Value>,
    #[serde(rename = "is_explicit")]
    is_explicit: Option<bool>,
    main_artists: Option<Vec<VkArtistObj>>,
    featured_artists: Option<Vec<VkArtistObj>>,
    thumb: Option<VkThumb>,
    album: Option<VkAudioAlbum>,
}

#[derive(Deserialize)]
struct VkAudioAlbum {
    title: Option<String>,
    thumb: Option<VkThumb>,
}

#[derive(Deserialize)]
struct VkThumb {
    photo_300: Option<String>,
    photo_600: Option<String>,
    photo_270: Option<String>,
    photo_135: Option<String>,
}

impl VkThumb {
    fn best(&self) -> Option<String> {
        self.photo_600
            .as_ref()
            .or(self.photo_300.as_ref())
            .or(self.photo_270.as_ref())
            .or(self.photo_135.as_ref())
            .cloned()
    }
}

#[derive(Deserialize)]
struct VkPlaylist {
    id: i64,
    owner_id: i64,
    title: Option<String>,
    description: Option<String>,
    count: Option<u64>,
    access_key: Option<String>,
    photo: Option<VkThumb>,
    thumbs: Option<Vec<VkThumb>>,
}

#[derive(Deserialize)]
struct VkUserObj {
    id: i64,
    first_name: Option<String>,
    last_name: Option<String>,
    photo_100: Option<String>,
    photo_200: Option<String>,
}

#[derive(Deserialize)]
struct VkLyricsLine {
    begin: Option<f32>,
    end: Option<f32>,
    line: Option<String>,
}

#[derive(Deserialize)]
struct VkLyricsData {
    text: Option<Vec<String>>,
    timestamps: Option<Vec<VkLyricsLine>>,
}

#[derive(Deserialize)]
struct VkLyrics {
    text: Option<String>,
    credits: Option<String>,
    lyrics: Option<VkLyricsData>,
}

impl VkApi {
    pub fn new(token: &str, client_kind: &str, uid: &str) -> Self {
        let tok = token.trim();
        let is_web = client_kind == "web";
        let ua = if is_web { VK_WEB_UA } else { VK_ANDROID_UA };
        let http = Client::builder()
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(ua)
            .gzip(true)
            .build()
            .expect("vk http client");
        VkApi { http, token: tok.to_string(), is_web, uid: uid.to_string() }
    }

    pub fn uid(&self) -> &str {
        &self.uid
    }

    pub fn user_info(&self) -> Res<VkUser> {
        let users: Vec<VkUserObj> = self.call("users.get", &[("fields", "photo_100,photo_200")])?;
        let u = users.into_iter().next().ok_or_else(|| "пустой профиль VK".to_string())?;
        let name = format!(
            "{} {}",
            u.first_name.as_deref().unwrap_or(""),
            u.last_name.as_deref().unwrap_or("")
        )
        .trim()
        .to_string();
        Ok(VkUser {
            uid: u.id.to_string(),
            name: if name.is_empty() { format!("id{}", u.id) } else { name },
            avatar: u.photo_200.or(u.photo_100),
        })
    }

    pub fn my_audios(&self, count: usize, offset: usize) -> Res<Vec<Track>> {
        let c = count.to_string();
        let o = offset.to_string();
        let mut params = vec![("count", c.as_str()), ("offset", o.as_str())];
        if !self.uid.is_empty() {
            params.push(("owner_id", self.uid.as_str()));
        }
        let list: VkList<VkAudio> = self.call("audio.get", &params)?;
        Ok(list.items.unwrap_or_default().into_iter().map(into_track).collect())
    }

    /// Первые `limit` аудиозаписей и точное общее число треков по `response.count`.
    pub fn my_audios_preview(&self, limit: usize) -> Res<(u64, Vec<Track>)> {
        let c = limit.max(1).to_string();
        let mut params = vec![("count", c.as_str()), ("offset", "0")];
        if !self.uid.is_empty() {
            params.push(("owner_id", self.uid.as_str()));
        }
        let list: VkList<VkAudio> = self.call("audio.get", &params)?;
        let items: Vec<Track> = list.items.unwrap_or_default().into_iter().map(into_track).collect();
        let total = list.count.unwrap_or(items.len() as u64);
        Ok((total, items))
    }

    /// Постранично загружает все сохранённые аудиозаписи пользователя.
    pub fn my_audios_all(&self) -> Res<Vec<Track>> {
        let mut all = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut offset = 0usize;
        for _ in 0..20 {
            let c = "500";
            let o = offset.to_string();
            let mut params = vec![("count", c), ("offset", o.as_str())];
            if !self.uid.is_empty() {
                params.push(("owner_id", self.uid.as_str()));
            }
            let list: VkList<VkAudio> = self.call("audio.get", &params)?;
            let total = list.count.map(|v| v as usize);
            let items = list.items.unwrap_or_default();
            if items.is_empty() {
                break;
            }
            let fetched = items.len();
            let mut added = 0usize;
            for item in items {
                let t = into_track(item);
                if seen.insert(t.id.clone()) {
                    all.push(t);
                    added += 1;
                }
            }
            offset += fetched;
            if added == 0 || total.is_some_and(|tot| offset >= tot) {
                break;
            }
        }
        Ok(all)
    }

    /// Постранично загружает все плейлисты пользователя (`audio.getPlaylists`).
    pub fn playlists_all(&self) -> Res<Vec<Playlist>> {
        let uid = if self.uid.is_empty() {
            self.user_info()?.uid
        } else {
            self.uid.clone()
        };
        let mut all = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut offset = 0usize;
        for _ in 0..20 {
            let o = offset.to_string();
            let list: VkList<VkPlaylist> = self.call(
                "audio.getPlaylists",
                &[("owner_id", uid.as_str()), ("count", "100"), ("offset", o.as_str())],
            )?;
            let total = list.count.map(|v| v as usize);
            let items = list.items.unwrap_or_default();
            if items.is_empty() {
                break;
            }
            let fetched = items.len();
            let mut added = 0usize;
            for item in items {
                let p = into_playlist(item);
                if seen.insert((p.uid.clone(), p.kind.clone())) {
                    all.push(p);
                    added += 1;
                }
            }
            offset += fetched;
            if added == 0 || total.is_some_and(|tot| offset >= tot) {
                break;
            }
        }
        Ok(all)
    }

    pub fn playlist_info(&self, owner_id: &str, playlist_id: &str, access_key: Option<&str>) -> Res<Playlist> {
        let mut params = vec![
            ("owner_id", owner_id),
            ("playlist_id", playlist_id),
            ("extended", "1"),
        ];
        if let Some(ak) = access_key.filter(|s| !s.is_empty()) {
            params.push(("access_key", ak));
        }
        let pl: VkPlaylist = self.call("audio.getPlaylistById", &params)?;
        Ok(into_playlist(pl))
    }

    pub fn playlist_tracks(&self, owner_id: &str, album_id: &str, access_key: Option<&str>) -> Res<Vec<Track>> {
        let mut all = Vec::new();
        let mut offset = 0usize;
        for _ in 0..20 {
            let o = offset.to_string();
            let mut params = vec![
                ("owner_id", owner_id),
                ("album_id", album_id),
                ("count", "500"),
                ("offset", o.as_str()),
            ];
            if let Some(ak) = access_key.filter(|s| !s.is_empty()) {
                params.push(("access_key", ak));
            }
            let list: VkList<VkAudio> = self.call("audio.get", &params)?;
            let total = list.count.map(|v| v as usize);
            let items = list.items.unwrap_or_default();
            if items.is_empty() {
                break;
            }
            let fetched = items.len();
            all.extend(items.into_iter().map(into_track));
            offset += fetched;
            if total.is_some_and(|tot| offset >= tot) {
                break;
            }
        }
        Ok(all)
    }

    pub fn search_audios(&self, query: &str, count: usize) -> Res<Vec<Track>> {
        let c = count.to_string();
        let primary_err = match self.call::<VkList<VkAudio>>(
            "audio.search",
            &[("q", query), ("count", c.as_str()), ("auto_complete", "1")],
        ) {
            Ok(list) => {
                let tracks: Vec<Track> = list.items.unwrap_or_default().into_iter().map(into_track).collect();
                if !tracks.is_empty() {
                    return Ok(tracks);
                }
                None
            }
            Err(e) => Some(e),
        };
        #[derive(Deserialize)]
        struct CatalogSearchResp {
            audios: Option<Vec<VkAudio>>,
        }
        match self.call::<CatalogSearchResp>("catalog.getAudioSearch", &[("query", query), ("need_blocks", "1")]) {
            Ok(cat) => Ok(cat.audios.unwrap_or_default().into_iter().map(into_track).collect()),
            Err(e2) => match primary_err {
                None => Ok(Vec::new()),
                Some(e1) => {
                    if e2.contains("Токен VK истёк") || e2.contains("VK (5):") {
                        Err(e2)
                    } else {
                        Err(e1)
                    }
                }
            },
        }
    }

    pub fn search_playlists(&self, query: &str, count: usize) -> Res<Vec<Playlist>> {
        let c = count.to_string();
        let list: VkList<VkPlaylist> =
            self.call("audio.searchPlaylists", &[("q", query), ("count", c.as_str())])?;
        Ok(list.items.unwrap_or_default().into_iter().map(into_playlist).collect())
    }

    pub fn recommendations(&self, count: usize) -> Res<Vec<Track>> {
        self.recommendations_page(count, 0)
    }

    pub fn recommendations_page(&self, count: usize, offset: usize) -> Res<Vec<Track>> {
        let c = count.to_string();
        let off = offset.to_string();
        let list: VkList<VkAudio> = self.call(
            "audio.getRecommendations",
            &[("count", c.as_str()), ("offset", off.as_str()), ("shuffle", "1")],
        )?;
        Ok(list
            .items
            .unwrap_or_default()
            .into_iter()
            .filter(|a| !is_restricted(&a.content_restricted))
            .map(into_track)
            .collect())
    }

    /// «VK Микс» — аналог «Моей волны» в VK Music; при сбое метода падает на `audio.getRecommendations`.
    pub fn stream_mix_page(&self, count: usize, offset: usize) -> Res<Vec<Track>> {
        let c = count.to_string();
        if offset == 0 {
            if let Ok(val) = self.call::<serde_json::Value>(
                "audio.getStreamMixAudios",
                &[("mix_id", "common"), ("count", c.as_str())],
            ) {
                let arr = val
                    .as_array()
                    .or_else(|| val.get("items").and_then(|v| v.as_array()))
                    .cloned()
                    .unwrap_or_default();
                let tracks: Vec<Track> = arr
                    .into_iter()
                    .filter_map(|v| serde_json::from_value::<VkAudio>(v).ok())
                    .filter(|a| !is_restricted(&a.content_restricted))
                    .map(into_track)
                    .collect();
                if !tracks.is_empty() {
                    return Ok(tracks);
                }
            }
        }
        self.recommendations_page(count, offset)
    }

    /// Секции «Обзора» VK Музыки для стартового экрана поиска: `catalog.getAudio` + `catalog.getSection`,
    /// с запасным вариантом через рекомендации и подборки плейлистов.
    pub fn explore_sections(&self) -> Res<Vec<ExploreSection>> {
        if let Some(sections) = self.fetch_catalog_explore() {
            if !sections.is_empty() {
                return Ok(sections);
            }
        }
        let mut out = Vec::new();
        if let Ok(tracks) = self.recommendations(12) {
            if !tracks.is_empty() {
                out.push(ExploreSection { title: "Сегодня в плеере".into(), tracks, cards: Vec::new() });
            }
        }
        for (title, query) in [
            ("Чарт и популярное", "Чарт"),
            ("Новинки", "Новинки"),
            ("Подборки под настроение", "настроение"),
        ] {
            if let Ok(pls) = self.search_playlists(query, 12) {
                let cards: Vec<Card> = pls.iter().map(vk_playlist_card).collect();
                if !cards.is_empty() {
                    out.push(ExploreSection { title: title.into(), cards, tracks: Vec::new() });
                }
            }
        }
        Ok(out)
    }

    fn fetch_catalog_explore(&self) -> Option<Vec<ExploreSection>> {
        let mut params = vec![("need_blocks", "1")];
        if !self.uid.is_empty() {
            params.push(("owner_id", self.uid.as_str()));
        }
        let root: serde_json::Value = self.call("catalog.getAudio", &params).ok()?;
        let sections = root.get("catalog")?.get("sections")?.as_array()?;
        // Ищем вкладку «Обзор» / «Главная» (в VK URL обычно содержит `section=explore`).
        let picked = sections
            .iter()
            .find(|s| {
                let url = s.get("url").and_then(|v| v.as_str()).unwrap_or("");
                let title = s.get("title").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                url.contains("explore") || title == "обзор" || title == "главная" || title == "рекомендации"
            })
            .or_else(|| sections.get(1))
            .or_else(|| sections.first())?;
        let has_blocks = picked.get("blocks").and_then(|b| b.as_array()).is_some_and(|b| !b.is_empty());
        if has_blocks {
            let parsed = parse_catalog_sections(&root, picked);
            if !parsed.is_empty() {
                return Some(parsed);
            }
        }
        let section_id = picked.get("id").and_then(|v| v.as_str())?;
        let sec_resp: serde_json::Value = self
            .call("catalog.getSection", &[("section_id", section_id), ("need_blocks", "1")])
            .ok()?;
        let sec = sec_resp.get("section")?;
        let parsed = parse_catalog_sections(&sec_resp, sec);
        (!parsed.is_empty()).then_some(parsed)
    }

    pub fn track_by_id(&self, track_id: &str) -> Res<Track> {
        let raw = parse_vk_track_id(track_id)?;
        let list: Vec<VkAudio> = self.call("audio.getById", &[("audios", raw.as_str())])?;
        list.into_iter()
            .next()
            .map(into_track)
            .ok_or_else(|| "трек VK не найден".to_string())
    }

    pub fn lyrics(&self, track_id: &str) -> Res<Lyrics> {
        let raw = parse_vk_track_id(track_id)?;
        let raw_no_ak = raw.split('_').take(2).collect::<Vec<_>>().join("_");
        if let Ok(l) = self.call::<VkLyrics>("audio.getLyrics", &[("audio_id", raw_no_ak.as_str())]) {
            let parsed = parse_vk_lyrics(l);
            if !parsed.synced.is_empty() || !parsed.text.is_empty() {
                return Ok(parsed);
            }
        }
        let list: Vec<VkAudio> = self.call("audio.getById", &[("audios", raw.as_str())])?;
        let Some(lid) = list.first().and_then(|a| a.lyrics_id) else {
            return Ok(Lyrics::default());
        };
        let l: VkLyrics = self.call("audio.getLyrics", &[("lyrics_id", &lid.to_string())])?;
        Ok(parse_vk_lyrics(l))
    }

    pub fn add_audio(&self, track_id: &str) -> Res<()> {
        let (owner, id, ak) = split_vk_track_id(track_id)?;
        let mut params = vec![("audio_id", id.as_str()), ("owner_id", owner.as_str())];
        if let Some(ref k) = ak {
            params.push(("access_key", k.as_str()));
        }
        let _: serde_json::Value = self.call("audio.add", &params)?;
        Ok(())
    }

    pub fn delete_audio(&self, track_id: &str) -> Res<()> {
        let (owner, id, _) = split_vk_track_id(track_id)?;
        let _: serde_json::Value =
            self.call("audio.delete", &[("audio_id", id.as_str()), ("owner_id", owner.as_str())])?;
        Ok(())
    }

    /// Добавляет один или несколько VK-треков в плейлист VK (`audio.addToPlaylist`).
    pub fn add_to_playlist(&self, owner_id: &str, playlist_id: &str, track_ids: &[String]) -> Res<()> {
        let owner = owner_id.strip_prefix("vk_").unwrap_or(owner_id);
        let pid = playlist_id.split(':').next().unwrap_or(playlist_id);
        let mut pairs = Vec::with_capacity(track_ids.len());
        for tid in track_ids {
            let (o, a, _) = split_vk_track_id(tid)?;
            pairs.push(format!("{o}_{a}"));
        }
        if pairs.is_empty() {
            return Ok(());
        }
        let audio_ids = pairs.join(",");
        let _: serde_json::Value = self.call(
            "audio.addToPlaylist",
            &[("owner_id", owner), ("playlist_id", pid), ("audio_ids", audio_ids.as_str())],
        )?;
        Ok(())
    }

    /// Создаёт новый плейлист VK (`audio.createPlaylist`).
    pub fn create_playlist(&self, title: &str) -> Res<Playlist> {
        let uid = if self.uid.is_empty() {
            self.user_info()?.uid
        } else {
            self.uid.clone()
        };
        let pl: VkPlaylist = self.call(
            "audio.createPlaylist",
            &[("owner_id", uid.as_str()), ("title", title)],
        )?;
        Ok(into_playlist(pl))
    }

    /// Запрашивает свежую ссылку воспроизведения (MP3 или HLS `.m3u8`).
    pub fn track_url(&self, track_id: &str) -> Res<String> {
        let raw = parse_vk_track_id(track_id)?;
        let audios: Vec<VkAudio> = self.call("audio.getById", &[("audios", raw.as_str())])?;
        let restricted = audios.iter().any(|a| is_restricted(&a.content_restricted));
        audios
            .into_iter()
            .find_map(|a| a.url.filter(|u| !u.is_empty()))
            .ok_or_else(|| {
                if restricted {
                    "Трек недоступен в VK (ограничение правообладателя или подписки)".to_string()
                } else {
                    "VK не выдал ссылку на аудио (возможно, трек изъят или нужна повторная авторизация)".to_string()
                }
            })
    }

    /// Скачивает VK-трек (прямой MP3 или расшифрованный HLS/AAC поток) в файл `path`.
    pub fn download_to(&self, track_id: &str, path: &std::path::Path, stop: &std::sync::atomic::AtomicBool) -> Res<u64> {
        use std::io::{Read as _, Write as _};
        use std::sync::atomic::Ordering;
        if stop.load(Ordering::Relaxed) {
            return Err(crate::api::STOPPED.into());
        }
        let url = self.track_url(track_id)?;
        let mut file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        if url.contains(".m3u8") {
            let mut sink = FileHlsSink { file: &mut file, stop, written: 0 };
            stream_hls_to(&self.http, &url, &mut sink)?;
            if stop.load(Ordering::Relaxed) {
                return Err(crate::api::STOPPED.into());
            }
            let written = sink.written;
            file.sync_all().map_err(|e| e.to_string())?;
            return Ok(written);
        }
        let mut resp = self
            .http
            .get(&url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .timeout(Duration::from_secs(600))
            .send()
            .map_err(|e| format!("VK аудио: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("VK аудио: HTTP {}", resp.status()));
        }
        let expected = resp.content_length();
        let mut buf = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(crate::api::STOPPED.into());
            }
            let n = resp.read(&mut buf).map_err(|e| format!("VK аудио: {e}"))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            total += n as u64;
        }
        file.sync_all().map_err(|e| e.to_string())?;
        if expected.is_some_and(|e| e != total) {
            return Err(format!("VK аудио оборвалось: {total} из {} байт", expected.unwrap_or(0)));
        }
        Ok(total)
    }

    /// Скачивает обложку по URL (включая `cover-lookup://...`).
    pub(crate) fn fetch_cover(&self, url: &str, size: u32) -> Option<Vec<u8>> {
        if url.starts_with(crate::data::covers::LOOKUP_PREFIX) {
            return crate::data::covers::fetch_bytes(&self.http, url, size);
        }
        self.http
            .get(url)
            .timeout(Duration::from_secs(15))
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.bytes())
            .ok()
            .map(|b| b.to_vec())
    }

    /// Запрашивает свежую ссылку воспроизведения и открывает поток (MP3 либо HLS `.m3u8`).
    pub fn open_track(&self, track_id: &str) -> Res<(Arc<Buf>, String)> {
        let url = self.track_url(track_id)?;

        if url.contains(".m3u8") {
            let http = self.http.clone();
            let u = url.clone();
            let buf = Buf::produce(None, move |sink| stream_hls(&http, &u, sink))?;
            return Ok((buf, "AAC".into()));
        }

        let resp = self
            .http
            .get(&url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .timeout(Duration::from_secs(300))
            .send()
            .map_err(|e| format!("VK аудио: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("VK аудио: HTTP {}", resp.status()));
        }
        let vk = self.clone();
        let tid = track_id.to_string();
        let mut cur_url = url;
        let buf = Buf::download(resp, move |from| {
            let send = |u: &str| -> Res<reqwest::blocking::Response> {
                let mut req = vk
                    .http
                    .get(u)
                    .header(reqwest::header::ACCEPT_ENCODING, "identity")
                    .timeout(Duration::from_secs(300));
                if from > 0 {
                    req = req.header("Range", format!("bytes={from}-"));
                }
                let r = req.send().map_err(|e| format!("VK аудио: {e}"))?;
                if !r.status().is_success() {
                    return Err(format!("HTTP {}", r.status()));
                }
                if from > 0 && r.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                    return Err("сервер не отдаёт файл с середины".into());
                }
                Ok(r)
            };
            match send(&cur_url) {
                Ok(r) => Ok(r),
                Err(_) => {
                    if let Ok(fresh) = vk.track_url(&tid) {
                        if !fresh.contains(".m3u8") {
                            cur_url = fresh;
                        }
                    }
                    send(&cur_url)
                }
            }
        })?;
        Ok((buf, "MP3".into()))
    }

    fn call<T: for<'de> Deserialize<'de>>(&self, method: &str, params: &[(&str, &str)]) -> Res<T> {
        let mut form: Vec<(&str, &str)> = Vec::with_capacity(params.len() + 2);
        form.extend_from_slice(params);
        form.push(("access_token", &self.token));
        form.push(("v", VK_API_V));
        let url = format!("{VK_API_BASE}{method}");
        let req = self.http.post(&url);
        let req = if self.is_web {
            req.header("Origin", "https://vk.ru").header("Referer", "https://vk.ru/")
        } else {
            req.header("X-VK-Android-Client", "new")
        };
        let env: VkResp<T> = req
            .form(&form)
            .send()
            .map_err(|e| format!("VK {method}: {e}"))?
            .json()
            .map_err(|e| format!("VK {method} json: {e}"))?;
        if let Some(r) = env.response {
            return Ok(r);
        }
        let err = env.error.unwrap_or(VkApiErr { error_code: None, error_msg: None });
        let code = err.error_code.unwrap_or_default();
        let msg = err.error_msg.unwrap_or_else(|| "неизвестная ошибка VK".into());
        if code == 5 {
            return Err("Токен VK истёк — войдите в VK заново".into());
        }
        Err(format!("VK ({code}): {msg}"))
    }
}

pub fn is_vk_track(id: &str) -> bool {
    id.starts_with("vk:")
}

fn is_restricted(v: &Option<serde_json::Value>) -> bool {
    match v {
        Some(serde_json::Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Null) | None => false,
        Some(_) => true,
    }
}

fn parse_vk_track_id(track_id: &str) -> Res<String> {
    let raw = track_id.strip_prefix("vk:").ok_or_else(|| "не VK-трек".to_string())?;
    Ok(raw.to_string())
}

fn split_vk_track_id(track_id: &str) -> Res<(String, String, Option<String>)> {
    let raw = parse_vk_track_id(track_id)?;
    let mut parts = raw.splitn(3, '_');
    let owner = parts.next().unwrap_or_default().to_string();
    let id = parts.next().unwrap_or_default().to_string();
    let ak = parts.next().map(|s| s.to_string()).filter(|s| !s.is_empty());
    if owner.is_empty() || id.is_empty() {
        return Err("неверный id VK-трека".into());
    }
    Ok((owner, id, ak))
}

fn parse_vk_lyrics(v: VkLyrics) -> Lyrics {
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

fn into_track(a: VkAudio) -> Track {
    let id = match a.access_key.as_deref() {
        Some(ak) if !ak.is_empty() => format!("vk:{}_{}_{}", a.owner_id, a.id, ak),
        _ => format!("vk:{}_{}", a.owner_id, a.id),
    };
    let artist = a.artist.unwrap_or_default();
    let mut artists_vec: Vec<Named> = Vec::new();
    let push_name = |list: &mut Vec<Named>, name: &str| {
        let name = name.trim();
        if !name.is_empty() && !list.iter().any(|x| x.name.eq_ignore_ascii_case(name)) {
            list.push(Named { id: String::new(), name: name.to_string(), cover: None, cutout: None, decomposed: Vec::new(), various: false });
        }
    };
    if let Some(main) = a.main_artists {
        for ar in main {
            if let Some(n) = ar.name {
                push_name(&mut artists_vec, &n);
            }
        }
    }
    if let Some(feat) = a.featured_artists {
        for ar in feat {
            if let Some(n) = ar.name {
                push_name(&mut artists_vec, &n);
            }
        }
    }
    if artists_vec.is_empty() && !artist.is_empty() {
        push_name(&mut artists_vec, &artist);
    }
    let has_lyrics = a.has_lyrics.unwrap_or(false) || a.lyrics_id.is_some();
    let direct_thumb = a.thumb.and_then(|t| t.best());
    let (album_title, cover) = match a.album {
        Some(alb) => (alb.title.unwrap_or_default(), alb.thumb.and_then(|t| t.best()).or(direct_thumb)),
        None => (String::new(), direct_thumb),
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
}

fn into_playlist(p: VkPlaylist) -> Playlist {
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
    }
}

fn vk_playlist_card(p: &Playlist) -> Card {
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
fn parse_catalog_sections(resp: &serde_json::Value, section: &serde_json::Value) -> Vec<ExploreSection> {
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
                let card = vk_playlist_card(&into_playlist(p));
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

trait HlsSink {
    fn stopped(&self) -> bool;
    fn push(&mut self, bytes: &[u8]) -> Res<()>;
}

impl HlsSink for crate::audio::stream::ProduceSink<'_> {
    fn stopped(&self) -> bool {
        crate::audio::stream::ProduceSink::stopped(self)
    }
    fn push(&mut self, bytes: &[u8]) -> Res<()> {
        crate::audio::stream::ProduceSink::push(self, bytes)
    }
}

struct FileHlsSink<'a> {
    file: &'a mut std::fs::File,
    stop: &'a std::sync::atomic::AtomicBool,
    written: u64,
}

impl HlsSink for FileHlsSink<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn push(&mut self, bytes: &[u8]) -> Res<()> {
        use std::io::Write as _;
        if self.stopped() {
            return Err(crate::api::STOPPED.into());
        }
        self.file.write_all(bytes).map_err(|e| e.to_string())?;
        self.written += bytes.len() as u64;
        Ok(())
    }
}

/// Скачивает HLS `.m3u8` (мастер или медиа), расшифровывает AES-128 при наличии `#EXT-X-KEY`
/// и вынимает элементарный аудиопоток из MPEG-TS сегментов прямо во время воспроизведения.
fn stream_hls(http: &Client, url: &str, sink: &mut crate::audio::stream::ProduceSink<'_>) -> Res<()> {
    stream_hls_to(http, url, sink)
}

fn stream_hls_to(http: &Client, url: &str, sink: &mut impl HlsSink) -> Res<()> {
    let mut cur_url = url.to_string();
    let mut body = fetch_text(http, &cur_url)?;
    // Если отдали мастер-плейлист, переходим к первому варианту потока.
    if body.contains("#EXT-X-STREAM-INF") {
        if let Some(next_rel) = body.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')) {
            cur_url = resolve_url(&cur_url, next_rel);
            body = fetch_text(http, &cur_url)?;
        }
    }

    let mut media_seq: u64 = 0;
    let mut seg_idx: u64 = 0;
    let mut key: Option<([u8; 16], Option<[u8; 16]>)> = None;

    for raw_line in body.lines() {
        if sink.stopped() {
            return Ok(());
        }
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(seq) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            media_seq = seq.trim().parse().unwrap_or(0);
            continue;
        }
        if let Some(attrs) = line.strip_prefix("#EXT-X-KEY:") {
            key = parse_hls_key(http, &cur_url, attrs)?;
            continue;
        }
        if let Some(attrs) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = extract_attr(attrs, "URI") {
                let map_bytes = fetch_bytes(http, &resolve_url(&cur_url, &uri))?;
                sink.push(&map_bytes)?;
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let seg_url = resolve_url(&cur_url, line);
        let mut seg = fetch_bytes(http, &seg_url)?;
        if let Some((k, explicit_iv)) = key {
            let iv = explicit_iv.unwrap_or_else(|| media_seq.wrapping_add(seg_idx).to_be_bytes_16());
            seg = decrypt_aes128(&k, &iv, &mut seg)?;
        }
        if seg.first() == Some(&0x47) {
            let audio = demux_mpegts_audio(&seg);
            sink.push(&audio)?;
        } else {
            sink.push(&seg)?;
        }
        seg_idx += 1;
    }
    Ok(())
}

trait U64ToIv {
    fn to_be_bytes_16(self) -> [u8; 16];
}
impl U64ToIv for u64 {
    fn to_be_bytes_16(self) -> [u8; 16] {
        let mut iv = [0u8; 16];
        iv[8..16].copy_from_slice(&self.to_be_bytes());
        iv
    }
}

fn ensure_https(url: &str) -> Res<()> {
    if !url.starts_with("https://") {
        return Err("HLS: разрешены только адреса https://".into());
    }
    Ok(())
}

fn fetch_text(http: &Client, url: &str) -> Res<String> {
    ensure_https(url)?;
    let r = http.get(url).send().map_err(|e| format!("HLS: {e}"))?;
    if r.url().scheme() != "https" {
        return Err("HLS: небезопасный редирект".into());
    }
    if !r.status().is_success() {
        return Err(format!("HLS HTTP {}", r.status()));
    }
    r.text().map_err(|e| format!("HLS текст: {e}"))
}

fn fetch_bytes(http: &Client, url: &str) -> Res<Vec<u8>> {
    ensure_https(url)?;
    let r = http.get(url).send().map_err(|e| format!("HLS сегмент: {e}"))?;
    if r.url().scheme() != "https" {
        return Err("HLS сегмент: небезопасный редирект".into());
    }
    if !r.status().is_success() {
        return Err(format!("HLS сегмент HTTP {}", r.status()));
    }
    r.bytes().map(|b| b.to_vec()).map_err(|e| format!("HLS сегмент: {e}"))
}

type HlsKey = ([u8; 16], Option<[u8; 16]>);

fn parse_hls_key(http: &Client, base_url: &str, attrs: &str) -> Res<Option<HlsKey>> {
    let method = extract_unquoted_or_quoted(attrs, "METHOD").unwrap_or_default();
    if method.eq_ignore_ascii_case("NONE") || method.is_empty() {
        return Ok(None);
    }
    if !method.eq_ignore_ascii_case("AES-128") {
        return Err(format!("неподдерживаемый HLS метод шифрования: {method}"));
    }
    let uri = extract_attr(attrs, "URI").ok_or_else(|| "HLS ключ без URI".to_string())?;
    let key_bytes = fetch_bytes(http, &resolve_url(base_url, &uri))?;
    if key_bytes.len() != 16 {
        return Err("неверная длина HLS-ключа".into());
    }
    let mut k = [0u8; 16];
    k.copy_from_slice(&key_bytes);
    let iv = extract_unquoted_or_quoted(attrs, "IV").and_then(|s| parse_hex_iv(&s));
    Ok(Some((k, iv)))
}

fn extract_attr(attrs: &str, name: &str) -> Option<String> {
    let mut rest = attrs;
    while !rest.is_empty() {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if rest.is_empty() {
            break;
        }
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        let after_eq = &rest[eq + 1..];
        let (val, next) = if let Some(q) = after_eq.strip_prefix('"') {
            let end = q.find('"')?;
            (&q[..end], &q[end + 1..])
        } else {
            let end = after_eq.find(',').unwrap_or(after_eq.len());
            (after_eq[..end].trim(), &after_eq[end..])
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(val.to_string());
        }
        rest = next;
    }
    None
}

fn extract_unquoted_or_quoted(attrs: &str, name: &str) -> Option<String> {
    extract_attr(attrs, name)
}

fn parse_hex_iv(s: &str) -> Option<[u8; 16]> {
    let hex = s.trim().strip_prefix("0x").or_else(|| s.trim().strip_prefix("0X"))?;
    let padded = format!("{hex:0>32}");
    if padded.len() != 32 {
        return None;
    }
    let mut iv = [0u8; 16];
    for i in 0..16 {
        iv[i] = u8::from_str_radix(&padded[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(iv)
}

fn decrypt_aes128(key: &[u8; 16], iv: &[u8; 16], buf: &mut [u8]) -> Res<Vec<u8>> {
    let dec = cbc::Decryptor::<Aes128>::new(key.into(), iv.into());
    let plain = dec
        .decrypt_padded_mut::<Pkcs7>(buf)
        .map_err(|_| "ошибка расшифровки HLS-сегмента".to_string())?;
    Ok(plain.to_vec())
}

/// Разрешает относительный путь сегмента или ключа относительно URL плейлиста.
pub fn resolve_url(base: &str, rel: &str) -> String {
    if let Ok(u) = reqwest::Url::parse(base).and_then(|u| u.join(rel)) {
        return u.to_string();
    }
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    if rel.starts_with("//") {
        let scheme = base.split_once("://").map(|(s, _)| s).unwrap_or("https");
        return format!("{scheme}:{rel}");
    }
    let path_part = base.split_once('?').map(|(p, _)| p).unwrap_or(base);
    if let Some(slash) = path_part.rfind('/') {
        format!("{}{}", &path_part[..=slash], rel.trim_start_matches('/'))
    } else if path_part.is_empty() {
        rel.to_string()
    } else {
        format!("{path_part}/{}", rel.trim_start_matches('/'))
    }
}

/// Извлекает элементарный аудиопоток (ADTS AAC / MP3) из 188-байтных пакетов MPEG-TS.
pub fn demux_mpegts_audio(ts: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ts.len());
    let mut audio_pid: Option<u16> = None;
    let mut i = 0;
    while i + 188 <= ts.len() {
        if ts[i] != 0x47 {
            i += 1;
            continue;
        }
        let pkt = &ts[i..i + 188];
        i += 188;
        if (pkt[1] & 0x80) != 0 || (pkt[3] & 0xC0) != 0 {
            continue;
        }
        let pusi = (pkt[1] & 0x40) != 0;
        let pid = u16::from_be_bytes([pkt[1] & 0x1F, pkt[2]]);
        if pid == 0 || pid == 0x1FFF {
            continue;
        }
        let afc = (pkt[3] >> 4) & 0x03;
        let mut off = 4usize;
        if afc == 2 || afc == 3 {
            let afl = pkt[4] as usize;
            off = 5 + afl;
        }
        if afc == 0 || afc == 2 || off >= 188 {
            continue;
        }
        let mut payload = &pkt[off..];
        if pusi {
            if payload.len() < 9 || payload[0] != 0 || payload[1] != 0 || payload[2] != 1 {
                continue;
            }
            let stream_id = payload[3];
            // Аудиопоток MPEG-TS (0xC0..=0xDF).
            if (0xC0..=0xDF).contains(&stream_id) {
                audio_pid = Some(pid);
                let pes_hdr_len = payload[8] as usize;
                let skip = 9 + pes_hdr_len;
                if skip <= payload.len() {
                    payload = &payload[skip..];
                } else {
                    continue;
                }
            } else {
                continue;
            }
        }
        if audio_pid == Some(pid) {
            out.extend_from_slice(payload);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_root_urls() {
        let base = "https://cs9-1.vkuseraudio.net/s/v1/ac/abc/index.m3u8?extra=1";
        assert_eq!(
            resolve_url(base, "seg-1.ts"),
            "https://cs9-1.vkuseraudio.net/s/v1/ac/abc/seg-1.ts"
        );
        assert_eq!(
            resolve_url(base, "/k/key.pub"),
            "https://cs9-1.vkuseraudio.net/k/key.pub"
        );
        assert_eq!(
            resolve_url(base, "https://other.host/a.ts"),
            "https://other.host/a.ts"
        );
        assert_eq!(resolve_url(base, "//cdn.vk.com/a.ts"), "https://cdn.vk.com/a.ts");
        assert_eq!(resolve_url("https://host.example", "seg.ts"), "https://host.example/seg.ts");
        assert_eq!(resolve_url("not-a-url", "seg.ts"), "not-a-url/seg.ts");
        assert_eq!(
            extract_attr(r#"METHOD=AES-128,KEYFORMAT="x,URI=fake",URI="https://a/k",IV=0x01"#, "URI").as_deref(),
            Some("https://a/k")
        );
        assert_eq!(
            extract_attr(r#"METHOD=AES-128,URI="https://a/k",IV=0x01"#, "IV").as_deref(),
            Some("0x01")
        );
    }

    #[test]
    fn demux_extracts_audio_pes_payload() {
        let mut pkt = [0u8; 188];
        pkt[0] = 0x47;
        pkt[1] = 0x41; // PUSI + PID 0x101
        pkt[2] = 0x01;
        pkt[3] = 0x10; // payload only
        // PES header: 00 00 01 C0 + len(2) + flags(2) + hdr_len(1)
        pkt[4..13].copy_from_slice(&[0x00, 0x00, 0x01, 0xC0, 0x00, 0x00, 0x80, 0x00, 0x00]);
        pkt[13..17].copy_from_slice(&[0xFF, 0xF1, 0x50, 0x80]); // ADTS sync
        let audio = demux_mpegts_audio(&pkt);
        assert_eq!(&audio[..4], &[0xFF, 0xF1, 0x50, 0x80]);
        assert_eq!(audio.len(), 188 - 13);
    }

    #[test]
    fn parses_synced_and_legacy_vk_lyrics() {
        let v: VkLyrics = serde_json::from_value(serde_json::json!({
            "credits": "Test Author",
            "lyrics": {
                "timestamps": [
                    { "begin": 1200, "end": 3500, "line": "First line" },
                    { "begin": 4000, "end": 6200, "line": "Second line" }
                ]
            }
        }))
        .unwrap();
        let l = parse_vk_lyrics(v);
        assert_eq!(l.synced.len(), 2);
        assert!((l.synced[0].from - 1.2).abs() < 0.01);
        assert_eq!(l.synced[1].text, "Second line");
        assert_eq!(l.writers, "Test Author");

        let legacy: VkLyrics = serde_json::from_value(serde_json::json!({
            "text": "Line A\nLine B"
        }))
        .unwrap();
        let l2 = parse_vk_lyrics(legacy);
        assert!(l2.synced.is_empty());
        assert_eq!(l2.text, vec!["Line A", "Line B"]);
    }

    #[test]
    fn into_track_uses_main_artists_and_has_lyrics() {
        let raw: VkAudio = serde_json::from_value(serde_json::json!({
            "id": 10,
            "owner_id": 20,
            "artist": "A, B",
            "title": "Song",
            "duration": 100,
            "has_lyrics": true,
            "main_artists": [{"name": "A"}, {"name": "B"}]
        }))
        .unwrap();
        let t = into_track(raw);
        assert!(t.lyrics);
        assert_eq!(t.artist_list.len(), 2);
        assert_eq!(t.artist_list[0].name, "A");
        assert_eq!(t.artist_list[1].name, "B");
    }

    #[test]
    fn parses_vk_catalog_explore_sections() {
        let resp = serde_json::json!({
            "audios": [
                {"id": 100, "owner_id": 1, "artist": "LIZA BOYKA", "title": "Отношения", "duration": 89},
                {"id": 101, "owner_id": 2, "artist": "BUDNI", "title": "Пули", "duration": 128}
            ],
            "playlists": [
                {"id": 50, "owner_id": -20001, "title": "Новогодний джаз", "access_key": "abc"},
                {"id": 51, "owner_id": -20001, "title": "Русский хип-хоп"}
            ],
            "section": {
                "id": "explore",
                "blocks": [
                    {"data_type": "none", "layout": {"name": "header", "title": "Сегодня в плеере"}},
                    {"data_type": "music_audios", "audios_ids": ["1_100", "2_101"]},
                    {"data_type": "none", "layout": {"name": "header", "title": "Новогоднее настроение"}},
                    {"data_type": "music_playlists", "playlists_ids": ["-20001_50_abc", "-20001_51"]}
                ]
            }
        });
        let secs = parse_catalog_sections(&resp, &resp["section"]);
        assert_eq!(secs.len(), 2);
        assert_eq!(secs[0].title, "Сегодня в плеере");
        assert_eq!(secs[0].tracks.len(), 2);
        assert_eq!(secs[0].tracks[0].title, "Отношения");
        assert_eq!(secs[1].title, "Новогоднее настроение");
        assert_eq!(secs[1].cards.len(), 2);
        assert_eq!(secs[1].cards[0].target, "playlist:vk_-20001:50:abc");
    }
}
