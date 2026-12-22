//! Светлые страницы: стек живёт в UI-потоке, данные качаются в фоне.

mod actions;
mod fetch;
mod render;

pub use actions::open;
pub use fetch::tracks_word;
use actions::{action, card, chip, menu, menu_action, more, part, pick, search_edited, track};
use fetch::fetch;
use render::{load_block_images, pblock};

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
    Shelf,
    NewEpisodes,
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
    p.on_pick_current(|| {
        with(|s| {
            let Some(t) = s.player.state().track else { return };
            if crate::vk_api::is_vk_track(&t.id) {
                toast("Добавление треков VK в плейлисты Яндекса недоступно");
                return;
            }
            s.menu_track = Some(t);
            if now::playlist(0).is_none() {
                now::reload_playlists();
            }
            if let Some(ui) = s.ui.upgrade() {
                ui.global::<Pages>().set_pick_open(true);
            }
        });
    });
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
pub fn open_artists(artists: &[api::Named], allow_by_name: bool) {
    let artists: Vec<&api::Named> = artists
        .iter()
        .filter(|a| if allow_by_name { !a.name.trim().is_empty() } else { !a.id.is_empty() })
        .collect();
    match artists.as_slice() {
        [] => {}
        [one] => open_artist(one),
        many => {
            let Some(ui) = crate::UI.get().and_then(|w| w.upgrade()) else { return };
            ARTIST_LIST.with(|list| *list.borrow_mut() = many.iter().map(|a| (*a).clone()).collect());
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
                    | Key::Shelf
                    | Key::NewEpisodes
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
        Key::Shelf => "Моя полка".into(),
        Key::NewEpisodes => "Новые выпуски".into(),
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
