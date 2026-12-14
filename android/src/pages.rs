//! Светлые страницы: стек живёт в UI-потоке, данные качаются в фоне.

use crate::api::{self, Api, Track};
use crate::config::log;
use crate::landing::{self, LBlock, LCard};
use crate::player::{After, Cmd, ListKind, Player, Shared, Source};
use crate::save::list_dir;
use crate::vk_api::VkApi;
use crate::{now, sys, toast, App, Icons, PBlock, PCard, PPage, PRow, Pages, IMAGES};
use chrono::{Datelike, NaiveDate};
use serde_json::Value;
use slint::{Color, ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

// Виды блоков, те же в pages.slint (global K).
const CARDS: i32 = 1;
const ARTISTS: i32 = 2;
const TRACKS: i32 = 3;
const PAIR: i32 = 4;
const PROMO: i32 = 5;
const VIBES: i32 = 6;
const WAVE: i32 = 7;
const CONCERTS: i32 = 8;
const SHORTCUTS: i32 = 9;
const LINK: i32 = 10;
const ABOUT: i32 = 11;
const TILES: i32 = 12;
const MIXES: i32 = 13;
const CHIPS: i32 = 14;
const SUGGEST: i32 = 15;
const ARTIST_HEAD: i32 = 16;
const LIST_HEAD: i32 = 17;
const PLAY: i32 = 18;
const BANNERS: i32 = 19;
const GRID: i32 = 20;
const TEXT: i32 = 21;
const LIKES_HEAD: i32 = 22;
const ROWS: i32 = 23;
const EMPTY: i32 = 24;
const HEADING: i32 = 25;
const ALBUM_HEAD: i32 = 26;
const NUMBERED: i32 = 27;
const RELEASES: i32 = 28;

const FEED: &str = "/concerts/feed";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Home,
    Concerts,
    Collection,
    Search,
    Results(String),
    Landing(String, usize, String),
    Artist(String),
    ArtistTracks(String),
    ArtistAlbums(String),
    ArtistPlaylists(String),
    Similar(String),
    About(String),
    Album(String),
    Playlist(String, String),
    Likes,
    LikedArtists,
    Dislikes,
    Playlists,
    Albums,
    History,
    Block(String, String, String),
    VkHome,
    VkCollection,
    VkLikes,
    VkPlaylists,
    VkPlaylist(String, String),
    VkSearch,
    VkResults(String),
}

/// Что делают кнопки шапки: лайк, трейлер, слушать, поделиться.
#[derive(Clone, Debug, Default)]
enum Entity {
    #[default]
    None,
    Artist(String),
    Album(String),
    Playlist(String, String),
}

#[derive(Clone, Default)]
struct Block {
    kind: i32,
    title: String,
    subtitle: String,
    more: Option<Key>,
    artists: Vec<api::Named>,
    cards: Vec<LCard>,
    tabs: Vec<(String, Vec<LCard>)>,
    chip: usize,
    tracks: Vec<Track>,
    pos: Vec<String>,
    image: Option<String>,
    text: String,
    bg: Option<[u8; 3]>,
    liked: bool,
    disliked: bool,
    /// Выпуски подкаста: под названием дата.
    dates: bool,
}

impl Block {
    fn new(kind: i32, title: &str) -> Self {
        Block { kind, title: title.to_string(), ..Default::default() }
    }

    fn cards(kind: i32, title: &str, cards: Vec<LCard>) -> Self {
        Block { cards, ..Block::new(kind, title) }
    }

    fn tracks(title: &str, tracks: Vec<Track>) -> Self {
        Block { tracks, ..Block::new(TRACKS, title) }
    }

    fn more(mut self, key: Key) -> Self {
        self.more = Some(key);
        self
    }

    fn is_empty(&self) -> bool {
        matches!(self.kind, CARDS | ARTISTS | MIXES | PROMO | BANNERS | GRID | CONCERTS | PAIR | TILES | ROWS | SUGGEST | VIBES | RELEASES)
            && self.cards.is_empty()
            && self.tabs.iter().all(|t| t.1.is_empty())
            || matches!(self.kind, TRACKS | NUMBERED) && self.tracks.is_empty()
    }

    /// Карточки выбранной вкладки блока, если вкладки есть.
    fn shown_cards(&self) -> &[LCard] {
        match self.tabs.get(self.chip) {
            Some((_, c)) => c,
            None => &self.cards,
        }
    }
}

#[derive(Clone, Default)]
struct PageData {
    title: String,
    overlay: bool,
    has_search: bool,
    head: Vec<Block>,
    /// Вкладки страницы («Популярное / История»): полоса вкладок встаёт после head.
    tabs: Vec<(String, Vec<Block>)>,
    tab: usize,
    entity: Entity,
}

impl PageData {
    fn new(title: &str, head: Vec<Block>) -> Self {
        PageData { title: title.to_string(), head: head.into_iter().filter(|b| !b.is_empty()).collect(), ..Default::default() }
    }

    fn visible(&self) -> Vec<&Block> {
        let mut out: Vec<&Block> = self.head.iter().collect();
        if let Some((_, blocks)) = self.tabs.get(self.tab) {
            out.extend(blocks.iter());
        }
        out
    }

    fn visible_mut(&mut self, i: usize) -> Option<&mut Block> {
        let n = self.head.len();
        if i < n {
            return self.head.get_mut(i);
        }
        let tab = self.tab;
        self.tabs.get_mut(tab).and_then(|(_, b)| b.get_mut(i - n))
    }

    fn tracks(&self) -> &[Track] {
        self.visible().into_iter().find(|b| matches!(b.kind, TRACKS | NUMBERED)).map_or(&[], |b| &b.tracks)
    }

    /// Играет трек с этой страницы, у исполнителя — его волна, у плейлиста/альбома — его очередь (#267).
    fn is_playing(&self, now: &Shared) -> bool {
        if now.track.is_none() {
            return false;
        }
        match &self.entity {
            Entity::Artist(id) => matches!(&now.source, Source::Seed { station, .. } if station.strip_prefix("artist:") == Some(id)),
            Entity::Playlist(owner, playlist) => matches!(
                &now.source,
                Source::List { kind: ListKind::Playlist, id, .. }
                    if id.split_once(':') == Some((owner.as_str(), playlist.as_str()))
            ),
            Entity::Album(album) => matches!(&now.source, Source::List { kind: ListKind::Album, id, .. } if id == album),
            Entity::None => now.track.as_ref().is_some_and(|now| self.tracks().iter().any(|t| t.id == now.id)),
        }
    }
}

struct Entry {
    id: u64,
    key: Key,
    data: Option<PageData>,
    error: String,
    scroll: f32,
    blocks: Rc<VecModel<PBlock>>,
    parts: Vec<Part>,
}

/// Сколько треков в одной части списка: ListView создаёт только видимые части.
const PART_ROWS: usize = 40;

/// Блок на экране: блок страницы `block` и его треки `rows`. Длинный список треков
/// режется на части, иначе «Мне нравится» на тысячи треков создаёт все строки сразу.
struct Part {
    block: usize,
    rows: Range<usize>,
    loaded: bool,
}

fn parts_of(block: usize, b: &Block) -> Vec<Part> {
    let n = b.tracks.len();
    if !matches!(b.kind, TRACKS | NUMBERED) || n <= PART_ROWS {
        return vec![Part { block, rows: 0..n, loaded: false }];
    }
    (0..n).step_by(PART_ROWS).map(|s| Part { block, rows: s..(s + PART_ROWS).min(n), loaded: false }).collect()
}

struct St {
    ui: slint::Weak<App>,
    api: Option<Arc<Api>>,
    vk: Option<VkApi>,
    vk_mode: bool,
    player: Player,
    stack: Vec<Entry>,
    tab: i32,
    serial: u64,
    cache: HashMap<Key, PageData>,
    search_timer: slint::Timer,
    /// Номер запроса поиска: устаревшие ответы не показываются.
    search_seq: u64,
    menu_track: Option<Track>,
}

