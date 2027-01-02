//! Данные страниц: грузятся в фоне по ключу, пока грузятся свежие — показываются старые.

use crate::api::{Album, Api, Artist, ArtistFull, Collection, Lyrics, Playlist, Res, Search, SearchLanding, Track};
use crate::config::log;
use crate::player::{After, Cmd, ListKind, Player, Source};
use crate::vk_api::VkApi;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone)]
pub struct ListData {
    pub kind: ListKind,
    pub title: String,
    pub covers: Vec<String>,
    pub tracks: Vec<Track>,
    pub playlist: Option<Playlist>,
    pub album: Option<Album>,
    /// Полный список «Популярных треков» исполнителя.
    pub artist: Option<Artist>,
}

#[derive(Clone)]
pub enum Data {
    Search(Search),
    Artist(ArtistFull),
    SearchLanding(SearchLanding),
    List(ListData),
    Playlists(Vec<Playlist>),
    Lyrics(Lyrics),
    Collection(Collection),
    Skeleton(crate::api::landing::Skeleton),
    Block(crate::api::landing::LBlock),
    History(Vec<crate::api::history::Day>),
}

struct Slot {
    data: Option<Result<Arc<Data>, String>>,
    loading: bool,
    refresh_again: bool,
    at: Instant,
    gen: u64,
}

impl Slot {
    fn edit(&mut self) -> Option<&mut Data> {
        self.refresh_again |= self.loading;
        self.data.as_mut()?.as_mut().ok().map(Arc::make_mut)
    }
}

fn set_track_liked(tracks: &mut Vec<Track>, track: &Track, liked: bool) -> bool {
    match (liked, tracks.iter().position(|t| t.id == track.id)) {
        (true, None) => tracks.insert(0, track.clone()),
        (false, Some(i)) => { tracks.remove(i); }
        _ => return false,
    }
    true
}

type Store = Arc<Mutex<HashMap<String, Slot>>>;
pub type Toast = Arc<Mutex<Option<(String, Instant)>>>;
pub type Notify = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Net {
    pub api: Api,
    pub vk: Arc<Mutex<Option<VkApi>>>,
    pub uid: String,
    store: Store,
    slot_gen: Arc<AtomicU64>,
    notify: Notify,
    pub toast: Toast,
}

pub fn plural(n: u64, one: &str, few: &str, many: &str) -> String {
    let (m10, m100) = (n % 10, n % 100);
    let w = if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    };
    format!("{} {w}", group_digits(n))
}

/// «6 441 232»: разряды через пунктуационный пробел U+2008 — он шире обычного
/// (0,26 em против 0,2 в YS Text), числа читаются легче.
pub fn group_digits(n: u64) -> String {
    let d = n.to_string();
    let mut out = String::with_capacity(d.len() + d.len() / 3 * 3);
    for (i, ch) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push('\u{2008}');
        }
        out.push(ch);
    }
    out
}

pub fn tracks_word(n: u64) -> String {
    plural(n, "трек", "трека", "треков")
}

pub fn listeners_word(n: u64) -> String {
    format!("{} в месяц", plural(n, "слушатель", "слушателя", "слушателей"))
}

