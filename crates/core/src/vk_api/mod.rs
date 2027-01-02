//! Клиент VK Music API (`api.vk.ru`) + стриминг MP3 и HLS (`.m3u8` с AES-128 и MPEG-TS).

mod catalog;
mod hls;
mod types;

pub use hls::{demux_mpegts_audio, resolve_url};

use std::sync::Arc;
use std::time::Duration;

use reqwest::blocking::Client;
use serde::Deserialize;

use self::hls::{snap_bitrate, stream_hls, stream_hls_to, FileHlsSink};
use self::types::{
    into_playlist, into_track, parse_catalog_sections, parse_vk_lyrics, vk_playlist_card, VkApiErr, VkAudio, VkList,
    VkLyrics, VkPlaylist, VkResp, VkUserObj,
};
use crate::api::{Card, ExploreSection, Lyrics, Playlist, Track};
use crate::audio::stream::Buf;
use crate::vk_auth::VK_ANDROID_UA;

const VK_WEB_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

const VK_API_BASE: &str = "https://api.vk.ru/method/";
const VK_API_V: &str = "5.131";

pub(super) type Res<T> = Result<T, String>;

#[derive(Clone)]
pub struct VkApi {
    http: Client,
    stream_http: Client,
    token: String,
    is_web: bool,
    pub uid: String,
    #[cfg(test)]
    base_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct VkUser {
    pub uid: String,
    pub name: String,
    pub avatar: Option<String>,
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
        let stream_http = Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(ua)
            .build()
            .expect("vk stream http client");
        VkApi {
            http,
            stream_http,
            token: tok.to_string(),
            is_web,
            uid: uid.to_string(),
            #[cfg(test)]
            base_url: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn local_server(base: String) -> Self {
        let mut api = Self::new("test_tok", "android", "1");
        api.base_url = Some(base);
        api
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
        let tracks = self.recommendations_page(count, offset)?;
        if tracks.is_empty() && offset > 0 {
            return self.recommendations_page(count, 0);
        }
        Ok(tracks)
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
            stream_hls_to(&self.http, &url, &mut sink, None)?;
            if stop.load(Ordering::Relaxed) {
                return Err(crate::api::STOPPED.into());
            }
            let written = sink.written;
            file.sync_all().map_err(|e| e.to_string())?;
            return Ok(written);
        }
        let mut resp = self
            .stream_http
            .get(&url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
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
    /// Возвращает буфер, атомарную оценку битрейта (кбит/с, если удалось определить) и запасное имя формата.
    pub fn open_track(
        &self,
        track_id: &str,
        duration_ms: u64,
    ) -> Res<(Arc<Buf>, Arc<std::sync::atomic::AtomicU32>, &'static str)> {
        let url = self.track_url(track_id)?;
        let bitrate_kbps = Arc::new(std::sync::atomic::AtomicU32::new(0));

        if url.contains(".m3u8") {
            let http = self.http.clone();
            let u = url.clone();
            let br = bitrate_kbps.clone();
            let buf = Buf::produce(None, move |sink| stream_hls(&http, &u, sink, Some(br)))?;
            return Ok((buf, bitrate_kbps, "AAC"));
        }

        let resp = self
            .stream_http
            .get(&url)
            .header(reqwest::header::ACCEPT_ENCODING, "identity")
            .send()
            .map_err(|e| format!("VK аудио: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("VK аудио: HTTP {}", resp.status()));
        }
        if let Some(len) = resp.content_length().filter(|_| duration_ms > 0) {
            let raw = (len.saturating_mul(8) / duration_ms) as u32;
            if (32..=512).contains(&raw) {
                bitrate_kbps.store(snap_bitrate(raw), std::sync::atomic::Ordering::Release);
            }
        }
        let vk = self.clone();
        let tid = track_id.to_string();
        let mut cur_url = url;
        let buf = Buf::download(resp, move |from| {
            let send = |u: &str| -> Res<reqwest::blocking::Response> {
                let mut req = vk
                    .stream_http
                    .get(u)
                    .header(reqwest::header::ACCEPT_ENCODING, "identity");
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
        Ok((buf, bitrate_kbps, "MP3"))
    }

    fn call<T: for<'de> Deserialize<'de>>(&self, method: &str, params: &[(&str, &str)]) -> Res<T> {
        let mut form: Vec<(&str, &str)> = Vec::with_capacity(params.len() + 2);
        form.extend_from_slice(params);
        form.push(("access_token", &self.token));
        form.push(("v", VK_API_V));
        #[cfg(test)]
        let base = self.base_url.as_deref().unwrap_or(VK_API_BASE);
        #[cfg(not(test))]
        let base = VK_API_BASE;
        let url = format!("{base}{method}");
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

pub(super) fn is_restricted(v: &Option<serde_json::Value>) -> bool {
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


#[cfg(test)]
mod tests {
    use super::hls::{demux_mpegts_audio, extract_attr, resolve_url};
    use super::types::{into_track, parse_catalog_sections, parse_vk_lyrics, VkAudio, VkLyrics};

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

    #[test]
    fn stream_mix_page_uses_stream_mix_even_when_offset_nonzero_and_falls_back_to_zero() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;

        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://{}/", server.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for step in 0..4 {
                let (mut client, _) = server.accept().unwrap();
                let mut reader = BufReader::new(&client);
                let mut req_line = String::new();
                reader.read_line(&mut req_line).unwrap();
                let method = req_line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("")
                    .trim_start_matches('/')
                    .to_string();
                let mut content_len = 0usize;
                loop {
                    let mut hdr = String::new();
                    if reader.read_line(&mut hdr).unwrap() == 0 || hdr == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = hdr.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                let mut body_bytes = vec![0u8; content_len];
                if content_len > 0 {
                    reader.read_exact(&mut body_bytes).unwrap();
                }
                let form = String::from_utf8_lossy(&body_bytes).to_string();
                seen.push((method.clone(), form));
                let resp = match step {
                    // Первый вызов (offset=25): getStreamMixAudios возвращает треки.
                    0 => serde_json::json!({
                        "response": [{"id": 101, "owner_id": 1, "artist": "A", "title": "Mix", "duration": 120}]
                    }),
                    // Второй вызов (offset=50): getStreamMixAudios пустой -> падаем на getRecommendations(offset=50).
                    1 => serde_json::json!({"response": []}),
                    // getRecommendations(offset=50) пустой -> ретрай с offset=0.
                    2 => serde_json::json!({"response": {"items": []}}),
                    // getRecommendations(offset=0) отдаёт трек.
                    _ => serde_json::json!({
                        "response": {"items": [{"id": 202, "owner_id": 2, "artist": "B", "title": "Rec", "duration": 130}]}
                    }),
                }
                .to_string();
                write!(
                    client,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    resp.len(),
                    resp
                )
                .unwrap();
            }
            seen
        });

        let vk = super::VkApi::local_server(base);
        let batch1 = vk.stream_mix_page(25, 25).expect("stream_mix at offset=25");
        assert_eq!(batch1.len(), 1);
        assert_eq!(batch1[0].id, "vk:1_101");

        let batch2 = vk.stream_mix_page(25, 50).expect("fallback to offset=0");
        assert_eq!(batch2.len(), 1);
        assert_eq!(batch2[0].id, "vk:2_202");

        let calls = worker.join().unwrap();
        assert_eq!(calls[0].0, "audio.getStreamMixAudios");
        assert_eq!(calls[1].0, "audio.getStreamMixAudios");
        assert_eq!(calls[2].0, "audio.getRecommendations");
        assert!(calls[2].1.contains("offset=50"));
        assert_eq!(calls[3].0, "audio.getRecommendations");
        assert!(calls[3].1.contains("offset=0"));
    }

    #[test]
    fn select_best_hls_variant_picks_highest_bandwidth() {
        let master = "\
#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS=\"mp4a.40.2\"
low/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=320000,CODECS=\"mp4a.40.2\"
high/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=192000,CODECS=\"mp4a.40.2\"
mid/index.m3u8
";
        let (uri, kbps) = super::hls::select_best_hls_variant(master).expect("variant");
        assert_eq!(uri, "high/index.m3u8");
        assert_eq!(kbps, Some(320));
        assert_eq!(super::hls::snap_bitrate(318), 320);
        assert_eq!(super::hls::snap_bitrate(195), 192);
        assert_eq!(super::hls::snap_bitrate(240), 240);
    }
}