thread_local! {
    static ST: RefCell<Option<St>> = const { RefCell::new(None) };
    static ARTIST_LIST: RefCell<Vec<api::Named>> = RefCell::default();
    // Вне ST: `IMAGES.get` при cache-hit вызывает колбэк синхронно внутри `with(|s| ...)`.
    static VIEWER_GEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

const MAX_PAGE_CACHE: usize = 40;

pub fn clear_cache() {
    with(|s| s.cache.clear());
}

fn with<R>(f: impl FnOnce(&mut St) -> R) -> Option<R> {
    ST.with(|s| s.borrow_mut().as_mut().map(f))
}

pub fn set_vk(vk: Option<VkApi>) {
    with(|s| {
        s.vk = vk;
        s.cache.retain(|k, _| !k.is_vk());
    });
}

pub fn set_vk_mode(on: bool) {
    with(|s| {
        s.cancel_search();
        s.vk_mode = on;
        if let Some(top) = s.stack.last().map(|e| e.key.clone()) {
            let swapped = match (on, &top) {
                (true, Key::Home) => Some(Key::VkHome),
                (false, Key::VkHome) => Some(Key::Home),
                (true, Key::Collection) => Some(Key::VkCollection),
                (false, Key::VkCollection) => Some(Key::Collection),
                (true, Key::Search) => Some(Key::VkSearch),
                (false, Key::VkSearch) => Some(Key::Search),
                _ => None,
            };
            if let Some(next) = swapped {
                s.stack.pop();
                s.open(next);
            }
        }
    });
}

pub fn refresh_vk() {
    with(|s| {
        s.cache.retain(|k, _| !k.is_vk());
        if let Some(top) = s.stack.last().map(|e| e.key.clone()).filter(|k| k.is_vk()) {
            s.stack.pop();
            s.open(top);
        }
    });
}

impl Key {
    fn is_vk(&self) -> bool {
        matches!(
            self,
            Key::VkHome | Key::VkCollection | Key::VkLikes | Key::VkPlaylists | Key::VkPlaylist(_, _) | Key::VkSearch | Key::VkResults(_)
        )
    }
}

pub fn start(ui: &App, api: Option<Arc<Api>>, player: Player) {
    ST.with(|s| {
        if let Some(old) = s.borrow_mut().take() {
            old.search_timer.stop();
        }
        *s.borrow_mut() = Some(St {
            ui: ui.as_weak(),
            api,
            vk: None,
            vk_mode: false,
            player,
            stack: Vec::new(),
            tab: 0,
            serial: 0,
            cache: HashMap::new(),
            search_timer: slint::Timer::default(),
            search_seq: 0,
            menu_track: None,
        })
    });
    ui.on_tab_clicked(tab);
    let p = ui.global::<Pages>();
    p.on_back(back);
    p.on_open_search(|| {
        let vk = with(|s| s.vk_mode || s.api.is_none()).unwrap_or(false);
        push(if vk { Key::VkSearch } else { Key::Search });
    });
    p.on_card(|b, i| card(part(b).0, i as usize));
    p.on_track(|b, i| {
        let (b, first) = part(b);
        track(b, first + i as usize)
    });
    p.on_appeared(|b| {
        with(|s| s.load_part(b as usize));
    });
    p.on_more(|b| more(part(b).0));
    p.on_chip(|b, i| chip(part(b).0, i as usize));
    p.on_action(|b, n| action(part(b).0, n));
    p.on_search_edited(|t| search_edited(t.to_string(), Duration::from_millis(450)));
    p.on_search_submit(|t| search_edited(t.to_string(), Duration::ZERO));
    p.on_show_keyboard(sys::show_keyboard);
    p.on_hide_keyboard(sys::hide_keyboard);
    p.on_menu(|b, i| {
        let (b, first) = part(b);
        menu(b, first + i as usize)
    });
    p.on_menu_action(menu_action);
    p.on_pick(|i| pick(i as usize));
    p.on_pick_artist(|i| {
        if let Some(a) = ARTIST_LIST.with(|list| list.borrow().get(i as usize).cloned()) {
            open_artist(&a);
        }
    });
}

/// Полный сброс стека страниц и таймера поиска при выходе.
pub fn clear(ui: &App) {
    VIEWER_GEN.with(|g| g.set(g.get().wrapping_add(1)));
    ST.with(|s| {
        if let Some(old) = s.borrow_mut().take() {
            old.search_timer.stop();
        }
    });
    ARTIST_LIST.with(|list| list.borrow_mut().clear());
    let p = ui.global::<Pages>();
    p.set_shown(false);
    p.set_menu_open(false);
    p.set_pick_open(false);
    p.set_artists_open(false);
    p.set_viewer_open(false);
    p.set_viewer(Image::default());
    p.set_query("".into());
}

/// Открыть исполнителя (для VK-треков ищем профиль на Яндекс Музыке по имени).
pub fn open_artist(artist: &api::Named) {
    if !artist.id.is_empty() && !artist.id.starts_with("vk:") {
        open(&format!("artist:{}", artist.id));
        return;
    }
    let raw = artist.name.trim();
    if raw.is_empty() {
        return;
    }
    let Some(api) = with(|s| s.api.clone()).flatten() else {
        toast("Войдите в Яндекс Музыку для открытия профиля исполнителя");
        return;
    };
    let query = raw.to_string();
    std::thread::spawn(move || {
        let mut candidates = vec![query.clone()];
        if let Some((first, _)) = query.split_once(',').or_else(|| query.split_once(" feat.")).or_else(|| query.split_once(" & ")) {
            let f = first.trim();
            if !f.is_empty() && !f.eq_ignore_ascii_case(&query) {
                candidates.push(f.to_string());
            }
        }
        let mut found_id: Option<String> = None;
        for q in &candidates {
            if let Ok(res) = api.search(q, "artist") {
                if !res.artists.is_empty() {
                    let q_low = q.to_lowercase();
                    let picked = res.artists.iter().find(|a| a.name.to_lowercase() == q_low).unwrap_or(&res.artists[0]);
                    found_id = Some(picked.id.clone());
                    break;
                }
            }
        }
        let _ = slint::invoke_from_event_loop(move || match found_id {
            Some(id) => open(&format!("artist:{id}")),
            None => toast("Исполнитель не найден"),
        });
    });
}

/// Одного исполнителя открывает сразу, из нескольких даёт выбрать в шторке.
pub fn open_artists(artists: &[api::Named]) {
    match artists {
        [] => {}
        [one] => open_artist(one),
        many => {
            let Some(ui) = crate::UI.get().and_then(|w| w.upgrade()) else { return };
            ARTIST_LIST.with(|list| *list.borrow_mut() = many.to_vec());
            let names: Vec<SharedString> = many.iter().map(|a| a.name.as_str().into()).collect();
            let pages = ui.global::<Pages>();
            pages.set_artist_names(ModelRc::new(VecModel::from(names)));
            pages.set_artists_open(true);
        }
    }
}

fn tab(t: i32) {
    with(|s| {
        s.cancel_search();
        if s.stack.last().is_some_and(|e| matches!(e.key, Key::Search | Key::VkSearch)) {
            sys::hide_keyboard();
        }
        let Some(ui) = s.ui.upgrade() else { return };
        if t == 0 {
            s.stack.clear();
            s.tab = 0;
            ui.set_tab(0);
            ui.global::<Pages>().set_shown(false);
            return;
        }
        if s.tab == t && s.stack.len() > 1 {
            s.stack.truncate(1);
            s.show();
            return;
        }
        if t == 2 && s.api.is_none() {
            return;
        }
        s.tab = t;
        ui.set_tab(t);
        s.stack.clear();
        let vk = s.vk_mode || s.api.is_none();
        let key = match t {
            1 => if vk { Key::VkHome } else { Key::Home },
            2 => Key::Concerts,
            _ => if vk { Key::VkCollection } else { Key::Collection },
        };
        s.open(key);
    });
}

fn push(key: Key) {
    with(|s| s.open(key));
}

fn back() {
    with(|s| {
        s.cancel_search();
        if s.stack.last().is_some_and(|e| matches!(e.key, Key::Search | Key::VkSearch)) {
            sys::hide_keyboard();
        }
        if let Some(ui) = s.ui.upgrade() {
            ui.invoke_refocus();
        }
        if s.stack.len() > 1 {
            s.stack.pop();
            s.show();
        } else {
            s.stack.clear();
            s.tab = 0;
            if let Some(ui) = s.ui.upgrade() {
                ui.set_tab(0);
                ui.global::<Pages>().set_shown(false);
            }
        }
    });
}

impl St {
    fn cancel_search(&mut self) {
        self.search_timer.stop();
        self.search_seq += 1;
    }

    fn open(&mut self, key: Key) {
        self.cancel_search();
        let Some(ui) = self.ui.upgrade() else { return };
        if self.stack.last().is_some_and(|e| matches!(e.key, Key::Search | Key::VkSearch)) && !matches!(key, Key::Search | Key::VkSearch) {
            sys::hide_keyboard();
        }
        if let Some(top) = self.stack.last_mut() {
            top.scroll = ui.global::<Pages>().get_scroll();
        }
        if key == Key::Search || key == Key::VkSearch {
            ui.global::<Pages>().set_query("".into());
        }
        self.serial += 1;
        let id = self.serial;
        let cached = self.cache.get(&key).cloned();
        self.stack.push(Entry { id, key: key.clone(), data: cached.clone(), error: String::new(), scroll: 0.0, blocks: Rc::new(VecModel::default()), parts: Vec::new() });
        self.show();
        if cached.is_some()
            && !matches!(
                key,
                Key::Collection
                    | Key::Likes
                    | Key::LikedArtists
                    | Key::Dislikes
                    | Key::Playlists
                    | Key::Albums
                    | Key::History
                    | Key::VkCollection
                    | Key::VkLikes
                    | Key::VkPlaylists
            )
        {
            return;
        }
        let (api, vk, uid) = (self.api.clone(), self.vk.clone(), now::uid());
        std::thread::spawn(move || {
            let res = fetch(api.as_deref(), vk.as_ref(), &uid, &key);
            let _ = slint::invoke_from_event_loop(move || {
                with(|s| s.loaded(id, key, res));
            });
        });
    }

    fn cache_put(&mut self, key: Key, data: PageData) {
        if self.cache.len() >= MAX_PAGE_CACHE && !self.cache.contains_key(&key) {
            let victim = self
                .cache
                .keys()
                .find(|k| !self.stack.iter().any(|e| &e.key == *k))
                .or_else(|| self.cache.keys().next())
                .cloned();
            if let Some(k) = victim {
                self.cache.remove(&k);
            }
        }
        self.cache.insert(key, data);
    }

    fn loaded(&mut self, id: u64, key: Key, res: Result<PageData, String>) {
        if matches!(key, Key::Search | Key::VkSearch) {
            if let Some(ui) = self.ui.upgrade() {
                if !ui.global::<Pages>().get_query().trim().is_empty() {
                    if let Ok(d) = res {
                        self.cache_put(key, d);
                    }
                    return;
                }
            }
        }
        let Some(pos) = self.stack.iter().position(|e| e.id == id) else {
            if let Ok(d) = res {
                self.cache_put(key, d);
            }
            return;
        };
        let had_data = self.stack[pos].data.is_some();
        match res {
            Ok(d) => {
                self.cache_put(key, d.clone());
                let e = &mut self.stack[pos];
                e.data = Some(d);
                e.error.clear();
            }
            Err(err) => {
                log(format!("страница {key:?}: {err}"));
                let e = &mut self.stack[pos];
                if e.data.is_none() {
                    e.error = format!("Не удалось загрузить: {err}");
                }
            }
        }
        if self.stack.last().is_some_and(|e| e.id == id) {
            if had_data {
                if let Some(ui) = self.ui.upgrade() {
                    if let Some(top) = self.stack.last_mut() {
                        top.scroll = ui.global::<Pages>().get_scroll();
                    }
                }
            }
            self.show();
        }
    }

    /// Показать верх стека: собрать модели и докачать картинки.
    fn show(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let pages = ui.global::<Pages>();
        let is_root = self.stack.len() == 1 && self.tab != 0;
        let Some(e) = self.stack.last_mut() else {
            pages.set_shown(false);
            return;
        };
        // Лайк исполнителя знает только UI-поток.
        if let Some(d) = e.data.as_mut() {
            if let (Entity::Artist(id), Some(h)) = (&d.entity, d.head.first_mut()) {
                if h.kind == ARTIST_HEAD {
                    h.liked = now::artist_liked(id);
                    h.disliked = now::artist_disliked(id);
                }
            }
        }
        let icons = ui.get_icons();
        let visible = e.data.as_ref().map(|d| d.visible()).unwrap_or_default();
        e.parts = visible.iter().enumerate().flat_map(|(i, b)| parts_of(i, b)).collect();
        let blocks: Vec<PBlock> = e.parts.iter().map(|p| pblock(visible[p.block], p.rows.clone(), &icons)).collect();
        e.blocks = Rc::new(VecModel::from(blocks));
        let d = e.data.as_ref();
        pages.set_page(PPage {
            title: d.map(|d| d.title.clone()).unwrap_or_else(|| title_of(&e.key)).into(),
            overlay: d.is_some_and(|d| d.overlay),
            search: matches!(e.key, Key::Search | Key::VkSearch),
            has_search: d.is_some_and(|d| d.has_search),
            has_vk_toggle: is_root && matches!(e.key, Key::Home | Key::VkHome | Key::Collection | Key::VkCollection),
            has_profile: is_root && matches!(e.key, Key::Collection | Key::VkCollection),
            root: is_root,
            loading: e.data.is_none() && e.error.is_empty(),
            error: e.error.clone().into(),
            blocks: ModelRc::from(e.blocks.clone()),
        });
        pages.set_scroll(e.scroll);
        pages.set_shown(true);
    }

    fn top(&self) -> Option<&Entry> {
        self.stack.last()
    }

    /// Блок страницы и сдвиг его треков для блока на экране.
    fn part(&self, shown: usize) -> (usize, usize) {
        self.top().and_then(|e| e.parts.get(shown)).map_or((shown, 0), |p| (p.block, p.rows.start))
    }

    /// Картинки части грузятся, когда она впервые попала на экран.
    fn load_part(&mut self, shown: usize) {
        let Some(ui) = self.ui.upgrade() else { return };
        let scale = ui.window().scale_factor();
        let Some(e) = self.stack.last_mut() else { return };
        let Some(p) = e.parts.get_mut(shown).filter(|p| !p.loaded) else { return };
        let Some(block) = e.data.as_ref().and_then(|d| d.visible().get(p.block).copied()) else { return };
        p.loaded = true;
        load_block_images(&e.blocks, shown, block, p.rows.clone(), scale);
    }

    fn block(&self, b: usize) -> Option<Block> {
        self.top()?.data.as_ref()?.visible().get(b).map(|b| (*b).clone())
    }

    fn play(&self, tracks: Vec<Track>, start: usize, kind: ListKind, id: String, title: String) {
        if tracks.is_empty() {
            return;
        }
        let is_vk = tracks.get(start).is_some_and(|t| crate::vk_api::is_vk_track(&t.id))
            || self.stack.last().is_some_and(|e| e.key.is_vk());
        let wave = if is_vk { Source::VkMix } else { Source::Wave };
        self.player.send(Cmd::PlayList { source: Source::List { kind, id, title }, tracks, start, after: After::Wave(wave) });
    }

    /// Источник для плеера по открытой странице.
    fn list_source(&self) -> (ListKind, String, String) {
        let Some(e) = self.top() else { return (ListKind::Tracks, String::new(), String::new()) };
        let title = e.data.as_ref().map(|d| d.title.clone()).unwrap_or_default();
        match &e.key {
            Key::Album(id) => (ListKind::Album, id.clone(), title),
            Key::Playlist(u, k) | Key::VkPlaylist(u, k) => (ListKind::Playlist, format!("{u}:{k}"), title),
            Key::Artist(id) | Key::ArtistTracks(id) => (ListKind::Artist, id.clone(), title),
            Key::Likes | Key::VkLikes => (ListKind::Likes, "likes".into(), title),
            _ => (ListKind::Tracks, String::new(), title),
        }
    }

    fn rebuild_block(&mut self, b: usize) {
        let Some(ui) = self.ui.upgrade() else { return };
        let icons = ui.get_icons();
        let scale = ui.window().scale_factor();
        let Some(e) = self.stack.last() else { return };
        let Some(block) = e.data.as_ref().and_then(|d| d.visible().get(b).copied()) else { return };
        for (shown, p) in e.parts.iter().enumerate().filter(|(_, p)| p.block == b) {
            e.blocks.set_row_data(shown, pblock(block, p.rows.clone(), &icons));
            load_block_images(&e.blocks, shown, block, p.rows.clone(), scale);
        }
    }
}

fn title_of(key: &Key) -> String {
    match key {
        Key::Home => "Что послушать".into(),
        Key::Concerts => "Концерты рядом".into(),
        Key::Collection => "Коллекция".into(),
        Key::ArtistTracks(_) => "Все треки".into(),
        Key::Likes => "Мне нравится".into(),
        Key::LikedArtists => "Любимые исполнители".into(),
        Key::Dislikes => "Ваши дизлайки".into(),
        Key::Playlists => "Плейлисты".into(),
        Key::Albums => "Альбомы".into(),
        Key::History => "История".into(),
        Key::VkHome => "VK Музыка".into(),
        Key::VkCollection => "Коллекция VK".into(),
        Key::VkLikes => "Мои аудиозаписи VK".into(),
        Key::VkPlaylists => "Плейлисты VK".into(),
        Key::Landing(_, _, t) | Key::Block(_, _, t) => t.clone(),
        _ => String::new(),
    }
}

// ---------- клики ----------

/// Блок страницы и сдвиг треков для номера блока на экране.
fn part(shown: i32) -> (usize, usize) {
    let shown = shown as usize;
    with(|s| s.part(shown)).unwrap_or((shown, 0))
}

fn card(b: usize, i: usize) {
    let target = with(|s| {
        let block = s.block(b)?;
        let c = block.shown_cards().get(i)?.clone();
        Some((c.target, c.title))
    })
    .flatten();
    if let Some((target, title)) = target {
        open_target(&target, &title);
    }
}

/// Открыть страницу поверх волны или плеера: album:ID, artist:ID, playlists.
pub fn open(target: &str) {
    open_target(target, "");
}

fn open_target(target: &str, title: &str) {
    let (kind, arg) = target.split_once(':').unwrap_or((target, ""));
    let key = match kind {
        "album" => Key::Album(arg.into()),
        "playlist" => match arg.split_once(':') {
            Some((u, k)) if u.starts_with("vk_") => Key::VkPlaylist(u.into(), k.into()),
            Some((u, k)) => Key::Playlist(u.into(), k.into()),
            None => return,
        },
        "vk" => match arg {
            "likes" => Key::VkLikes,
            "playlists" => Key::VkPlaylists,
            "collection" => Key::VkCollection,
            _ => return,
        },
        "artist" => Key::Artist(arg.into()),
        "likes" => Key::Likes,
        "history" => Key::History,
        "playlists" => Key::Playlists,
        "albums" => Key::Albums,
        "landing" => {
            let mut p = arg.splitn(2, ':');
            let skel = p.next().unwrap_or("main").to_string();
            let tab = p.next().and_then(|t| t.parse().ok()).unwrap_or(0);
            Key::Landing(skel, tab, title.into())
        }
        "tag" | "query" => {
            let q = if kind == "query" { arg } else { title };
            with(|s| {
                let search_key = if s.vk_mode || s.api.is_none() { Key::VkSearch } else { Key::Search };
                s.open(search_key);
                if let Some(ui) = s.ui.upgrade() {
                    ui.global::<Pages>().set_query(q.into());
                }
            });
            search_edited(q.to_string(), Duration::ZERO);
            return;
        }
        "station" => {
            with(|s| {
                s.player.send(Cmd::Wave(Source::Seed { station: arg.into(), header: "Моя волна".into(), title: title.into() }));
                s.player.send(Cmd::Resume);
            });
            return;
        }
        "url" => return sys::open_url(arg),
        "concert" => return sys::open_url(&format!("https://music.yandex.ru/concert/{arg}")),
        _ => return,
    };
    push(key);
}

fn track(b: usize, i: usize) {
    with(|s| {
        let Some(block) = s.block(b) else { return };
        let current = s.player.state().track.map(|t| t.id);
        if current.is_some() && block.tracks.get(i).map(|t| &t.id) == current.as_ref() {
            s.player.send(Cmd::PlayPause);
            return;
        }
        let (kind, id, title) = s.list_source();
        let title = if title.is_empty() { block.title.clone() } else { title };
        s.play(block.tracks, i, kind, id, title);
    });
}

fn menu(b: usize, i: usize) {
    with(|s| {
        let Some(t) = s.block(b).and_then(|b| b.tracks.get(i).cloned()) else { return };
        let Some(ui) = s.ui.upgrade() else { return };
        let pages = ui.global::<Pages>();
        let mut row = prow(&t, None);
        let expected_id = t.id.clone();
        pages.set_menu_track(row.clone());
        pages.set_menu_liked(s.player.is_liked(&t.id));
        pages.set_menu_open(true);
        let px = ((80.0 * ui.window().scale_factor()).round() as u32).min(1000);
        if let Some(url) = crate::covers::track_url(&t, px) {
            let weak = s.ui.clone();
            IMAGES.with(|images| {
                images.get(&url, px, move |img| {
                    // Без обращения к ST: при cache-hit колбэк вызывается синхронно внутри with().
                    if let Some(ui) = weak.upgrade() {
                        let p = ui.global::<Pages>();
                        if p.get_menu_open() && p.get_menu_track().id.as_str() == expected_id {
                            row.cover = img.clone();
                            p.set_menu_track(row.clone());
                        }
                    }
                })
            });
        }
        s.menu_track = Some(t);
    });
}

fn menu_action(n: i32) {
    let Some((t, player, _api)) = with(|s| s.menu_track.clone().map(|t| (t, s.player.clone(), s.api.clone()))).flatten() else { return };
    let is_vk = crate::vk_api::is_vk_track(&t.id);
    match n {
        0 => {
            if is_vk {
                player.send(Cmd::VkMix);
                player.send(Cmd::Resume);
            } else {
                player.send(Cmd::Wave(Source::Seed { station: format!("track:{}", t.id), header: "Моя волна по треку".into(), title: t.title.clone() }));
                player.send(Cmd::Resume);
            }
        }
        1 => {
            let liked = !player.is_liked(&t.id);
            player.send(Cmd::LikeTrack(t, None));
            with(|s| {
                if let Some(ui) = s.ui.upgrade() {
                    ui.global::<Pages>().set_menu_liked(liked);
                }
            });
        }
        2 | 3 => player.send(Cmd::Enqueue { tracks: vec![t], next: n == 2 }),
        4 => sys::share(&crate::track_link(&t)),
        6 => {
            if !is_vk {
                if let Some(a) = &t.album_id {
                    open(&format!("album:{a}"));
                }
            }
        }
        7 => open_artists(&t.artist_list),
        8 => player.send(Cmd::DislikeTrack(t, None)),
        _ => {}
    }
}

fn pick(i: usize) {
    let Some((t, api)) = with(|s| s.menu_track.clone().map(|t| (t, s.api.clone()))).flatten() else { return };
    if crate::vk_api::is_vk_track(&t.id) {
        toast("Добавление треков VK в плейлисты Яндекса недоступно");
        return;
    }
    let Some(api) = api else { return };
    let Some((uid, list)) = now::playlist(i) else { return };
    std::thread::spawn(move || match api.add_to_playlist(&uid, &list.kind, &[t]) {
        Ok(()) => {
            let _ = slint::invoke_from_event_loop(now::reload_playlists);
        }
        Err(e) => log(format!("добавить в плейлист: {e}")),
    });
}

fn more(b: usize) {
    if let Some(key) = with(|s| s.block(b).and_then(|b| b.more)).flatten() {
        push(key);
    }
}

fn chip(b: usize, i: usize) {
    with(|s| {
        let Some(e) = s.stack.last_mut() else { return };
        let Some(d) = e.data.as_mut() else { return };
        let Some(block) = d.visible_mut(b) else { return };
        if block.kind == CHIPS {
            // Вкладки всей страницы: блоки ниже полосы меняются целиком.
            block.chip = i;
            d.tab = i;
            s.show();
            return;
        }
        block.chip = i;
        s.rebuild_block(b);
    });
}

fn action(b: usize, n: i32) {
    with(|s| {
        let Some(e) = s.top() else { return };
        let Some(d) = e.data.clone() else { return };
        let Some(block) = d.visible().get(b).map(|b| (*b).clone()) else { return };
        match (n, &d.entity) {
            // «Моя волна по исполнителю» и «Слушать» у исполнителя.
            (_, Entity::Album(id)) if block.kind == WAVE => {
                s.player.send(Cmd::Wave(Source::Seed { station: format!("album:{id}"), header: "Моя волна по альбому".into(), title: d.title.clone() }));
                s.player.send(Cmd::Resume);
            }
            (4, _) => {
                let Some(ui) = s.ui.upgrade() else { return };
                let pages = ui.global::<Pages>();
                let info = block.cards.first().cloned().unwrap_or_default();
                pages.set_viewer_title(block.title.clone().into());
                pages.set_viewer_artist(info.title.into());
                pages.set_viewer_year(info.subtitle.into());
                pages.set_viewer_bg(color(block.bg, Color::from_rgb_u8(0x55, 0x55, 0x55)));
                pages.set_viewer(Image::default());
                pages.set_viewer_open(true);
                let gen = VIEWER_GEN.with(|g| {
                    let next = g.get().wrapping_add(1);
                    g.set(next);
                    next
                });
                if let Some(uri) = &block.image {
                    let weak = s.ui.clone();
                    IMAGES.with(|images| {
                        images.get(&api::pic(uri, 1000), 1000, move |img| {
                            if VIEWER_GEN.with(|g| g.get()) == gen {
                                if let Some(ui) = weak.upgrade() {
                                    let p = ui.global::<Pages>();
                                    if p.get_viewer_open() {
                                        p.set_viewer(img.clone());
                                    }
                                }
                            }
                        })
                    });
                }
            }
            (5, Entity::Album(_)) if block.artists.len() > 1 => open_artists(&block.artists),
            (5, _) => {
                if let Some(key) = block.more.clone() {
                    s.open(key);
                }
            }
            (_, Entity::Artist(id)) if block.kind == WAVE || n == 2 => {
                let name = d.title.clone();
                s.player.send(Cmd::Wave(Source::Seed { station: format!("artist:{id}"), header: "Моя волна по исполнителю".into(), title: name }));
                s.player.send(Cmd::Resume);
            }
            (0, Entity::Artist(id)) => {
                now::toggle_artist(id);
                let (liked, disliked) = (now::artist_liked(id), now::artist_disliked(id));
                let mut cached_update = None;
                if let Some(e) = s.stack.last_mut() {
                    if let Some(d) = e.data.as_mut() {
                        if let Some(bl) = d.visible_mut(b) {
                            bl.liked = liked;
                            bl.disliked = disliked;
                        }
                        cached_update = Some((e.key.clone(), d.clone()));
                    }
                }
                if let Some((k, d)) = cached_update {
                    s.cache_put(k, d);
                }
                s.rebuild_block(b);
            }
            (1, Entity::Artist(id)) => {
                let Some(api) = s.api.clone() else { return };
                let p = s.player.clone();
                let id = id.clone();
                std::thread::spawn(move || match api.trailer(&format!("artists/{id}")) {
                    Ok((title, tracks)) => {
                        p.send(Cmd::PlayList { source: Source::List { kind: ListKind::Artist, id, title }, tracks, start: 0, after: After::Wave(Source::Wave) })
                    }
                    Err(e) => log(format!("трейлер: {e}")),
                });
            }
            (2, _) => {
                // Уже играет очередь с этой страницы: кнопка ставит на паузу и снимает с неё (#267).
                if d.is_playing(&s.player.state()) {
                    s.player.send(Cmd::PlayPause);
                    return;
                }
                let tracks = d.tracks().to_vec();
                let (kind, id, title) = s.list_source();
                s.play(tracks, 0, kind, id, title);
            }
            (0, entity @ (Entity::Album(_) | Entity::Playlist(_, _))) => {
                if matches!(&entity, Entity::Playlist(u, _) if u.starts_with("vk_")) {
                    return;
                }
                let (what, key) = match &entity {
                    Entity::Album(id) => ("albums", id.clone()),
                    Entity::Playlist(u, id) => ("playlists", format!("{u}:{id}")),
                    _ => unreachable!(),
                };
                let Some(api) = s.api.clone() else { return };
                let remove = block.liked;
                let uid = now::uid();
                std::thread::spawn(move || {
                    if let Err(e) = api.like_entity(&uid, what, &key, remove) {
                        log(format!("лайк: {e}"));
                    }
                });
                let mut cached_update = None;
                if let Some(e) = s.stack.last_mut() {
                    if let Some(d) = e.data.as_mut() {
                        if let Some(bl) = d.visible_mut(b) {
                            bl.liked = !remove;
                        }
                        cached_update = Some((e.key.clone(), d.clone()));
                    }
                }
                if let Some((k, d)) = cached_update {
                    s.cache_put(k, d);
                }
                s.rebuild_block(b);
            }
            (6, _) => {
                let tracks = d.tracks().to_vec();
                let artist = matches!(d.entity, Entity::Album(_)).then(|| {
                    d.head
                        .first()
                        .map(|h| h.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "))
                        .unwrap_or_default()
                });
                let (folder, naming) = list_dir(artist.as_deref(), &d.title);
                crate::download::start(s.api.clone(), s.vk.clone(), &folder, naming, tracks);
            }
            (3, Entity::Artist(id)) => sys::share(&format!("https://music.yandex.ru/artist/{id}")),
            (3, Entity::Album(id)) => sys::share(&format!("https://music.yandex.ru/album/{id}")),
            (3, Entity::Playlist(u, k)) if u.starts_with("vk_") => {
                let owner = u.strip_prefix("vk_").unwrap_or(u);
                let (pid, _) = k.split_once(':').unwrap_or((k.as_str(), ""));
                sys::share(&format!("https://vk.com/music/playlist/{owner}_{pid}"));
            }
            (3, Entity::Playlist(u, k)) => sys::share(&format!("https://music.yandex.ru/users/{u}/playlists/{k}")),
            _ => {}
        }
    });
}

// ---------- поиск ----------

fn search_edited(text: String, delay: Duration) {
    let immediate = with(|s| {
        s.search_seq += 1;
        let seq = s.search_seq;
        let text = text.trim().to_string();
        if text.is_empty() {
            s.search_timer.stop();
            if let Some(e) = s.stack.last_mut().filter(|e| matches!(e.key, Key::Search | Key::VkSearch)) {
                e.data = s.cache.get(&e.key).cloned();
                e.error.clear();
                s.show();
            }
            return None;
        }
        let is_vk = s.stack.last().is_some_and(|e| e.key == Key::VkSearch) || s.vk_mode || s.api.is_none();
        let run = move || {
            let Some((api, vk)) = with(|s| (s.api.clone(), s.vk.clone())) else { return };
            let text = text.clone();
            std::thread::spawn(move || {
                let res_key = if is_vk { Key::VkResults(text) } else { Key::Results(text) };
                let res = fetch(api.as_deref(), vk.as_ref(), "", &res_key);
                let _ = slint::invoke_from_event_loop(move || {
                    with(|s| {
                        if s.search_seq != seq {
                            return;
                        }
                        let Some(e) = s.stack.last_mut().filter(|e| matches!(e.key, Key::Search | Key::VkSearch)) else { return };
                        match res {
                            Ok(d) => {
                                e.data = Some(d);
                                e.error.clear();
                            }
                            Err(err) => {
                                e.data = None;
                                e.error = format!("Поиск не удался: {err}");
                            }
                        }
                        e.scroll = 0.0;
                        s.show();
                    });
                });
            });
        };
        if delay.is_zero() {
            s.search_timer.stop();
            Some(run)
        } else {
            s.search_timer.start(slint::TimerMode::SingleShot, delay, run);
            None
        }
    })
    .flatten();
    if let Some(run) = immediate {
        run();
    }
}

// ---------- модели для Slint ----------

fn color(c: Option<[u8; 3]>, fallback: Color) -> Color {
    c.map_or(fallback, |[r, g, b]| Color::from_rgb_u8(r, g, b))
}

fn icon_for(name: &str, icons: &Icons) -> Image {
    match name {
        "chart" => icons.chart.clone(),
        "book" => icons.book.clone(),
        "kids" => icons.kids.clone(),
        "podcast" => icons.podcast.clone(),
        "clip" => icons.clip.clone(),
        "playlist" => icons.playlist.clone(),
        "album" => icons.album.clone(),
        _ => Image::default(),
    }
}

fn pcard(c: &LCard, icons: &Icons) -> PCard {
    let (month, day, weekday) = c.date.clone().unwrap_or_default();
    let icon = c.extra.strip_prefix("icon:").map(|n| icon_for(n, icons));
    PCard {
        title: c.title.clone().into(),
        subtitle: c.subtitle.clone().into(),
        sub2: if icon.is_some() { "icon".into() } else { c.sub2.clone().into() },
        cover: icon.unwrap_or_default(),
        cover2: Image::default(),
        round: c.round,
        explicit: c.explicit,
        bg: color(c.bg, Color::from_rgb_u8(0x33, 0x33, 0x33)),
        fg: color(c.fg, Color::from_rgb_u8(0xff, 0xff, 0xff)),
        month: month.into(),
        day: day.into(),
        weekday: weekday.into(),
    }
}

fn prow(t: &Track, pos: Option<&String>) -> PRow {
    PRow {
        id: t.id.clone().into(),
        title: if t.version.is_empty() { t.title.clone() } else { format!("{} {}", t.title, t.version) }.into(),
        subtitle: t.artists.clone().into(),
        cover: Image::default(),
        explicit: t.explicit,
        pos: pos.cloned().unwrap_or_default().into(),
    }
}

/// «Сегодня», «Вчера», «24 ноября», у прошлых лет с годом.
fn episode_day(day: NaiveDate, today: NaiveDate) -> String {
    if day == today {
        return "Сегодня".into();
    }
    if today.pred_opt() == Some(day) {
        return "Вчера".into();
    }
    let text = format!("{} {}", day.day(), landing::MONTHS[day.month0() as usize]);
    if day.year() == today.year() { text } else { format!("{text} {} г.", day.year()) }
}

/// Текст вкладки «О подкасте», «О книге», «О сказке».
fn about_text(a: &api::Album, about: &api::AlbumAbout) -> String {
    let mut out = vec![about.description.clone()];
    let names = a.artist_list.iter().map(|x| x.name.as_str()).collect::<Vec<_>>();
    if !names.is_empty() {
        out.push(format!("{}: {}", if names.len() > 1 { "Чтецы" } else { "Чтец" }, names.join(", ")));
    }
    let labels = about.labels.iter().map(|l| l.1.as_str()).collect::<Vec<_>>();
    if !labels.is_empty() {
        let title = match (a.kind.as_str(), labels.len() > 1) {
            ("podcast", false) => "Издатель",
            ("podcast", true) => "Издатели",
            (_, false) => "Лейбл",
            (_, true) => "Лейблы",
        };
        out.push(format!("{title}: {}", labels.join(", ")));
    }
    if about.explicit {
        out.push("Возрастное ограничение: 18+".into());
    }
    out.retain(|s| !s.is_empty());
    out.join("\n\n")
}

/// Блок на экране с треками `rows`; у продолжения длинного списка нет заголовка.
fn pblock(b: &Block, rows: Range<usize>, icons: &Icons) -> PBlock {
    let first = rows.start;
    let cards: Vec<PCard> = b.shown_cards().iter().map(|c| pcard(c, icons)).collect();
    let mut rows: Vec<PRow> = rows.map(|i| prow(&b.tracks[i], b.pos.get(i))).collect();
    if b.dates {
        let today = chrono::Local::now().date_naive();
        for (row, t) in rows.iter_mut().zip(&b.tracks[first..]) {
            row.subtitle = t.pub_date.map(|day| episode_day(day, today)).unwrap_or_default().into();
        }
    }
    // В альбоме оригинал подписывает только треки с другим составом исполнителей.
    if b.kind == NUMBERED {
        rows.iter_mut().filter(|r| r.subtitle.as_str() == b.subtitle).for_each(|r| r.subtitle = "".into());
    }
    let chips: Vec<SharedString> = b.tabs.iter().map(|t| SharedString::from(t.0.as_str())).collect();
    PBlock {
        kind: b.kind,
        title: if first == 0 { b.title.clone().into() } else { SharedString::default() },
        subtitle: b.subtitle.clone().into(),
        more: first == 0 && b.more.is_some(),
        cards: ModelRc::from(Rc::new(VecModel::from(cards))),
        rows: ModelRc::from(Rc::new(VecModel::from(rows))),
        chips: ModelRc::from(Rc::new(VecModel::from(chips))),
        chip: b.chip as i32,
        image: Image::default(),
        text: b.text.clone().into(),
        bg: color(b.bg, Color::from_rgb_u8(0x55, 0x55, 0x55)),
        liked: b.liked,
        disliked: b.disliked,
    }
}

/// Размер картинки в точках экрана для блока.
fn card_dp(kind: i32) -> f32 {
    match kind {
        MIXES => 96.0,
        PROMO | BANNERS | ABOUT | RELEASES => 400.0,
        WAVE => 56.0,
        CONCERTS | GRID => 200.0,
        PAIR | ROWS | TILES => 72.0,
        VIBES => 400.0,
        _ => 140.0,
    }
}

fn load_block_images(blocks: &Rc<VecModel<PBlock>>, bi: usize, b: &Block, shown_rows: Range<usize>, scale: f32) {
    let Some(pb) = blocks.row_data(bi) else { return };
    let px = |dp: f32| ((dp * scale).round() as u32).clamp(1, 1000);
    IMAGES.with(|images| {
        if let Some(uri) = &b.image {
            let size = px(if b.kind == LIKES_HEAD { 84.0 } else { 420.0 });
            let (m, url) = (blocks.clone(), api::pic(uri, size));
            images.get(&url, size, move |img| {
                if let Some(mut row) = m.row_data(bi) {
                    row.image = img.clone();
                    m.set_row_data(bi, row);
                }
            });
        }
        let cards = pb.cards.clone();
        let size = px(card_dp(b.kind));
        for (i, c) in b.shown_cards().iter().enumerate() {
            if c.extra.starts_with("icon:") {
                continue;
            }
            for (slot, uri) in c.covers.iter().filter(|u| !u.is_empty()).take(2).enumerate() {
                let m = cards.clone();
                let url = if b.kind == BANNERS { api::pic_wide(uri) } else { api::pic(uri, size) };
                images.get(&url, size, move |img| {
                    if let Some(mut row) = m.row_data(i) {
                        if slot == 0 {
                            row.cover = img.clone();
                        } else {
                            row.cover2 = img.clone();
                        }
                        m.set_row_data(i, row);
                    }
                });
            }
        }
        let rows = pb.rows.clone();
        let size = px(52.0);
        for (i, t) in b.tracks[shown_rows].iter().enumerate() {
            let Some(url) = crate::covers::track_url(t, size) else { continue };
            let m = rows.clone();
            images.get(&url, size, move |img| {
                if let Some(mut row) = m.row_data(i) {
                    row.cover = img.clone();
                    m.set_row_data(i, row);
                }
            });
        }
    });
}

// ---------- загрузка ----------

fn str_at<'a>(v: &'a Value, p: &str) -> &'a str {
    v.pointer(p).and_then(|x| x.as_str()).unwrap_or("")
}