fn fetch(api: &Api, vk: Option<&VkApi>, uid: &str, key: &str) -> Res<Data> {
    if let Some(vk_key) = key.strip_prefix("vk:") {
        return fetch_vk(api, vk, vk_key);
    }
    let (kind, arg) = key.split_once(':').unwrap_or((key, ""));
    match kind {
        "search" => {
            let (t, text) = arg.split_once(':').unwrap_or(("all", arg));
            api.search(text, t).map(Data::Search)
        }
        "artist" => api.artist_full(arg).map(Data::Artist),
        "search-landing" => api.search_landing().map(Data::SearchLanding),
        "album" => api.album(arg).map(|(a, tracks)| {
            Data::List(ListData {
                kind: ListKind::Album,
                title: a.title.clone(),
                covers: a.cover.iter().cloned().collect(),
                tracks,
                playlist: None,
                album: Some(a),
                artist: None,
            })
        }),
        "playlist" => {
            let (owner, k) = arg.split_once(':').ok_or("плохой ключ плейлиста")?;
            api.playlist(owner, k).map(|(p, tracks)| {
                Data::List(ListData {
                    kind: ListKind::Playlist,
                    title: p.title.clone(),
                    covers: p.covers.clone(),
                    tracks,
                    playlist: Some(p),
                    album: None,
                    artist: None,
                })
            })
        }
        "likes" => api.liked_tracks(uid).map(|tracks| {
            Data::List(ListData {
                kind: ListKind::Likes,
                title: "Мне нравится".into(),
                covers: api.likes_cover(uid).into_iter().collect(),
                tracks,
                playlist: None,
                album: None,
                artist: None,
            })
        }),
        "dislikes" => {
            let ids = api.disliked_ids(uid)?;
            let tracks = if ids.is_empty() { Vec::new() } else { api.tracks(&ids)? };
            Ok(Data::List(ListData {
                kind: ListKind::Tracks,
                title: "Мои дизлайки".into(),
                covers: Vec::new(),
                tracks,
                playlist: None,
                album: None,
                artist: None,
            }))
        }
        "new-episodes" => api.new_episodes().map(|(title, tracks)| {
            Data::List(ListData {
                kind: ListKind::Tracks,
                title: if title.is_empty() { "Новые выпуски".into() } else { title },
                covers: Vec::new(),
                tracks,
                playlist: None,
                album: None,
                artist: None,
            })
        }),
        "artist-tracks" | "familiar" => {
            let info = api.get_raw(&format!("/artists/{arg}/info"))?;
            let a = info.get("artist").and_then(crate::api::parse_artist).ok_or("нет данных об исполнителе")?;
            let familiar = kind == "familiar";
            Ok(Data::List(ListData {
                kind: ListKind::Artist,
                title: if familiar { "Знакомое вам".into() } else { a.name.clone() },
                covers: a.cover.iter().cloned().collect(),
                tracks: if familiar { api.artist_familiar(arg)? } else { api.artist_tracks(arg)? },
                playlist: None,
                album: None,
                artist: Some(a),
            }))
        }
        "playlists" => api.playlists(uid).map(Data::Playlists),
        "lyrics" => fetch_yandex_lyrics(api, arg).map(Data::Lyrics),
        "collection" => api.collection(uid).map(Data::Collection),
        "history" => crate::api::history::load(api).map(Data::History),
        "skeleton" => {
            let v = api.get_raw(&format!("/landing/skeleton/{arg}?showWizard=false"))?;
            let tabs = v
                .pointer("/blocks")
                .and_then(|b| b.as_array())
                .and_then(|a| a.iter().find_map(|b| b.pointer("/data/source/uri").and_then(|u| u.as_str()).filter(|u| u.ends_with("/tabs"))))
                .and_then(|u| api.get_raw(u).ok());
            Ok(Data::Skeleton(crate::api::landing::parse_skeleton(&v, tabs.as_ref())))
        }
        "lblock" => {
            let (kind, uri) = arg.split_once('|').ok_or("плохой ключ блока")?;
            api.get_raw(uri).map(|v| Data::Block(crate::api::landing::parse_block(kind, &v)))
        }
        _ => Err(format!("неизвестный ключ {key}")),
    }
}