fn lcard_from(c: &api::Card) -> LCard {
    LCard {
        title: c.title.clone(),
        subtitle: if c.year.is_empty() { c.subtitle.clone() } else { c.year.clone() },
        covers: c.covers.clone(),
        round: c.round,
        explicit: c.explicit,
        target: c.target.clone(),
        ..Default::default()
    }
}

/// Блок лендинга мобильного клиента → блок страницы.
fn landing_block(kind: &str, title: &str, more: bool, uri: &str, b: LBlock) -> Block {
    // В блоке только начало чарта подкастов, весь он — на `/chart/podcasts`.
    let uri = if kind == "PODCASTS_CHART_ALBUMS" { "/chart/podcasts" } else { uri };
    let more_key = more.then(|| Key::Block(kind.to_string(), uri.to_string(), title.to_string()));
    let mut out = match kind {
        "LIKES_AND_HISTORY" => Block::cards(PAIR, "", b.cards),
        "ALBUM_PROMO" | "SIMPLE_ALBUM_PROMO" => Block::cards(PROMO, title, b.cards),
        "SETS_BY_WAVES" | "WAVES" => {
            // Над названием волны её подпись: «Сет Моей волны под занятие».
            let header_on_top = |mut c: LCard| {
                c.subtitle = std::mem::take(&mut c.extra);
                c
            };
            let tabs = b.tabs.into_iter().map(|(t, _, c)| (t, c.into_iter().map(header_on_top).collect())).collect();
            Block { tabs, ..Block::new(VIBES, title) }
        }
        "IN_STYLE" => Block { tabs: b.tabs.into_iter().map(|(t, _, c)| (t, c)).collect(), ..Block::new(CARDS, title) },
        "NEW_RELEASES" | "EDITORIAL_NEW_RELEASES" => Block::cards(
            RELEASES,
            title,
            b.cards
                .into_iter()
                .map(|mut c| {
                    c.covers.reverse();
                    c
                })
                .collect(),
        ),
        "CONCERTS_PERSONAL" | "CONCERTS_TOP" | "VIEWED_CONCERTS" => Block::cards(CONCERTS, title, b.cards.into_iter().take(4).collect()),
        "SMART_OPEN_PLAYLIST" | "OPEN_PLAYLIST" | "NON_MUSIC_OPEN_PLAYLIST" => {
            let mut x = Block::tracks(title, b.tracks.into_iter().take(5).collect());
            if let Some(t) = b.target.as_ref().and_then(|t| t.strip_prefix("playlist:")).and_then(|t| t.split_once(':')) {
                x.more = Some(Key::Playlist(t.0.into(), t.1.into()));
            }
            return x;
        }
        "CHART_TRACKS" => {
            let pos = b.chart.iter().map(|(p, _)| p.to_string()).collect();
            return Block { pos, more: more_key, ..Block::tracks(title, b.tracks.into_iter().take(5).collect()) };
        }
        "DONATIONS" | "EDITORIAL_ARTISTS" => Block::cards(ARTISTS, title, b.cards),
        "EDITORIAL_PROMOTIONS" => Block::cards(BANNERS, title, b.cards),
        "SPECIAL" => match b.banner {
            // Платное промо с пометкой «Реклама» не показываем.
            Some(bn) if !bn.ad => Block::cards(
                BANNERS,
                title,
                vec![LCard { title: bn.title, subtitle: bn.subtitle, covers: bn.image.into_iter().collect(), target: format!("url:{}", bn.url), ..Default::default() }],
            ),
            _ => Block::default(),
        },
        "MIXES" | "MIXES_MUSIC" | "MIXES_GRID" => Block::cards(MIXES, if title.is_empty() { "Подборки музыки" } else { title }, b.cards),
        "CLIPS" | "EDITORIAL_CLIPS" | "DYNAMIC_BANNER" | "STATIC_DIV" | "NON_MUSIC_BANNER" | "KIDS_EASY_LOGIN_PROMO" => Block::default(),
        "HISTORY" => Block::cards(ROWS, title, b.cards),
        _ => {
            if !b.tracks.is_empty() {
                Block::tracks(title, b.tracks)
            } else {
                let all_round = !b.cards.is_empty() && b.cards.iter().all(|c| c.round);
                Block::cards(if all_round { ARTISTS } else { CARDS }, title, b.cards)
            }
        }
    };
    if out.more.is_none() {
        out.more = more_key;
    }
    out
}

type SkeletonBlocks = (Vec<landing::BlockDef>, Vec<(String, Vec<landing::BlockDef>)>);

/// Скелет мобильного клиента: блоки над вкладками и блоки каждой вкладки.
fn skeleton(api: &Api, id: &str) -> Result<SkeletonBlocks, String> {
    let v = api.get_raw(&format!("/landing/skeleton/{id}?showWizard=false"))?;
    let sk = landing::parse_skeleton(&v, None);
    Ok((sk.head, sk.tabs.into_iter().map(|t| (t.title, t.blocks)).collect()))
}

/// Все блоки грузятся параллельно, порядок — как в скелете.
fn load_blocks(api: &Api, defs: &[landing::BlockDef]) -> Vec<Block> {
    std::thread::scope(|sc| {
        let handles: Vec<_> = defs
            .iter()
            .map(|d| {
                sc.spawn(move || {
                    let uri = d.uri.as_deref()?;
                    let v = api.get_raw(uri).map_err(|e| log(format!("блок {}: {e}", d.kind))).ok()?;
                    let b = landing_block(&d.kind, &d.title, d.more, uri, landing::parse_block(&d.kind, &v));
                    if b.is_empty() {
                        log(format!("пустой блок {} {uri}: {}", d.kind, v.to_string().chars().take(1500).collect::<String>()));
                    }
                    Some(b)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok().flatten()).filter(|b| !b.is_empty() && b.kind != 0).collect()
    })
}

fn shortcut(title: &str, icon: &str, target: &str, bg: [u8; 3], fg: [u8; 3]) -> LCard {
    LCard { title: title.into(), extra: format!("icon:{icon}"), target: target.into(), bg: Some(bg), fg: Some(fg), ..Default::default() }
}

pub fn tracks_word(n: u64) -> String {
    crate::net::tracks_word(n)
}

fn fetch(api: Option<&Api>, vk: Option<&VkApi>, uid: &str, key: &Key) -> Result<PageData, String> {
    let mut d = match key {
        Key::VkHome => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку (раздел Профиль)".to_string())?;
            let recs = vk.recommendations(25).unwrap_or_default();
            let pls = vk.playlists_all().unwrap_or_default();
            let cards: Vec<LCard> = pls.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
            let head = vec![
                Block::tracks("Рекомендации VK", recs),
                Block::cards(CARDS, "Плейлисты VK", cards).more(Key::VkPlaylists),
            ];
            PageData { has_search: true, ..PageData::new("VK Музыка", head) }
        }
        Key::VkCollection => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку (раздел Профиль)".to_string())?;
            let (total, preview) = vk.my_audios_preview(8)?;
            let playlists = vk.playlists_all().unwrap_or_default();
            let likes = Block { subtitle: tracks_word(total), more: Some(Key::VkLikes), ..Block::new(LIKES_HEAD, "Мои аудиозаписи VK") };
            let preview_block = Block::tracks("", preview.into_iter().take(5).collect());
            let cards: Vec<LCard> = playlists.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
            let head = vec![
                likes,
                preview_block,
                Block::cards(ROWS, "Плейлисты VK", cards).more(Key::VkPlaylists),
            ];
            PageData { has_search: true, ..PageData::new("Коллекция VK", head) }
        }
        Key::VkLikes => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let tracks = vk.my_audios_all()?;
            PageData { has_search: true, ..PageData::new("Мои аудиозаписи VK", vec![Block::new(PLAY, ""), Block::tracks("", tracks)]) }
        }
        Key::VkPlaylists => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let pls = vk.playlists_all()?;
            let cards: Vec<LCard> = pls.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
            PageData { has_search: true, ..PageData::new("Плейлисты VK", vec![Block::cards(ROWS, "", cards)]) }
        }
        Key::VkPlaylist(owner, k) => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let (id, ak) = k.split_once(':').map_or((k.as_str(), None), |(id, ak)| (id, Some(ak)));
            let owner_clean = owner.strip_prefix("vk_").unwrap_or(owner);
            let tracks = vk.playlist_tracks(owner_clean, id, ak)?;
            let pl = vk.playlist_info(owner_clean, id, ak).ok();
            let title = pl.as_ref().map(|p| p.title.clone()).unwrap_or_else(|| "Плейлист VK".into());
            let cover = pl.and_then(|p| p.covers.into_iter().next()).or_else(|| tracks.first().and_then(|t| t.cover.clone()));
            let sub = tracks_word(tracks.len() as u64);
            let head = Block { subtitle: sub, image: cover, ..Block::new(LIST_HEAD, &title) };
            PageData { entity: Entity::Playlist(owner.clone(), k.clone()), ..PageData::new(&title, vec![head, Block::tracks("", tracks)]) }
        }
        Key::VkSearch => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let recs = vk.recommendations(12).unwrap_or_default();
            let mut head = Vec::new();
            if !recs.is_empty() {
                head.push(Block::tracks("Рекомендации VK", recs));
            }
            PageData::new("", head)
        }
        Key::VkResults(q) => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let tracks = vk.search_audios(q, 80)?;
            let playlists = vk.search_playlists(q, 20).unwrap_or_default();
            let pl_cards: Vec<LCard> = playlists.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
            let mut head = vec![
                Block::tracks("Треки VK", tracks),
                Block::cards(CARDS, "Плейлисты VK", pl_cards),
            ];
            head.retain(|b| !b.is_empty());
            if head.is_empty() {
                head.push(Block { text: format!("По запросу «{q}» ничего не нашлось"), ..Block::new(EMPTY, "") });
            }
            PageData { head, ..Default::default() }
        }
        other => {
            let api = api.ok_or_else(|| "Войдите в Яндекс Музыку".to_string())?;
            match other {
        Key::Home => {
            let (_, tabs) = skeleton(api, "main")?;
            let defs = tabs.into_iter().next().map(|t| t.1).unwrap_or_default();
            let mut head = vec![Block::cards(
                SHORTCUTS,
                "",
                vec![
                    shortcut("Тренды", "chart", "landing:main:1", [0xff, 0x2d, 0x7a], [0xff, 0x8a, 0x3d]),
                    shortcut("Книги", "book", "landing:non_music:0", [0x2b, 0x8c, 0xff], [0x7a, 0xd3, 0xff]),
                    shortcut("Детям", "kids", "landing:kids:0", [0xff, 0x8a, 0x00], [0xff, 0xd0, 0x3d]),
                    shortcut("Подкасты", "podcast", "landing:non_music:1", [0x1f, 0xb5, 0x4a], [0x9b, 0xe8, 0x5a]),
                ],
            )];
            head.extend(load_blocks(api, &defs));
            PageData { has_search: true, ..PageData::new("Что послушать", head) }
        }
        Key::Landing(skel, tab, title) => {
            let (head_defs, tabs) = skeleton(api, skel)?;
            let mut head = load_blocks(api, &head_defs);
            let defs = tabs.get(*tab).or(tabs.first()).map(|t| t.1.clone()).unwrap_or_default();
            head.extend(load_blocks(api, &defs));
            PageData { has_search: true, ..PageData::new(title, head) }
        }
        Key::Concerts => {
            let v = api.get_raw(FEED)?;
            let b = landing::parse_block("CONCERTS_PERSONAL", &v);
            PageData { has_search: true, ..PageData::new("Концерты рядом", vec![Block::cards(CONCERTS, "Концерты для вас", b.cards)]) }
        }
        Key::Collection => collection(api, uid)?,
        Key::Search => {
            let sug = api.get_raw("/search/suggestions/q2v").unwrap_or_default();
            let suggest: Vec<LCard> = sug
                .get("items")
                .and_then(|i| i.as_array())
                .into_iter()
                .flatten()
                .filter_map(|x| x.get("query")?.as_str())
                .map(|q| LCard { title: q.into(), target: format!("query:{q}"), ..Default::default() })
                .collect();
            let (_, tabs) = skeleton(api, "Search")?;
            let mut d = PageData::new("", vec![Block::cards(SUGGEST, "", suggest)]);
            let titles: Vec<(String, Vec<LCard>)> = tabs.iter().map(|t| (t.0.clone(), Vec::new())).collect();
            d.head.push(Block { tabs: titles, ..Block::new(CHIPS, "") });
            d.tabs = tabs.iter().map(|(t, defs)| (t.clone(), load_blocks(api, defs))).collect();
            d
        }
        Key::Results(q) => search(api, q)?,
        Key::Artist(id) => artist(api, id)?,
        Key::ArtistTracks(id) => PageData::new("Все треки", vec![Block::new(PLAY, ""), Block::tracks("", api.artist_tracks(id)?)]),
        Key::ArtistAlbums(id) => {
            let cards = api.artist_albums(id, "direct-albums")?.iter().map(lcard_from).collect();
            PageData::new("Альбомы", vec![Block::cards(GRID, "", cards)])
        }
        Key::ArtistPlaylists(id) => {
            let v = api.get_raw(&format!("/artists/{id}/blocks/artist-playlists"))?;
            PageData::new("Плейлисты", vec![Block::cards(GRID, "", landing::parse_block("", &v).cards)])
        }
        Key::Similar(id) => {
            let cards = api.similar_artists(id)?.iter().map(lcard_from).collect();
            PageData::new("Похожие исполнители", vec![Block::cards(GRID, "", cards)])
        }
        Key::About(id) => {
            let v = api.get_raw(&format!("/artists/{id}/brief-info"))?;
            let text = str_at(&v, "/artist/description/text").to_string();
            let text = if text.is_empty() { "Описания пока нет.".to_string() } else { text };
            PageData::new("Об исполнителе", vec![Block { text, ..Block::new(TEXT, "") }])
        }
        Key::Album(id) => {
            let (a, tracks) = api.album(id)?;
            let year = a.year.map(|y| y.to_string()).unwrap_or_default();
            let sub = [a.artists.clone(), year.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let bg = tracks.iter().find_map(|t| t.color);
            // Карточка шапки несёт аватар исполнителя, а для просмотра обложки — исполнителей и год.
            let avatar = LCard { title: a.artists.clone(), subtitle: year, covers: a.artist_cover.iter().cloned().collect(), ..Default::default() };
            let liked = api.liked_album_ids(uid).is_ok_and(|ids| ids.contains(&a.id));
            let head = Block {
                subtitle: sub,
                image: a.cover.clone(),
                text: likes_text(a.likes),
                liked,
                bg,
                cards: vec![avatar],
                more: a.artist_list.first().map(|ar| Key::Artist(ar.id.clone())),
                artists: a.artist_list.clone(),
                ..Block::new(ALBUM_HEAD, &a.title)
            };
            let pos = (1..=tracks.len()).map(|n| n.to_string()).collect();
            let podcast = a.kind == "podcast";
            let episodes = if podcast { crate::net::plural(tracks.len() as u64, "выпуск", "выпуска", "выпусков") } else { "Оглавление".into() };
            let list = Block { kind: NUMBERED, pos, subtitle: a.artists.clone(), dates: podcast, ..Block::tracks("", tracks) };
            let cover = LCard { covers: a.cover.iter().cloned().collect(), ..Default::default() };
            let wave = Block { subtitle: a.title.clone(), bg, cards: vec![cover], ..Block::new(WAVE, "Моя волна по альбому") };
            let mut d = PageData { overlay: true, has_search: true, entity: Entity::Album(a.id.clone()), ..PageData::new(&a.title, vec![head]) };
            match &a.about {
                Some(about) => {
                    let title = match a.kind.as_str() {
                        "podcast" => "О подкасте",
                        "audiobook" => "О книге",
                        _ => "О сказке",
                    };
                    let text = Block { text: about_text(&a, about), ..Block::new(TEXT, "") };
                    let tabs = vec![(episodes, vec![list, wave]), (title.to_string(), vec![text])];
                    d.head.push(Block { tabs: tabs.iter().map(|t| (t.0.clone(), Vec::new())).collect(), ..Block::new(CHIPS, "") });
                    d.tabs = tabs;
                }
                None => d.head.extend([list, wave].into_iter().filter(|b| !b.is_empty())),
            }
            d
        }
        Key::Playlist(u, k) => {
            let (p, tracks) = api.playlist(u, k)?;
            let sub = [p.owner.clone(), tracks_word(tracks.len() as u64)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let liked = api.liked_playlist_keys(uid).is_ok_and(|keys| keys.contains(&format!("playlist:{u}:{k}")));
            let head = Block { subtitle: sub, image: p.covers.first().cloned(), text: likes_text(p.likes), liked, ..Block::new(LIST_HEAD, &p.title) };
            PageData { entity: Entity::Playlist(p.uid.clone(), p.kind.clone()), ..PageData::new(&p.title, vec![head, Block::tracks("", tracks)]) }
        }
        Key::Likes => {
            let tracks = api.liked_tracks(uid)?;
            PageData::new("Мне нравится", vec![Block::new(PLAY, ""), Block::tracks("", tracks)])
        }
        Key::LikedArtists => {
            let cards = api
                .liked_artists(uid)?
                .into_iter()
                .map(|a| LCard { title: a.name, covers: a.cover.into_iter().collect(), round: true, target: format!("artist:{}", a.id), ..Default::default() })
                .collect();
            PageData::new("Любимые исполнители", vec![Block::cards(GRID, "", cards)])
        }
        Key::Dislikes => {
            let v = api.get_raw(&format!("/users/{uid}/dislikes/tracks"))?;
            let ids: Vec<String> = v
                .pointer("/library/tracks")
                .and_then(|t| t.as_array())
                .into_iter()
                .flatten()
                .filter_map(|t| t.get("id").map(|id| id.as_str().map(String::from).unwrap_or_else(|| id.to_string())))
                .take(300)
                .collect();
            let tracks = if ids.is_empty() { Vec::new() } else { api.tracks(&ids)? };
            let artists = api
                .disliked_artists(uid)?
                .into_iter()
                .map(|a| LCard { title: a.name, covers: a.cover.into_iter().collect(), round: true, target: format!("artist:{}", a.id), ..Default::default() })
                .collect();
            let or_empty = |b: Block| if b.is_empty() { Block { text: "Здесь пока пусто".into(), ..Block::new(EMPTY, "") } } else { b };
            let tabs = vec![
                ("Треки".to_string(), vec![or_empty(Block::tracks("", tracks))]),
                ("Исполнители".to_string(), vec![or_empty(Block::cards(GRID, "", artists))]),
            ];
            let mut d = PageData::new("Ваши дизлайки", vec![]);
            d.head.push(Block { tabs: tabs.iter().map(|t| (t.0.clone(), Vec::new())).collect(), ..Block::new(CHIPS, "") });
            d.tabs = tabs;
            d
        }
        Key::Playlists | Key::Albums => {
            let (block, title, kind) = if *key == Key::Playlists {
                ("playlists-liked-and-playlists-created", "Плейлисты", ROWS)
            } else {
                ("albums-liked-and-albums-presaved", "Альбомы", GRID)
            };
            let tabs: Vec<(String, Vec<LCard>)> = api.collection_tabs(block)?.into_iter().map(|(t, c)| (t, c.iter().map(lcard_from).collect())).collect();
            let mut d = PageData::new(title, vec![]);
            d.head.push(Block { tabs: tabs.iter().map(|t| (t.0.clone(), Vec::new())).collect(), ..Block::new(CHIPS, "") });
            d.tabs = tabs.into_iter().map(|(t, c)| (t, vec![Block::cards(kind, "", c)])).collect();
            d
        }
        Key::History => {
            let days = crate::history::load(api)?;
            let blocks = days
                .iter()
                .map(|day| {
                    let cards = day
                        .groups
                        .iter()
                        .map(|g| LCard { title: g.title.clone(), subtitle: g.subtitle.clone(), covers: g.cover.iter().cloned().collect(), target: g.target.clone(), ..Default::default() })
                        .collect();
                    Block::cards(ROWS, &day.date, cards)
                })
                .collect();
            PageData::new("История", blocks)
        }
        Key::Block(kind, uri, title) => {
            let v = api.get_raw(uri)?;
            let b = landing::parse_block(kind, &v);
            let block = if !b.tracks.is_empty() {
                Block { pos: b.chart.iter().map(|(p, _)| p.to_string()).collect(), ..Block::tracks("", b.tracks) }
            } else if kind.contains("CONCERT") {
                Block::cards(CONCERTS, "", b.cards)
            } else {
                let mut cards = b.cards;
                if kind.contains("NEW_RELEASES") {
                    cards.iter_mut().for_each(|c| c.covers.reverse());
                }
                Block::cards(GRID, "", cards)
            };
            PageData::new(title, vec![block])
        }
        Key::VkHome | Key::VkCollection | Key::VkLikes | Key::VkPlaylists | Key::VkPlaylist(_, _) | Key::VkSearch | Key::VkResults(_) => unreachable!(),
            }
        }
    };
    if d.head.is_empty() && d.tabs.is_empty() {
        d.head.push(Block { text: "Здесь пока пусто".into(), ..Block::new(EMPTY, "") });
    }
    Ok(d)
}