fn fetch_vk(api: &Api, vk: Option<&VkApi>, key: &str) -> Res<Data> {
    let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
    let (kind, arg) = key.split_once(':').unwrap_or((key, ""));
    match kind {
        "collection" => {
            let (total, preview) = vk.my_audios_preview(8)?;
            let playlists = vk.playlists_all().unwrap_or_default();
            let tabs = if playlists.is_empty() {
                Vec::new()
            } else {
                vec![("Плейлисты VK".into(), playlists)]
            };
            Ok(Data::Collection(Collection {
                likes_count: total,
                likes_cover: preview.first().and_then(|t| t.cover.clone()),
                likes_preview: preview,
                playlist_tabs: Arc::from(tabs),
                ..Default::default()
            }))
        }
        "playlists" => Ok(Data::Playlists(vk.playlists_all()?)),
        "likes" => {
            let tracks = vk.my_audios_all()?;
            let covers = tracks.first().and_then(|t| t.cover.clone()).into_iter().collect();
            Ok(Data::List(ListData {
                kind: ListKind::Likes,
                title: "Мои аудиозаписи VK".into(),
                covers,
                tracks,
                playlist: None,
                album: None,
                artist: None,
            }))
        }
        "playlist" => {
            let mut parts = arg.splitn(3, ':');
            let owner = parts.next().ok_or("плохой ключ VK-плейлиста")?;
            let id = parts.next().ok_or("плохой ключ VK-плейлиста")?;
            let ak = parts.next();
            let owner_clean = owner.strip_prefix("vk_").unwrap_or(owner);
            let tracks = vk.playlist_tracks(owner_clean, id, ak)?;
            let fallback_cover = tracks.first().and_then(|t| t.cover.clone());
            let pl = vk.playlist_info(owner_clean, id, ak).unwrap_or_else(|_| Playlist {
                uid: format!("vk_{owner_clean}"),
                kind: match ak {
                    Some(k) if !k.is_empty() => format!("{id}:{k}"),
                    _ => id.to_string(),
                },
                title: "Плейлист VK".into(),
                owner: String::new(),
                covers: fallback_cover.into_iter().collect(),
                description: String::new(),
                modified: String::new(),
                color: None,
                likes: 0,
                login: String::new(),
                track_count: tracks.len() as u64,
                private: false,
            });
            let covers = if !pl.covers.is_empty() {
                pl.covers.clone()
            } else {
                tracks.first().and_then(|t| t.cover.clone()).into_iter().collect()
            };
            Ok(Data::List(ListData {
                kind: ListKind::Playlist,
                title: pl.title.clone(),
                covers,
                tracks,
                playlist: Some(pl),
                album: None,
                artist: None,
            }))
        }
        "search" => {
            let (_, text) = arg.split_once(':').unwrap_or(("all", arg));
            let tracks = vk.search_audios(text, 80)?;
            let artists = vk.search_artists(text, 12).unwrap_or_default();
            let playlists = vk.search_playlists(text, 20).unwrap_or_default();
            Ok(Data::Search(Search { tracks, artists, playlists, ..Default::default() }))
        }
        "artist" => vk.artist_full(arg).map(Data::Artist),
        "artist-tracks" => {
            let tracks = vk.artist_audios(arg, 100, 0)?;
            let full = vk.artist_full(arg).ok();
            let title = full
                .as_ref()
                .map(|a| a.name.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    tracks.first().and_then(|t| {
                        t.artist_list
                            .iter()
                            .find(|a| a.id == format!("vk:{arg}"))
                            .map(|a| a.name.clone())
                            .or_else(|| (!t.artists.is_empty()).then(|| t.artists.clone()))
                    })
                })
                .unwrap_or_else(|| "Исполнитель VK".into());
            let cover = full
                .as_ref()
                .and_then(|a| a.cover.clone())
                .or_else(|| tracks.first().and_then(|t| t.cover.clone()));
            let covers = cover.clone().into_iter().collect();
            Ok(Data::List(ListData {
                kind: ListKind::Artist,
                title: title.clone(),
                covers,
                tracks,
                playlist: None,
                album: None,
                artist: Some(Artist {
                    id: format!("vk:{arg}"),
                    name: title,
                    cover,
                    color: None,
                }),
            }))
        }
        "album" => {
            let (owner, id, ak) = if arg.contains(':') {
                let mut parts = arg.splitn(3, ':');
                (
                    parts.next().ok_or("плохой ключ VK-альбома")?,
                    parts.next().ok_or("плохой ключ VK-альбома")?,
                    parts.next(),
                )
            } else {
                let mut parts = arg.splitn(3, '_');
                (
                    parts.next().ok_or("плохой ключ VK-альбома")?,
                    parts.next().ok_or("плохой ключ VK-альбома")?,
                    parts.next(),
                )
            };
            let owner_clean = owner.strip_prefix("vk_").unwrap_or(owner);
            let (album, tracks) = vk.album_full(owner_clean, id, ak)?;
            let covers = album
                .cover
                .clone()
                .or_else(|| tracks.first().and_then(|t| t.cover.clone()))
                .into_iter()
                .collect();
            Ok(Data::List(ListData {
                kind: ListKind::Album,
                title: album.title.clone(),
                covers,
                tracks,
                playlist: None,
                album: Some(album),
                artist: None,
            }))
        }
        "search-landing" => {
            let sections = vk.explore_sections().unwrap_or_default();
            Ok(Data::SearchLanding(SearchLanding { sections, ..Default::default() }))
        }
        "lyrics" => {
            let mut plain_fallback: Option<Lyrics> = None;
            if let Ok(l) = vk.lyrics(arg) {
                if !l.synced.is_empty() {
                    return Ok(Data::Lyrics(l));
                }
                if !l.text.is_empty() {
                    plain_fallback = Some(l);
                }
            }
            if let Ok(tr) = vk.track_by_id(arg) {
                if let Some(ym_l) = lookup_yandex_lyrics(api, &tr.artists, &tr.title) {
                    if !ym_l.synced.is_empty() {
                        return Ok(Data::Lyrics(ym_l));
                    }
                    if plain_fallback.is_none() && !ym_l.text.is_empty() {
                        plain_fallback = Some(ym_l);
                    }
                }
                if let Some(lrc_l) = crate::api::lrclib::fetch(&tr.artists, &tr.title, tr.duration_ms) {
                    if !lrc_l.synced.is_empty() {
                        return Ok(Data::Lyrics(lrc_l));
                    }
                    if plain_fallback.is_none() && !lrc_l.text.is_empty() {
                        plain_fallback = Some(lrc_l);
                    }
                }
            }
            Ok(Data::Lyrics(plain_fallback.unwrap_or_default()))
        }
        _ => Err(format!("неизвестный VK-ключ {key}")),
    }
}