/// «3 часа», «40 минут» — как подпись исполнителя в коллекции оригинала.
fn listened(seconds: u64) -> String {
    let word = |n: u64, forms: [&str; 3]| {
        let (m10, m100) = (n % 10, n % 100);
        let f = if m10 == 1 && m100 != 11 {
            forms[0]
        } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
            forms[1]
        } else {
            forms[2]
        };
        format!("{n} {f}")
    };
    if seconds >= 3600 {
        word(seconds / 3600, ["час", "часа", "часов"])
    } else {
        word((seconds / 60).max(1), ["минута", "минуты", "минут"])
    }
}

fn likes_text(n: u64) -> String {
    if n == 0 {
        String::new()
    } else {
        crate::net::group_digits(n)
    }
}

fn collection(api: &Api, uid: &str) -> Result<PageData, String> {
    let c = api.collection(uid)?;
    let sk = api.get_raw("/landing/skeleton/collection?showWizard=false").unwrap_or_default();
    let heart = sk
        .pointer("/blocks/0/data/tabs/0/blocks")
        .and_then(|b| b.as_array())
        .and_then(|a| a.iter().find(|b| b.get("type").and_then(|t| t.as_str()) == Some("COLLECTION_FAVOURITE_PLAYLIST")))
        .and_then(|b| b.pointer("/data/cover/uri"))
        .and_then(|u| u.as_str())
        .map(String::from);
    let likes = Block { subtitle: tracks_word(c.likes_count), image: heart, more: Some(Key::Likes), ..Block::new(LIKES_HEAD, "Мне нравится") };
    let preview = Block::tracks("", c.likes_preview.into_iter().take(3).collect());
    let first_names = |names: Vec<String>| names.into_iter().take(3).collect::<Vec<_>>().join(", ");
    let pls: Vec<_> = c.playlist_tabs.first().map(|t| t.1.clone()).unwrap_or_default();
    let als: Vec<_> = c.album_tabs.first().map(|t| t.1.clone()).unwrap_or_default();
    let tiles = vec![
        LCard {
            title: "Плейлисты".into(),
            subtitle: first_names(pls.iter().map(|p| p.title.clone()).collect()),
            covers: pls.first().and_then(|p| p.covers.first().cloned()).into_iter().collect(),
            target: "playlists".into(),
            ..Default::default()
        },
        LCard {
            title: "Альбомы".into(),
            subtitle: first_names(als.iter().map(|a| a.title.clone()).collect()),
            covers: als.first().and_then(|a| a.cover.clone()).into_iter().collect(),
            target: "albums".into(),
            ..Default::default()
        },
        LCard { title: "Клипы".into(), extra: "icon:clip".into(), ..Default::default() },
        LCard { title: "Книги".into(), extra: "icon:book".into(), target: "landing:non_music:0".into(), ..Default::default() },
        LCard { title: "Подкасты".into(), extra: "icon:podcast".into(), target: "landing:non_music:1".into(), ..Default::default() },
        LCard { title: "Детям".into(), extra: "icon:kids".into(), target: "landing:kids:0".into(), ..Default::default() },
    ];
    let mut head = vec![likes, preview];
    if !c.top_artists.is_empty() {
        let cards = c
            .top_artists
            .iter()
            .map(|t| LCard {
                title: t.artist.name.clone(),
                subtitle: format!("{} · {}", t.position, listened(t.seconds)),
                covers: t.artist.cover.iter().cloned().collect(),
                round: true,
                target: format!("artist:{}", t.artist.id),
                ..Default::default()
            })
            .collect();
        head.push(Block::cards(ARTISTS, "Любимые исполнители", cards).more(Key::LikedArtists));
    }
    head.push(Block::cards(TILES, "Ещё у вас в Коллекции", tiles));
    head.push(Block::new(HEADING, "Ваши дизлайки").more(Key::Dislikes));
    Ok(PageData { has_search: true, ..PageData::new("Коллекция", head) })
}

fn search(api: &Api, q: &str) -> Result<PageData, String> {
    let r = api.search(q, "all")?;
    let artists = r.artists.iter().map(|a| LCard { title: a.name.clone(), covers: a.cover.iter().cloned().collect(), round: true, target: format!("artist:{}", a.id), ..Default::default() }).collect();
    let albums = r.albums.iter().map(|a| lcard_from(&api::album_card(a))).collect();
    let playlists = r.playlists.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
    let mut head = vec![Block::tracks("Треки", r.tracks.into_iter().take(10).collect()), Block::cards(ARTISTS, "Исполнители", artists), Block::cards(CARDS, "Альбомы", albums), Block::cards(CARDS, "Плейлисты", playlists)];
    head.retain(|b| !b.is_empty());
    if head.is_empty() {
        head.push(Block { text: format!("По запросу «{q}» ничего не нашлось"), ..Block::new(EMPTY, "") });
    }
    Ok(PageData { head, ..Default::default() })
}

fn artist(api: &Api, id: &str) -> Result<PageData, String> {
    let a = api.artist_full(id)?;
    let brief = api.get_raw(&format!("/artists/{id}/brief-info")).unwrap_or_default();
    let likes = brief.pointer("/artist/likesCount").and_then(|x| x.as_u64()).unwrap_or(0);
    let about = str_at(&brief, "/artist/description/text").to_string();
    let photo = a.cover.clone();
    let head = Block {
        subtitle: a.listeners.map(|n| format!("{} за месяц", crate::net::group_digits(n))).unwrap_or_default(),
        image: photo.clone(),
        bg: a.color,
        text: likes_text(likes),
        liked: false,
        ..Block::new(ARTIST_HEAD, &a.name)
    };
    let mut blocks = vec![
        head,
        Block::tracks("Популярные треки", a.popular.clone()).more(Key::ArtistTracks(id.into())),
        Block { subtitle: a.name.clone(), ..Block::new(WAVE, "Моя волна по артисту") },
    ];
    let albums: Vec<LCard> = if a.albums.is_empty() { &a.studio } else { &a.albums }.iter().map(lcard_from).collect();
    blocks.push(Block::cards(CARDS, "Популярные альбомы", albums).more(Key::ArtistAlbums(id.into())));
    if let Some(r) = &a.release {
        blocks.push(Block::cards(CARDS, "Новый релиз", vec![lcard_from(r)]));
    }
    if !a.playlists.is_empty() {
        blocks.push(Block { subtitle: a.name.clone(), ..Block::new(LINK, "Плейлисты, где встречается") }.more(Key::ArtistPlaylists(id.into())));
    }
    if !about.is_empty() {
        blocks.push(Block { image: photo, ..Block::new(ABOUT, "Об исполнителе") }.more(Key::About(id.into())));
    }
    if !a.compilations.is_empty() {
        blocks.push(Block::cards(CARDS, "Сборники", a.compilations.iter().map(lcard_from).collect()));
    }
    blocks.push(Block::cards(ARTISTS, "Похожие исполнители", a.similar.iter().map(lcard_from).collect()).more(Key::Similar(id.into())));
    Ok(PageData { overlay: true, has_search: true, entity: Entity::Artist(id.into()), ..PageData::new(&a.name, blocks) })
}

#[cfg(test)]
#[test]
fn playlist_header_toggles_only_its_own_queue() {
    let track = api::parse_track(&serde_json::json!({"id": 7, "title": "track"})).unwrap();
    let mut page = PageData::new("Плейлист", vec![Block::tracks("", vec![track.clone()])]);
    page.entity = Entity::Playlist("10".into(), "2".into());
    let mut now = Shared::default();
    now.track = Some(track);
    for (kind, id, expected) in [
        (ListKind::Playlist, "10:2", true),
        (ListKind::Playlist, "11:2", false),
        (ListKind::Album, "10:2", false),
    ] {
        now.source = Source::List { kind, id: id.into(), title: page.title.clone() };
        assert_eq!(page.is_playing(&now), expected);
    }
}