fn fetch_yandex_lyrics(api: &Api, track_id: &str) -> Res<Lyrics> {
    let ym = api.lyrics(track_id);
    if let Ok(l) = &ym {
        if !l.synced.is_empty() {
            return Ok(l.clone());
        }
    }
    let plain_ym = ym.as_ref().ok().filter(|l| !l.text.is_empty()).cloned();
    if let Ok(tracks) = api.tracks(&[track_id.to_string()]) {
        if let Some(tr) = tracks.first() {
            if let Some(lrc) = crate::api::lrclib::fetch(&tr.artists, &tr.title, tr.duration_ms) {
                if !lrc.synced.is_empty() {
                    return Ok(lrc);
                }
                if plain_ym.is_none() && !lrc.text.is_empty() {
                    return Ok(lrc);
                }
            }
        }
    }
    if let Some(l) = plain_ym {
        return Ok(l);
    }
    // Если Яндекс ответил 404 (Ok(empty)), текста действительно нет; сетевую ошибку не кэшируем как Ok(empty).
    ym
}

fn norm_text(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn lookup_yandex_lyrics(api: &Api, artist: &str, title: &str) -> Option<Lyrics> {
    let q = format!("{} {}", artist.trim(), title.trim());
    let q = q.trim();
    if q.is_empty() {
        return None;
    }
    let res = api.search(q, "track").ok()?;
    let target_title = norm_text(title);
    let target_artist = norm_text(artist);
    let found = res.tracks.iter().find(|t| {
        if !t.lyrics {
            return false;
        }
        let tt = norm_text(&t.title);
        let ta = norm_text(&t.artists);
        let title_ok = !target_title.is_empty() && (tt == target_title || tt.contains(&target_title) || target_title.contains(&tt));
        let artist_ok = target_artist.is_empty()
            || ta == target_artist
            || target_artist.split(' ').any(|w| w.chars().count() >= 3 && ta.contains(w));
        title_ok && artist_ok
    })?;
    api.lyrics(&found.id).ok().filter(|l| !l.synced.is_empty() || !l.text.is_empty())
}

impl Net {
    pub fn new(api: Api, uid: String, notify: Notify) -> Self {
        Net {
            api,
            vk: Arc::default(),
            uid,
            store: Default::default(),
            slot_gen: Arc::new(AtomicU64::new(0)),
            notify,
            toast: Default::default(),
        }
    }

    pub fn set_vk(&self, vk: Option<VkApi>) {
        *self.vk.lock().unwrap() = vk;
        self.store.lock().unwrap().retain(|k, _| !k.starts_with("vk:"));
        (self.notify)();
    }

    pub fn vk(&self) -> Option<VkApi> {
        self.vk.lock().unwrap().clone()
    }

    /// None — ещё грузится.
    pub fn get(&self, key: &str) -> Option<Result<Arc<Data>, String>> {
        let mut st = self.store.lock().unwrap();
        if let Some(s) = st.get_mut(key) {
            s.at = Instant::now();
            return s.data.clone();
        }
        let gen = self.slot_gen.fetch_add(1, Ordering::Relaxed) + 1;
        st.insert(key.to_string(), Slot { data: None, loading: true, refresh_again: false, at: Instant::now(), gen });
        if st.len() > 80 {
            let oldest = st.iter().filter(|(_, s)| !s.loading).min_by_key(|(_, s)| s.at).map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                st.remove(&k);
            }
        }
        drop(st);
        self.load(key, gen);
        None
    }

    /// Есть ли ключ в кэше (загружен или грузится), без запроса.
    pub fn peek(&self, key: &str) -> Option<()> {
        self.store.lock().unwrap().contains_key(key).then_some(())
    }

    pub fn remove_lyrics_except(&self, keep: Option<&str>) {
        let mut st = self.store.lock().unwrap();
        st.retain(|k, _| (!k.starts_with("lyrics:") && !k.starts_with("vk:lyrics:")) || keep == Some(k.as_str()));
    }

    pub fn refresh(&self, key: &str) {
        let mut st = self.store.lock().unwrap();
        let gen = match st.get_mut(key) {
            Some(s) if s.loading => {
                s.refresh_again = true;
                return;
            }
            Some(s) => {
                s.loading = true;
                s.gen = self.slot_gen.fetch_add(1, Ordering::Relaxed) + 1;
                s.gen
            }
            None => return,
        };
        drop(st);
        self.load(key, gen);
    }

    /// Выкинуть ключ из кэша: при следующем открытии загрузится заново.
    pub fn forget(&self, key: &str) {
        self.store.lock().unwrap().remove(key);
    }

    pub fn dislike_saved(&self, track: &Track) {
        self.forget("dislikes");
        // Дизлайк мог относиться к треку, у которого вообще не было лайка.
        self.update_likes(track, false, false);
    }

    /// Обновляем «Мне нравится» и коллекцию в том порядке, в каком сервер подтвердил лайки.
    pub fn like_saved(&self, track: &Track, liked: bool) {
        self.update_likes(track, liked, true);
    }

    fn update_likes(&self, track: &Track, liked: bool, toggled_like: bool) {
        let is_vk = crate::vk_api::is_vk_track(&track.id);
        let likes_key = if is_vk { "vk:likes" } else { "likes" };
        let coll_key = if is_vk { "vk:collection" } else { "collection" };
        let mut store = self.store.lock().unwrap();
        for key in [likes_key, coll_key] {
            if store.get(key).is_some_and(|s| !s.loading && matches!(s.data, Some(Err(_)))) {
                store.remove(key);
            }
        }
        let full = match store.get_mut(likes_key).and_then(Slot::edit) {
            Some(Data::List(list)) => {
                let changed = set_track_liked(&mut list.tracks, track, liked);
                Some((changed, list.tracks.iter().take(8).cloned().collect::<Vec<_>>()))
            }
            _ => None,
        };
        let mut refill = false;
        if let Some(Data::Collection(c)) = store.get_mut(coll_key).and_then(Slot::edit) {
            let was_visible = c.likes_preview.iter().any(|t| t.id == track.id);
            let changed = full.as_ref().map_or(toggled_like, |(changed, _)| *changed);
            if liked && !was_visible && changed {
                c.likes_count += 1;
            } else if !liked && (changed || was_visible) {
                c.likes_count = c.likes_count.saturating_sub(1);
            }
            if let Some((_, preview)) = full {
                c.likes_preview = preview;
            } else {
                set_track_liked(&mut c.likes_preview, track, liked);
                c.likes_preview.truncate(8);
                refill = !is_vk && !liked && (!was_visible || c.likes_preview.len() < c.likes_count.min(8) as usize);
            }
        }
        drop(store);
        (self.notify)();
        if refill {
            if let Ok((count, tracks)) = self.api.collection_likes() {
                let mut store = self.store.lock().unwrap();
                if let Some(Data::Collection(c)) = store.get_mut("collection").and_then(Slot::edit) {
                    c.likes_count = count;
                    c.likes_preview = tracks;
                }
                drop(store);
                (self.notify)();
            }
        }
    }

    fn load(&self, key: &str, slot_gen: u64) {
        let (api, vk, uid, store, notify, key) = (
            self.api.clone(),
            self.vk.clone(),
            self.uid.clone(),
            self.store.clone(),
            self.notify.clone(),
            key.to_string(),
        );
        std::thread::spawn(move || loop {
            let vk_cur = vk.lock().unwrap().clone();
            let res = fetch(&api, vk_cur.as_ref(), &uid, &key).map(Arc::new);
            if let Err(e) = &res {
                log(format!("{key}: {e}"));
            }
            let mut st = store.lock().unwrap();
            let Some(slot) = st.get_mut(&key) else {
                break;
            };
            if slot.gen != slot_gen {
                break;
            }
            if std::mem::take(&mut slot.refresh_again) {
                continue;
            }
            match (&slot.data, res) {
                (Some(Ok(_)), Err(_)) => {}
                (_, res) => slot.data = Some(res),
            }
            slot.loading = false;
            drop(st);
            notify();
            break;
        });
    }

    pub fn say(&self, msg: impl Into<String>) {
        *self.toast.lock().unwrap() = Some((msg.into(), Instant::now()));
        (self.notify)();
    }

    /// «Слушать» у исполнителя: все его треки по кругу (Яндекс) или в VK Микс (VK).
    pub fn play_artist(&self, player: &Player, id: &str, name: &str, start: Option<String>) {
        if let Some(raw) = id.strip_prefix("vk:") {
            let Some(vk) = self.vk() else {
                self.say("Войдите в VK Музыку");
                return;
            };
            let (player, id, raw, name, me) = (
                player.clone(),
                id.to_string(),
                raw.to_string(),
                name.to_string(),
                self.clone(),
            );
            std::thread::spawn(move || match vk.artist_audios(&raw, 100, 0) {
                Ok(tracks) => {
                    if tracks.is_empty() {
                        return me.say("У исполнителя нет доступных треков в VK");
                    }
                    let start = start
                        .and_then(|sid| tracks.iter().position(|track| track.id == sid))
                        .unwrap_or(0);
                    player.send(Cmd::PlayList {
                        source: Source::List { kind: ListKind::Artist, id, title: name },
                        tracks,
                        start,
                        after: After::Wave(Source::VkMix),
                    });
                }
                Err(e) => me.say(format!("Не удалось загрузить треки исполнителя VK: {e}")),
            });
            return;
        }
        let (api, player, id, name, me) = (self.api.clone(), player.clone(), id.to_string(), name.to_string(), self.clone());
        std::thread::spawn(move || match api.artist_tracks(&id) {
            Ok(tracks) => {
                let start = match start {
                    Some(id) => match tracks.iter().position(|track| track.id == id) {
                        Some(index) => index,
                        None => return me.say("Выбранный трек не найден в списке исполнителя"),
                    },
                    None => 0,
                };
                player.send(Cmd::PlayList {
                    source: Source::List { kind: ListKind::Artist, id, title: name },
                    tracks,
                    start,
                    after: After::Loop,
                });
            }
            Err(e) => me.say(format!("Не удалось загрузить треки исполнителя: {e}")),
        });
    }

    /// `what` — название для тоста: трек, альбом или плейлист целиком.
    pub fn add_to_playlist(&self, pl: &Playlist, tracks: Vec<Track>, what: String) {
        let (me, pl) = (self.clone(), pl.clone());
        std::thread::spawn(move || match me.api.add_to_playlist(&me.uid, &pl.kind, &tracks) {
            Ok(()) => {
                me.say(format!("«{what}» добавлен в «{}»", pl.title));
                me.refresh(&format!("playlist:{}:{}", pl.uid, pl.kind));
                me.refresh("playlists");
            }
            Err(e) => me.say(format!("Не удалось добавить в плейлист: {e}")),
        });
    }

    /// Очистить историю поиска на сервере и в кэше стартового поиска.
    pub fn clear_search_history(&self) {
        let me = self.clone();
        std::thread::spawn(move || match me.api.clear_search_history(&me.uid) {
            Ok(()) => {
                {
                    let mut store = me.store.lock().unwrap();
                    if let Some(Data::SearchLanding(l)) = store.get_mut("search-landing").and_then(Slot::edit) {
                        l.history.clear();
                    }
                }
                me.say("История удалена");
            }
            Err(e) => me.say(format!("Не удалось очистить историю: {e}")),
        });
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_like_updates_open_and_cached_favorites() {
        let track = |i: u32| crate::api::parse_track(&serde_json::json!({"id": i, "title": format!("Track {i}")})).unwrap();
        let tracks: Vec<_> = (1..=12).map(track).collect();
        let net = Net::new(Api::new(""), "test".into(), Arc::new(|| {}));
        let slot = |data| Slot { data: Some(Ok(Arc::new(data))), loading: false, refresh_again: false, at: Instant::now(), gen: 1 };
        let collection = Collection { likes_count: 12, likes_preview: tracks[..8].to_vec(), ..Default::default() };
        let list = ListData { kind: ListKind::Likes, title: String::new(), covers: vec![], tracks, playlist: None, album: None, artist: None };
        {
            let mut store = net.store.lock().unwrap();
            store.insert("collection".into(), slot(Data::Collection(collection)));
            store.insert("likes".into(), slot(Data::List(list)));
        }
        let snapshot = |key: &str| net.get(key).unwrap().unwrap();
        let open = snapshot("likes");
        for (liked, first, count) in [(true, "99", 13), (true, "99", 13), (false, "1", 12), (false, "1", 12)] {
            net.like_saved(&track(99), liked);
            let (list, collection) = (snapshot("likes"), snapshot("collection"));
            let (Data::List(l), Data::Collection(c)) = (&*list, &*collection) else { panic!("favorites cache") };
            assert!(!Arc::ptr_eq(&list, &open));
            assert_eq!(l.tracks.len(), count);
            assert_eq!(c.likes_count, count as u64);
            assert_eq!(c.likes_preview.len(), 8);
            assert_eq!(c.likes_preview[0].id, first);
            assert!(c.likes_preview.iter().zip(&l.tracks).all(|(a, b)| a.id == b.id));
        }
        net.dislike_saved(&track(2));
        net.dislike_saved(&track(2));
        let (list, collection) = (snapshot("likes"), snapshot("collection"));
        let (Data::List(list), Data::Collection(c)) = (&*list, &*collection) else { unreachable!() };
        assert!(!list.tracks.iter().chain(&c.likes_preview).any(|t| t.id == "2"));
        assert_eq!(c.likes_count, 11);
        let Data::List(original) = &*open else { unreachable!() };
        assert_eq!(original.tracks[0].id, "1");

        // Коллекцию уже загрузили, а «Мне нравится» ещё не открывали.
        net.store.lock().unwrap().remove("likes");
        net.like_saved(&track(77), true);
        let preview = snapshot("collection");
        let Data::Collection(c) = &*preview else { unreachable!() };
        assert_eq!((c.likes_count, c.likes_preview[0].id.as_str()), (12, "77"));
        assert!(net.peek("likes").is_none());
        net.store.lock().unwrap().get_mut("collection").unwrap().loading = true;
        net.like_saved(&track(78), true);
        assert!(net.store.lock().unwrap()["collection"].refresh_again);
    }

    #[test]
    fn words() {
        assert_eq!(tracks_word(1), "1 трек");
        assert_eq!(tracks_word(3), "3 трека");
        assert_eq!(tracks_word(11), "11 треков");
        assert_eq!(listeners_word(1964082), "1\u{2008}964\u{2008}082 слушателя в месяц");
    }

    #[test]
    fn set_vk_does_not_resurrect_removed_inflight_vk_key() {
        let net = Net::new(Api::new(""), "test".into(), Arc::new(|| {}));
        assert!(net.get("vk:collection").is_none());
        net.set_vk(None);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(net.peek("vk:collection").is_none(), "удалённый ключ vk: не должен воскресать после завершения потока");
    }
}
