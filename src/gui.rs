//! Окно на Slint: связывает интерфейс с плеером и данными.

slint::include_modules!();

mod album_about;
mod history_ui;
mod keys;
mod landing_ui;
mod playlist_cards;
mod scroll_memory;
mod track_about;
mod track_card;

use crate::save::{list_dir, save_track, saved_already, Naming};
use crate::api::{album_kind_word, Album, Api, Card, Collection, Pin, Playlist, Track};
use crate::assets::Sprite;
use crate::config::{log, Config};
use crate::images::Images;
use crate::net::{tracks_word, Data, ListData, Net};
use crate::player::{After, Cmd, ListKind, Loudness, Player, Repeat, Source, Status};
use crate::sys;
use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{Color, ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SEARCH_TRACK_KIND: &str = "track";

struct ListDownload {
    uid: String,
    list_key: String,
    stop: Arc<AtomicBool>,
}

impl ListDownload {
    fn stop_for(&self, uid: &str, list_key: Option<&str>) -> Option<&AtomicBool> {
        let key = list_key?;
        (self.uid == uid && self.list_key == Self::key(uid, key)).then_some(&self.stop)
    }

    fn key(uid: &str, key: &str) -> String {
        if key == "likes" { format!("playlist:{uid}:3") } else { key.to_string() }
    }
}

struct State {
    cfg: Config,
    dark: bool,
    uid: String,
    /// Пока пользователь ничего не включил, плеер показывается пустым — как в официальном приложении.
    started: bool,
    wheel: Vec<crate::api::WheelItem>,
    liked_albums: std::collections::HashSet<String>,
    liked_playlists: std::collections::HashSet<String>,
    pending_playlist_likes: HashMap<String, Arc<()>>,
    playlist_card_menu: Option<(String, String)>,
    play_target_request: u64,
    /// «Смотреть всё»: ключ страницы, её вкладки и выбранная вкладка.
    grid_key: Option<String>,
    grid_titles: HashMap<String, String>,
    grid: Vec<(String, Vec<Card>)>,
    grid_tab: usize,
    net: Option<Net>,
    ym_pins: Vec<Pin>,
    pins: Vec<Pin>,
    playlists: Vec<Playlist>,
    albums: Vec<Album>,
    coll_shown: Option<Arc<Data>>,
    pl_tab: usize,
    album_tab: usize,
    list_key: Option<String>,
    list_shown: Option<Arc<Data>>,
    view: Vec<usize>,
    history: Vec<scroll_memory::Visit>,
    forward: Vec<scroll_memory::Visit>,
    track_id: Option<String>,
    toast_timer: Option<Timer>,
    cards: HashMap<String, Vec<Card>>,
    search_shown: Option<Arc<Data>>,
    results_key: Option<String>,
    results_shown: Option<Arc<Data>>,
    results: Vec<Track>,
    search_timer: Option<Timer>,
    chart: Vec<Track>,
    artist_key: Option<String>,
    artist_shown: Option<Arc<Data>>,
    artist_tracks: Vec<Track>,
    liked_artists: std::collections::HashSet<String>,
    /// None, пока список не пришёл с сервера.
    disliked_artists: Option<std::collections::HashSet<String>>,
    menu_track: Option<Track>,
    /// Только что созданный плейлист: когда откроется, сразу править название.
    rename_key: Option<String>,
    menu_playlists: Vec<Playlist>,
    lyrics_for: Option<String>,
    lyrics_track: Option<String>,
    lyrics: Vec<crate::api::SyncLine>,
    /// Текст без меток времени: все строки видны, прокрутка свободная.
    lyrics_static: bool,
    lyric_target: i32,
    lyrics_wheel_timer: Option<Timer>,
    lyrics_mouse_timer: Option<Timer>,
    queue_ids: Vec<String>,
    blob_src: Option<SharedPixelBuffer<Rgba8Pixel>>,
    blob_requested: bool,
    vibe_key: Option<(bool, Option<[u8; 3]>)>,
    /// Анимация пятна: таймер есть, только пока волна играет на экране.
    trailer: Option<Trailer>,
    /// Настройки «Моей волны» с сервера, выбранный вариант в каждой группе и картинки вариантов.
    wave_tune: Vec<(crate::api::WaveSettingGroup, usize, Vec<Image>)>,
    /// Аккаунт и ключ списка, для которого можно отменить загрузку.
    download: Option<ListDownload>,
    /// Текущая QR-сессия VK для ввода 6-значного кода, если включится `status == 5` (`NEED_OTP`).
    vk_qr_session: Option<crate::vk_auth::QrSession>,
    /// Кэш уже отправленного в UI анализа трека и формата, чтобы не обновлять модель каждые 200 мс.
    analysis_shown: Option<(Option<crate::analyze::TrackAnalysis>, String)>,
    plays_sent: u64,
}

impl State {
    fn download_stop(&self) -> Option<&AtomicBool> {
        self.list_shown.as_ref()?;
        self.download.as_ref()?.stop_for(&self.uid, self.list_key.as_deref())
    }
}

/// Трейлер: треки звучат по 12,5 с с середины, потом следующий.
struct Trailer {
    ids: Vec<String>,
    seeked: Option<String>,
    start: f32,
    seek_at: Option<Instant>,
    done: Option<String>,
    /// Плеер уже переключился на трейлер; до этого чужой трек — не повод его сбрасывать.
    began: bool,
}

const TRAILER_PART: f32 = 12.5;

struct Ctx {
    ui: slint::Weak<AppWindow>,
    /// Лёгкий режим работы: без анимаций, кэши меньше.
    lite: Cell<bool>,
    player: Player,
    discord: Arc<crate::discord::Discord>,
    images: Images,
    tracks: Rc<VecModel<TrackItem>>,
    st: RefCell<State>,
}

thread_local! {
    static CTX: RefCell<Option<Rc<Ctx>>> = const { RefCell::new(None) };
}

fn with_ctx(f: impl FnOnce(&Rc<Ctx>)) {
    let c = CTX.with(|c| c.borrow().clone());
    if let Some(c) = c {
        f(&c);
    }
}

fn rgb(c: [u8; 3]) -> Color {
    Color::from_rgb_u8(c[0], c[1], c[2])
}

fn mmss(secs: f32) -> String {
    let s = secs.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn mm_ss(ms: u64) -> String {
    let s = (ms + 500) / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

use crate::net::group_digits;

fn matches_track_filter(t: &Track, query: &str) -> bool {
    query.is_empty() || t.title.to_lowercase().contains(query) || t.artists.to_lowercase().contains(query)
}

fn plural<'a>(n: u64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    }
}

/// «4,5 часа», «4 часа», «45 минут» — как в «Любимых исполнителях».
fn listen_time(secs: u64) -> String {
    if secs < 3600 {
        let m = (secs + 30) / 60;
        return format!("{m} {}", plural(m, "минута", "минуты", "минут"));
    }
    let halves = (secs + 900) / 1800;
    let (h, half) = (halves / 2, halves % 2 == 1);
    if half {
        format!("{h},5 часа")
    } else {
        format!("{h} {}", plural(h, "час", "часа", "часов"))
    }
}

fn date_ru(iso: &str) -> String {
    const MONTHS: [&str; 12] = [
        "января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря",
    ];
    let mut it = iso.get(..10).unwrap_or("").split('-').map(|p| p.parse::<u32>().unwrap_or(0));
    let (y, m, d) = (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0));
    if m == 0 || m > 12 {
        return String::new();
    }
    let this_year = 1970 + (crate::config::now_secs() / 31_556_952) as u32;
    if y == this_year {
        format!("{d} {}", MONTHS[m as usize - 1])
    } else {
        format!("{d} {} {y}", MONTHS[m as usize - 1])
    }
}

impl Ctx {
    fn ui(&self) -> AppWindow {
        self.ui.upgrade().expect("окно живо")
    }

    /// Ближайший размер обложки для `css` логических пикселей.
    fn size_for(&self, css: f32) -> u32 {
        // Ровно под экран: картинка 1:1 рисуется без сглаживания, а это вдвое быстрее.
        // Адрес на сервере округляет `api::pic`.
        ((css * self.ui().window().scale_factor()).round() as u32).clamp(1, 1000)
    }

    fn toast(self: &Rc<Self>, msg: impl Into<String>) {
        let ui = self.ui();
        ui.global::<App>().set_toast_has_cover(false);
        ui.global::<App>().set_toast(crate::i18n::tr(&msg.into()).into());
        ui.global::<App>().set_toast_link(SharedString::new());
        let t = Timer::default();
        let weak = self.ui.clone();
        t.start(TimerMode::SingleShot, Duration::from_secs(4), move || {
            if let Some(ui) = weak.upgrade() {
                ui.global::<App>().set_toast(SharedString::new());
            }
        });
        self.st.borrow_mut().toast_timer = Some(t);
    }

    fn sync_player(self: &Rc<Self>) {
        let s = self.player.state();
        let ui = self.ui();
        let app = ui.global::<App>();

        if let Status::Failed(e) = &s.status {
            // Токен отозван или истёк — обратно на экран входа.
            if self.st.borrow().uid.is_empty() && e.contains("токен") && !app.get_logged_out() {
                self.st.borrow_mut().cfg.forget_token();
                self.st.borrow().cfg.save();
                self.login_start();
            } else if app.get_toast().is_empty() && !app.get_logged_out() {
                self.toast(e.clone());
            }
        }
        if app.get_page() == Page::Settings {
            app.set_discord_status(self.discord.status().into());
        }
        if s.status == Status::Ready && self.st.borrow().uid.is_empty() {
            self.on_ready(&s.uid);
        }

        if s.resumed && !self.st.borrow().started {
            self.st.borrow_mut().started = true;
        }
        let started = self.st.borrow().started;
        app.set_has_track(started && s.track.is_some());
        app.set_playing(s.playing);
        #[cfg(windows)]
        crate::thumbbar::update(ui.window(), started && s.track.is_some(), s.playing);
        self.update_source(&s.source);
        app.set_likes_revision(s.likes_revision);
        app.set_loading(s.loading);
        app.set_position(s.position);
        app.set_track_format(s.format.as_str().into());
        self.sync_audio_analysis(&app, &s, started);
        app.set_duration(s.duration);
        app.set_volume(s.volume);
        app.set_shuffle(s.shuffle);
        app.set_repeat(match s.repeat {
            Repeat::Off => 0,
            Repeat::All => 1,
            Repeat::One => 2,
        });
        app.set_is_wave(s.source.station().is_some() || s.source == Source::VkMix);
        // Обычная «Моя волна» / «VK Микс» подписаны просто; всё остальное — «челка» со сбросом.
        let (source_title, context) = match &s.source {
            Source::Wave => ("Моя волна".to_string(), false),
            Source::VkMix => ("VK Микс".to_string(), false),
            Source::Seed { header, title, .. } if title.is_empty() => (header.clone(), true),
            Source::Seed { header, title, .. } if header == "Моя волна" => (title.clone(), true),
            Source::Seed { header, title, .. } => (format!("{header} «{title}»"), true),
            Source::List { title, .. } => (title.clone(), true),
        };
        app.set_source_title(source_title.into());
        app.set_wave_context(context);

        app.set_can_prev(s.track.is_some());
        let playing_now = started && s.playing;
        self.sync_vibe(playing_now, s.track.as_ref().and_then(|t| t.color));

        self.sync_trailer(&s);
        self.sync_queue(&s);
        let plays_sent = std::mem::replace(&mut self.st.borrow_mut().plays_sent, s.plays_sent) != s.plays_sent;
        if plays_sent && app.get_page() == Page::History {
            if let Some(net) = self.st.borrow().net.clone() {
                net.refresh("history");
            }
        }
        let tid = s.track.as_ref().map(|t| t.id.clone());
        if self.st.borrow().lyrics_track != tid {
            self.st.borrow_mut().lyrics_track = tid;
            self.reset_lyrics();
        }
        self.update_lyric_current(s.position);
        if app.get_fullscreen() && app.get_fs_mode() == 2 {
            self.sync_lyrics();
        }
        let Some(t) = s.track.filter(|_| started) else {
            app.set_audio_info_open(false);
            app.set_title(SharedString::new());
            app.set_artists(SharedString::new());
            return;
        };
        app.set_liked(self.player.is_liked(&t.id));
        app.set_disliked(s.disliked);
        let changed = self.st.borrow().track_id.as_deref() != Some(t.id.as_str());
        if changed {
            self.st.borrow_mut().track_id = Some(t.id.clone());
            app.set_title(t.title.clone().into());
            app.set_artists(t.artists.clone().into());
            let names: Vec<SharedString> = t.artist_list.iter().map(|a| SharedString::from(a.name.as_str())).collect();
            app.set_artist_list(ModelRc::from(Rc::new(VecModel::from(names))));
            let longest = t.artists.split_whitespace().max_by_key(|w| w.chars().count()).unwrap_or("");
            app.set_artists_longest(longest.into());
            app.set_track_version(t.version.clone().into());
            app.set_track_explicit(t.explicit);
            app.set_has_lyrics(t.lyrics);
            if crate::vk_api::is_vk_track(&t.id) && !t.lyrics {
                if let Some(net) = self.st.borrow().net.clone() {
                    let _ = net.get(&format!("vk:lyrics:{}", t.id));
                }
            }
            if let Some(c) = t.color {
                app.set_tint(player_tint(c));
                app.set_accent(rgb(c));
            }
            if app.get_fullscreen() {
                self.load_cover_big();
            }
            self.update_artist_current();
            self.update_likes_current();
            app.set_cover(Image::default());
            if let Some(url) = crate::covers::track_url(&t, self.size_for(96.0)) {
                let weak = self.ui.clone();
                let id = t.id.clone();
                self.images.get(&url, self.size_for(96.0), move |img| {
                    with_ctx(|c| {
                        if c.st.borrow().track_id.as_deref() == Some(id.as_str()) {
                            if let Some(ui) = weak.upgrade() {
                                ui.global::<App>().set_cover(img.clone());
                            }
                        }
                    })
                });
            }
            self.update_list_current();
        }
    }

    fn sync_audio_analysis(self: &Rc<Self>, app: &App<'_>, s: &crate::player::Shared, started: bool) {
        let cur = if started && s.track.is_some() {
            (s.analysis.clone(), s.format.clone())
        } else {
            (None, String::new())
        };
        if self.st.borrow().analysis_shown.as_ref() == Some(&cur) {
            return;
        }
        let (a, fmt) = &cur;
        app.set_audio_analyzing(a.as_ref().is_some_and(|x| x.analyzing));
        app.set_audio_format_detail(
            a.as_ref()
                .map(|x| x.format_detail(fmt))
                .unwrap_or_else(|| fmt.clone())
                .into(),
        );
        app.set_audio_bpm(a.as_ref().and_then(|x| x.bpm).map(i32::from).unwrap_or(0));
        app.set_audio_key(a.as_ref().map(|x| x.key_label()).unwrap_or_default().into());
        app.set_audio_tonic(a.as_ref().and_then(|x| x.key_index).map(|i| i as i32).unwrap_or(-1));
        let chroma: Vec<f32> = a.as_ref().map(|x| x.chroma.to_vec()).unwrap_or_else(|| vec![0.0; 12]);
        app.set_audio_chroma(ModelRc::from(Rc::new(VecModel::from(chroma))));
        self.st.borrow_mut().analysis_shown = Some(cur);
    }

    fn on_ready(self: &Rc<Self>, uid: &str) {
        let token = self.st.borrow().cfg.token.clone().unwrap_or_default();
        let notify = notifier();
        let net = Net::new(Api::new(&token), uid.to_string(), notify);
        crate::covers::set_yandex_api(Some(net.api.clone()));
        self.attach_vk_from_cfg(&net);
        self.st.borrow_mut().net = Some(net.clone());
        self.st.borrow_mut().uid = uid.to_string();
        net.get("collection");

        let weak = self.ui.clone();
        let api = net.api.clone();
        let uid = uid.to_string();
        std::thread::spawn(move || {
            let about = api.about();
            let pins = api.pins();
            let wheel = api.wheel();
            let liked_albums = api.liked_album_ids(&uid);
            let liked_playlists = api.liked_playlist_keys(&uid);
            let less_ai = api.account_settings().ok().and_then(|v| v.get("aiContentReductionEnabled").and_then(|b| b.as_bool()));
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    let Some(ui) = weak.upgrade() else { return };
                    let app = ui.global::<App>();
                    match about {
                        Ok((name, avatar)) => {
                            app.set_login(name.into());
                            if let Some(url) = avatar {
                                let w = weak.clone();
                                c.images.get(&url, 100, move |img| {
                                    if let Some(ui) = w.upgrade() {
                                        ui.global::<App>().set_avatar(img.clone());
                                    }
                                });
                            }
                        }
                        Err(e) => log(format!("профиль: {e}")),
                    }
                    match pins {
                        Ok(p) => {
                            c.st.borrow_mut().ym_pins = p;
                            c.sync_pins();
                        }
                        Err(e) => log(format!("pins: {e}")),
                    }
                    match liked_albums {
                        Ok(ids) => c.st.borrow_mut().liked_albums = ids.into_iter().collect(),
                        Err(e) => log(format!("понравившиеся альбомы: {e}")),
                    }
                    match liked_playlists {
                        Ok(keys) => c.st.borrow_mut().liked_playlists = keys.into_iter().collect(),
                        Err(e) => log(format!("понравившиеся плейлисты: {e}")),
                    }
                    c.update_playlist_cards();
                    if let Some(on) = less_ai {
                        crate::api::LESS_AI.store(on, std::sync::atomic::Ordering::Relaxed);
                        app.set_less_ai(on);
                    }
                    match wheel {
                        Ok(w) => c.set_wheel(w),
                        Err(e) => log(format!("wheel: {e}")),
                    }
                })
            });
        });
        let s = self.player.state();
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_plus(s.has_plus);
        if app.get_login().is_empty() {
            app.set_login(s.login.into());
        }
    }

    fn sync_pins(self: &Rc<Self>) {
        let vk_mode = self.ui().global::<App>().get_vk_mode();
        let pins = {
            let st = self.st.borrow();
            if vk_mode { st.cfg.vk_pins.clone() } else { st.ym_pins.clone() }
        };
        self.set_pins(pins);
    }

    fn set_pins(self: &Rc<Self>, pins: Vec<Pin>) {
        let items: Vec<PinItem> = pins
            .iter()
            .map(|p| PinItem { title: p.title.clone().into(), subtitle: p.subtitle.clone().into(), cover: Image::default(), round: p.round })
            .collect();
        let model = Rc::new(VecModel::from(items));
        self.ui().global::<App>().set_pins(ModelRc::from(model.clone()));
        let size = self.size_for(40.0);
        for (i, p) in pins.iter().enumerate() {
            if let Some(uri) = &p.cover {
                let m = model.clone();
                self.images.get(&crate::api::pic(uri, size), size, move |img| {
                    if let Some(mut row) = m.row_data(i) {
                        row.cover = img.clone();
                        m.set_row_data(i, row);
                    }
                });
            }
        }
        self.st.borrow_mut().pins = pins;
        self.update_playlist_cards();
    }

    fn navigate(self: &Rc<Self>, page: Page, key: Option<String>, remember: bool) {
        self.open_page(page, key, remember, None);
    }

    /// `back` — «Назад» или «Вперёд»: страница встанет, где была.
    fn open_page(self: &Rc<Self>, page: Page, key: Option<String>, remember: bool, back: Option<scroll_memory::Spot>) {
        let key = match key {
            Some(k) if page == Page::List && k.strip_prefix("playlist:").and_then(|s| s.strip_suffix(":3")) == Some(self.st.borrow().uid.as_str()) => Some("likes".into()),
            key => key,
        };
        let ui = self.ui();
        let app = ui.global::<App>();
        // Поле ввода старой страницы исчезает вместе с ней и о потере фокуса не сообщает.
        app.set_text_focused(false);
        let from = app.get_page();
        let cur = self.here();
        let moved = cur.0 != page || cur.1 != key;
        if remember {
            let mut st = self.st.borrow_mut();
            if moved && st.history.last().map(|v| &v.0) != Some(&cur) {
                st.history.push((cur, scroll_memory::take(&app)));
                if st.history.len() > 100 {
                    st.history.remove(0);
                }
            }
            st.forward.clear();
        }
        if moved {
            scroll_memory::show(&app, back);
        }
        if page != Page::List {
            self.images.cancel_pending();
        }
        app.set_menu_open(false);
        app.set_page(page);
        app.set_hint_open(false);
        app.set_cover_open(false);
        if from != page {
            self.release_page(from);
        }
        app.set_can_back(!self.st.borrow().history.is_empty());
        app.set_can_forward(!self.st.borrow().forward.is_empty());
        ui.global::<Theme>().set_dark(page == Page::Wave || self.st.borrow().dark);
        match page {
            Page::List => {
                if let Some(k) = key {
                    let same = self.st.borrow().list_key.as_deref() == Some(k.as_str());
                    if !same {
                        self.images.cancel_pending();
                        let mut st = self.st.borrow_mut();
                        st.list_key = Some(k);
                        st.list_shown = None;
                        st.view.clear();
                        drop(st);
                        self.tracks.set_vec(Vec::new());
                        app.set_list_disks(ModelRc::default());
                        app.set_list_filter(SharedString::new());
                        app.set_list_edit(0);
                        app.set_list_desc_raw(SharedString::new());
                        app.set_list_title(SharedString::new());
                        app.set_list_desc(SharedString::new());
                        app.set_list_meta(SharedString::new());
                        app.set_list_cover(Image::default());
                        app.set_list_label(SharedString::new());
                        app.set_list_label_id(SharedString::new());
                        // Другой подкаст открывается на вкладке «О подкасте», как у оригинала.
                        app.set_list_tab(0);
                        app.set_list_tabs(ModelRc::default());
                        app.set_list_about(ModelRc::default());
                    }
                }
                self.refresh_list();
            }
            Page::Collection => self.refresh_collection(),
            Page::Search => {
                let text = app.get_search_text();
                let tracks_only = key.as_deref() == Some(SEARCH_TRACK_KIND) && !text.trim().is_empty();
                self.refresh_search();
                if app.get_search_tracks_only() != tracks_only {
                    app.set_search_tracks_only(tracks_only);
                    self.search_now(text.to_string());
                } else {
                    self.refresh_results();
                }
            }
            Page::Artist => {
                if let Some(k) = key {
                    if self.st.borrow().artist_key.as_deref() != Some(k.as_str()) {
                        self.images.cancel_pending();
                        let mut st = self.st.borrow_mut();
                        st.artist_key = Some(k);
                        st.artist_shown = None;
                        drop(st);
                        app.set_ar_name(SharedString::new());
                        app.set_ar_listeners(SharedString::new());
                        app.set_ar_cover(Image::default());
                        app.set_ar_familiar(SharedString::new());
                        app.set_ar_popular(ModelRc::default());
                        for f in [App::set_ar_release, App::set_ar_studio, App::set_ar_albums, App::set_ar_playlists, App::set_ar_compilations, App::set_ar_similar] {
                            f(&app, ModelRc::default());
                        }
                        app.set_ar_tint(Color::from_argb_u8(0, 0, 0, 0));
                    }
                }
                self.refresh_artist();
            }
            Page::Artists => self.refresh_my_artists(),
            Page::Trends | Page::Concerts | Page::Nonmusic => self.refresh_landing(),
            Page::Chart => self.refresh_chart(),
            Page::History => self.enter_history(),
            Page::Grid => {
                if let Some(k) = key {
                    let previous = self.st.borrow_mut().grid_key.replace(k.clone());
                    if previous.as_ref() != Some(&k) {
                        app.set_grid_label_popular(false);
                    }
                }
                self.refresh_grid();
            }
            _ => {}
        }
    }

    /// «Смотреть всё»: всё содержимое блока, у коллекции — с вкладками.
    fn refresh_grid(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let Some(key) = self.st.borrow().grid_key.clone() else { return };
        let title = self.st.borrow().grid_titles.get(&key).cloned().unwrap_or_default();
        let label_overview = key.starts_with("label:");
        let label_releases = key.starts_with("label-releases:");
        let by_popularity = app.get_grid_label_popular();
        app.set_grid_title(title.into());
        app.set_grid_tabs(ModelRc::default());
        app.set_grid_cards(ModelRc::default());
        app.set_grid_create(false);
        app.set_grid_label(label_overview);
        app.set_grid_label_sortable(label_releases);
        app.set_grid_label_releases(ModelRc::default());
        app.set_grid_label_artists(ModelRc::default());
        {
            let mut st = self.st.borrow_mut();
            st.grid.clear();
            st.grid_tab = 0;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let vk_mode = app.get_vk_mode();
        let cached = self.st.borrow().cards.get(key.split(':').next().unwrap_or("")).cloned().unwrap_or_default();
        std::thread::spawn(move || {
            let (block, arg) = key.split_once(':').unwrap_or((key.as_str(), ""));
            let one = |r: Result<Vec<Card>, String>| r.map(|c| vec![(String::new(), c)]);
            let mut title = None;
            let res = match block {
                "playlists" if vk_mode => match net.vk() {
                    Some(vk) => vk.playlists_all().map(|pls| {
                        let cards: Vec<Card> = pls.iter().map(card_from_playlist).collect();
                        vec![("Плейлисты VK".into(), cards)]
                    }),
                    None => Err("Войдите в VK Музыку".into()),
                },
                "nm-category" => one(net.api.nonmusic_category(arg).map(|(t, c)| {
                    title = Some(t).filter(|t| !t.is_empty());
                    c
                })),
                "shelf" => net.api.bookshelf(),
                "playlists" => net.api.collection_tabs("playlists-liked-and-playlists-created"),
                "albums" => net.api.collection_tabs("albums-liked-and-albums-presaved"),
                "label" => (|| {
                    Ok(vec![
                        (String::new(), net.api.label_albums(arg, 12, false)?),
                        (String::new(), net.api.label_artists(arg, 12)?),
                    ])
                })(),
                "label-releases" => one(net.api.label_albums(arg, 100, by_popularity)),
                "label-artists" => one(net.api.label_artists(arg, 100)),
                // Как у оригинала: «Студийные альбомы» ведут на discography-albums, а не на все альбомы.
                "ar-studio" => one(net.api.artist_albums(arg, "discography-albums")),
                "ar-albums" => one(net.api.artist_albums(arg, "direct-albums")),
                "ar-compilations" => one(net.api.artist_albums(arg, "also-albums")),
                "ar-similar" => one(net.api.similar_artists(arg)),
                "entities" => one(net.api.block_entities(arg)),
                "disliked-artists" => one(net.api.disliked_artists(&net.uid).map(|list| list.iter().map(crate::api::artist_card).collect())),
                _ => Ok(vec![(String::new(), cached)]),
            };
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    let ui = c.ui();
                    let app = ui.global::<App>();
                    if app.get_page() != Page::Grid || c.st.borrow().grid_key.as_deref() != Some(key.as_str())
                        || (label_releases && app.get_grid_label_popular() != by_popularity) {
                        return;
                    }
                    if let Some(title) = title {
                        c.st.borrow_mut().grid_titles.insert(key.clone(), title.clone());
                        app.set_grid_title(title.into());
                    }
                    match res {
                        Ok(tabs) if label_overview => {
                            let mut cards = tabs.into_iter().map(|(_, cards)| cards);
                            app.set_grid_label_releases(c.card_model("label-releases", &cards.next().unwrap_or_default(), 191.0));
                            app.set_grid_label_artists(c.card_model("label-artists", &cards.next().unwrap_or_default(), 191.0));
                        }
                        Ok(tabs) => {
                            c.st.borrow_mut().grid = tabs;
                            c.show_grid_tab();
                        }
                        Err(e) => c.toast(format!("Не удалось загрузить: {e}")),
                    }
                })
            });
        });
    }

    fn show_grid_tab(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let (names, cards, tab, playlists) = {
            let st = self.st.borrow();
            let tab = st.grid_tab.min(st.grid.len().saturating_sub(1));
            // Счётчик — только у выбранной вкладки: «Альбомы • 54».
            let names: Vec<SharedString> = st
                .grid
                .iter()
                .enumerate()
                .map(|(i, (t, items))| if i == tab { format!("{t} • {}", items.len()) } else { t.clone() }.into())
                .collect();
            let cards = st.grid.get(tab).map(|t| t.1.clone()).unwrap_or_default();
            (names, cards, tab, st.grid_key.as_deref() == Some("playlists"))
        };
        app.set_grid_tabs(ModelRc::from(Rc::new(VecModel::from(names))));
        app.set_grid_tab(tab as i32);
        app.set_grid_create(!app.get_vk_mode() && playlists && tab == 0);
        let model = self.card_model("grid", &cards, 204.0);
        app.set_grid_cards(model);
    }

    /// «Исполнители»: топ месяца из коллекции и понравившиеся — отдельным запросом.
    fn refresh_my_artists(self: &Rc<Self>) {
        self.show_my_top();
        let Some(net) = self.st.borrow().net.clone() else { return };
        let uid = self.st.borrow().uid.clone();
        std::thread::spawn(move || match net.api.liked_artists(&uid) {
            Ok(list) => {
                let _ = slint::invoke_from_event_loop(move || {
                    with_ctx(|c| {
                        if c.ui().global::<App>().get_page() != Page::Artists {
                            return;
                        }
                        let cards: Vec<Card> = list
                            .iter()
                            .map(|a| Card {
                                title: a.name.clone(),
                                subtitle: String::new(),
                                year: String::new(),
                                likes: None,
                                covers: a.cover.iter().cloned().collect(),
                                round: true,
                                explicit: false,
                                target: format!("artist:{}", a.id),
                                kind: String::new(),
                            })
                            .collect();
                        let model = c.card_model("my-artists", &cards, 178.0);
                        c.ui().global::<App>().set_my_artists(model);
                    })
                });
            }
            Err(e) => net.say(format!("Не удалось загрузить исполнителей: {e}")),
        });
    }

    fn show_my_top(self: &Rc<Self>) {
        let Some(data) = self.collection() else { return };
        if let Data::Collection(c) = &*data {
            self.set_top_artists(c);
        }
    }

    fn refresh(self: &Rc<Self>) {
        let said = self.st.borrow().net.as_ref().and_then(|n| n.toast.lock().unwrap().take());
        if let Some((msg, _)) = said {
            self.toast(msg);
        }
        match self.ui().global::<App>().get_page() {
            Page::List => self.refresh_list(),
            Page::Collection => self.refresh_collection(),
            Page::Search => {
                self.refresh_search();
                self.refresh_results();
            }
            Page::Artist => self.refresh_artist(),
            Page::Artists => self.show_my_top(),
            Page::Trends | Page::Concerts | Page::Nonmusic => self.refresh_landing(),
            Page::Chart => self.refresh_chart(),
            Page::History => self.refresh_history(),
            _ => {}
        }
        if self.ui().global::<App>().get_menu_open() {
            self.load_menu_playlists();
        }
        if let Some(tid) = self.st.borrow().track_id.clone() {
            if crate::vk_api::is_vk_track(&tid) && !self.ui().global::<App>().get_has_lyrics() {
                if let Some(net) = self.st.borrow().net.clone() {
                    let key = format!("vk:lyrics:{tid}");
                    if net.peek(&key).is_some() {
                        if let Some(Ok(data)) = net.get(&key) {
                            if let Data::Lyrics(l) = &*data {
                                if !l.synced.is_empty() || !l.text.is_empty() {
                                    self.ui().global::<App>().set_has_lyrics(true);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn refresh_collection(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let Some(net) = self.st.borrow().net.clone() else { return };
        let key = if app.get_vk_mode() { "vk:collection" } else { "collection" };
        match net.get(key) {
            None => app.set_coll_loading(true),
            Some(Err(e)) => {
                app.set_coll_loading(false);
                self.toast(format!("Не удалось загрузить коллекцию: {e}"));
            }
            Some(Ok(data)) => {
                app.set_coll_loading(false);
                if self.st.borrow().coll_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                    return;
                }
                let previous = self.st.borrow_mut().coll_shown.replace(data.clone());
                if let Data::Collection(c) = &*data {
                    self.show_likes_preview(c);
                    if let Some(Data::Collection(old)) = previous.as_deref() {
                        if old.likes_cover == c.likes_cover && Arc::ptr_eq(&old.top_artists, &c.top_artists)
                            && Arc::ptr_eq(&old.playlist_tabs, &c.playlist_tabs) && Arc::ptr_eq(&old.album_tabs, &c.album_tabs) {
                            return;
                        }
                    }
                    self.show_collection(c);
                }
            }
        }
    }

    fn collection(&self) -> Option<Arc<Data>> {
        if let Some(d) = self.st.borrow().coll_shown.clone() {
            return Some(d);
        }
        let net = self.st.borrow().net.clone()?;
        let key = if self.ui().global::<App>().get_vk_mode() { "vk:collection" } else { "collection" };
        net.get(key)?.ok()
    }

    fn load_cover<T: Clone + 'static>(&self, model: &Rc<VecModel<T>>, i: usize, uri: Option<&str>, css: f32, set: fn(&mut T, Image)) {
        let Some(uri) = uri else { return };
        let size = self.size_for(css);
        let url = if uri.starts_with(crate::covers::LOOKUP_PREFIX) {
            uri.to_string()
        } else {
            crate::covers::expand_template(uri, size)
        };
        let m = model.clone();
        self.images.get(&url, size, move |img| {
            if let Some(mut row) = m.row_data(i) {
                set(&mut row, img.clone());
                m.set_row_data(i, row);
            }
        });
    }

    fn show_likes_preview(&self, c: &Collection) {
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_likes_subtitle(tracks_word(c.likes_count).into());
        let preview = Rc::new(VecModel::from(c.likes_preview.iter().map(|t| self.track_item(t)).collect::<Vec<_>>()));
        app.set_likes_preview(ModelRc::from(preview.clone()));
        for (i, t) in c.likes_preview.iter().enumerate() {
            let uri = crate::covers::track_uri(t);
            self.load_cover(&preview, i, uri.as_deref(), 40.0, |r, img| r.cover = img);
        }
        self.update_likes_current();
    }

    fn update_likes_current(&self) {
        let s = self.player.state();
        let cur = (|| {
            let data = self.st.borrow().coll_shown.clone()?;
            let Data::Collection(c) = &*data else { return None };
            let id = &s.track.as_ref()?.id;
            c.likes_preview.iter().position(|x| x.id == *id)
        })();
        self.ui().global::<App>().set_likes_current(cur.map(|i| i as i32).unwrap_or(-1));
    }

    fn show_collection(self: &Rc<Self>, c: &Collection) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if let Some(uri) = &c.likes_cover {
            let size = self.size_for(58.0);
            let w = self.ui.clone();
            self.images.get(&crate::api::pic(uri, size), size, move |img| {
                if let Some(ui) = w.upgrade() {
                    ui.global::<App>().set_likes_cover(img.clone());
                }
            });
        }

        self.set_top_artists(c);

        let names = |tabs: Vec<SharedString>| ModelRc::from(Rc::new(VecModel::from(tabs)));
        app.set_playlist_tabs(names(c.playlist_tabs.iter().map(|t| SharedString::from(t.0.as_str())).collect()));
        app.set_album_tabs(names(c.album_tabs.iter().map(|t| SharedString::from(t.0.as_str())).collect()));
        self.show_playlist_tab();
    }

    fn set_top_artists(self: &Rc<Self>, c: &crate::api::Collection) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let top = Rc::new(VecModel::from(
            c.top_artists
                .iter()
                .map(|a| TopArtistItem {
                    name: a.artist.name.clone().into(),
                    cover: Image::default(),
                    rank: a.position.to_string().into(),
                    trend: match (a.position, a.progress.as_str()) {
                        (1, _) => 0,
                        (_, "up") => 2,
                        (_, "down") => 3,
                        (_, "new") => 4,
                        _ => 1,
                    },
                    time: listen_time(a.seconds).into(),
                })
                .collect::<Vec<_>>(),
        ));
        app.set_top_artists(ModelRc::from(top.clone()));
        for (i, a) in c.top_artists.iter().enumerate() {
            self.load_cover(&top, i, a.artist.cover.as_deref(), 191.0, |r, img| r.cover = img);
        }
        self.show_album_tab();
    }

    fn show_playlist_tab(self: &Rc<Self>) {
        let Some(data) = self.collection() else { return };
        let Data::Collection(c) = &*data else { return };
        let tab = self.st.borrow().pl_tab.min(c.playlist_tabs.len().saturating_sub(1));
        let pls = c.playlist_tabs.get(tab).map(|t| t.1.clone()).unwrap_or_default();
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_playlist_tab(tab as i32);
        let model = Rc::new(VecModel::from(
            pls.iter()
                .map(|p| CardItem {
                    title: p.title.clone().into(),
                    playlist_target: playlist_cards::card_target(&format!("playlist:{}:{}", p.uid, p.kind), ""),
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        ));
        app.set_playlists(ModelRc::from(model.clone()));
        for (i, p) in pls.iter().enumerate() {
            self.load_cover(&model, i, p.covers.first().map(|s| s.as_str()), 186.0, |r, img| r.cover = img);
        }
        self.st.borrow_mut().playlists = pls;
    }

    fn show_album_tab(self: &Rc<Self>) {
        let Some(data) = self.collection() else { return };
        let Data::Collection(c) = &*data else { return };
        let tab = self.st.borrow().album_tab.min(c.album_tabs.len().saturating_sub(1));
        let albums = c.album_tabs.get(tab).map(|t| t.1.clone()).unwrap_or_default();
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_album_tab(tab as i32);
        let model = Rc::new(VecModel::from(
            albums
                .iter()
                .map(|a| CardItem { title: a.title.clone().into(), subtitle: a.artists.clone().into(), ..Default::default() })
                .collect::<Vec<_>>(),
        ));
        app.set_albums(ModelRc::from(model.clone()));
        for (i, a) in albums.iter().enumerate() {
            self.load_cover(&model, i, a.cover.as_deref(), 186.0, |r, img| r.cover = img);
        }
        self.st.borrow_mut().albums = albums;
    }

    fn track_item(&self, t: &Track) -> TrackItem {
        TrackItem {
            id: t.id.as_str().into(),
            title: t.title.clone().into(),
            version: t.version.clone().into(),
            artists: t.artists.clone().into(),
            duration: mm_ss(t.duration_ms).into(),
            cover: Image::default(),
            explicit: t.explicit,
            best: t.best,
            available: true,
            artist_names: ModelRc::from(Rc::new(VecModel::from(
                t.artist_list.iter().map(|a| SharedString::from(a.name.as_str())).collect::<Vec<_>>(),
            ))),
            shift: 0,
            num: 0,
            date: SharedString::new(),
            soon: false,
        }
    }

    fn refresh_list(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let (net, key) = {
            let st = self.st.borrow();
            (st.net.clone(), st.list_key.clone())
        };
        let (Some(net), Some(key)) = (net, key) else {
            app.set_list_loading(true);
            return;
        };
        match net.get(&key) {
            None => app.set_list_loading(true),
            Some(Err(e)) => {
                app.set_list_loading(false);
                self.toast(format!("Не удалось загрузить: {e}"));
            }
            Some(Ok(data)) => {
                app.set_list_loading(false);
                if self.st.borrow().list_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                    return;
                }
                let previous = self.st.borrow_mut().list_shown.replace(data.clone());
                if let Data::List(l) = &*data {
                    if let Some(Data::List(old)) = previous.as_deref() {
                        if old.kind == ListKind::Likes && l.kind == ListKind::Likes && self.update_liked_rows(&old.tracks, &l.tracks) {
                            self.update_list_current();
                            return;
                        }
                    }
                    self.show_list_header(l);
                    self.track_card_list_loaded(l);
                    self.apply_filter();
                }
            }
        }
    }

    fn show_list_header(self: &Rc<Self>, l: &ListData) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let soft = |c: [u8; 3]| Color::from_argb_u8(38, c[0], c[1], c[2]);
        app.set_list_desc(SharedString::new());
        app.set_list_year(SharedString::new());
        app.set_list_likes(SharedString::new());
        app.set_list_label(SharedString::new());
        app.set_list_label_id(SharedString::new());
        app.set_list_own(false);
        app.set_list_artist_cover(Image::default());
        app.set_list_tint(Color::from_argb_u8(0, 0, 0, 0));
        match l.kind {
            ListKind::Likes => {
                app.set_list_kind("likes".into());
                app.set_list_kind_label(crate::i18n::tr("Плейлист").into());
                app.set_list_meta(if app.get_vk_mode() { app.get_vk_login() } else { app.get_login() });
                app.set_list_tint(Color::from_rgb_u8(217, 217, 217));
            }
            ListKind::Artist => {
                app.set_list_kind("artist".into());
                app.set_list_kind_label(crate::i18n::tr("Популярные треки").into());
                app.set_list_meta(tracks_word(l.tracks.len() as u64).into());
                if let Some(c) = l.artist.as_ref().and_then(|a| a.color) {
                    app.set_list_tint(soft(c));
                }
            }
            ListKind::Album => {
                let a = l.album.as_ref();
                app.set_list_kind("album".into());
                app.set_list_kind_label(crate::i18n::tr(album_kind_word(a.map(|a| a.kind.as_str()).unwrap_or(""))).into());
                app.set_list_meta(a.map(|a| a.artists.clone()).unwrap_or_default().into());
                let names: Vec<SharedString> = a.map(|a| a.artist_list.iter().map(|x| SharedString::from(x.name.as_str())).collect()).unwrap_or_default();
                app.set_list_artists(ModelRc::from(Rc::new(VecModel::from(names))));
                app.set_list_year(a.and_then(|a| a.year).map(|y| y.to_string()).unwrap_or_default().into());
                app.set_list_likes(a.map(|a| group_digits(a.likes)).unwrap_or_default().into());
                app.set_list_label(a.map(|a| a.label.clone()).unwrap_or_default().into());
                app.set_list_label_id(a.and_then(|a| a.label_id).map(|id| id.to_string()).unwrap_or_default().into());
                app.set_list_liked(a.is_some_and(|a| self.st.borrow().liked_albums.contains(&a.id)));
                if let Some(c) = l.tracks.first().and_then(|t| t.color) {
                    app.set_list_tint(soft(c));
                }
                if let Some(uri) = a.and_then(|a| a.artist_cover.clone()) {
                    let size = self.size_for(20.0);
                    let w = self.ui.clone();
                    self.images.get(&crate::api::pic(&uri, size), size, move |img| {
                        if let Some(ui) = w.upgrade() {
                            ui.global::<App>().set_list_artist_cover(img.clone());
                        }
                    });
                }
            }
            _ => {
                let p = l.playlist.as_ref();
                let date = p.map(|p| date_ru(&p.modified)).unwrap_or_default();
                let mine = p.is_some_and(|p| p.uid == self.st.borrow().uid);
                let raw = p.map(|p| p.description.clone()).unwrap_or_default();
                app.set_list_desc_raw(raw.clone().into());
                let desc = match raw {
                    d if d.is_empty() && mine => format!("{} ...", crate::i18n::tr("Добавить описание")),
                    d => d,
                };
                app.set_list_kind("playlist".into());
                app.set_list_kind_label(crate::i18n::tr("Плейлист").into());
                app.set_list_own(mine);
                if let Some(p) = p {
                    let key = format!("playlist:{}:{}", p.uid, p.kind);
                    app.set_list_liked(self.st.borrow().liked_playlists.contains(&key));
                    if p.likes > 0 {
                        app.set_list_likes(group_digits(p.likes).into());
                    }
                }
                app.set_list_desc(desc.into());
                app.set_list_meta(
                    match p {
                        Some(p) if !date.is_empty() => format!("{} обновил плейлист {date}", p.owner),
                        Some(p) => p.owner.clone(),
                        None => String::new(),
                    }
                    .into(),
                );
                if let Some(c) = p.and_then(|p| p.color) {
                    app.set_list_tint(soft(c));
                }
            }
        }
        app.set_list_title(l.title.clone().into());
        match self.st.borrow().list_key.as_deref() {
            Some("dislikes") => app.set_list_kind("dislikes".into()),
            Some("new-episodes") => app.set_list_kind("plain".into()),
            _ => {}
        }
        self.show_album_about(l);
        app.set_list_vk(self.st.borrow().list_key.as_deref().is_some_and(|k| k.starts_with("vk:")));
        if l.playlist.is_some() && self.st.borrow().rename_key.is_some() && self.st.borrow().rename_key == self.st.borrow().list_key {
            self.st.borrow_mut().rename_key = None;
            app.set_list_edit_request(1);
        }
        app.set_pinned(self.list_target().is_some_and(|t| self.is_pinned(&t)));
        if let Some(uri) = l.covers.first() {
            let size = self.size_for(204.0);
            let weak = self.ui.clone();
            let key = self.st.borrow().list_key.clone();
            self.images.get(&crate::api::pic(uri, size), size, move |img| {
                with_ctx(|c| {
                    if c.st.borrow().list_key == key {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<App>().set_list_cover(img.clone());
                        }
                    }
                })
            });
        }
    }

    fn list(&self) -> Option<Arc<Data>> {
        self.st.borrow().list_shown.clone()
    }

    /// Вставляем или убираем одну строку, чтобы сохранить фильтр и загруженные обложки.
    fn update_liked_rows(&self, old: &[Track], new: &[Track]) -> bool {
        if old.len().abs_diff(new.len()) != 1 { return false; }
        let added = new.len() > old.len();
        let (long, short) = if added { (new, old) } else { (old, new) };
        let i = long.iter().zip(short).position(|(a, b)| a.id != b.id).unwrap_or(short.len());
        if !long[i + 1..].iter().zip(&short[i..]).all(|(a, b)| a.id == b.id) { return false; }
        let mut st = self.st.borrow_mut();
        let pos = st.view.partition_point(|&index| index < i);
        if added {
            for index in &mut st.view[pos..] { *index += 1; }
            let q = self.ui().global::<App>().get_list_filter().to_lowercase();
            if matches_track_filter(&long[i], &q) {
                st.view.insert(pos, i);
                drop(st);
                self.tracks.insert(pos, self.track_item(&long[i]));
            }
        } else {
            let visible = st.view.get(pos) == Some(&i);
            if visible { st.view.remove(pos); }
            for index in &mut st.view[pos..] { *index -= 1; }
            drop(st);
            if visible { self.tracks.remove(pos); }
        }
        true
    }

    fn apply_filter(self: &Rc<Self>) {
        let Some(data) = self.list() else { return };
        let Data::List(l) = &*data else { return };
        let q = self.ui().global::<App>().get_list_filter().to_lowercase();
        let view: Vec<usize> = l
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| matches_track_filter(t, &q))
            .map(|(i, _)| i)
            .collect();
        // Строка с тем же треком обложку заново не попросит (#261).
        let loaded: HashMap<SharedString, Image> = (0..self.tracks.row_count())
            .filter_map(|i| self.tracks.row_data(i))
            .filter(|r| r.cover.size().width > 0)
            .map(|r| (r.id, r.cover))
            .collect();
        let mut items: Vec<TrackItem> = view
            .iter()
            .map(|&i| {
                let mut item = self.track_item(&l.tracks[i]);
                if let Some(cover) = loaded.get(&item.id) {
                    item.cover = cover.clone();
                }
                item
            })
            .collect();
        // «Диск N» — строка той же высоты, что и трек, поэтому строка трека сдвигается на число
        // заголовков над ней, а счёт треков после заголовка идёт снова с 1. Только когда видны
        // все треки: поиска по альбому нет.
        let mut heads: Vec<DiskRow> = Vec::new();
        if l.kind == ListKind::Album && view.len() == l.tracks.len() {
            // «Сезон N» у подкаста и книги (`isNonMusic` оригинала).
            let season = l.album.as_ref().is_some_and(|a| matches!(a.kind.as_str(), "podcast" | "audiobook" | "fairy-tale"));
            let word = crate::i18n::tr(if season { "Сезон {number}" } else { "Диск {number}" });
            let mut start = 0;
            for (row, (item, t)) in items.iter_mut().zip(&l.tracks).enumerate() {
                if let Some(n) = t.disk {
                    heads.push(DiskRow { slot: (row + heads.len()) as i32, text: word.replace("{number}", &n.to_string()).into() });
                    start = row;
                }
                if !heads.is_empty() {
                    item.shift = heads.len() as i32;
                    item.num = (row - start + 1) as i32;
                }
            }
        }
        album_about::set_episode_dates(l, &view, &mut items);
        self.ui().global::<App>().set_list_disks(ModelRc::from(Rc::new(VecModel::from(heads))));
        self.st.borrow_mut().view = view;
        self.tracks.set_vec(items);
        self.update_list_current();
    }

    fn view_track(&self, i: usize) -> Option<Track> {
        let data = self.list()?;
        let Data::List(l) = &*data else { return None };
        let idx = *self.st.borrow().view.get(i)?;
        l.tracks.get(idx).cloned()
    }

    fn list_id(l: &ListData, page: &str) -> String {
        match (&l.playlist, &l.album, &l.artist) {
            (Some(p), _, _) => format!("{}:{}", p.uid, p.kind),
            (_, Some(a), _) => a.id.clone(),
            (_, _, Some(a)) => a.id.clone(),
            _ if l.kind == ListKind::Likes => "likes".into(),
            _ => page.to_owned(),
        }
    }

    fn shown_list_id(&self, list: &ListData) -> String {
        Self::list_id(list, self.st.borrow().list_key.as_deref().unwrap_or_default())
    }

    /// Открытый список или исполнитель сейчас в плеере: «Слушать» в шапке ставит на паузу.
    fn update_source(&self, source: &Source) {
        let playing = |is: fn(ListKind) -> bool, id: &str| matches!(source, Source::List { kind, id: current, .. } if is(*kind) && current == id);
        let list = self.list().is_some_and(|d| match &*d {
            Data::List(l) if l.kind == ListKind::Artist => playing(|k| k == ListKind::Artist, &self.shown_list_id(l)),
            Data::List(l) => playing(|k| k != ListKind::Artist, &self.shown_list_id(l)),
            _ => false,
        });
        let artist = self.current_artist().is_some_and(|(id, _)| playing(|k| k == ListKind::Artist, &id));
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_list_source(list);
        app.set_ar_source(artist);
    }

    fn update_list_current(&self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let s = self.player.state();
        let cur = (|| {
            let data = self.list()?;
            let Data::List(l) = &*data else { return None };
            let Source::List { kind, id, .. } = &s.source else { return None };
            if *kind != l.kind || *id != self.shown_list_id(l) {
                return None;
            }
            let tid = &s.track.as_ref()?.id;
            let st = self.st.borrow();
            st.view.iter().position(|&i| l.tracks[i].id == *tid)
        })();
        app.set_list_current(cur.map(|i| i as i32).unwrap_or(-1));
        self.update_source(&s.source);
    }

    /// «Слушать» в шапке списка.
    fn play_header(self: &Rc<Self>) {
        if self.ui().global::<App>().get_list_source() {
            self.player.send(Cmd::PlayPause);
        } else {
            self.play_list(0);
        }
    }

    fn request_cover(self: &Rc<Self>, i: usize) {
        let Some(row) = self.tracks.row_data(i) else { return };
        if row.cover.size().width > 0 {
            return;
        }
        let Some(t) = self.view_track(i) else { return };
        let size = self.size_for(40.0);
        let Some(url) = crate::covers::track_url(&t, size) else { return };
        let model = self.tracks.clone();
        self.images.get_cancellable(&url, size, move |img| {
            with_ctx(|c| {
                if c.view_track(i).is_some_and(|x| x.id == t.id) {
                    if let Some(mut row) = model.row_data(i) {
                        row.cover = img.clone();
                        model.set_row_data(i, row);
                    }
                }
            })
        });
    }

    fn play_list(self: &Rc<Self>, i: usize) {
        let Some(data) = self.list() else { return };
        let Data::List(l) = &*data else { return };
        if l.tracks.is_empty() {
            return;
        }
        if self.ui().global::<App>().get_list_current() == i as i32 {
            self.player.send(Cmd::PlayPause);
            return;
        }
        let start = self.st.borrow().view.get(i).copied().unwrap_or(0);
        let wave = match (&l.playlist, &l.album, &l.artist) {
            (Some(p), _, _) => Source::Seed { station: p.seed(), header: "Моя волна по плейлисту".into(), title: p.title.clone() },
            (_, Some(a), _) => Source::Seed { station: format!("album:{}", a.id), header: "Моя волна по альбому".into(), title: a.title.clone() },
            (_, _, Some(a)) => Source::Seed { station: format!("artist:{}", a.id), header: "Моя волна по исполнителю".into(), title: a.name.clone() },
            _ => Source::Wave,
        };
        self.player.send(Cmd::PlayList {
            source: Source::List { kind: l.kind, id: self.shown_list_id(l), title: l.title.clone() },
            tracks: l.tracks.clone(),
            start,
            after: After::Wave(wave),
        });
        self.start();
    }

    /// Панель настроек «Моей волны»: варианты приходят с сервера, выбранные — из последней волны
    /// в любом клиенте.
    fn open_wave_settings(self: &Rc<Self>) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        if let Some(ui) = self.ui.upgrade() {
            ui.global::<App>().set_wave_settings_open(true);
        }
        std::thread::spawn(move || {
            let groups = net.api.wave_setting_groups();
            let current = net.api.wave_settings();
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| match groups {
                    Ok(groups) => c.set_wave_settings(groups, &current),
                    Err(e) => log(format!("rotor/wave/settings: {e}")),
                })
            });
        });
    }

    fn set_wave_settings(self: &Rc<Self>, groups: Vec<crate::api::WaveSettingGroup>, current: &[String]) {
        let tune: Vec<_> = groups
            .into_iter()
            .map(|g| {
                let chosen = g
                    .options
                    .iter()
                    .position(|o| current.contains(&o.seed))
                    .or_else(|| g.options.iter().position(|o| o.any))
                    .unwrap_or(0);
                let images = vec![Image::default(); g.options.len()];
                (g, chosen, images)
            })
            .collect();
        let urls: Vec<(usize, usize, String)> = tune
            .iter()
            .enumerate()
            .flat_map(|(gi, (g, _, _))| g.options.iter().enumerate().filter_map(move |(oi, o)| Some((gi, oi, o.image.clone()?))))
            .collect();
        self.st.borrow_mut().wave_tune = tune;
        self.show_wave_settings();
        for (gi, oi, url) in urls {
            self.images.get(&url, 48, move |img| {
                with_ctx(|c| {
                    if let Some(slot) = c.st.borrow_mut().wave_tune.get_mut(gi).and_then(|e| e.2.get_mut(oi)) {
                        *slot = img.clone();
                    }
                    c.show_wave_settings();
                })
            });
        }
    }

    fn show_wave_settings(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let groups: Vec<WaveSettingGroup> = self
            .st
            .borrow()
            .wave_tune
            .iter()
            .map(|(g, chosen, images)| WaveSettingGroup {
                name: g.name.as_str().into(),
                options: ModelRc::new(VecModel::from(
                    g.options
                        .iter()
                        .zip(images)
                        .enumerate()
                        .map(|(i, (o, image))| WaveOption { name: o.name.as_str().into(), image: image.clone(), selected: i == *chosen })
                        .collect::<Vec<_>>(),
                )),
            })
            .collect();
        ui.global::<App>().set_wave_settings(ModelRc::new(VecModel::from(groups)));
    }

    /// Пользователь что-то включил: показать плеер и снять с паузы.
    fn start(self: &Rc<Self>) {
        self.st.borrow_mut().started = true;
        self.player.send(Cmd::Resume);
        self.st.borrow_mut().track_id = None;
        self.sync_player();
    }

    fn set_wheel(self: &Rc<Self>, items: Vec<crate::api::WheelItem>) {
        let model = Rc::new(VecModel::from(
            items
                .iter()
                .map(|w| WheelEntry {
                    name: w.name.clone().into(),
                    description: w.description.clone().into(),
                    cover: Image::default(),
                    round: w.round,
                    control_accent: w.control_accent,
                })
                .collect::<Vec<_>>(),
        ));
        self.ui().global::<App>().set_wheel(ModelRc::from(model.clone()));
        for (i, w) in items.iter().enumerate() {
            self.load_cover(&model, i, w.cover.as_deref(), 80.0, |r, img| r.cover = img);
        }
        self.st.borrow_mut().wheel = items;
    }

    fn play_wheel(self: &Rc<Self>, i: usize) {
        let Some(w) = self.st.borrow().wheel.get(i).cloned() else { return };
        let source = match w.station() {
            Some(station) => Source::Seed { station, header: "Моя волна".into(), title: w.name.clone() },
            None => Source::Wave,
        };
        self.player.send(Cmd::Wave(source));
        self.start();
    }

    fn open_pin(self: &Rc<Self>, i: usize) {
        let Some(pin) = self.st.borrow().pins.get(i).cloned() else { return };
        if pin.target.starts_with("vk:") {
            self.navigate(Page::List, Some(pin.target.clone()), true);
            return;
        }
        let (kind, arg) = pin.target.split_once(':').unwrap_or(("", ""));
        match kind {
            "album" | "playlist" => self.navigate(Page::List, Some(pin.target.clone()), true),
            "station" => {
                self.player.send(Cmd::Wave(Source::Seed { station: arg.to_string(), header: pin.subtitle.clone(), title: pin.title.clone() }));
                self.start();
                self.navigate(Page::Wave, None, true);
            }
            "artist" => self.navigate(Page::Artist, Some(pin.target.clone()), true),
            _ => {}
        }
    }

    fn open_artist(self: &Rc<Self>, a: &crate::api::Named) {
        if !a.id.is_empty() && !a.id.starts_with("vk:") {
            self.ui().global::<App>().set_fullscreen(false);
            self.navigate(Page::Artist, Some(format!("artist:{}", a.id)), true);
            return;
        }
        self.open_yandex_artist_by_name(&a.name);
    }

    fn open_yandex_artist_by_name(self: &Rc<Self>, name: &str) {
        let raw = name.trim();
        if raw.is_empty() {
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else {
            self.toast("Войдите в Яндекс Музыку для открытия профиля исполнителя");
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
                match net.api.search(q, "artist") {
                    Ok(res) if !res.artists.is_empty() => {
                        let q_low = q.to_lowercase();
                        let picked = res
                            .artists
                            .iter()
                            .find(|a| a.name.to_lowercase() == q_low)
                            .unwrap_or(&res.artists[0]);
                        found_id = Some(picked.id.clone());
                        break;
                    }
                    _ => {}
                }
            }
            match found_id {
                Some(id) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ctx(|c| {
                            c.ui().global::<App>().set_fullscreen(false);
                            c.navigate(Page::Artist, Some(format!("artist:{id}")), true);
                        });
                    });
                }
                None => net.say(format!("Исполнитель «{query}» не найден в Яндекс Музыке")),
            }
        });
    }
}

/// Масштаб как у оригинала: начиная с 1920 CSS-пикселей ширины корневой шрифт
/// `0.75rem + 0.3vw`, и всё, что задано в rem, растёт вместе с ним.
fn apply_ui_scale(ui: &AppWindow) {
    rescale(ui, false);
}

/// `force` — после переноса на монитор с другим масштабом: размер и масштаб окна пересылаются
/// Slint заново, даже если масштаб совпал, и окно перерисовывается целиком. Иначе после
/// переноса могла остаться недорисованная часть окна (#16).
fn rescale(ui: &AppWindow, force: bool) {
    let w = ui.window();
    #[cfg(windows)]
    let phys = w.with_winit_window(|ww| {
        let size = ww.inner_size();
        slint::PhysicalSize::new(size.width, size.height)
    }).unwrap_or_else(|| w.size());
    #[cfg(not(windows))]
    let phys = w.size();
    if phys.width == 0 || phys.height == 0 {
        return;
    }
    let base = std::env::var("SLINT_SCALE_FACTOR").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or_else(|| sys::scale(ui.window()));
    let css_w = phys.width as f32 / base;
    let k = if css_w >= 1920.0 { (12.0 + 0.003 * css_w) / 16.0 } else { 1.0 };
    let target = base * k;
    ui.global::<App>().set_ui_scale(k);
    ui.global::<App>().set_dpr(target);
    if !force && (w.scale_factor() - target).abs() < 0.001 {
        return;
    }
    // Windows: масштаб окна задаёт само приложение (DPI монитора). На Linux масштабом владеет
    // композитор: синтетические события заставляют Slint менять размер настоящего окна, и на
    // широком экране окно растёт с каждым тиком — `Resized` считается от `target`, а следующий
    // пересчёт берёт уже новый размер (#252).
    #[cfg(windows)]
    {
        w.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged { scale_factor: target });
        w.dispatch_event(slint::platform::WindowEvent::Resized { size: phys.to_logical(target) });
    }
    #[cfg(not(windows))]
    let _ = (phys, target);
    if force {
        full_repaint(ui);
    }
}

/// Перерисовать окно целиком, а не только изменившиеся места. Кадр выводится в окно через GDI,
/// и часть окна за краем экрана при этом отсекается: если окно потом вернуть на экран, там
/// осталась бы пустота или старый кадр (#16).
fn full_repaint(ui: &AppWindow) {
    ui.global::<App>().set_repaint(true);
    let weak = ui.as_weak();
    Timer::single_shot(Duration::from_millis(50), move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<App>().set_repaint(false);
        }
    });
}

#[cfg(target_os = "linux")]
thread_local! {
    static LAST_CURSOR: std::cell::Cell<slint::LogicalPosition> = const { std::cell::Cell::new(slint::LogicalPosition::new(0.0, 0.0)) };
}

/// Окно двигает и тянет за край сама система, и отпускание кнопки до Slint не доходит.
/// Slint так и считает левую зажатой и отдаёт все клики полосе заголовка, а та снова начинает
/// перетаскивание (#17). То же происходит на Windows после Win32-перетаскивания и Snap.
/// Отпускаем кнопку за него. Не прямо здесь: мы внутри обработки нажатия.
fn release_after_system_drag(ui: &AppWindow) {
    let weak = ui.as_weak();
    Timer::single_shot(Duration::ZERO, move || {
        if let Some(ui) = weak.upgrade() {
            #[cfg(target_os = "linux")]
            let position = LAST_CURSOR.get();
            // За пределами заголовка: сброс захвата не должен считаться кликом по нему.
            #[cfg(not(target_os = "linux"))]
            let position = slint::LogicalPosition::new(-1.0, -1.0);
            ui.window().dispatch_event(slint::platform::WindowEvent::PointerReleased {
                position,
                button: slint::platform::PointerEventButton::Left,
            });
        }
    });
}

/// После переключения режима ограничения Slint и события Windows применяются не сразу.
/// Повторно согласуем стиль, геометрию и захват мыши после применения этих изменений.
fn after_window_mode_change(ui: &AppWindow) {
    #[cfg(windows)]
    for ms in [0, 150] {
        let weak = ui.as_weak();
        Timer::single_shot(Duration::from_millis(ms), move || {
            let Some(ui) = weak.upgrade() else { return };
            sys::set_mini_mode(ui.window(), ui.global::<App>().get_mini());
            rescale(&ui, true);
            ui.global::<App>().set_maximized(sys::is_maximized(ui.window()));
            release_after_system_drag(&ui);
        });
    }
    #[cfg(not(windows))]
    let _ = ui;
}

fn window_maximized(w: &slint::Window) -> bool {
    #[cfg(windows)]
    { sys::is_maximized(w) }
    #[cfg(not(windows))]
    { w.is_maximized() }
}

thread_local! {
    static MOVED: Timer = Timer::default();
}

/// Окно сдвинули: перерисовать целиком, когда его перестанут двигать.
fn after_move() {
    MOVED.with(|t| {
        t.start(TimerMode::SingleShot, Duration::from_millis(150), || with_ctx(|c| full_repaint(&c.ui())));
    });
}

/// Окно перенесли на монитор с другим масштабом. Пока его тащат, Windows может прислать
/// смену масштаба несколько раз, поэтому пересчёт ещё раз — когда всё уляжется.
fn after_dpi_change() {
    for ms in [0, 300] {
        Timer::single_shot(Duration::from_millis(ms), || with_ctx(|c| rescale(&c.ui(), true)));
    }
}

const DONATE_URL: &str = "https://pay.cloudtips.ru/p/befb620d";

/// Чат поддержки, как `createSupportChatUrl` оригинала.
const SUPPORT_CHAT: &str =
    "https://yandex.ru/chat?context=%7B%22entrypoint%22%3A%22web_desktop%22%7D#/user/ee219503-b69b-9484-405b-6877a510e13c";

fn quit() {
    #[cfg(windows)]
    crate::tray::remove();
    let _ = slint::quit_event_loop();
}

/// Обычное окно перед мини-плеером, место плашки и последний размер неразвёрнутого окна.
#[derive(Default)]
struct Places {
    normal: Cell<Option<(Option<slint::PhysicalPosition>, slint::PhysicalSize, bool)>>,
    mini: Cell<Option<slint::PhysicalPosition>>,
    restored: Cell<Option<slint::PhysicalSize>>,
}

/// Место окна на экране; Wayland его приложению не сообщает.
fn window_pos(w: &slint::Window) -> Option<slint::PhysicalPosition> {
    w.with_winit_window(|ww| ww.outer_position().ok()).flatten().map(|p| slint::PhysicalPosition::new(p.x, p.y))
}

fn save_places(ui: &AppWindow, places: &Places) {
    let w = ui.window();
    if !sys::created(w) || w.is_minimized() {
        return;
    }
    let mini = ui.global::<App>().get_mini();
    if mini {
        places.mini.set(window_pos(w).or(places.mini.get()));
    }
    let normal = if mini { places.normal.get() } else { Some((window_pos(w), w.size(), window_maximized(w))) };
    with_ctx(|c| {
        let mut st = c.st.borrow_mut();
        let cfg = &mut st.cfg;
        if let Some((pos, size, max)) = normal {
            if let Some(p) = pos {
                cfg.window_pos = Some([p.x, p.y]);
            }
            if let Some(s) = if max { places.restored.get() } else { Some(size) } {
                cfg.window_size = Some([s.width, s.height]);
            }
            cfg.window_maximized = max;
        }
        cfg.mini_pos = places.mini.get().map(|p| [p.x, p.y]);
        cfg.save();
    });
}

/// Вернуть окно на экран, если его монитор с прошлого раза отключили.
fn keep_on_screen(w: &slint::Window) {
    let fix = w
        .with_winit_window(|ww| {
            let p = ww.outer_position().ok()?;
            let seen = ww.available_monitors().any(|m| {
                let (mp, ms) = (m.position(), m.size());
                (mp.x..mp.x + ms.width as i32).contains(&(p.x + 100)) && (mp.y..mp.y + ms.height as i32).contains(&(p.y + 20))
            });
            if seen {
                return None;
            }
            let m = ww.primary_monitor().or_else(|| ww.available_monitors().next())?;
            let (mp, ms, s) = (m.position(), m.size(), ww.outer_size());
            let x = mp.x + (ms.width as i32 - s.width as i32).max(0) / 2;
            let y = mp.y + (ms.height as i32 - s.height as i32).max(0) / 2;
            Some(slint::PhysicalPosition::new(x, y))
        })
        .flatten();
    if let Some(p) = fix {
        w.set_position(p);
    }
}

/// Показать окно: при запуске в трей оно ещё не создано, после закрытия в трей — спрятано.
fn reveal(ui: &AppWindow) {
    let first = !sys::created(ui.window());
    if let Err(e) = ui.show() {
        log(format!("окно не показалось: {e}"));
        return;
    }
    finish_reveal(ui.as_weak(), first, 0);
}

/// Режим работы: анимации в интерфейсе и размер кэша глифов Skia.
fn apply_mode(ui: &AppWindow, lite: bool) {
    ui.global::<App>().set_motion(!lite);
    // Кэш глифов по умолчанию 2 МБ. В «Плавном» крупный текст песни и анимация масштаба
    // строки его вытесняют, и тогда весь текст растеризуется заново в каждом кадре.
    skia_safe::graphics::set_font_cache_limit(if lite { 2 << 20 } else { 16 << 20 });
}

/// Окно winit создаётся не сразу после `show()` (до запуска цикла событий и с OpenGL),
/// поэтому масштаб и прочее применяются, когда окно появится.
fn finish_reveal(weak: slint::Weak<AppWindow>, first: bool, tries: u32) {
    let Some(ui) = weak.upgrade() else { return };
    if !sys::created(ui.window()) {
        if tries < 100 {
            Timer::single_shot(Duration::from_millis(20), move || finish_reveal(weak, first, tries + 1));
        }
        return;
    }
    if first {
        apply_ui_scale(&ui);
        sys::prepare(ui.window());
        sys::set_glass(ui.window(), ui.global::<App>().get_glass(), ui.global::<Theme>().get_dark());
        keep_on_screen(ui.window());
    }
    sys::raise(ui.window());
    Timer::single_shot(Duration::from_millis(150), || with_ctx(|c| full_repaint(&c.ui())));
}

fn notifier() -> Arc<dyn Fn() + Send + Sync> {
    let pending = Arc::new(AtomicBool::new(false));
    Arc::new(move || {
        if pending.swap(true, Ordering::AcqRel) {
            return;
        }
        let pending = pending.clone();
        let _ = slint::invoke_from_event_loop(move || {
            pending.store(false, Ordering::Release);
            with_ctx(|c| {
                c.sync_player();
                c.refresh();
            });
        });
    })
}

fn load_assets() -> Option<Sprite> {
    let mut src = crate::assets::Source::open();
    if matches!(src, crate::assets::Source::Web(_)) {
        log("официальное приложение не найдено — шрифты и иконки из веб-версии");
    }
    if !crate::assets::register_fonts(&mut src) {
        log("шрифты YS Text не найдены — будет системный шрифт");
    }
    Sprite::load(&mut src)
}

/// Сеть до music.yandex.ru бывает медленной, и при запуске шрифты с иконками не успевают
/// скачаться. Тогда пробуем ещё раз в 20 с и подставляем их без перезапуска (#48).
fn retry_assets(ui: &AppWindow) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_secs(20));
            let Some(sprite) = load_assets() else { continue };
            log("шрифты и иконки догрузились");
            let _ = weak.upgrade_in_event_loop(move |ui| set_icons(&ui, &sprite));
            return;
        }
    });
}

thread_local! {
    /// Найденный новый релиз — для кнопки «Обновить».
    static UPDATE: RefCell<Option<crate::update::Release>> = const { RefCell::new(None) };
}

/// Проверка обновлений в фоне (первая — через 10 с после запуска) и кнопка «Обновить» в тосте.
fn start_updates(ui: &AppWindow) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        loop {
            if !crate::update::ENABLED.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(60));
                continue;
            }
            match crate::update::check() {
                Ok(Some(r)) => {
                    let weak = weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.global::<App>().set_update_version(r.version.clone().into());
                            UPDATE.with(|u| *u.borrow_mut() = Some(r));
                        }
                    });
                }
                Ok(None) => {}
                Err(e) => log(format!("обновления: {e}")),
            }
            std::thread::sleep(crate::update::POLL);
        }
    });
    ui.global::<App>().on_update_changes(|| {
        if let Some(r) = UPDATE.with(|u| u.borrow().clone()) {
            sys::open_url(&crate::update::changes_url(&r.version));
        }
    });
    ui.global::<App>().on_update_install(|| {
        let Some(r) = UPDATE.with(|u| u.borrow().clone()) else { return };
        // В релизе нет exe — обновить можно только руками, ведём на страницу.
        if r.exe.is_none() {
            sys::open_url(&r.page);
            return;
        }
        with_ctx(|c| c.ui().global::<App>().set_update_busy(true));
        std::thread::spawn(move || {
            let res = crate::update::install(&r).and_then(|exe| crate::update::relaunch(&exe));
            let _ = slint::invoke_from_event_loop(move || match res {
                // Новая версия ждёт, пока мы закроемся.
                Ok(()) => quit(),
                Err(e) => {
                    log(format!("обновление: {e}"));
                    with_ctx(|c| {
                        c.ui().global::<App>().set_update_busy(false);
                        c.toast(format!("Не удалось обновить: {e}"));
                    });
                    sys::open_url(&r.page);
                }
            });
        });
    });
}

/// Иконки меню профиля: из кэша сразу, иначе скачиваются в фоне и подставляются, когда готовы.
fn load_id_icons(ui: &AppWindow) {
    fn apply(ui: &AppWindow, svgs: &crate::yandex_id::Svgs) {
        let icons = ui.global::<Icons>();
        let img = |name: &str| {
            svgs.get(name).and_then(|s| Image::load_from_svg_data(s.as_bytes()).ok()).unwrap_or_default()
        };
        icons.set_id_logo(img("logo"));
        icons.set_id_logo_dark(img("logo-dark"));
        icons.set_id_check(img("check"));
        icons.set_id_close(img("close"));
        icons.set_id_account(img("id"));
        icons.set_id_settings(img("settings"));
        icons.set_id_support(img("support"));
        icons.set_id_language(img("language"));
        icons.set_id_appearance(img("appearance"));
        icons.set_id_dark(img("dark"));
        icons.set_id_system(img("system"));
    }
    if let Some(svgs) = crate::yandex_id::cached() {
        apply(ui, &svgs);
        return;
    }
    let weak = ui.as_weak();
    std::thread::spawn(move || match crate::yandex_id::download() {
        Ok(svgs) => {
            crate::yandex_id::save(&svgs);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak.upgrade() {
                    apply(&ui, &svgs);
                }
            });
        }
        Err(e) => log(format!("Яндекс ID: {e}")),
    });
}

const VK_LOGO_MARK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" viewBox="0 0 48 48">
  <defs>
    <linearGradient id="vk-bg" x1="0" y1="0" x2="48" y2="48" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#0077ff"/>
      <stop offset="100%" stop-color="#2756ff"/>
    </linearGradient>
    <linearGradient id="vk-wave" x1="0" y1="14" x2="48" y2="48" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#7c3aed"/>
      <stop offset="50%" stop-color="#e040fb"/>
      <stop offset="100%" stop-color="#ff3d9a"/>
    </linearGradient>
    <clipPath id="vk-sq">
      <rect x="0" y="0" width="48" height="48" rx="12"/>
    </clipPath>
  </defs>
  <g clip-path="url(#vk-sq)">
    <rect x="0" y="0" width="48" height="48" fill="url(#vk-bg)"/>
    <path d="M0 24 C10 26 16 12 28 11 C38 10 42 15 48 13 L48 48 L0 48 Z" fill="url(#vk-wave)"/>
    <rect x="9.2" y="24.3" width="3.6" height="4.4" rx="1.8" fill="#ffffff"/>
    <rect x="15.7" y="20.0" width="3.6" height="13.0" rx="1.8" fill="#ffffff"/>
    <rect x="22.2" y="16.0" width="3.6" height="21.0" rx="1.8" fill="#ffffff"/>
    <rect x="28.7" y="12.0" width="3.6" height="29.0" rx="1.8" fill="#ffffff"/>
    <rect x="35.2" y="18.0" width="3.6" height="17.0" rx="1.8" fill="#ffffff"/>
  </g>
</svg>"##;

const NAV_VK_MIX_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <path fill="#ffffff" fill-rule="evenodd" d="M7.5 2.5 H16.5 A5 5 0 0 1 21.5 7.5 V16.5 A5 5 0 0 1 16.5 21.5 H7.5 A5 5 0 0 1 2.5 16.5 V7.5 A5 5 0 0 1 7.5 2.5 Z M5.3 10.8 A0.9 0.9 0 0 1 7.1 10.8 V13.2 A0.9 0.9 0 0 1 5.3 13.2 Z M8.2 8.9 A0.9 0.9 0 0 1 10.0 8.9 V15.1 A0.9 0.9 0 0 1 8.2 15.1 Z M11.1 7.0 A0.9 0.9 0 0 1 12.9 7.0 V17.0 A0.9 0.9 0 0 1 11.1 17.0 Z M14.0 5.5 A0.9 0.9 0 0 1 15.8 5.5 V18.5 A0.9 0.9 0 0 1 14.0 18.5 Z M16.9 8.3 A0.9 0.9 0 0 1 18.7 8.3 V15.7 A0.9 0.9 0 0 1 16.9 15.7 Z"/>
</svg>"##;

fn set_icons(ui: &AppWindow, sprite: &Sprite) {
    let icons = ui.global::<Icons>();
    let none = HashMap::new();
    let get = |id: &str| sprite.image(id, &none);
    let light_vars = HashMap::from([("--ym-logo-color-primary-back", "#000"), ("--ym-logo-text-color", "#000"), ("currentColor", "#fe0")]);
    let dark_vars = HashMap::from([("--ym-logo-color-primary-back", "transparent"), ("--ym-logo-text-color", "#ff0"), ("currentColor", "#ff0")]);
    icons.set_logo(sprite.image("musicLogoLeftRu", &light_vars));
    icons.set_logo_dark(sprite.image("musicLogoLeftRu", &dark_vars));
    icons.set_logo_mark(sprite.image("musicLogo", &light_vars));
    icons.set_logo_mark_dark(sprite.image("musicLogo", &dark_vars));
    icons.set_nav_search(get("navigationSearch_xs"));
    icons.set_nav_wave(get("navigationMyVibe_xs"));
    icons.set_nav_trends(get("navigationForYouAndTrends_xs"));
    icons.set_nav_trends_selected(get("navigationForYouAndTrends_selected_xs"));
    icons.set_nav_concerts(get("navigationConcerts_xs"));
    icons.set_nav_concerts_selected(get("navigationConcerts_selected_xs"));
    icons.set_nav_nonmusic(get("navigationNonMusic_xs"));
    icons.set_nav_nonmusic_selected(get("navigationNonMusic_selected_xs"));
    icons.set_nav_collection(get("navigationCollection_xs"));
    icons.set_nav_collection_selected(get("navigationCollection_selected_xs"));
    icons.set_play(get("play_xs"));
    icons.set_pause(get("pause_xs"));
    icons.set_next(get("next_xs"));
    icons.set_prev(get("previous_xs"));
    icons.set_like(get("like_xs"));
    icons.set_liked(get("liked_xs"));
    icons.set_dislike(get("dislike_xs"));
    icons.set_disliked(get("disliked_xs"));
    icons.set_shuffle(get("shuffle_xs"));
    icons.set_repeat(get("repeat_xs"));
    icons.set_repeat_one(get("repeat_one_xs"));
    icons.set_lyrics(get("syncLyrics_xs"));
    icons.set_queue(get("playQueue_xs"));
    icons.set_settings(get("settings_xs"));
    icons.set_volume(get("volume_xs"));
    icons.set_volume_off(get("volumeOff_xs"));
    icons.set_more(get("more_xs"));
    icons.set_search(get("search_xs"));
    icons.set_arrow_left(get("arrowLeft_xs"));
    icons.set_arrow_right(get("arrowRight_xs"));
    icons.set_pin(get("pin_xs"));
    icons.set_trailer(get("trailer_xs"));
    icons.set_explicit(get("explicit_xs"));
    icons.set_plus_badge(get("plus"));
    icons.set_add(get("add_xxs"));
    icons.set_note(get("note_xs"));
    icons.set_more_small(get("more_xxs"));
    icons.set_prev_small(get("previous_xxs"));
    icons.set_next_small(get("next_xxs"));
    icons.set_play_filled(get("play_filled_l"));
    icons.set_pause_filled(get("pause_filled_l"));
    icons.set_play_small(get("play_xxs"));
    icons.set_pause_small(get("pause_xxs"));
    icons.set_trailer_small(get("trailer_xxs"));
    icons.set_like_small(get("like_xxs"));
    icons.set_best(get("lightning_xxs"));
    icons.set_liked_small(get("liked_xxs"));
    icons.set_pin_small(get("pin_xxs"));
    icons.set_pin_filled_small(get("pin_filled_xxs"));
    icons.set_arrow_left_small(get("arrowLeft_xxs"));
    icons.set_arrow_right_small(get("arrowRight_xxs"));
    icons.set_exclamation(get("exclamation_xxxs"));
    icons.set_close_small(get("close_xxs"));
    icons.set_bucket_small(get("bucket_xxs"));
    icons.set_more_xs(get("more_xs"));
    icons.set_play_big(get("play"));
    icons.set_pause_big(get("pause"));
    icons.set_pause_filled_xs(get("pause_filled_xs"));
    icons.set_play_filled_xs(get("play_filled_xs"));
    icons.set_crown(get("crown_xxs"));
    icons.set_chart_up(get("chartUp_xxs"));
    icons.set_chart_down(get("chartDown_xxs"));
    icons.set_chart_new(get("chartNew_xxs"));
    icons.set_chart_same(get("chartSame_xxs"));
    icons.set_add_large(get("add_l"));
    icons.set_pencil(get("pencil_xxs"));
    icons.set_download_small(get("download_xxs"));
    icons.set_fullscreen(get("fullscreen_xs"));
    icons.set_arrow_down(get("arrowDown_xs"));
    icons.set_queue_m(get("playQueue_m"));
    icons.set_lyrics_m(get("syncLyrics_m"));
    icons.set_more_m(get("more_m"));
    icons.set_like_m(get("like_m"));
    icons.set_liked_m(get("liked_m"));
    icons.set_play_m(get("play_m"));
    icons.set_pause_m(get("pause_m"));
    icons.set_repeat_small(get("repeat_xxs"));
    icons.set_repeat_one_small(get("repeat_one_xxs"));
    icons.set_users(get("users_xxxs"));
    icons.set_m_like(get("like_xxs"));
    icons.set_m_liked(get("liked_xxs"));
    icons.set_m_trailer(get("trailer_xxs"));
    icons.set_m_vibe(get("vibe_xxs"));
    icons.set_m_download(get("download_xxs"));
    icons.set_m_play_next(get("playNext_xxs"));
    icons.set_m_play_last(get("playLast_xxs"));
    icons.set_m_dislike(get("dislike_xxs"));
    icons.set_m_disliked(get("disliked_xxs"));
    icons.set_m_add_playlist(get("addToPlaylist_xxs"));
    icons.set_m_lyrics(get("lyrics_xxs"));
    icons.set_m_share(get("share_xxs"));
    icons.set_m_pin(get("pin_xxs"));
    icons.set_m_unpin(get("unpin_xxs"));
    icons.set_m_link(get("link_xxs"));
    icons.set_m_code(get("code_xxs"));
    icons.set_m_album(get("album_xxs"));
    icons.set_m_artist(get("artist_xxs"));
    icons.set_m_info(get("info_xxs"));
    icons.set_m_complain(get("complain_xxs"));
    icons.set_link(get("link_rounded_xxs"));
    icons.set_check(get("check_xxs"));
    icons.set_history_m(get("history_m"));
    icons.set_ruble(get("ruble_xxxs"));
    icons.set_arrow_down_tiny(get("arrowDown_xxxs"));
    icons.set_play_xxs(get("play_xxs"));
    icons.set_play_filled_m(get("play_filled_m"));
    icons.set_like_variant(get("likeVariant_xxs"));
    icons.set_play_filled_xl(get("play_filled_xl"));
    icons.set_edit(get("edit_xxs"));
    icons.set_close_xs(get("close_xs"));
    icons.set_upload(get("upload_xxs"));
}

pub fn run(start_hidden: bool) -> Result<(), slint::PlatformError> {
    let cfg = Config::load();
    crate::api::set_lang(&cfg.lang);
    crate::i18n::set_lang(&cfg.lang);
    let dark = match cfg.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => !sys::system_light_theme(),
    };
    let assets = load_assets();
    if assets.is_none() {
        log("шрифты и иконки недоступны — нет ни оригинала, ни сети, пробуем ещё в фоне");
    }

    let ui = AppWindow::new()?;
    ui.global::<Theme>().set_dark(true);
    let lite = cfg.mode == "lite";
    apply_mode(&ui, lite);
    match &assets {
        Some(sprite) => set_icons(&ui, sprite),
        None => retry_assets(&ui),
    }
    load_id_icons(&ui);
    if let Ok(vk_mark) = slint::Image::load_from_svg_data(VK_LOGO_MARK_SVG.as_bytes()) {
        ui.global::<Icons>().set_vk_logo_mark(vk_mark);
    }
    if let Ok(vk_mix) = slint::Image::load_from_svg_data(NAV_VK_MIX_SVG.as_bytes()) {
        ui.global::<Icons>().set_nav_vk_mix(vk_mix);
    }
    crate::update::ENABLED.store(cfg.check_updates, Ordering::Relaxed);
    start_updates(&ui);

    crate::api::ALLOW_EXPLICIT.store(cfg.allow_explicit, Ordering::Relaxed);
    let player = Player::spawn(notifier());
    player.send(Cmd::Volume(cfg.volume));
    if cfg.log_volume {
        player.send(Cmd::Loudness(Loudness::Decibels));
    }
    player.send(Cmd::Crossfade(cfg.crossfade()));
    if let Some(t) = cfg.token.clone() {
        player.send(Cmd::Login(t));
    }

    let tracks = Rc::new(VecModel::<TrackItem>::default());
    let app = ui.global::<App>();
    app.set_tracks(ModelRc::from(tracks.clone()));
    app.set_version("v1.0.2 (Suzuki)".into());
    app.set_app_name(env!("APP_NAME").into());
    app.set_theme_mode(cfg.theme.clone().into());
    app.set_lang(cfg.lang.clone().into());
    ui.global::<T>().set_lang(cfg.lang.clone().into());
    ui.global::<T>().on_tr(|s: SharedString| SharedString::from(crate::i18n::tr(s.as_str())));
    app.set_nav_collapsed(cfg.navbar_collapsed);
    app.set_hide_nav_trends(cfg.hide_nav_trends);
    app.set_hide_nav_concerts(cfg.hide_nav_concerts);
    app.set_hide_nav_nonmusic(cfg.hide_nav_nonmusic);

    let discord = crate::discord::Discord::spawn(
        player.clone(),
        crate::discord::DiscordCfg { enabled: cfg.discord_enabled, app_id: cfg.discord_app_id.clone() },
    );
    app.set_discord_on(cfg.discord_enabled);
    app.set_autostart(sys::autostart_enabled());
    app.set_check_updates(cfg.check_updates);
    app.set_allow_explicit(cfg.allow_explicit);
    app.set_linux(cfg!(target_os = "linux"));
    app.set_translations(crate::i18n::available());
    app.set_download_dir(music_dir(&cfg).display().to_string().into());
    app.set_download_flac(cfg.download_flac);
    crate::covers::set_enabled(cfg.vk_cover_lookup);
    app.set_vk_cover_lookup(cfg.vk_cover_lookup);
    keys::init(&app, &cfg.hotkeys);
    app.set_log_volume(cfg.log_volume);
    app.set_wave_motion(cfg.wave_motion);
    app.set_glass(cfg.glass);
    app.set_glass_gradient(cfg.glass_gradient);
    app.set_crossfade(cfg.crossfade_secs > 0);
    app.set_hidden_blocks(landing_ui::hidden_titles(&cfg).into());
    let places = Rc::new(Places::default());
    places.mini.set(cfg.mini_pos.map(|[x, y]| slint::PhysicalPosition::new(x, y)));
    if let Some([w, h]) = cfg.window_size {
        let size = slint::PhysicalSize::new(w, h);
        places.restored.set(Some(size));
        ui.window().set_size(size);
    }
    if let Some([x, y]) = cfg.window_pos {
        ui.window().set_position(slint::PhysicalPosition::new(x, y));
    }
    if cfg.window_maximized {
        ui.window().set_maximized(true);
        app.set_maximized(true);
    }
    let ctx = Rc::new(Ctx {
        ui: ui.as_weak(),
        lite: Cell::new(lite),
        player: player.clone(),
        discord,
        images: Images::new(lite),
        tracks,
        st: RefCell::new(State {
            cfg,
            dark,
            uid: String::new(),
            started: false,
            wheel: Vec::new(),
            liked_albums: Default::default(),
            liked_playlists: Default::default(),
            pending_playlist_likes: HashMap::new(),
            playlist_card_menu: None,
            play_target_request: 0,
            grid_key: None,
            grid_titles: HashMap::new(),
            grid: Vec::new(),
            grid_tab: 0,
            net: None,
            ym_pins: Vec::new(),
            pins: Vec::new(),
            playlists: Vec::new(),
            albums: Vec::new(),
            coll_shown: None,
            pl_tab: 0,
            album_tab: 0,
            list_key: None,
            list_shown: None,
            view: Vec::new(),
            history: Vec::new(),
            forward: Vec::new(),
            track_id: None,
            toast_timer: None,
            cards: HashMap::new(),
            search_shown: None,
            results_key: None,
            results_shown: None,
            results: Vec::new(),
            search_timer: None,
            chart: Vec::new(),
            artist_key: None,
            artist_shown: None,
            artist_tracks: Vec::new(),
            liked_artists: Default::default(),
            disliked_artists: None,
            menu_track: None,
            rename_key: None,
            menu_playlists: Vec::new(),
            lyrics_for: None,
            lyrics_track: None,
            lyrics: Vec::new(),
            lyrics_static: false,
            lyric_target: -1,
            lyrics_wheel_timer: None,
            lyrics_mouse_timer: None,
            queue_ids: Vec::new(),
            blob_src: None,
            blob_requested: false,
            vibe_key: None,
            trailer: None,
            wave_tune: Vec::new(),
            download: None,
            vk_qr_session: None,
            analysis_shown: None,
            plays_sent: 0,
        }),
    });
    CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));
    app.set_vk_logged_out(ctx.st.borrow().cfg.vk_token.is_none());
    if let Some(name) = ctx.st.borrow().cfg.vk_name.clone() {
        app.set_vk_login(name.into());
    }
    if ctx.st.borrow().cfg.token.is_none() {
        ctx.login_start();
    } else {
        ctx.refresh_token_if_needed();
    }
    if let Some(vk) = ctx.st.borrow().cfg.vk_token.as_ref().map(|t| {
        let cfg = &ctx.st.borrow().cfg;
        crate::vk_api::VkApi::new(t, &cfg.vk_client, cfg.vk_user_id.as_deref().unwrap_or(""))
    }) {
        ctx.player.send(Cmd::Vk(Some(vk)));
    }

    let p = player.clone();
    app.on_play_pause(move || {
        let (started, on_vk_wave) = CTX
            .with(|c| {
                c.borrow().as_ref().map(|c| {
                    let ui = c.ui();
                    let app = ui.global::<App>();
                    (c.st.borrow().started, app.get_vk_mode() && app.get_page() == Page::Wave)
                })
            })
            .unwrap_or((true, false));
        let st = p.state();
        if on_vk_wave && (!started || (!st.playing && st.source != Source::VkMix)) {
            with_ctx(|c| c.vk_play_mix());
        } else if started {
            p.send(Cmd::PlayPause);
        } else {
            with_ctx(|c| c.start());
        }
    });
    let p = player.clone();
    app.on_next(move || p.send(Cmd::Next));
    let p = player.clone();
    app.on_prev(move || p.send(Cmd::Prev));
    app.on_seek(|seconds| with_ctx(|c| {
        if let Some(position) = c.player.seek(seconds) {
            c.ui().global::<App>().set_position(position);
        }
    }));
    let p = player.clone();
    app.on_track_liked(move |id, _revision| p.is_liked(id.as_str()));
    let p = player.clone();
    app.on_like(move || {
        if let Some(t) = p.state().track {
            with_ctx(|c| c.like(t));
        }
    });
    app.on_dislike(|| with_ctx(|c| c.dislike()));
    let p = player.clone();
    app.on_cycle_repeat(move || {
        let s = p.state();
        // В волне повторять можно только трек, как у оригинала: «нет ↔ трек».
        let next = match (s.repeat, s.source.station().is_some()) {
            (Repeat::Off, true) => Repeat::One,
            (_, true) => Repeat::Off,
            (Repeat::Off, false) => Repeat::All,
            (Repeat::All, false) => Repeat::One,
            (Repeat::One, false) => Repeat::Off,
        };
        p.send(Cmd::Repeat(next));
    });
    let p = player.clone();
    app.on_toggle_shuffle(move || p.send(Cmd::Shuffle(!p.state().shuffle)));
    let p = player.clone();
    app.on_set_volume(move |v| {
        p.send(Cmd::Volume(v));
        with_ctx(|c| {
            let mut st = c.st.borrow_mut();
            st.cfg.volume = v;
            st.cfg.save();
        });
    });
    app.on_format_time(|s| mmss(s).into());

    app.on_navigate(|page| with_ctx(|c| c.navigate(page, None, true)));
    app.on_open_pin(|i| with_ctx(|c| c.open_pin(i as usize)));
    app.on_open_pin_menu(|i, x, y| with_ctx(|c| {
        if let Some(pin) = c.st.borrow().pins.get(i as usize) {
            let item = c.menu_entry(&format!("unpin:{}", pin.target), "Открепить", c.ui().global::<Icons>().get_m_unpin(), false);
            c.show_menu(vec![item], x, y, true);
        }
    }));
    app.on_open_likes(|| {
        with_ctx(|c| {
            let key = if c.ui().global::<App>().get_vk_mode() { "vk:likes" } else { "likes" };
            c.navigate(Page::List, Some(key.into()), true);
        })
    });
    app.on_open_playlist(|i| {
        with_ctx(|c| {
            let p = c.st.borrow().playlists.get(i as usize).cloned();
            if let Some(p) = p {
                let key = if p.uid.starts_with("vk_") {
                    format!("vk:playlist:{}:{}", p.uid, p.kind)
                } else {
                    format!("playlist:{}:{}", p.uid, p.kind)
                };
                c.navigate(Page::List, Some(key), true);
            }
        })
    });
    app.on_open_album(|i| {
        with_ctx(|c| {
            let a = c.st.borrow().albums.get(i as usize).cloned();
            if let Some(a) = a {
                c.navigate(Page::List, Some(format!("album:{}", a.id)), true);
            }
        })
    });
    app.on_open_top_artist(|i| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            let Some(a) = col.top_artists.get(i as usize) else { return };
            c.navigate(Page::Artist, Some(format!("artist:{}", a.artist.id)), true);
        })
    });
    app.on_select_playlist_tab(|i| {
        with_ctx(|c| {
            c.st.borrow_mut().pl_tab = i.max(0) as usize;
            c.show_playlist_tab();
        })
    });
    app.on_select_album_tab(|i| {
        with_ctx(|c| {
            c.st.borrow_mut().album_tab = i.max(0) as usize;
            c.show_album_tab();
        })
    });
    app.on_create_playlist(|| {
        with_ctx(|c| {
            let Some(net) = c.st.borrow().net.clone() else { return };
            let title = crate::i18n::tr("Новый плейлист");
            std::thread::spawn(move || match net.api.create_playlist(&net.uid, &title) {
                Ok(pl) => {
                    net.refresh("playlists");
                    net.refresh("collection");
                    let key = format!("playlist:{}:{}", pl.uid, pl.kind);
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ctx(|c| {
                            c.st.borrow_mut().rename_key = Some(key.clone());
                            c.navigate(Page::List, Some(key), true);
                        })
                    });
                }
                Err(e) => net.say(format!("{}: {e}", crate::i18n::tr("Не удалось создать плейлист"))),
            });
        })
    });
    app.on_play_likes_preview(|i| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            let Some(t) = col.likes_preview.get(i as usize).cloned() else { return };
            let vk_mode = c.ui().global::<App>().get_vk_mode();
            let likes_key = if vk_mode { "vk:likes" } else { "likes" };
            let full = c.st.borrow().net.as_ref().and_then(|n| n.get(likes_key)).and_then(|r| r.ok());
            let tracks = match full.as_deref() {
                Some(Data::List(l)) => l.tracks.clone(),
                _ => col.likes_preview.clone(),
            };
            let start = tracks.iter().position(|x| x.id == t.id).unwrap_or(0);
            c.player.send(Cmd::PlayList {
                source: Source::List {
                    kind: ListKind::Likes,
                    id: likes_key.into(),
                    title: if vk_mode { "Мои аудиозаписи VK" } else { "Мне нравится" }.into(),
                },
                tracks,
                start,
                after: if vk_mode { After::Loop } else { After::Wave(Source::Wave) },
            });
            c.start();
        })
    });
    app.on_like_preview(|i| {
        with_ctx(|c| {
            let Some(data) = c.collection() else { return };
            let Data::Collection(col) = &*data else { return };
            if let Some(t) = col.likes_preview.get(i as usize).cloned() {
                c.like(t);
            }
        })
    });
    app.on_play_wheel(|i| with_ctx(|c| c.play_wheel(i as usize)));
    app.on_go_back(|| with_ctx(|c| c.go_back()));
    app.on_go_forward(|| with_ctx(|c| c.go_forward()));
    app.on_play_header(|| with_ctx(|c| c.play_header()));
    app.on_play_list(|i| with_ctx(|c| c.play_list(i as usize)));
    app.on_like_track(|i| {
        with_ctx(|c| {
            let Some(t) = c.view_track(i as usize) else { return };
            c.like(t);
        })
    });
    app.on_request_cover(|i| with_ctx(|c| c.request_cover(i as usize)));
    app.on_filter_changed(|_| with_ctx(|c| c.apply_filter()));

    register_extra(&app);
    landing_ui::register(&app);
    playlist_cards::register(&app);
    history_ui::register(&app);
    scroll_memory::register(&app);
    track_about::register(&app);
    landing_ui::load_concert_assets(&app);

    let weak = ui.as_weak();
    app.on_drag_window(move || {
        if let Some(ui) = weak.upgrade() {
            #[cfg(windows)]
            sys::start_move(ui.window());
            #[cfg(not(windows))]
            {
                ui.window().with_winit_window(|w| {
                    let _ = w.drag_window();
                });
            }
            release_after_system_drag(&ui);
        }
    });
    let weak = ui.as_weak();
    let pl = places.clone();
    app.on_toggle_mini(move || {
        use winit::dpi::LogicalSize;
        let Some(ui) = weak.upgrade() else { return };
        let app = ui.global::<App>();
        let w = ui.window();
        if !app.get_mini() {
            let was_max = window_maximized(w);
            pl.normal.set(Some((window_pos(w), w.size(), was_max)));
            app.set_mini(true);
            app.set_audio_info_open(false);
            app.set_maximized(false);
            // KWin в ответ на set_maximized(false) присылает текущий размер и перебивает размер плашки.
            w.set_maximized(false);
            #[cfg(windows)]
            sys::set_mini_mode(w, true);
            // Slint обновит ограничения размера только на следующем кадре, а Windows без этого не даст ужать окно.
            w.with_winit_window(|ww| {
                if was_max {
                    ww.set_maximized(false);
                }
                ww.set_min_inner_size(Some(LogicalSize::new(320.0, 88.0)));
            });
            w.set_size(slint::LogicalSize::new(400.0, 88.0));
            // Композитор на Linux возвращает размер развёрнутого окна уже после нашего запроса.
            #[cfg(target_os = "linux")]
            {
                let weak = weak.clone();
                Timer::single_shot(Duration::from_millis(150), move || {
                    let Some(ui) = weak.upgrade() else { return };
                    let w = ui.window();
                    if ui.global::<App>().get_mini() && w.size().height as f32 > 120.0 * w.scale_factor() {
                        w.set_size(slint::LogicalSize::new(400.0, 88.0));
                    }
                });
            }
            let k = w.scale_factor();
            let (mw, mh, gap) = ((400.0 * k) as i32, (88.0 * k) as i32, (16.0 * k) as i32);
            let (l, t, r, b) = sys::work_area(w);
            let p = pl.mini.get().unwrap_or(slint::PhysicalPosition::new(r - mw - gap, b - mh - gap));
            w.set_position(slint::PhysicalPosition::new(p.x.min(r - mw).max(l), p.y.min(b - mh).max(t)));
        } else {
            pl.mini.set(window_pos(w).or(pl.mini.get()));
            app.set_mini(false);
            // Только если плашку всё же развернули: лишний set_maximized(false) на мониторе
            // со 125% возвращал обычное окно в 1,25 раза больше прежнего.
            if window_maximized(w) {
                w.set_maximized(false);
            }
            #[cfg(windows)]
            sys::set_mini_mode(w, false);
            w.with_winit_window(|ww| ww.set_min_inner_size(Some(LogicalSize::new(960.0, 640.0))));
            match pl.normal.take() {
                Some((pos, size, max)) => {
                    w.set_size(if max { pl.restored.get().unwrap_or(size) } else { size });
                    if let Some(pos) = pos {
                        w.set_position(pos);
                        // Оконный менеджер X11 может сдвинуть окно, пока применяет новый размер.
                        #[cfg(target_os = "linux")]
                        {
                            let weak = weak.clone();
                            Timer::single_shot(Duration::from_millis(150), move || {
                                let Some(ui) = weak.upgrade() else { return };
                                if !ui.global::<App>().get_mini() && window_pos(ui.window()) != Some(pos) {
                                    ui.window().set_position(pos);
                                }
                            });
                        }
                    }
                    if max {
                        w.set_maximized(true);
                        app.set_maximized(true);
                    }
                }
                None => w.set_size(slint::LogicalSize::new(1280.0, 800.0)),
            }
        }
        after_window_mode_change(&ui);
    });
    let weak = ui.as_weak();
    app.on_resize_window(move |dir| {
        if let Some(ui) = weak.upgrade() {
            #[cfg(windows)]
            sys::start_resize(ui.window(), dir);
            #[cfg(not(windows))]
            {
                use winit::window::ResizeDirection as D;
                let d = [D::North, D::NorthEast, D::East, D::SouthEast, D::South, D::SouthWest, D::West, D::NorthWest][dir.clamp(0, 7) as usize];
                ui.window().with_winit_window(|w| {
                    let _ = w.drag_resize_window(d);
                });
            }
            release_after_system_drag(&ui);
        }
    });
    let weak = ui.as_weak();
    app.on_toggle_maximize(move || {
        if let Some(ui) = weak.upgrade() {
            #[cfg(windows)]
            let m = !sys::is_maximized(ui.window());
            #[cfg(not(windows))]
            let m = !ui.window().is_maximized();
            ui.window().set_maximized(m);
            ui.global::<App>().set_maximized(m);
        }
    });
    let weak = ui.as_weak();
    app.on_minimize(move || {
        if let Some(ui) = weak.upgrade() {
            sys::minimize(ui.window());
        }
    });
    // Как у оригинала на Windows: пока играет трек, окно прячется в трей, иначе приложение закрывается.
    // На Linux трея пока нет, там закрытие всегда выход.
    #[cfg(windows)]
    {
        let weak = ui.as_weak();
        let p = player.clone();
        app.on_close(move || {
            if p.state().playing {
                if let Some(ui) = weak.upgrade() {
                    if sys::created(ui.window()) {
                        sys::hide(ui.window());
                        sys::trim_memory();
                        return;
                    }
                }
            }
            quit();
        });
        install_tray(&ui, &player);
        install_smtc(&ui, &player);
    }
    #[cfg(not(windows))]
    {
        app.on_close(quit);
        let weak = ui.as_weak();
        sys::on_wake(move || {
            let _ = weak.upgrade_in_event_loop(|ui| reveal(&ui));
        });
        install_mpris(&ui, &player);
    }
    // Alt+F4 и закрытие из панели задач: Slint сам только прячет окно, а процесс остаётся жить.
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<App>().invoke_close();
        }
        slint::CloseRequestResponse::KeepWindowShown
    });

    ui.window().on_winit_window_event(|_w, ev| {
        use slint::winit_030::EventResult;
        use winit::event::{ElementState, MouseButton, WindowEvent};
        match ev {
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f32>(_w.scale_factor() as f64);
                let p = slint::LogicalPosition::new(p.x, p.y);
                keys::set_cursor(p);
                #[cfg(target_os = "linux")]
                LAST_CURSOR.set(p);
                EventResult::Propagate
            }
            WindowEvent::ModifiersChanged(m) => {
                keys::set_modifiers(m.state());
                EventResult::Propagate
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                if let winit::keyboard::PhysicalKey::Code(code) = event.physical_key {
                    if keys::on_key(code, event.state == ElementState::Pressed, event.repeat) {
                        return EventResult::PreventDefault;
                    }
                }
                EventResult::Propagate
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                keys::on_mouse_down();
                EventResult::Propagate
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Back, .. } => {
                with_ctx(|c| c.go_back());
                EventResult::PreventDefault
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Forward, .. } => {
                with_ctx(|c| c.go_forward());
                EventResult::PreventDefault
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                after_dpi_change();
                EventResult::Propagate
            }
            WindowEvent::Moved(_) => {
                after_move();
                EventResult::Propagate
            }
            // Кадры, нарисованные до того, как окно показано и растянуто, теряются (i3 — #87,
            // Windows под нагрузкой при открытии из трея — #194), а Slint дорисовывает только
            // изменившееся: окно оставалось пустым кусками. Ждём, пока окно сменит размер или станет видно.
            WindowEvent::Occluded(false) | WindowEvent::Focused(true) | WindowEvent::Resized(_) => {
                Timer::single_shot(Duration::from_millis(150), || with_ctx(|c| full_repaint(&c.ui())));
                EventResult::Propagate
            }
            _ => EventResult::Propagate,
        }
    });

    let tick = Timer::default();
    tick.start(TimerMode::Repeated, Duration::from_millis(250), || with_ctx(|c| c.sync_player()));
    // Строки текста переключаются точнее, чем раз в 250 мс.
    let lyric_tick = Timer::default();
    lyric_tick.start(TimerMode::Repeated, Duration::from_millis(50), || {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            if app.get_fullscreen() && app.get_fs_mode() == 2 && app.get_playing() {
                c.update_lyric_current(c.player.state().position);
            }
        })
    });

    // «Как в системе» следит за темой Windows и на ходу. На Linux её отдаёт портал через
    // gdbus, запускать его каждые пару секунд не стоит.
    #[cfg(windows)]
    let theme_tick = Timer::default();
    #[cfg(windows)]
    theme_tick.start(TimerMode::Repeated, Duration::from_secs(2), || {
        with_ctx(|c| {
            if c.st.borrow().cfg.theme != "system" {
                return;
            }
            let dark = !sys::system_light_theme();
            if c.st.borrow().dark == dark {
                return;
            }
            c.st.borrow_mut().dark = dark;
            let ui = c.ui();
            ui.global::<Theme>().set_dark(ui.global::<App>().get_page() == Page::Wave || dark);
        })
    });

    let weak = ui.as_weak();
    let pl = places.clone();
    app.on_window_resized(move || {
        let weak = weak.clone();
        let pl = pl.clone();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = weak.upgrade() {
                apply_ui_scale(&ui);
                let w = ui.window();
                // Snap и восстановление через Win32 обходят состояние кнопки в Slint.
                #[cfg(windows)]
                ui.global::<App>().set_maximized(sys::is_maximized(w));
                if !window_maximized(w) && !w.is_minimized() && !ui.global::<App>().get_mini() {
                    pl.restored.set(Some(w.size()));
                }
            }
        });
    });

    if !start_hidden {
        reveal(&ui);
    }
    slint::run_event_loop_until_quit()?;
    crate::covers::flush();
    player.leave();
    save_places(&ui, &places);
    sys::cleanup();
    // Фоновые потоки (аудио, сеть, обложки) не ждём: иначе процесс может остаться
    // без окна и держать мьютекс, и следующий запуск молча закроется.
    std::process::exit(0)
}

/// Медиаклавиши и плеер в панели Linux. Команды выполняются так же, как кнопки в окне.
#[cfg(target_os = "linux")]
fn install_mpris(ui: &AppWindow, player: &Player) {
    let weak = ui.as_weak();
    let p = player.clone();
    crate::mpris::spawn(player.clone(), move |e| {
        let p = p.clone();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            use crate::mpris::Event;
            let app = ui.global::<App>();
            let s = p.state();
            match e {
                Event::PlayPause => app.invoke_play_pause(),
                Event::Play if !s.playing => app.invoke_play_pause(),
                Event::Pause if s.playing => app.invoke_play_pause(),
                Event::Play | Event::Pause => {}
                Event::Next => p.send(Cmd::Next),
                Event::Prev => p.send(Cmd::Prev),
                Event::Seek(sec) => p.send(Cmd::Seek(sec)),
                Event::SeekBy(sec) => p.send(Cmd::Seek((s.position + sec).max(0.0))),
                Event::Volume(v) => app.invoke_set_volume(v),
                Event::Repeat(repeat) => p.send(Cmd::Repeat(repeat)),
                Event::Shuffle(on) => p.send(Cmd::Shuffle(on)),
                Event::Raise => reveal(&ui),
                Event::Quit => quit(),
            }
        });
    });
}

/// Медиаклавиши, наушники и карточка трека в системном плеере Windows (SMTC).
#[cfg(windows)]
fn install_smtc(ui: &AppWindow, player: &Player) {
    let weak = ui.as_weak();
    let p = player.clone();
    crate::smtc::spawn(player.clone(), move |e| {
        let p = p.clone();
        let _ = weak.upgrade_in_event_loop(move |ui| {
            use crate::smtc::Event;
            let app = ui.global::<App>();
            let s = p.state();
            match e {
                Event::Play if !s.playing => app.invoke_play_pause(),
                Event::Pause if s.playing => app.invoke_play_pause(),
                Event::Play | Event::Pause => {}
                Event::Next => p.send(Cmd::Next),
                Event::Prev => p.send(Cmd::Prev),
                Event::Seek(sec) => p.send(Cmd::Seek(sec)),
            }
        });
    });
}

#[cfg(windows)]
fn install_tray(ui: &AppWindow, player: &Player) {
    let weak = ui.as_weak();
    let p = player.clone();
    crate::tray::install(
        move |e| {
            use crate::tray::Event;
            let Some(ui) = weak.upgrade() else { return };
            match e {
                Event::Toggle => {
                    if !sys::is_shown(ui.window()) {
                        reveal(&ui);
                    } else if sys::is_minimized(ui.window()) {
                        sys::raise(ui.window());
                    } else {
                        ui.window().set_minimized(true);
                    }
                }
                Event::Show => reveal(&ui),
                Event::PlayPause => ui.global::<App>().invoke_play_pause(),
                Event::Prev => p.send(Cmd::Prev),
                Event::Next => p.send(Cmd::Next),
                Event::Updates => sys::open_url(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases")),
                Event::Terms => sys::open_url("https://yandex.ru/legal/music_mobile_agreement/"),
                Event::Recommendations => sys::open_url("https://music.yandex.ru/legal/recommendations/ru/#music"),
                Event::Support => sys::open_url(SUPPORT_CHAT),
                Event::Quit => quit(),
            }
        },
        {
            let weak = ui.as_weak();
            let p = player.clone();
            move || {
                let minimized = weak.upgrade().is_none_or(|ui| !sys::is_shown(ui.window()) || sys::is_minimized(ui.window()));
                let s = p.state();
                crate::tray::MenuState {
                    minimized,
                    playing: s.playing,
                    can_prev: s.track.is_some(),
                    can_next: s.track.is_some(),
                }
            }
        },
    );
}

// ---------- цвета волны и плеера ----------

fn hsl(c: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l * 100.0);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (h.round(), (s * 100.0).round(), (l * 100.0).round())
}

fn from_hsl(h: f32, s: f32, l: f32) -> Color {
    let (s, l) = (s / 100.0, l / 100.0);
    let k = |n: f32| (n + h / 30.0) % 12.0;
    let a = s * l.min(1.0 - l);
    let f = |n: f32| l - a * (-1.0f32).max((k(n) - 3.0).min(9.0 - k(n)).min(1.0));
    Color::from_rgb_u8((f(0.0) * 255.0).round() as u8, (f(8.0) * 255.0).round() as u8, (f(4.0) * 255.0).round() as u8)
}

/// Фон плеера оригинала: тот же оттенок и насыщенность, светлота 20%.
fn player_tint(c: [u8; 3]) -> Color {
    let (h, s, _) = hsl(c);
    from_hsl(h, s, 20.0)
}

/// Корзина палитры «Моей волны» для цвета трека — как getVibePaletteColors.
fn vibe_bucket(c: Option<[u8; 3]>) -> &'static (&'static str, u16, u16, [u8; 3], [[u8; 3]; 16]) {
    use crate::palette::{BUCKETS, LIGHTNESS};
    let by_name = |n: &str| BUCKETS.iter().find(|b| b.0 == n);
    let fallback = by_name("slate").expect("slate");
    let Some(c) = c else { return fallback };
    let (h, s, l) = hsl(c);
    let found = if s > 0.0 {
        let h = h as u16;
        BUCKETS.iter().find(|b| if b.1 > b.2 { h >= b.1 || h <= b.2 } else { h >= b.1 && h <= b.2 })
    } else {
        let l = l as u8;
        let last = LIGHTNESS.len() - 1;
        LIGHTNESS
            .iter()
            .enumerate()
            .find(|(i, b)| if *i == last { l >= b.1 && l <= b.2 } else { l >= b.1 && l < b.2 })
            .and_then(|(_, b)| by_name(b.0))
    };
    found.unwrap_or(fallback)
}

/// Режим наложения luminosity: оттенок фона, яркость картинки.
fn recolor(src: &SharedPixelBuffer<Rgba8Pixel>, c: [u8; 3]) -> Image {
    let lum = |r: f32, g: f32, b: f32| 0.3 * r + 0.59 * g + 0.11 * b;
    let (cr, cg, cb) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let cl = lum(cr, cg, cb);
    let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(src.width(), src.height());
    for (o, p) in out.make_mut_slice().iter_mut().zip(src.as_slice()) {
        let l = lum(p.r as f32 / 255.0, p.g as f32 / 255.0, p.b as f32 / 255.0);
        let d = l - cl;
        let (mut r, mut g, mut b) = (cr + d, cg + d, cb + d);
        let ll = lum(r, g, b);
        let n = r.min(g).min(b);
        let x = r.max(g).max(b);
        if n < 0.0 {
            r = ll + (r - ll) * ll / (ll - n);
            g = ll + (g - ll) * ll / (ll - n);
            b = ll + (b - ll) * ll / (ll - n);
        }
        if x > 1.0 {
            r = ll + (r - ll) * (1.0 - ll) / (x - ll);
            g = ll + (g - ll) * (1.0 - ll) / (x - ll);
            b = ll + (b - ll) * (1.0 - ll) / (x - ll);
        }
        *o = Rgba8Pixel { r: (r * 255.0) as u8, g: (g * 255.0) as u8, b: (b * 255.0) as u8, a: p.a };
    }
    Image::from_rgba8(out)
}

const BLOB_URL: &str = "https://avatars.mds.yandex.net/get-music-misc/2419084/img.69c4e2a11982013a65e2121b/400x400";

fn card_from_artist(a: &crate::api::Artist) -> Card {
    Card {
        title: a.name.clone(),
        subtitle: String::new(),
        year: String::new(),
        likes: None,
        covers: a.cover.iter().cloned().collect(),
        round: true,
        explicit: false,
        target: format!("artist:{}", a.id),
        kind: String::new(),
    }
}

fn card_from_album(a: &Album) -> Card {
    Card {
        title: a.title.clone(),
        subtitle: a.artists.clone(),
        year: a.year.map(|y| y.to_string()).unwrap_or_default(),
        likes: None,
        covers: a.cover.iter().cloned().collect(),
        round: false,
        explicit: false,
        target: format!("album:{}", a.id),
        kind: a.kind.clone(),
    }
}

fn card_from_playlist(p: &Playlist) -> Card {
    Card {
        title: p.title.clone(),
        subtitle: p.owner.clone(),
        year: String::new(),
        likes: None,
        covers: p.covers.clone(),
        round: false,
        explicit: false,
        target: format!("playlist:{}:{}", p.uid, p.kind),
        kind: String::new(),
    }
}

fn track_link(t: &Track) -> String {
    match &t.album_id {
        Some(a) => format!("https://music.yandex.ru/album/{a}/track/{}", t.id),
        None => format!("https://music.yandex.ru/track/{}", t.id),
    }
}

/// Код для вставки плеера на сайт, как в окне «HTML-код» оригинала.
fn iframe_code(path: &str, w: u32, h: u32, link: &str) -> String {
    format!(
        "<iframe frameborder=\"0\" allow=\"clipboard-write\" style=\"border:none;width:{w}px;height:{h}px;\" width=\"{w}\" height=\"{h}\" src=\"https://music.yandex.ru/iframe/{path}\">Слушайте {link} на Яндекс Музыке</iframe>"
    )
}

impl Ctx {
    // ---------- вход ----------

    /// Показать экран входа и запросить код устройства; дальше поток ждёт подтверждения.
    fn login_start(self: &Rc<Self>) {
        static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_logged_out(true);
        app.set_login_code(SharedString::new());
        app.set_login_error(SharedString::new());
        let weak = self.ui.clone();
        std::thread::spawn(move || {
            let alive = || GEN.load(Ordering::SeqCst) == gen;
            let set = move |code: String, err: String| {
                let w = weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = w.upgrade() {
                        let app = ui.global::<App>();
                        let chars: Vec<SharedString> = code.chars().map(|c| SharedString::from(c.to_string())).collect();
                        app.set_login_code_chars(ModelRc::from(Rc::new(VecModel::from(chars))));
                        app.set_login_code(code.into());
                        app.set_login_error(err.into());
                    }
                });
            };
            let dc = match crate::auth::device_code() {
                Ok(dc) => dc,
                Err(e) => return set(String::new(), format!("Не удалось получить код: {e}")),
            };
            set(dc.user_code.clone(), String::new());
            let deadline = Instant::now() + Duration::from_secs(dc.expires_in);
            while alive() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_secs(dc.interval));
                if !alive() {
                    return;
                }
                match crate::auth::poll(&dc.device_code) {
                    crate::auth::Poll::Pending => continue,
                    crate::auth::Poll::Failed(e) => return set(String::new(), format!("Вход не удался: {e}")),
                    crate::auth::Poll::Done(t) => {
                        let _ = slint::invoke_from_event_loop(move || with_ctx(|c| c.login_done(t)));
                        return;
                    }
                }
            }
            if alive() {
                set(String::new(), "Код устарел".into());
            }
        });
    }

    fn login_done(self: &Rc<Self>, t: crate::auth::Token) {
        {
            let mut st = self.st.borrow_mut();
            st.cfg.token = Some(t.access.clone());
            if t.refresh.is_some() {
                st.cfg.refresh_token = t.refresh;
            }
            st.cfg.token_expires = t.expires_in.map(|s| crate::config::now_secs() + s);
            st.cfg.save();
        }
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_logged_out(false);
        app.set_login_code(SharedString::new());
        self.player.send(Cmd::Login(t.access));
    }

    /// Токен живёт около года: за месяц до конца продлеваем его в фоне.
    fn refresh_token_if_needed(self: &Rc<Self>) {
        let (refresh, expires) = {
            let st = self.st.borrow();
            (st.cfg.refresh_token.clone(), st.cfg.token_expires)
        };
        let (Some(refresh), Some(expires)) = (refresh, expires) else { return };
        if expires > crate::config::now_secs() + 30 * 86400 {
            return;
        }
        std::thread::spawn(move || match crate::auth::refresh(&refresh) {
            Ok(t) => {
                let _ = slint::invoke_from_event_loop(move || {
                    with_ctx(|c| {
                        let mut st = c.st.borrow_mut();
                        st.cfg.token = Some(t.access);
                        if t.refresh.is_some() {
                            st.cfg.refresh_token = t.refresh;
                        }
                        st.cfg.token_expires = t.expires_in.map(|s| crate::config::now_secs() + s);
                        st.cfg.save();
                    })
                });
            }
            Err(e) => log(format!("продление токена: {e}")),
        });
    }

    fn logout(self: &Rc<Self>) {
        crate::covers::set_yandex_api(None);
        self.player.send(Cmd::Logout);
        {
            let mut st = self.st.borrow_mut();
            if let Some(token) = st.cfg.token.clone() {
                std::thread::spawn(move || match crate::auth::revoke(&token) {
                    Ok(()) => log("выход: токен отозван"),
                    Err(e) => log(format!("выход: токен не отозван: {e}")),
                });
            }
            st.cfg.forget_token();
            st.cfg.forget_refresh();
            st.cfg.token_expires = None;
            st.cfg.save();
            st.net = None;
            st.started = false;
            st.uid.clear();
            st.pins.clear();
            st.liked_playlists.clear();
            st.pending_playlist_likes.clear();
            st.playlist_card_menu = None;
            st.play_target_request = st.play_target_request.wrapping_add(1);
            st.history.clear();
            st.forward.clear();
        }
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_login(SharedString::new());
        app.set_avatar(Image::default());
        app.set_pins(ModelRc::default());
        app.set_fullscreen(false);
        self.navigate(Page::Wave, None, false);
        self.login_start();
    }

    fn ensure_net(&self) -> Net {
        if let Some(net) = self.st.borrow().net.clone() {
            return net;
        }
        let token = self.st.borrow().cfg.token.clone().unwrap_or_default();
        let uid = self.st.borrow().uid.clone();
        let net = Net::new(Api::new(&token), uid, notifier());
        self.attach_vk_from_cfg(&net);
        self.st.borrow_mut().net = Some(net.clone());
        net
    }

    fn attach_vk_from_cfg(&self, net: &Net) {
        let (tok, client, uid, cached_name) = {
            let st = self.st.borrow();
            (
                st.cfg.vk_token.clone(),
                st.cfg.vk_client.clone(),
                st.cfg.vk_user_id.clone().unwrap_or_default(),
                st.cfg.vk_name.clone(),
            )
        };
        let ui = self.ui();
        let app = ui.global::<App>();
        let Some(tok) = tok else {
            app.set_vk_logged_out(true);
            net.set_vk(None);
            return;
        };
        app.set_vk_logged_out(false);
        if let Some(name) = cached_name {
            app.set_vk_login(name.into());
        }
        let vk = crate::vk_api::VkApi::new(&tok, &client, &uid);
        net.set_vk(Some(vk.clone()));
        self.player.send(Cmd::Vk(Some(vk.clone())));
        let weak = self.ui.clone();
        std::thread::spawn(move || {
            let Ok(u) = vk.user_info() else { return };
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    {
                        let mut st = c.st.borrow_mut();
                        let need_save = st.cfg.vk_user_id.as_deref() != Some(u.uid.as_str())
                            || st.cfg.vk_name.as_deref() != Some(u.name.as_str());
                        if need_save {
                            st.cfg.vk_user_id = Some(u.uid.clone());
                            st.cfg.vk_name = Some(u.name.clone());
                            st.cfg.save();
                        }
                        if let Some(net) = &st.net {
                            if net.vk().is_some_and(|v| v.uid != u.uid) {
                                let updated = crate::vk_api::VkApi::new(
                                    st.cfg.vk_token.as_deref().unwrap_or(""),
                                    &st.cfg.vk_client,
                                    &u.uid,
                                );
                                net.set_vk(Some(updated.clone()));
                                c.player.send(Cmd::Vk(Some(updated)));
                            }
                        }
                    }
                    if let Some(ui) = weak.upgrade() {
                        ui.global::<App>().set_vk_login(u.name.into());
                    }
                    if let Some(url) = u.avatar {
                        let w = weak.clone();
                        c.images.get(&url, 100, move |img| {
                            if let Some(ui) = w.upgrade() {
                                ui.global::<App>().set_vk_avatar(img.clone());
                            }
                        });
                    }
                });
            });
        });
    }

    fn switch_source(self: &Rc<Self>, vk_mode: bool) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if app.get_vk_mode() == vk_mode {
            return;
        }
        app.set_vk_mode(vk_mode);
        app.set_account_open(false);
        {
            let mut st = self.st.borrow_mut();
            st.coll_shown = None;
            st.search_shown = None;
            st.results_key = None;
            st.results_shown = None;
            st.results.clear();
            st.list_key = None;
            st.list_shown = None;
            st.grid_key = None;
            st.grid.clear();
            st.grid_tab = 0;
            st.cards.clear();
        }
        app.set_sr_tracks(ModelRc::default());
        app.set_sr_artists(ModelRc::default());
        app.set_sr_albums(ModelRc::default());
        app.set_sr_playlists(ModelRc::default());
        app.set_playlists(ModelRc::default());
        app.set_playlist_tabs(ModelRc::default());
        app.set_albums(ModelRc::default());
        app.set_album_tabs(ModelRc::default());
        app.set_top_artists(ModelRc::default());
        app.set_likes_preview(ModelRc::default());
        app.set_likes_subtitle(SharedString::new());
        app.set_likes_cover(Image::default());
        app.set_grid_tabs(ModelRc::default());
        app.set_grid_cards(ModelRc::default());

        let logged_out = self.st.borrow().cfg.vk_token.is_none();
        app.set_vk_logged_out(logged_out);
        self.sync_pins();
        if vk_mode {
            let _ = self.ensure_net();
            if logged_out {
                self.vk_qr_start();
            } else {
                let page = match app.get_page() {
                    Page::Search => Page::Search,
                    Page::Wave => Page::Wave,
                    _ => Page::Collection,
                };
                self.navigate(page, None, false);
            }
        } else {
            let page = app.get_page();
            if matches!(page, Page::Collection | Page::Search | Page::Wave) {
                self.navigate(page, None, false);
            } else {
                self.navigate(Page::Wave, None, false);
            }
        }
    }

    fn vk_qr_gen() -> &'static std::sync::atomic::AtomicU64 {
        static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        &GEN
    }

    fn vk_qr_start(self: &Rc<Self>) {
        let gen = Self::vk_qr_gen().fetch_add(1, Ordering::SeqCst) + 1;
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_vk_logged_out(true);
        app.set_vk_qr_loading(true);
        app.set_vk_qr_need_otp(false);
        app.set_vk_qr_otp_busy(false);
        app.set_vk_qr_image(Image::default());
        app.set_vk_qr_error(SharedString::new());
        app.set_vk_qr_status("Создаём QR-код...".into());
        self.st.borrow_mut().vk_qr_session = None;
        let weak = self.ui.clone();
        std::thread::spawn(move || {
            let alive = || Self::vk_qr_gen().load(Ordering::SeqCst) == gen;
            let weak_otp = weak.clone();
            let set_ui = move |loading: bool, svg: Option<Vec<u8>>, status: String, err: String| {
                let w = weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = w.upgrade() {
                        let app = ui.global::<App>();
                        app.set_vk_qr_loading(loading);
                        if let Some(bytes) = svg {
                            if let Ok(img) = Image::load_from_svg_data(&bytes) {
                                app.set_vk_qr_image(img);
                            }
                        } else if !err.is_empty() {
                            app.set_vk_qr_image(Image::default());
                        }
                        app.set_vk_qr_status(status.into());
                        app.set_vk_qr_error(err.into());
                    }
                });
            };
            let sess = match crate::vk_auth::qr_start() {
                Ok(s) => s,
                Err(e) => {
                    if alive() {
                        set_ui(false, None, String::new(), format!("Не удалось получить QR: {e}"));
                    }
                    return;
                }
            };
            if !alive() {
                return;
            }
            let sess_store = sess.clone();
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    if Self::vk_qr_gen().load(Ordering::SeqCst) == gen {
                        c.st.borrow_mut().vk_qr_session = Some(sess_store);
                    }
                });
            });
            let svg = match crate::vk_auth::qr_svg(&sess.auth_url) {
                Ok(v) => v,
                Err(e) => {
                    set_ui(false, None, String::new(), e);
                    return;
                }
            };
            set_ui(
                false,
                Some(svg),
                "Отсканируйте QR-код камерой или приложением ВКонтакте".into(),
                String::new(),
            );
            let deadline = Instant::now() + Duration::from_secs(sess.expires_in);
            while alive() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(2500));
                if !alive() {
                    return;
                }
                match crate::vk_auth::qr_poll(&sess) {
                    crate::vk_auth::QrPoll::Pending => continue,
                    crate::vk_auth::QrPoll::Scanned => {
                        set_ui(false, None, "QR-код отсканирован — подтвердите вход на телефоне".into(), String::new());
                    }
                    crate::vk_auth::QrPoll::NeedOtp => {
                        let w2 = weak_otp.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = w2.upgrade() {
                                let app = ui.global::<App>();
                                app.set_vk_qr_need_otp(true);
                                app.set_vk_qr_status("Введите 6-значный код с экрана телефона".into());
                                app.set_vk_qr_error(SharedString::new());
                            }
                        });
                    }
                    crate::vk_auth::QrPoll::Done(tok) => {
                        let _ = slint::invoke_from_event_loop(move || with_ctx(|c| c.vk_login_done(tok)));
                        return;
                    }
                    crate::vk_auth::QrPoll::Expired => {
                        if alive() {
                            set_ui(false, None, String::new(), "QR-код устарел — нажмите «Обновить QR»".into());
                        }
                        return;
                    }
                    crate::vk_auth::QrPoll::Failed(e) => {
                        if alive() {
                            set_ui(false, None, String::new(), e);
                        }
                        return;
                    }
                }
            }
            if alive() {
                set_ui(false, None, String::new(), "QR-код устарел — нажмите «Обновить QR»".into());
            }
        });
    }

    fn vk_qr_submit_otp(self: &Rc<Self>, code: String) {
        let Some(sess) = self.st.borrow().vk_qr_session.clone() else {
            self.ui().global::<App>().set_vk_qr_error("QR-сессия не найдена — обновите QR".into());
            return;
        };
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_vk_qr_otp_busy(true);
        app.set_vk_qr_error(SharedString::new());
        std::thread::spawn(move || {
            let res = crate::vk_auth::qr_validate_otp(&sess, &code);
            let immediate_tok = if res.is_ok() {
                match crate::vk_auth::qr_poll(&sess) {
                    crate::vk_auth::QrPoll::Done(t) => Some(t),
                    _ => None,
                }
            } else {
                None
            };
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    let ui = c.ui();
                    let app = ui.global::<App>();
                    app.set_vk_qr_otp_busy(false);
                    match res {
                        Ok(()) => {
                            if let Some(tok) = immediate_tok {
                                c.vk_login_done(tok);
                            } else {
                                app.set_vk_qr_status("Код принят — завершаем вход...".into());
                            }
                        }
                        Err(e) => app.set_vk_qr_error(e.into()),
                    }
                });
            });
        });
    }

    fn vk_login_done(self: &Rc<Self>, tok: crate::vk_auth::VkToken) {
        Self::vk_qr_gen().fetch_add(1, Ordering::SeqCst);
        {
            let mut st = self.st.borrow_mut();
            st.cfg.vk_token = Some(tok.access);
            st.cfg.vk_client = tok.client;
            if tok.user_id.is_some() {
                st.cfg.vk_user_id = tok.user_id;
            }
            st.cfg.save();
            st.coll_shown = None;
            st.search_shown = None;
            st.vk_qr_session = None;
        }
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_vk_logged_out(false);
        app.set_vk_qr_need_otp(false);
        app.set_vk_qr_otp_busy(false);
        app.set_vk_qr_image(Image::default());
        app.set_vk_qr_status(SharedString::new());
        app.set_vk_qr_error(SharedString::new());
        let net = self.ensure_net();
        self.attach_vk_from_cfg(&net);
        if app.get_vk_mode() {
            self.navigate(Page::Collection, None, false);
        }
    }

    fn vk_logout(self: &Rc<Self>) {
        Self::vk_qr_gen().fetch_add(1, Ordering::SeqCst);
        {
            let mut st = self.st.borrow_mut();
            st.cfg.forget_vk_token();
            st.cfg.save();
            st.coll_shown = None;
            st.search_shown = None;
            if let Some(net) = &st.net {
                net.set_vk(None);
            }
        }
        self.player.send(Cmd::Vk(None));
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_vk_login(SharedString::new());
        app.set_vk_avatar(Image::default());
        app.set_vk_logged_out(true);
        if app.get_vk_mode() {
            self.vk_qr_start();
        }
    }

    fn vk_play_mix(self: &Rc<Self>) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        if net.vk().is_none() {
            self.vk_qr_start();
            return;
        }
        self.st.borrow_mut().started = true;
        self.player.send(Cmd::VkMix);
        self.sync_player();
    }

    fn menu_entry(&self, id: &str, text: &str, icon: Image, submenu: bool) -> MenuEntry {
        MenuEntry { id: id.into(), text: crate::i18n::tr(text).into(), icon, submenu, checked: false }
    }

    // ---------- карточки ----------

    fn card_model(self: &Rc<Self>, block: &str, cards: &[Card], css: f32) -> ModelRc<CardItem> {
        let items: Vec<CardItem> = cards
            .iter()
            .map(|c| CardItem {
                title: c.title.clone().into(),
                playlist_target: playlist_cards::card_target(&c.target, &c.kind),
                subtitle: c.subtitle.clone().into(),
                round: c.round,
                year: c.year.clone().into(),
                likes: c.likes.map(group_digits).unwrap_or_default().into(),
                explicit: c.explicit,
                ..Default::default()
            })
            .collect();
        let model = Rc::new(VecModel::from(items));
        for (i, c) in cards.iter().enumerate() {
            self.load_cover(&model, i, c.covers.first().map(|s| s.as_str()), css, |r, img| r.cover = img);
            self.load_cover(&model, i, c.covers.get(1).map(|s| s.as_str()), css * 0.6, |r, img| r.cover2 = img);
            self.load_cover(&model, i, c.covers.get(2).map(|s| s.as_str()), css * 0.6, |r, img| r.cover3 = img);
        }
        self.st.borrow_mut().cards.insert(block.to_string(), cards.to_vec());
        ModelRc::from(model)
    }

    fn track_model(self: &Rc<Self>, tracks: &[Track]) -> ModelRc<TrackItem> {
        let model = Rc::new(VecModel::from(tracks.iter().map(|t| self.track_item(t)).collect::<Vec<_>>()));
        for (i, t) in tracks.iter().enumerate() {
            let uri = crate::covers::track_uri(t);
            self.load_cover(&model, i, uri.as_deref(), 40.0, |r, img| r.cover = img);
        }
        ModelRc::from(model)
    }

    fn open_target(self: &Rc<Self>, target: &str, title: &str) {
        let (kind, _) = target.split_once(':').unwrap_or((target, ""));
        match kind {
            "album" | "playlist" | "new-episodes" => {
                let key = if target.starts_with("playlist:vk_") {
                    format!("vk:{target}")
                } else {
                    target.to_string()
                };
                self.navigate(Page::List, Some(key), true);
            }
            "shelf" | "nm-category" => {
                self.st.borrow_mut().grid_titles.entry(target.to_string()).or_insert_with(|| title.to_string());
                self.navigate(Page::Grid, Some(target.to_string()), true);
            }
            "artist" => self.navigate(Page::Artist, Some(target.to_string()), true),
            "tag" => {
                let ui = self.ui();
                let app = ui.global::<App>();
                app.set_search_text(title.into());
                self.navigate(Page::Search, None, true);
                self.search_now(title.to_string());
            }
            _ => {}
        }
    }

    fn open_card(self: &Rc<Self>, block: &str, i: usize) {
        match block {
            "chart" => return self.navigate(Page::Chart, None, true),
            "dislikes" => return self.navigate(Page::List, Some("dislikes".into()), true),
            "artist-tracks" => {
                if let Some((id, _)) = self.current_artist() {
                    self.navigate(Page::List, Some(format!("artist-tracks:{id}")), true);
                }
                return;
            }
            "artist-more" => {
                let (x, y) = (self.ui().window().size().width as f32 / self.ui().window().scale_factor() / 2.0, 300.0);
                return self.open_artist_menu(x, y);
            }
            _ => {}
        }
        let card = self.st.borrow().cards.get(block).and_then(|c| c.get(i).cloned());
        if let Some(c) = card {
            self.open_target(&c.target, &c.title);
        }
    }

    // ---------- поиск ----------

    fn refresh_search(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let Some(net) = self.st.borrow().net.clone() else { return };
        let key = if app.get_vk_mode() { "vk:search-landing" } else { "search-landing" };
        match net.get(key) {
            None => app.set_search_loading(true),
            Some(Err(e)) => {
                app.set_search_loading(false);
                self.toast(format!("Не удалось загрузить поиск: {e}"));
            }
            Some(Ok(data)) => {
                app.set_search_loading(false);
                if self.st.borrow().search_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                    return;
                }
                self.st.borrow_mut().search_shown = Some(data.clone());
                let Data::SearchLanding(l) = &*data else { return };
                app.set_search_suggest(ModelRc::from(Rc::new(VecModel::from(l.suggestions.iter().map(|s| SharedString::from(s.as_str())).collect::<Vec<_>>()))));
                app.set_search_mixes(self.card_model("search-mixes", &l.mixes, 112.0));
                app.set_search_missed(self.card_model("search-missed", &l.missed, 186.0));
                app.set_search_newpl(self.card_model("search-newpl", &l.new_playlists, 186.0));
                app.set_search_history(self.card_model("search-history", &l.history, 186.0));
                let tracks: Vec<Track> = l.chart.iter().map(|c| c.track.clone()).collect();
                let rows = Rc::new(VecModel::from(
                    l.chart
                        .iter()
                        .map(|c| ChartRow {
                            item: self.track_item(&c.track),
                            pos: c.position.to_string().into(),
                            trend: match c.progress.as_str() {
                                "up" => 2,
                                "down" => 3,
                                "new" => 4,
                                _ => 1,
                            },
                        })
                        .collect::<Vec<_>>(),
                ));
                for (i, t) in tracks.iter().enumerate() {
                    let Some(uri) = t.cover.as_deref() else { continue };
                    let size = self.size_for(40.0);
                    let m = rows.clone();
                    self.images.get(&crate::api::pic(uri, size), size, move |img| {
                        if let Some(mut r) = m.row_data(i) {
                            r.item.cover = img.clone();
                            m.set_row_data(i, r);
                        }
                    });
                }
                app.set_search_chart(ModelRc::from(rows));
                self.st.borrow_mut().chart = tracks;
            }
        }
    }

    fn search_now(self: &Rc<Self>, text: String) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let text = text.trim().to_string();
        app.set_searching(!text.is_empty());
        if text.is_empty() {
            app.set_search_tracks_only(false);
        }
        let kind = if app.get_search_tracks_only() { SEARCH_TRACK_KIND } else { "all" };
        let prefix = if app.get_vk_mode() { "vk:search" } else { "search" };
        let key = (!text.is_empty()).then(|| format!("{prefix}:{kind}:{text}"));
        {
            let mut st = self.st.borrow_mut();
            if st.results_key == key {
                return;
            }
            st.results_key = key;
            st.results_shown = None;
            st.results.clear();
            for block in ["sr-artists", "sr-albums", "sr-playlists"] {
                st.cards.remove(block);
            }
        }
        app.set_sr_tracks(ModelRc::default());
        for set_cards in [App::set_sr_artists, App::set_sr_albums, App::set_sr_playlists] {
            set_cards(&app, ModelRc::default());
        }
        app.set_results_loading(false);
        if !text.is_empty() {
            self.refresh_results();
        }
    }

    fn refresh_results(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let (net, key) = {
            let st = self.st.borrow();
            (st.net.clone(), st.results_key.clone())
        };
        let (Some(net), Some(key)) = (net, key) else { return };
        match net.get(&key) {
            None => app.set_results_loading(true),
            Some(Err(e)) => {
                app.set_results_loading(false);
                self.toast(format!("Поиск не удался: {e}"));
            }
            Some(Ok(data)) => {
                app.set_results_loading(false);
                if self.st.borrow().results_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                    return;
                }
                self.st.borrow_mut().results_shown = Some(data.clone());
                let Data::Search(s) = &*data else { return };
                app.set_sr_tracks(self.track_model(&s.tracks));
                let artists: Vec<Card> = s.artists.iter().map(card_from_artist).collect();
                let albums: Vec<Card> = s.albums.iter().map(card_from_album).collect();
                let pls: Vec<Card> = s.playlists.iter().map(card_from_playlist).collect();
                app.set_sr_artists(self.card_model("sr-artists", &artists, 186.0));
                app.set_sr_albums(self.card_model("sr-albums", &albums, 186.0));
                app.set_sr_playlists(self.card_model("sr-playlists", &pls, 186.0));
                self.st.borrow_mut().results = s.tracks.clone();
            }
        }
    }

    // ---------- исполнитель ----------

    fn refresh_artist(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let (net, key) = {
            let st = self.st.borrow();
            (st.net.clone(), st.artist_key.clone())
        };
        let (Some(net), Some(key)) = (net, key) else { return };
        match net.get(&key) {
            None => app.set_ar_loading(true),
            Some(Err(e)) => {
                app.set_ar_loading(false);
                self.toast(format!("Не удалось загрузить исполнителя: {e}"));
            }
            Some(Ok(data)) => {
                app.set_ar_loading(false);
                if self.st.borrow().artist_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                    return;
                }
                self.st.borrow_mut().artist_shown = Some(data.clone());
                let Data::Artist(a) = &*data else { return };
                app.set_ar_name(a.name.clone().into());
                app.set_ar_listeners(a.listeners.map(crate::net::listeners_word).unwrap_or_default().into());
                app.set_ar_tint(a.color.map(|c| Color::from_argb_u8(178, c[0], c[1], c[2])).unwrap_or(Color::from_argb_u8(0, 0, 0, 0)));
                app.set_ar_liked(self.st.borrow().liked_artists.contains(&a.id));
                self.load_disliked_artists();
                app.set_ar_pinned(self.st.borrow().pins.iter().any(|p| p.target == key));
                app.set_ar_popular(self.track_model(&a.popular));
                let fam = if a.familiar_tracks > 0 {
                    let mut s = tracks_word(a.familiar_tracks);
                    if a.familiar_albums > 0 {
                        s.push_str(&format!(" • {} {}", a.familiar_albums, plural(a.familiar_albums, "альбом", "альбома", "альбомов")));
                    }
                    s
                } else {
                    String::new()
                };
                app.set_ar_familiar(fam.into());
                app.set_ar_release(self.card_model("ar-release", a.release.as_slice(), 204.0));
                app.set_ar_studio(self.card_model("ar-studio", &a.studio, 191.0));
                app.set_ar_albums(self.card_model("ar-albums", &a.albums, 191.0));
                app.set_ar_playlists(self.card_model("ar-playlists", &a.playlists, 191.0));
                app.set_ar_compilations(self.card_model("ar-compilations", &a.compilations, 191.0));
                app.set_ar_similar(self.card_model("ar-similar", &a.similar, 191.0));
                if let Some(uri) = &a.cover {
                    let size = self.size_for(204.0);
                    let w = self.ui.clone();
                    let k = key.clone();
                    self.images.get(&crate::api::pic(uri, size), size, move |img| {
                        with_ctx(|c| {
                            if c.st.borrow().artist_key.as_deref() == Some(k.as_str()) {
                                if let Some(ui) = w.upgrade() {
                                    ui.global::<App>().set_ar_cover(img.clone());
                                }
                            }
                        })
                    });
                }
                self.st.borrow_mut().artist_tracks = a.popular.clone();
                self.update_artist_current();
            }
        }
    }

    fn current_artist(&self) -> Option<(String, String)> {
        let data = self.st.borrow().artist_shown.clone()?;
        let Data::Artist(a) = &*data else { return None };
        Some((a.id.clone(), a.name.clone()))
    }

    fn update_artist_current(&self) {
        let s = self.player.state();
        let cur = s.track.as_ref().and_then(|t| self.st.borrow().artist_tracks.iter().position(|x| x.id == t.id));
        self.ui().global::<App>().set_ar_current(cur.map(|i| i as i32).unwrap_or(-1));
        self.update_source(&s.source);
    }

    fn play_tracks(self: &Rc<Self>, tracks: Vec<Track>, start: usize, kind: ListKind, id: &str, title: &str) {
        if tracks.is_empty() {
            return;
        }
        let playing = self.player.state();
        let same_playlist = matches!(&playing.source, Source::List { kind: ListKind::Playlist, id: current, .. } if current == id);
        if playing.track.as_ref().map(|t| t.id.as_str()) == tracks.get(start).map(|t| t.id.as_str())
            && (kind != ListKind::Playlist || same_playlist) {
            self.player.send(Cmd::PlayPause);
            return;
        }
        self.player.send(Cmd::PlayList {
            source: Source::List { kind, id: id.to_string(), title: title.to_string() },
            tracks,
            start,
            after: After::Wave(Source::Wave),
        });
        self.start();
    }

    // ---------- меню трека ----------

    fn open_track_menu(self: &Rc<Self>, x: f32, y: f32) {
        let Some(t) = self.player.state().track else { return };
        self.open_menu_for(t, x, y, false);
    }

    fn open_menu_for(self: &Rc<Self>, t: Track, x: f32, y: f32, below: bool) {
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let liked = self.player.is_liked(&t.id);
        let current = self.player.state().track.is_some_and(|c| c.id == t.id);
        let mut items = vec![
            self.menu_entry("like", if liked { "Удалить из «Мне нравится»" } else { "Нравится" }, if liked { icons.get_m_liked() } else { icons.get_m_like() }, false),
            self.menu_entry("trailer", "Трейлер", icons.get_m_trailer(), false),
            self.menu_entry("vibe", "Моя волна по треку", icons.get_m_vibe(), false),
            self.menu_entry("download", "Скачать", icons.get_m_download(), false),
            self.menu_entry("next", "Играть следующим", icons.get_m_play_next(), false),
            self.menu_entry("last", "Добавить в конец очереди", icons.get_m_play_last(), false),
        ];
        if current {
            let entry = if self.player.state().disliked {
                self.menu_entry("dislike", "Убрать из «Не нравится»", icons.get_m_disliked(), false)
            } else {
                self.menu_entry("dislike", "Не нравится", icons.get_m_dislike(), false)
            };
            items.push(entry);
        }
        items.push(self.menu_entry("playlist", "Добавить в плейлист", icons.get_m_add_playlist(), true));
        if t.lyrics && current {
            items.push(self.menu_entry("lyrics", "Показать текст песни", icons.get_m_lyrics(), false));
        }
        items.push(self.menu_entry("share", "Поделиться", icons.get_m_share(), true));
        if t.album_id.is_some() {
            items.push(self.menu_entry("album", "Перейти к альбому", icons.get_m_album(), false));
        }
        if !t.artist_list.is_empty() {
            items.push(self.menu_entry("artist", "Перейти к исполнителю", icons.get_m_artist(), false));
        }
        // Заголовок по типу (`track-modal.*-title`): глава, выпуск или трек.
        let about = if t.is_chapter() { "О главе" } else if t.is_episode() { "О выпуске" } else { "О треке" };
        items.push(self.menu_entry("info", about, icons.get_m_info(), false));
        items.push(self.menu_entry("complain", "Сообщить о проблеме", icons.get_m_complain(), false));
        self.st.borrow_mut().menu_track = Some(t);
        self.show_menu(items, x, y, below);
        self.load_menu_playlists();
    }

    fn account_action(self: &Rc<Self>, id: &str) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if let Some(l) = id.strip_prefix("lang:") {
            crate::api::set_lang(l);
            crate::i18n::set_lang(l);
            app.set_lang(l.into());
            ui.global::<T>().set_lang(l.into());
            keys::show(&app);
            let mut st = self.st.borrow_mut();
            st.cfg.lang = l.to_string();
            st.cfg.save();
            return;
        }
        if let Some(mode) = id.strip_prefix("theme:") {
            let dark = match mode {
                "dark" => true,
                "light" => false,
                _ => !sys::system_light_theme(),
            };
            app.set_theme_mode(mode.into());
            {
                let mut st = self.st.borrow_mut();
                st.dark = dark;
                st.cfg.theme = mode.to_string();
                st.cfg.save();
            }
            ui.global::<Theme>().set_dark(app.get_page() == Page::Wave || dark);
            return;
        }
        if id == "explicit" {
            let allow = !app.get_allow_explicit();
            app.set_allow_explicit(allow);
            self.player.send(Cmd::AllowExplicit(allow));
            let mut st = self.st.borrow_mut();
            st.cfg.allow_explicit = allow;
            st.cfg.save();
            return;
        }
        app.set_account_open(false);
        match id {
            "account" => sys::open_url("https://id.yandex.ru"),
            "settings" => self.navigate(Page::Settings, None, true),
            "support" => sys::open_url(SUPPORT_CHAT),
            _ => {}
        }
    }

    fn setting(self: &Rc<Self>, id: &str) {
        let ui = self.ui();
        let app = ui.global::<App>();
        match id {
            "clear" => {
                self.images.clear();
                sys::release_memory();
                self.toast("Память очищена");
            }
            "mode:smooth" | "mode:lite" => {
                let lite = id == "mode:lite";
                apply_mode(&ui, lite);
                self.lite.set(lite);
                self.images.set_lite(lite);
                if lite {
                    sys::release_memory();
                }
                let mut st = self.st.borrow_mut();
                st.cfg.mode = if lite { "lite" } else { "smooth" }.to_string();
                st.cfg.save();
            }
            "less-ai" => {
                let on = !app.get_less_ai();
                app.set_less_ai(on);
                crate::api::LESS_AI.store(on, std::sync::atomic::Ordering::Relaxed);
                let Some(net) = self.st.borrow().net.clone() else { return };
                std::thread::spawn(move || {
                    if let Err(e) = net.api.set_account_setting("aiContentReductionEnabled", if on { "true" } else { "false" }) {
                        net.say(format!("Не удалось сохранить настройку: {e}"));
                    }
                });
            }
            "download-dir" => {
                let cur = music_dir(&self.st.borrow().cfg).display().to_string();
                let Some(dir) = sys::pick_folder(ui.window(), &crate::i18n::tr("Папка для скачивания"), &cur) else { return };
                app.set_download_dir(dir.clone().into());
                let mut st = self.st.borrow_mut();
                st.cfg.download_dir = dir;
                st.cfg.save();
            }
            "log-volume" => {
                let on = !app.get_log_volume();
                app.set_log_volume(on);
                self.player.send(Cmd::Loudness(if on { Loudness::Decibels } else { Loudness::Square }));
                let mut st = self.st.borrow_mut();
                st.cfg.log_volume = on;
                st.cfg.save();
            }
            "crossfade" => {
                let on = !app.get_crossfade();
                app.set_crossfade(on);
                let mut st = self.st.borrow_mut();
                st.cfg.crossfade_secs = if on { crate::config::CROSSFADE_SECS } else { 0 };
                self.player.send(Cmd::Crossfade(st.cfg.crossfade()));
                st.cfg.save();
            }
            "wave-motion" => {
                let on = !app.get_wave_motion();
                app.set_wave_motion(on);
                let mut st = self.st.borrow_mut();
                st.cfg.wave_motion = on;
                st.cfg.save();
            }
            "nav-trends" | "nav-concerts" | "nav-nonmusic" => {
                let mut st = self.st.borrow_mut();
                let cfg = &mut st.cfg;
                match id {
                    "nav-trends" => {
                        cfg.hide_nav_trends = !cfg.hide_nav_trends;
                        app.set_hide_nav_trends(cfg.hide_nav_trends);
                    }
                    "nav-concerts" => {
                        cfg.hide_nav_concerts = !cfg.hide_nav_concerts;
                        app.set_hide_nav_concerts(cfg.hide_nav_concerts);
                    }
                    _ => {
                        cfg.hide_nav_nonmusic = !cfg.hide_nav_nonmusic;
                        app.set_hide_nav_nonmusic(cfg.hide_nav_nonmusic);
                    }
                }
                cfg.save();
            }
            "glass" => {
                let on = !app.get_glass();
                app.set_glass(on);
                sys::set_glass(ui.window(), on, ui.global::<Theme>().get_dark());
                let mut st = self.st.borrow_mut();
                st.cfg.glass = on;
                st.cfg.save();
            }
            "glass-gradient" => {
                let on = !app.get_glass_gradient();
                app.set_glass_gradient(on);
                let mut st = self.st.borrow_mut();
                st.cfg.glass_gradient = on;
                st.cfg.save();
            }
            "download-flac" => {
                let on = !app.get_download_flac();
                app.set_download_flac(on);
                let mut st = self.st.borrow_mut();
                st.cfg.download_flac = on;
                st.cfg.save();
            }
            "vk-cover-lookup" => {
                let on = !app.get_vk_cover_lookup();
                app.set_vk_cover_lookup(on);
                crate::covers::set_enabled(on);
                if on {
                    self.images.clear();
                }
                let mut st = self.st.borrow_mut();
                st.cfg.vk_cover_lookup = on;
                st.cfg.save();
            }
            "hidden-blocks" => {
                {
                    let mut st = self.st.borrow_mut();
                    st.cfg.hidden_blocks.clear();
                    st.cfg.save();
                }
                app.set_hidden_blocks(SharedString::new());
                self.toast("Скрытые блоки снова на главной");
            }
            "about" => sys::open_url(env!("CARGO_PKG_REPOSITORY")),
            "donate" => sys::open_url(DONATE_URL),
            "discord" => {
                let on = !app.get_discord_on();
                app.set_discord_on(on);
                self.discord.cfg.lock().unwrap().enabled = on;
                let mut st = self.st.borrow_mut();
                st.cfg.discord_enabled = on;
                st.cfg.save();
            }
            "autostart" => {
                let on = !app.get_autostart();
                if sys::set_autostart(on) {
                    app.set_autostart(on);
                } else {
                    self.toast("Не удалось изменить автозапуск");
                }
            }
            "check-updates" => {
                let on = !app.get_check_updates();
                app.set_check_updates(on);
                crate::update::ENABLED.store(on, Ordering::Relaxed);
                if !on {
                    app.set_update_version(SharedString::new());
                    UPDATE.with(|u| *u.borrow_mut() = None);
                }
                let mut st = self.st.borrow_mut();
                st.cfg.check_updates = on;
                st.cfg.save();
            }
            "logout" => self.logout(),
            "vk-logout" => self.vk_logout(),
            _ => {}
        }
    }

    /// Меню «…» в шапке альбома или плейлиста.
    fn open_list_menu(self: &Rc<Self>, x: f32, y: f32) {
        let Some(data) = self.list() else { return };
        let Data::List(l) = &*data else { return };
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let app = ui.global::<App>();
        let is_vk = self.st.borrow().list_key.as_deref().is_some_and(|k| k.starts_with("vk:"));
        let pinned = self.list_target().is_some_and(|t| self.is_pinned(&t));
        let liked = app.get_list_liked();
        let likes = l.kind == ListKind::Likes;
        let mut items = vec![self.menu_entry(
            "list-pin",
            if pinned { "Открепить" } else { "Закрепить" },
            if pinned { icons.get_m_unpin() } else { icons.get_m_pin() },
            false,
        )];
        if !is_vk && !likes && !app.get_list_own() {
            items.push(self.menu_entry(
                "list-like",
                playlist_cards::like_label(l.album.as_ref().map(|a| a.kind.as_str()), liked),
                if liked { icons.get_m_liked() } else { icons.get_m_like() },
                false,
            ));
        }
        if !is_vk && !likes {
            items.push(self.menu_entry("list-trailer", "Трейлер", icons.get_m_trailer(), false));
            let vibe = if l.album.is_some() { "Моя волна по альбому" } else { "Моя волна по плейлисту" };
            items.push(self.menu_entry("list-vibe", vibe, icons.get_m_vibe(), false));
        }
        if !is_vk && !l.tracks.is_empty() {
            items.push(self.menu_entry("list-playlist", "Добавить в плейлист", icons.get_m_add_playlist(), true));
        }
        if !is_vk && self.st.borrow().download_stop().is_some() {
            items.push(self.menu_entry("list-download-stop", "Отменить скачивание", icons.get_m_download(), false));
        } else if !is_vk && !l.tracks.is_empty() && !likes {
            // У «Мне нравится» скачивание вынесено кнопкой в шапку.
            items.push(self.menu_entry("list-download", "Скачать", icons.get_m_download(), false));
        }
        if !is_vk {
            items.push(self.menu_entry("list-share", "Поделиться", icons.get_m_share(), true));
        }
        if app.get_list_own() {
            items.push(self.menu_entry("list-rename", "Изменить название", icons.get_pencil(), false));
            let desc = if app.get_list_desc_raw().is_empty() { "Добавить описание" } else { "Изменить описание" };
            items.push(self.menu_entry("list-describe", desc, icons.get_edit(), false));
            let poster = if app.get_list_cover().size().width > 0 { "Изменить обложку" } else { "Добавить обложку" };
            items.push(self.menu_entry("list-cover", poster, icons.get_upload(), false));
            items.push(self.menu_entry("list-delete", "Удалить плейлист", icons.get_bucket_small(), false));
        }
        // Без трека menu_playlist добавит весь открытый список.
        self.st.borrow_mut().menu_track = None;
        self.show_menu(items, x, y, true);
        self.load_menu_playlists();
    }

    /// Цель закрепа открытого списка; «Мне нравится» — плейлист 3 владельца.
    fn list_target(&self) -> Option<String> {
        let st = self.st.borrow();
        match st.list_key.as_deref()? {
            "likes" => Some(format!("playlist:{}:3", st.uid)),
            "vk:likes" => Some("vk:likes".into()),
            k if k.starts_with("vk:") => Some(k.to_string()),
            k => Some(
                k.strip_prefix("artist-tracks:")
                    .or_else(|| k.strip_prefix("familiar:"))
                    .map_or_else(|| k.to_string(), |id| format!("artist:{id}")),
            ),
        }
    }

    fn is_pinned(&self, target: &str) -> bool {
        let st = self.st.borrow();
        if target.starts_with("vk:") {
            st.cfg.vk_pins.iter().any(|p| p.target == target)
        } else {
            st.ym_pins.iter().any(|p| p.target == target)
        }
    }

    fn toggle_pin(self: &Rc<Self>, target: String) {
        if target.starts_with("vk:") {
            let pin = !self.is_pinned(&target);
            {
                let mut st = self.st.borrow_mut();
                if pin {
                    let meta = st.list_shown.as_deref().and_then(|d| match d {
                        Data::List(l) if st.list_key.as_deref() == Some(target.as_str()) => Some(Pin {
                            title: l.title.clone(),
                            subtitle: if target == "vk:likes" { "Мои аудиозаписи".into() } else { "Плейлист VK".into() },
                            cover: l.covers.first().cloned(),
                            round: false,
                            target: target.clone(),
                        }),
                        _ => None,
                    });
                    if let Some(item) = meta {
                        st.cfg.vk_pins.push(item);
                    } else {
                        st.cfg.vk_pins.push(Pin {
                            title: "Плейлист VK".into(),
                            subtitle: "Плейлист VK".into(),
                            cover: None,
                            round: false,
                            target: target.clone(),
                        });
                    }
                } else {
                    st.cfg.vk_pins.retain(|p| p.target != target);
                }
                st.cfg.save();
            }
            if self.list_target().as_deref() == Some(target.as_str()) {
                self.ui().global::<App>().set_pinned(pin);
            }
            self.sync_pins();
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let pin = !self.is_pinned(&target);
        let ui = self.ui();
        let app = ui.global::<App>();
        if self.current_artist().is_some_and(|(id, _)| target.strip_prefix("artist:") == Some(id.as_str())) {
            app.set_ar_pinned(pin);
        }
        if self.list_target().as_deref() == Some(target.as_str()) {
            app.set_pinned(pin);
        }
        std::thread::spawn(move || {
            if let Err(e) = net.api.pin(&target, pin) {
                net.say(format!("Не удалось закрепить: {e}"));
            }
            Self::reload_pins(&net);
        });
    }

    fn toggle_vk_card_pin(self: &Rc<Self>, block: &str, i: usize) {
        let maybe: Option<Pin> = if block == "collection-playlists" {
            self.st.borrow().playlists.get(i).and_then(|p| {
                p.uid.starts_with("vk_").then(|| Pin {
                    title: p.title.clone(),
                    subtitle: "Плейлист VK".into(),
                    cover: p.covers.first().cloned(),
                    round: false,
                    target: format!("vk:playlist:{}:{}", p.uid, p.kind),
                })
            })
        } else {
            self.st.borrow().cards.get(block).and_then(|cs| cs.get(i)).and_then(|c| {
                c.target.starts_with("playlist:vk_").then(|| Pin {
                    title: c.title.clone(),
                    subtitle: "Плейлист VK".into(),
                    cover: c.covers.first().cloned(),
                    round: false,
                    target: format!("vk:{}", c.target),
                })
            })
        };
        let Some(item) = maybe else { return };
        let target = item.target.clone();
        let pin = !self.is_pinned(&target);
        {
            let mut st = self.st.borrow_mut();
            if pin {
                st.cfg.vk_pins.push(item);
            } else {
                st.cfg.vk_pins.retain(|p| p.target != target);
            }
            st.cfg.save();
        }
        if self.list_target().as_deref() == Some(target.as_str()) {
            self.ui().global::<App>().set_pinned(pin);
        }
        self.sync_pins();
    }

    fn open_card_menu(self: &Rc<Self>, block: &str, i: usize, x: f32, y: f32) {
        let target = if block == "collection-playlists" {
            self.st.borrow().playlists.get(i).and_then(|p| {
                p.uid.starts_with("vk_").then(|| format!("vk:playlist:{}:{}", p.uid, p.kind))
            })
        } else {
            self.st.borrow().cards.get(block).and_then(|cs| cs.get(i)).and_then(|c| {
                c.target.starts_with("playlist:vk_").then(|| format!("vk:{}", c.target))
            })
        };
        let Some(target) = target else { return };
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let pinned = self.is_pinned(&target);
        let item = self.menu_entry(
            &format!("vkpin:{block}:{i}"),
            if pinned { "Открепить" } else { "Закрепить" },
            if pinned { icons.get_m_unpin() } else { icons.get_m_pin() },
            false,
        );
        self.show_menu(vec![item], x, y, true);
    }

    /// Свой открытый плейлист: (uid, kind, название).
    fn own_playlist(&self) -> Option<(String, String, String)> {
        let data = self.list()?;
        let Data::List(l) = &*data else { return None };
        let p = l.playlist.as_ref()?;
        (p.uid == self.st.borrow().uid).then(|| (p.uid.clone(), p.kind.clone(), p.title.clone()))
    }

    /// После правки на сервере: перечитать плейлист, список плейлистов и коллекцию.
    fn refresh_playlist(net: &Net, uid: &str, kind: &str) {
        net.refresh(&format!("playlist:{uid}:{kind}"));
        net.refresh("playlists");
        net.refresh("collection");
    }

    /// `field` — `name` или `description`.
    fn list_save(self: &Rc<Self>, field: &'static str, text: String) {
        let Some((uid, kind, _)) = self.own_playlist() else { return };
        let Some(net) = self.st.borrow().net.clone() else { return };
        let ui = self.ui();
        let app = ui.global::<App>();
        let text = text.trim().to_string();
        if field == "name" {
            if text.is_empty() || text == app.get_list_title().as_str() {
                return;
            }
            app.set_list_title(text.clone().into());
            let target = format!("playlist:{uid}:{kind}");
            let mut pins = self.st.borrow().pins.clone();
            if let Some(p) = pins.iter_mut().find(|p| p.target == target) {
                p.title = text.clone();
                self.set_pins(pins);
            }
        } else {
            if text == app.get_list_desc_raw().as_str() {
                return;
            }
            app.set_list_desc_raw(text.clone().into());
            let shown = if text.is_empty() { format!("{} ...", crate::i18n::tr("Добавить описание")) } else { text.clone() };
            app.set_list_desc(shown.into());
        }
        std::thread::spawn(move || {
            match net.api.set_playlist_field(&uid, &kind, field, &text) {
                Ok(()) => {}
                Err(e) => {
                    let what = if field == "name" { "Не удалось изменить название плейлиста" } else { "Не удалось изменить описание плейлиста" };
                    net.say(format!("{}: {e}", crate::i18n::tr(what)));
                }
            }
            Self::refresh_playlist(&net, &uid, &kind);
            Self::reload_pins(&net);
        });
    }

    fn reload_pins(net: &Net) {
        if let Ok(p) = net.api.pins() {
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    c.st.borrow_mut().ym_pins = p;
                    c.sync_pins();
                })
            });
        }
    }

    fn list_change_cover(self: &Rc<Self>) {
        let Some((uid, kind, _)) = self.own_playlist() else { return };
        let Some(net) = self.st.borrow().net.clone() else { return };
        let ui = self.ui();
        let Some(path) = sys::pick_image(ui.window(), &crate::i18n::tr("Изменить обложку")) else { return };
        std::thread::spawn(move || {
            let res = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| {
                // Ограничение оригинала: файл до 20 МБ.
                if bytes.len() > 20_000_000 {
                    return Err("файл больше 20 МБ".to_string());
                }
                net.api.upload_playlist_cover(&uid, &kind, &path, bytes)
            });
            if let Err(e) = res {
                net.say(format!("{}: {e}", crate::i18n::tr("Не удалось изменить обложку плейлиста")));
            }
            Self::refresh_playlist(&net, &uid, &kind);
            Self::reload_pins(&net);
        });
    }

    fn list_remove_track(self: &Rc<Self>, row: usize) {
        let Some((uid, kind, title)) = self.own_playlist() else { return };
        let Some(net) = self.st.borrow().net.clone() else { return };
        let Some(at) = self.st.borrow().view.get(row).copied() else { return };
        let Some(t) = self.list().and_then(|d| match &*d {
            Data::List(l) => l.tracks.get(at).cloned(),
            _ => None,
        }) else {
            return;
        };
        std::thread::spawn(move || {
            match net.api.remove_from_playlist(&uid, &kind, &t) {
                Ok(()) => net.say(format!("Трек «{}» удален из плейлиста «{title}»", t.title)),
                Err(e) => net.say(format!("{}: {e}", crate::i18n::tr("Не удалось удалить трек из плейлиста"))),
            }
            Self::refresh_playlist(&net, &uid, &kind);
        });
    }

    fn list_delete(self: &Rc<Self>) {
        let Some((uid, kind, _)) = self.own_playlist() else { return };
        let Some(net) = self.st.borrow().net.clone() else { return };
        let target = format!("playlist:{uid}:{kind}");
        if self.is_pinned(&target) {
            let p: Vec<_> = self.st.borrow().pins.iter().filter(|p| p.target != target).cloned().collect();
            self.set_pins(p);
        }
        self.go_back();
        std::thread::spawn(move || {
            if let Err(e) = net.api.delete_playlist(&uid, &kind) {
                net.say(format!("{}: {e}", crate::i18n::tr("Не удалось удалить плейлист")));
            }
            net.refresh("playlists");
            net.refresh("collection");
            if let Ok(p) = net.api.pins() {
                let _ = slint::invoke_from_event_loop(move || with_ctx(|c| c.set_pins(p)));
            }
        });
    }

    fn list_like(self: &Rc<Self>) {
        let Some(data) = self.list() else { return };
        let Data::List(l) = &*data else { return };
        if let Some(p) = &l.playlist {
            let key = format!("playlist:{}:{}", p.uid, p.kind);
            self.toggle_playlist_like(&key, &l.title);
            return;
        }
        let Some(a) = &l.album else { return };
        self.toggle_album_like(&a.id, &a.kind, &l.title, a.cover.as_deref());
    }

    /// Тост подписки на подкаст, книгу или сказку, как BaseNotificationLike: «Подкаст {название}
    /// добавлен в Коллекцию»; название ведёт на страницу, «Коллекцию» — в коллекцию.
    fn subscribe_toast(self: &Rc<Self>, kind: &str, title: &str, id: &str, cover: Option<&str>, liked: bool) {
        let (pre, mid) = match (kind, liked) {
            ("audiobook", true) => ("Аудиокнига", "добавлена в"),
            ("audiobook", false) => ("Аудиокнига", "удалена из"),
            ("fairy-tale", true) => ("Сказка", "добавлена в"),
            ("fairy-tale", false) => ("Сказка", "удалена из"),
            (_, true) => ("Подкаст", "добавлен в"),
            (_, false) => ("Подкаст", "удален из"),
        };
        self.toast(pre);
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_toast_title(title.into());
        app.set_toast_mid(crate::i18n::tr(mid).into());
        app.set_toast_link(crate::i18n::tr(if liked { "Коллекцию" } else { "Коллекции" }).into());
        app.set_toast_target(format!("album:{id}").into());
        app.set_toast_cover(Image::default());
        app.set_toast_has_cover(true);
        let size = self.size_for(40.0);
        if let Some(url) = cover.map(|c| crate::api::pic(c, size)) {
            let w = self.ui.clone();
            self.images.get(&url, size, move |img| {
                if let Some(ui) = w.upgrade() {
                    ui.global::<App>().set_toast_cover(img.clone());
                }
            });
        }
    }

    /// Ссылка на открытый список или код для вставки на сайт.
    fn list_link(&self, html: bool) -> Option<String> {
        let data = self.list()?;
        let Data::List(l) = &*data else { return None };
        let uid = self.st.borrow().uid.clone();
        let (page, frame) = match (&l.playlist, &l.album) {
            (Some(p), _) => {
                let owner = if p.login.is_empty() { &p.uid } else { &p.login };
                (format!("users/{owner}/playlists/{}", p.kind), format!("playlist/{owner}/{}", p.kind))
            }
            (_, Some(a)) => (format!("album/{}", a.id), format!("album/{}", a.id)),
            _ => (format!("users/{uid}/playlists/3"), format!("playlist/{uid}/3")),
        };
        let url = format!("https://music.yandex.ru/{page}");
        Some(if html { iframe_code(&frame, 614, 450, &format!("<a href=\"{url}\">{}</a>", l.title)) } else { url })
    }

    fn open_artist_menu(self: &Rc<Self>, x: f32, y: f32) {
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let disliked = self.current_artist().is_some_and(|(id, _)| self.st.borrow().disliked_artists.as_ref().is_some_and(|d| d.contains(&id)));
        let items = vec![
            self.menu_entry("artist-vibe", "Моя волна по исполнителю", icons.get_m_vibe(), false),
            if disliked {
                self.menu_entry("artist-dislike", "Убрать из «Не нравится»", icons.get_m_disliked(), false)
            } else {
                self.menu_entry("artist-dislike", "Не нравится", icons.get_m_dislike(), false)
            },
            self.menu_entry("artist-share", "Поделиться", icons.get_m_share(), false),
        ];
        self.show_menu(items, x, y, false);
    }

    fn load_disliked_artists(self: &Rc<Self>) {
        if self.st.borrow().disliked_artists.is_some() {
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let uid = self.st.borrow().uid.clone();
        std::thread::spawn(move || {
            let Ok(list) = net.api.disliked_artists(&uid) else { return };
            let ids = list.into_iter().map(|a| a.id).collect();
            let _ = slint::invoke_from_event_loop(move || with_ctx(|c| c.st.borrow_mut().disliked_artists = Some(ids)));
        });
    }

    fn toggle_artist_dislike(self: &Rc<Self>, id: String, name: String) {
        let disliked = {
            let mut st = self.st.borrow_mut();
            let set = st.disliked_artists.get_or_insert_default();
            let disliked = !set.remove(&id);
            if disliked {
                set.insert(id.clone());
            }
            disliked
        };
        if disliked && self.st.borrow_mut().liked_artists.remove(&id) {
            self.ui().global::<App>().set_ar_liked(false);
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let uid = self.st.borrow().uid.clone();
        std::thread::spawn(move || match net.api.dislike_artist(&uid, &id, !disliked) {
            Ok(()) if disliked => net.say(format!("{name}: не нравится")),
            Ok(()) => net.say(format!("{name} убран из «Не нравится»")),
            Err(e) => net.say(format!("Не удалось сохранить: {e}")),
        });
    }

    fn show_menu(&self, items: Vec<MenuEntry>, x: f32, y: f32, below: bool) {
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_menu_themed(app.get_page() != Page::Wave && !app.get_fullscreen());
        app.set_menu_below(below);
        app.set_menu_items(ModelRc::from(Rc::new(VecModel::from(items))));
        app.set_menu_x(x);
        app.set_menu_y(y);
        app.set_submenu_open(-1);
        app.set_menu_open(true);
    }

    fn load_menu_playlists(self: &Rc<Self>) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        let uid = self.st.borrow().uid.clone();
        if let Some(Ok(data)) = net.get("playlists") {
            if let Data::Playlists(pls) = &*data {
                let own: Vec<Playlist> = pls.iter().filter(|p| p.uid == uid).cloned().collect();
                let names: Vec<SharedString> = own.iter().map(|p| SharedString::from(p.title.as_str())).collect();
                let ui = self.ui();
                let app = ui.global::<App>();
                app.set_menu_playlist_has(ModelRc::from(Rc::new(VecModel::from(vec![false; own.len()]))));
                app.set_menu_playlists(ModelRc::from(Rc::new(VecModel::from(names))));
                let kinds: Vec<String> = own.iter().map(|p| p.kind.clone()).collect();
                self.st.borrow_mut().menu_playlists = own;
                if let Some(t) = self.st.borrow().menu_track.clone() {
                    Self::mark_menu_playlists(net, uid, kinds, t.id);
                }
            }
        }
    }

    /// Галочки у плейлистов, где трек уже есть.
    fn mark_menu_playlists(net: Net, uid: String, kinds: Vec<String>, track_id: String) {
        std::thread::spawn(move || {
            let has = match net.api.playlists_with_track(&uid, &kinds, &track_id) {
                Ok(has) => has,
                Err(e) => return log(format!("плейлисты с треком {track_id}: {e}")),
            };
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    let st = c.st.borrow();
                    if st.menu_track.as_ref().is_none_or(|t| t.id != track_id) {
                        return;
                    }
                    let marks: Vec<bool> = st.menu_playlists.iter().map(|p| has.contains(&p.kind)).collect();
                    c.ui().global::<App>().set_menu_playlist_has(ModelRc::from(Rc::new(VecModel::from(marks))));
                });
            });
        });
    }

    fn menu_action(self: &Rc<Self>, id: &str) {
        if let Some(action) = id.strip_prefix("playlist-card-") {
            self.playlist_card_menu_action(action);
            return;
        }
        if matches!(id, "label-sort-popular" | "label-sort-date") {
            let ui = self.ui();
            let app = ui.global::<App>();
            let by_popularity = id == "label-sort-popular";
            if app.get_page() == Page::Grid && app.get_grid_label_sortable()
                && app.get_grid_label_popular() != by_popularity {
                app.set_grid_label_popular(by_popularity);
                self.refresh_grid();
            }
            return;
        }
        if let Some(rest) = id.strip_prefix("vkpin:") {
            if let Some((block, idx)) = rest.rsplit_once(':') {
                if let Ok(i) = idx.parse::<usize>() {
                    self.toggle_vk_card_pin(block, i);
                }
            }
            return;
        }
        if let Some(target) = id.strip_prefix("unpin:") {
            if self.is_pinned(target) { self.toggle_pin(target.to_owned()); }
            return;
        }
        if let Some(rest) = id.strip_prefix("artist-") {
            let Some((aid, name)) = self.current_artist() else { return };
            match rest {
                "vibe" => {
                    self.player.send(Cmd::Wave(Source::Seed { station: format!("artist:{aid}"), header: "Моя волна по исполнителю".into(), title: name }));
                    self.start();
                }
                "dislike" => self.toggle_artist_dislike(aid, name),
                "share" => {
                    sys::copy_text(&format!("https://music.yandex.ru/artist/{aid}"));
                    self.toast("Ссылка скопирована");
                }
                _ => {}
            }
            return;
        }
        if let Some(rest) = id.strip_prefix("list-") {
            match rest {
                "pin" => {
                    if let Some(t) = self.list_target() {
                        self.toggle_pin(t);
                    }
                }
                "like" => self.list_like(),
                "trailer" => self.ui().global::<App>().invoke_list_trailer(),
                "download" => self.ui().global::<App>().invoke_list_download(),
                "download-stop" => {
                    if let Some(stop) = self.st.borrow().download_stop() {
                        stop.store(true, Ordering::Relaxed);
                    }
                }
                "vibe" => {
                    let Some(data) = self.list() else { return };
                    let Data::List(l) = &*data else { return };
                    let (station, header) = match (&l.playlist, &l.album) {
                        (Some(p), _) => (format!("playlist:{}_{}", p.uid, p.kind), "Моя волна по плейлисту"),
                        (_, Some(a)) => (format!("album:{}", a.id), "Моя волна по альбому"),
                        _ => return,
                    };
                    self.player.send(Cmd::Wave(Source::Seed { station, header: header.into(), title: l.title.clone() }));
                    self.start();
                }
                "rename" => self.ui().global::<App>().set_list_edit_request(1),
                "describe" => self.ui().global::<App>().set_list_edit_request(2),
                "cover" => self.list_change_cover(),
                "delete" => self.list_delete(),
                "share-link" | "share-html" => {
                    if let Some(s) = self.list_link(rest == "share-html") {
                        sys::copy_text(&s);
                        self.toast(if rest == "share-html" { "HTML-код скопирован" } else { "Ссылка скопирована" });
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(t) = self.st.borrow().menu_track.clone() else { return };
        let net = self.st.borrow().net.clone();
        match id {
            "like" => self.like(t),
            "trailer" => self.play_trailer(format!("tracks/{}", t.id)),
            "vibe" => {
                self.player.send(Cmd::Wave(Source::Seed { station: format!("track:{}", t.id), header: "Моя волна по треку".into(), title: t.title.clone() }));
                self.start();
            }
            "download" => {
                let Some(net) = net else { return };
                let api = net.api.clone();
                let dir = music_dir(&self.st.borrow().cfg);
                let flac = self.st.borrow().cfg.download_flac;
                self.toast(format!("Скачиваем «{}»", t.title));
                std::thread::spawn(move || {
                    let res = save_track(&api, &dir, &t, Naming::Plain, flac, &AtomicBool::new(false));
                    net.say(match res {
                        Ok(p) => format!("Сохранено: {}", p.display()),
                        Err(e) => format!("Не удалось скачать: {e}"),
                    });
                });
            }
            "next" => {
                self.player.send(Cmd::Enqueue { track: t, next: true });
                self.toast("Трек будет следующим");
            }
            "last" => {
                self.player.send(Cmd::Enqueue { track: t, next: false });
                self.toast("Трек добавлен в конец очереди");
            }
            "dislike" => self.dislike(),
            "lyrics" => self.open_fullscreen(2),
            "share-link" => {
                sys::copy_text(&track_link(&t));
                self.toast("Ссылка скопирована");
            }
            "share-html" => {
                let frame = match &t.album_id {
                    Some(a) => format!("album/{a}/track/{}", t.id),
                    None => format!("track/{}", t.id),
                };
                let mut msg = format!("<a href=\"{}\">{}</a>", track_link(&t), t.title);
                if let Some(a) = t.artist_list.first() {
                    msg += &format!(" — <a href=\"https://music.yandex.ru/artist/{}\">{}</a>", a.id, a.name);
                }
                sys::copy_text(&iframe_code(&frame, 614, 244, &msg));
                self.toast("HTML-код скопирован");
            }
            "album" => {
                if let Some(a) = &t.album_id {
                    self.ui().global::<App>().set_fullscreen(false);
                    self.navigate(Page::List, Some(format!("album:{a}")), true);
                }
            }
            "artist" => {
                if let Some(a) = t.artist_list.first() {
                    self.ui().global::<App>().set_fullscreen(false);
                    self.navigate(Page::Artist, Some(format!("artist:{}", a.id)), true);
                }
            }
            "info" => self.open_track_about(t),
            "complain" => sys::open_url("https://yandex.ru/support/music/"),
            _ => {}
        }
    }

    fn menu_playlist(self: &Rc<Self>, i: usize) {
        let (t, pl, net) = {
            let st = self.st.borrow();
            (st.menu_track.clone(), st.menu_playlists.get(i).cloned(), st.net.clone())
        };
        let (Some(pl), Some(net)) = (pl, net) else { return };
        if let Some(t) = t {
            let has = self.ui().global::<App>().get_menu_playlist_has().row_data(i).unwrap_or(false);
            if !has {
                let title = t.title.clone();
                net.add_to_playlist(&pl, vec![t], title);
                return;
            }
            // Как у оригинала: повторный выбор плейлиста убирает из него трек.
            let t = t.detached();
            std::thread::spawn(move || {
                match net.api.remove_from_playlist(&pl.uid, &pl.kind, &t) {
                    Ok(()) => net.say(format!("Трек «{}» удален из плейлиста «{}»", t.title, pl.title)),
                    Err(e) => net.say(format!("{}: {e}", crate::i18n::tr("Не удалось удалить трек из плейлиста"))),
                }
                Self::refresh_playlist(&net, &pl.uid, &pl.kind);
            });
            return;
        }
        // Меню открыто у альбома или плейлиста — добавляем все его треки.
        let Some(data) = self.list() else { return };
        let Data::List(l) = &*data else { return };
        if !l.tracks.is_empty() {
            net.add_to_playlist(&pl, l.tracks.clone(), l.title.clone());
        }
    }

    // ---------- полноэкранный плеер ----------

    fn open_fullscreen(self: &Rc<Self>, mode: i32) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if self.player.state().track.is_none() {
            return;
        }
        app.set_fs_mode(mode);
        app.set_fullscreen(true);
        app.set_menu_open(false);
        app.set_eq_open(false);
        app.set_audio_info_open(false);
        self.load_cover_big();
        self.sync_lyrics();
    }

    fn load_cover_big(self: &Rc<Self>) {
        let Some(t) = self.player.state().track else { return };
        let size = self.size_for(400.0);
        let Some(url) = crate::covers::track_url(&t, size) else { return };
        let w = self.ui.clone();
        let id = t.id.clone();
        self.images.get(&url, size, move |img| {
            with_ctx(|c| {
                if c.st.borrow().track_id.as_deref() == Some(id.as_str()) {
                    if let Some(ui) = w.upgrade() {
                        ui.global::<App>().set_cover_big(img.clone());
                    }
                }
            })
        });
    }

    /// Текст песни грузится, только когда его показывают.
    fn sync_lyrics(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if !app.get_fullscreen() || app.get_fs_mode() != 2 {
            return;
        }
        let Some(t) = self.player.state().track else { return };
        let Some(net) = self.st.borrow().net.clone() else { return };
        let key = if crate::vk_api::is_vk_track(&t.id) { format!("vk:lyrics:{}", t.id) } else { format!("lyrics:{}", t.id) };
        match net.get(&key) {
            None => app.set_lyrics_loading(true),
            Some(res) => {
                app.set_lyrics_loading(false);
                if self.st.borrow().lyrics_for.as_deref() == Some(key.as_str()) {
                    return;
                }
                self.st.borrow_mut().lyrics_for = Some(key);
                let (lines, writers, source, synced) = match res.as_deref() {
                    Ok(Data::Lyrics(l)) if !l.synced.is_empty() => (l.synced.clone(), l.writers.clone(), l.source.clone(), true),
                    Ok(Data::Lyrics(l)) => (
                        l.text.iter().map(|s| crate::api::SyncLine { from: -1.0, to: None, text: s.clone() }).collect(),
                        l.writers.clone(),
                        l.source.clone(),
                        false,
                    ),
                    _ => (Vec::new(), String::new(), String::new(), false),
                };
                app.set_lyrics_writers(writers.into());
                app.set_lyrics_source(source.into());
                app.set_lyrics(ModelRc::from(Rc::new(VecModel::from(
                    lines.iter().map(|l| LyricLine { text: l.text.clone().into(), time: l.from }).collect::<Vec<_>>(),
                ))));
                {
                    let mut st = self.st.borrow_mut();
                    st.lyrics = lines;
                    st.lyrics_static = !synced;
                    st.lyric_target = -1;
                }
                app.set_lyrics_scrolled(!synced);
                app.set_lyrics_epoch(app.get_lyrics_epoch() + 1);
                self.update_lyric_current(self.player.state().position);
            }
        }
    }

    fn reset_lyrics(&self) {
        let net = {
            let mut st = self.st.borrow_mut();
            st.lyrics_for = None;
            st.lyrics.clear();
            st.lyrics_static = false;
            st.lyric_target = -1;
            st.lyrics_wheel_timer = None;
            st.net.clone()
        };
        if let Some(net) = net {
            net.remove_lyrics_except(None);
        }
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_lyrics(ModelRc::default());
        app.set_lyric_current(-1);
        app.set_lyric_target(-1);
        app.set_lyrics_scrolled(false);
        app.set_lyrics_epoch(app.get_lyrics_epoch() + 1);
    }

    /// Стадия и текущая строка, как у SyncLyricsScroller: до первой строки — точки,
    /// за 3 с до неё — отсчёт, после конца последней — финал.
    fn update_lyric_current(&self, pos: f32) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let mut st = self.st.borrow_mut();
        if st.lyrics_static || st.lyrics.is_empty() {
            app.set_lyric_state(2);
            app.set_lyric_current(-1);
            return;
        }
        let start = st.lyrics[0].from;
        let end = st.lyrics.last().and_then(|l| l.to);
        let state = if start >= 3.0 && start - pos > 0.0 && start - pos <= 3.0 {
            1
        } else if start > 0.0 && start > pos {
            0
        } else if end.is_some_and(|e| pos > e) {
            3
        } else {
            2
        };
        let active = if (start > 0.0 && pos < start) || end.is_some_and(|e| pos > e) {
            None
        } else {
            st.lyrics.iter().position(|l| pos >= l.from && l.to.is_none_or(|to| to >= pos))
        };
        if let Some(i) = active {
            st.lyric_target = i as i32;
        }
        if state != 2 {
            st.lyric_target = -1;
        }
        let counter = if state == 1 { (start - pos).ceil() as i32 } else { 0 };
        let cur = active.map(|i| i as i32).unwrap_or(-1);
        if app.get_lyric_state() != state {
            app.set_lyric_state(state);
        }
        if app.get_lyric_counter() != counter {
            app.set_lyric_counter(counter);
        }
        if app.get_lyric_current() != cur {
            app.set_lyric_current(cur);
        }
        if app.get_lyric_target() != st.lyric_target {
            app.set_lyric_target(st.lyric_target);
        }
    }

    /// Колесо над текстом: все строки видны и кликабельны, через 3 с без прокрутки — обратно.
    fn lyrics_wheel(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_lyrics_upper(false);
        app.set_lyrics_scrolled(true);
        if self.st.borrow().lyrics_static {
            return;
        }
        let w = self.ui.clone();
        let t = Timer::default();
        t.start(TimerMode::SingleShot, Duration::from_secs(3), move || {
            if let Some(ui) = w.upgrade() {
                ui.global::<App>().set_lyrics_scrolled(false);
            }
        });
        self.st.borrow_mut().lyrics_wheel_timer = Some(t);
    }

    /// Мышь двигалась: на 3 с видны строки выше текущей.
    fn lyrics_mouse(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if app.get_lyrics_scrolled() {
            return;
        }
        app.set_lyrics_upper(true);
        if let Some(t) = &self.st.borrow().lyrics_mouse_timer {
            t.restart();
            return;
        }
        let w = self.ui.clone();
        let t = Timer::default();
        t.start(TimerMode::SingleShot, Duration::from_secs(3), move || {
            if let Some(ui) = w.upgrade() {
                ui.global::<App>().set_lyrics_upper(false);
            }
        });
        self.st.borrow_mut().lyrics_mouse_timer = Some(t);
    }

    fn sync_queue(self: &Rc<Self>, s: &crate::player::Shared) {
        let ids: Vec<String> = s.upcoming.iter().map(|t| t.id.clone()).collect();
        if self.st.borrow().queue_ids == ids {
            return;
        }
        self.st.borrow_mut().queue_ids = ids;
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_queue(self.track_model(&s.upcoming));
        let (header, title) = match &s.source {
            Source::Wave => (String::new(), "Моя волна".to_string()),
            Source::VkMix => (String::new(), "VK Микс".to_string()),
            Source::Seed { header, title, .. } => (header.clone(), title.clone()),
            Source::List { kind, title, .. } => (
                match kind {
                    ListKind::Album => "альбом",
                    ListKind::Artist => "исполнитель",
                    _ => "плейлист",
                }
                .to_string(),
                title.clone(),
            ),
        };
        app.set_queue_header(header.into());
        app.set_queue_title(title.into());
    }

    /// Пятно и фон волны: в паузе — исходная картинка и чёрный фон, во время игры — цвета трека.
    fn sync_vibe(self: &Rc<Self>, playing: bool, color: Option<[u8; 3]>) {
        let key = (playing, if playing { color } else { None });
        if self.st.borrow().vibe_key == Some(key) && self.st.borrow().blob_src.is_some() {
            return;
        }
        let ui = self.ui();
        let app = ui.global::<App>();
        let bucket = vibe_bucket(color);
        let stops: Vec<Color> = if playing {
            bucket.4.iter().map(|c| rgb(*c)).collect()
        } else {
            vec![Color::from_rgb_u8(0, 0, 0); 16]
        };
        app.set_vibe_edge(stops[11]);
        app.set_vibe_stops(ModelRc::from(Rc::new(VecModel::from(stops))));
        let Some(src) = self.st.borrow().blob_src.clone() else {
            if std::mem::replace(&mut self.st.borrow_mut().blob_requested, true) {
                return;
            }
            let w = self.ui.clone();
            self.images.get(BLOB_URL, 400, move |img| {
                with_ctx(|c| {
                    c.st.borrow_mut().blob_src = img.to_rgba8();
                    c.st.borrow_mut().vibe_key = None;
                    if let Some(ui) = w.upgrade() {
                        ui.global::<App>().set_blob(img.clone());
                    }
                    let s = c.player.state();
                    let color = s.track.as_ref().and_then(|t| t.color);
                    c.sync_vibe(s.playing && c.st.borrow().started, color);
                })
            });
            return;
        };
        self.st.borrow_mut().vibe_key = Some(key);
        if playing {
            app.set_blob(recolor(&src, bucket.4[2]));
        } else {
            app.set_blob(Image::from_rgba8(src));
        }
    }

    // ---------- настройки звука ----------

    fn apply_eq(&self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let st = self.st.borrow();
        let c = &st.cfg;
        self.player.eq.set(c.eq_on, c.eq_preamp, &c.eq_gains);
        app.set_eq_on(c.eq_on);
        app.set_eq_preamp(c.eq_preamp);
        app.set_eq_preset(c.eq_preset.min(crate::eq::PRESETS.len() - 1) as i32);
        let existing = app.get_eq_gains();
        if existing.row_count() == c.eq_gains.len() {
            for (i, &val) in c.eq_gains.iter().enumerate() {
                if existing.row_data(i) != Some(val) {
                    existing.set_row_data(i, val);
                }
            }
        } else {
            app.set_eq_gains(ModelRc::from(Rc::new(VecModel::from(c.eq_gains.to_vec()))));
        }
        app.set_quality(c.quality as i32);
        crate::api::QUALITY.store(c.quality, std::sync::atomic::Ordering::Relaxed);
        c.save();
    }
}

impl Ctx {
    /// Где мы сейчас: страница и её ключ — для истории переходов.
    fn here(&self) -> (Page, Option<String>) {
        let st = self.st.borrow();
        let ui = self.ui();
        let app = ui.global::<App>();
        match app.get_page() {
            Page::Artist => (Page::Artist, st.artist_key.clone()),
            Page::List => (Page::List, st.list_key.clone()),
            Page::Grid => (Page::Grid, st.grid_key.clone()),
            Page::Search if app.get_search_tracks_only() => (Page::Search, Some(SEARCH_TRACK_KIND.into())),
            p => (p, None),
        }
    }

    fn go_back(self: &Rc<Self>) {
        let Some((prev, spot)) = self.st.borrow_mut().history.pop() else { return };
        let cur = (self.here(), scroll_memory::take(&self.ui().global::<App>()));
        self.st.borrow_mut().forward.push(cur);
        self.open_page(prev.0, prev.1, false, Some(spot));
    }

    fn go_forward(self: &Rc<Self>) {
        let Some((next, spot)) = self.st.borrow_mut().forward.pop() else { return };
        let cur = (self.here(), scroll_memory::take(&self.ui().global::<App>()));
        self.st.borrow_mut().history.push(cur);
        self.open_page(next.0, next.1, false, Some(spot));
    }

    /// Ушли со страницы: отдать её модели и обложки. Данные остаются в кэше сети,
    /// при возврате страница собирается заново.
    fn release_page(&self, page: Page) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let mut st = self.st.borrow_mut();
        match page {
            Page::List => {
                st.list_shown = None;
                st.view.clear();
                drop(st);
                self.tracks.set_vec(Vec::new());
                app.set_list_disks(ModelRc::default());
                app.set_list_cover(Image::default());
                app.set_list_artist_cover(Image::default());
            }
            Page::Artist => {
                st.artist_shown = None;
                drop(st);
                app.set_ar_cover(Image::default());
                app.set_ar_popular(ModelRc::default());
                for f in [App::set_ar_release, App::set_ar_studio, App::set_ar_albums, App::set_ar_playlists, App::set_ar_compilations, App::set_ar_similar] {
                    f(&app, ModelRc::default());
                }
            }
            Page::Search => {
                st.search_shown = None;
                st.results_shown = None;
                drop(st);
                for f in [App::set_search_mixes, App::set_search_missed, App::set_search_newpl, App::set_search_history, App::set_sr_artists, App::set_sr_albums, App::set_sr_playlists] {
                    f(&app, ModelRc::default());
                }
                app.set_search_chart(ModelRc::default());
                app.set_sr_tracks(ModelRc::default());
            }
            Page::Collection => {
                st.coll_shown = None;
                drop(st);
                app.set_likes_cover(Image::default());
                app.set_likes_preview(ModelRc::default());
                app.set_top_artists(ModelRc::default());
                app.set_playlists(ModelRc::default());
                app.set_albums(ModelRc::default());
            }
            Page::Trends | Page::Concerts | Page::Nonmusic => {
                drop(st);
                self.release_landing();
            }
            Page::Grid => {
                st.cards.remove("label-releases");
                st.cards.remove("label-artists");
                drop(st);
                app.set_grid_label_releases(ModelRc::default());
                app.set_grid_label_artists(ModelRc::default());
            }
            Page::Chart => {
                drop(st);
                self.release_chart();
            }
            Page::History => {
                drop(st);
                self.release_history();
            }
            Page::Artists => {
                drop(st);
                app.set_top_artists(ModelRc::default());
                app.set_my_artists(ModelRc::default());
            }
            _ => {}
        }
        self.images.trim();
        if self.lite.get() {
            sys::release_memory();
        }
    }

    fn like(self: &Rc<Self>, t: Track) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        self.player.send(Cmd::LikeTrack(t, Some(Box::new(move |track, liked, result| {
            if let Err(e) = result {
                net.say(format!("Лайк не сохранился: {e}"));
                return;
            }
            net.like_saved(track, liked);
            let (track, uid) = (track.clone(), net.uid.clone());
            let _ = slint::invoke_from_event_loop(move || with_ctx(|c| {
                if c.st.borrow().uid == uid { c.like_toast(&track, liked); }
            }));
        }))));
    }

    fn dislike(self: &Rc<Self>) {
        let net = self.st.borrow().net.clone();
        self.player.send(Cmd::Dislike(Some(Box::new(move |track, added, result| {
            let Some(net) = net.filter(|_| result.is_ok()) else { return };
            if added { net.dislike_saved(track) } else { net.forget("dislikes") }
        }))));
    }

    fn like_toast(self: &Rc<Self>, t: &Track, liked: bool) {
        let msg = if liked {
            format!("Трек «{}» добавлен в плейлист «Мне нравится»", t.title)
        } else {
            format!("Трек «{}» удален из плейлиста «Мне нравится»", t.title)
        };
        self.toast(msg);
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_toast_cover(Image::default());
        app.set_toast_has_cover(true);
        let size = self.size_for(40.0);
        if let Some(url) = crate::covers::track_url(t, size) {
            let w = self.ui.clone();
            self.images.get(&url, size, move |img| {
                if let Some(ui) = w.upgrade() {
                    ui.global::<App>().set_toast_cover(img.clone());
                }
            });
        }
    }

    /// Трек из строки списка: `block` говорит, из какого.
    fn row_track(&self, block: &str, i: usize) -> Option<Track> {
        match block {
            "list" => self.view_track(i),
            "ar-popular" => self.st.borrow().artist_tracks.get(i).cloned(),
            "chart" => self.st.borrow().chart.get(i).cloned(),
            "results" => self.st.borrow().results.get(i).cloned(),
            "history" => self.history_track(i),
            "track-card" => self.track_card_similar(i),
            "likes-preview" => {
                let data = self.collection()?;
                let Data::Collection(c) = &*data else { return None };
                c.likes_preview.get(i).cloned()
            }
            _ => self.landing_track(block, i),
        }
    }

    fn play_trailer(self: &Rc<Self>, path: String) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        let api = net.api.clone();
        std::thread::spawn(move || {
            let res = api.trailer(&path);
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| match res {
                    Ok((title, tracks)) => {
                        c.st.borrow_mut().trailer = Some(Trailer {
                            ids: tracks.iter().map(|t| t.id.clone()).collect(),
                            seeked: None,
                            start: 0.0,
                            seek_at: None,
                            done: None,
                            began: false,
                        });
                        c.player.send(Cmd::PlayList {
                            source: Source::List { kind: ListKind::Tracks, id: format!("trailer:{path}"), title },
                            tracks,
                            start: 0,
                            after: After::Wave(Source::Wave),
                        });
                        c.start();
                    }
                    Err(e) => c.toast(format!("Трейлер недоступен: {e}")),
                })
            });
        });
    }

    /// Трейлер: перемотать на середину, через 12,5 с — следующий, после последнего — пауза.
    fn sync_trailer(self: &Rc<Self>, s: &crate::player::Shared) {
        let Some((ids, seeked, start, seek_at, done, began)) =
            self.st.borrow().trailer.as_ref().map(|t| (t.ids.clone(), t.seeked.clone(), t.start, t.seek_at, t.done.clone(), t.began))
        else {
            return;
        };
        let Some(t) = &s.track else { return };
        let Some(at) = ids.iter().position(|i| *i == t.id) else {
            if began {
                self.st.borrow_mut().trailer = None;
            }
            return;
        };
        if !began {
            if let Some(tr) = self.st.borrow_mut().trailer.as_mut() {
                tr.began = true;
            }
        }
        // Позиция пошла — аудио загружено, перемотка дойдёт до плеера.
        if s.loading || s.duration <= 0.0 || s.position <= 0.0 || done.as_deref() == Some(t.id.as_str()) {
            return;
        }
        if seeked.as_deref() != Some(t.id.as_str()) {
            let from = (s.duration * 0.33).min((s.duration - TRAILER_PART - 1.0).max(0.0));
            self.player.send(Cmd::Seek(from));
            if let Some(tr) = self.st.borrow_mut().trailer.as_mut() {
                tr.seeked = Some(t.id.clone());
                tr.start = from;
                tr.seek_at = Some(Instant::now());
            }
            return;
        }
        // Перемотка не сработала (или ещё не дошла) — отсчёт от фактической позиции.
        if s.position + 3.0 < start && seek_at.is_some_and(|a| a.elapsed() > Duration::from_millis(1500)) {
            if let Some(tr) = self.st.borrow_mut().trailer.as_mut() {
                tr.start = s.position;
            }
            return;
        }
        if s.position + 3.0 < start {
            return;
        }
        if s.position >= start + TRAILER_PART {
            if let Some(tr) = self.st.borrow_mut().trailer.as_mut() {
                tr.done = Some(t.id.clone());
            }
            if at + 1 >= ids.len() {
                self.st.borrow_mut().trailer = None;
                if s.playing {
                    self.player.send(Cmd::PlayPause);
                }
            } else {
                self.player.send(Cmd::Next);
            }
        }
    }

    /// Скачать список в «Музыка/Яндекс Музыка/<папка>», по одному треку, с прогрессом.
    fn download_tracks(self: &Rc<Self>, folder: std::path::PathBuf, naming: Naming, tracks: Vec<Track>) {
        if tracks.is_empty() {
            return;
        }
        if self.st.borrow().download.is_some() {
            self.toast("Скачивание уже идёт");
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let stop = Arc::new(AtomicBool::new(false));
        let Some(list_key) = self.st.borrow().list_key.clone() else { return };
        self.st.borrow_mut().download = Some(ListDownload { list_key: ListDownload::key(&net.uid, &list_key), uid: net.uid.clone(), stop: stop.clone() });
        self.toast(format!("Скачиваем {}", tracks_word(tracks.len() as u64)));
        let api = net.api.clone();
        let dir = music_dir(&self.st.borrow().cfg).join(folder);
        let flac = self.st.borrow().cfg.download_flac;
        std::thread::spawn(move || {
            let total = tracks.len();
            let (mut ok, mut failed) = (0, 0);
            for (i, t) in tracks.iter().enumerate() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if saved_already(&dir, t, naming) {
                    ok += 1;
                    continue;
                }
                match save_track(&api, &dir, t, naming, flac, &stop) {
                    Ok(_) => ok += 1,
                    Err(_) if stop.load(Ordering::Relaxed) => break,
                    Err(e) => {
                        failed += 1;
                        log(format!("скачивание {}: {e}", t.id));
                    }
                }
                if (i + 1) % 10 == 0 && i + 1 < total {
                    net.say(format!("Скачано {} из {total}", i + 1));
                }
            }
            net.say(if stop.load(Ordering::Relaxed) {
                format!("Скачивание отменено, скачано {ok} из {total}: {}", dir.display())
            } else if failed == 0 {
                format!("Скачано {ok} из {total}: {}", dir.display())
            } else {
                format!("Скачано {ok} из {total}, не удалось {failed}: {}", dir.display())
            });
            let _ = slint::invoke_from_event_loop(|| with_ctx(|c| c.st.borrow_mut().download = None));
        });
    }
}

fn music_dir(cfg: &Config) -> std::path::PathBuf {
    if !cfg.download_dir.is_empty() {
        return cfg.download_dir.clone().into();
    }
    sys::music_dir().join("Яндекс Музыка")
}

/// Колбэки новых экранов: поиск, исполнитель, полноэкранный плеер, меню, настройки звука.
fn register_extra(app: &App) {
    app.on_open_fullscreen(|m| with_ctx(|c| c.open_fullscreen(m)));
    app.on_open_track_menu(|x, y| with_ctx(|c| c.open_track_menu(x, y)));
    app.on_open_list_menu(|x, y| with_ctx(|c| c.open_list_menu(x, y)));
    app.on_row_menu(|block, i, x, y| {
        with_ctx(|c| {
            if let Some(t) = c.row_track(&block, i.max(0) as usize) {
                c.open_menu_for(t, x, y, true);
            }
        })
    });
    app.on_list_pin(|| {
        with_ctx(|c| {
            if let Some(t) = c.list_target() {
                c.toggle_pin(t);
            }
        })
    });
    app.on_list_like(|| with_ctx(|c| c.list_like()));
    app.on_list_save_title(|t| with_ctx(|c| c.list_save("name", t.to_string())));
    app.on_list_save_desc(|t| with_ctx(|c| c.list_save("description", t.to_string())));
    app.on_list_change_cover(|| with_ctx(|c| c.list_change_cover()));
    app.on_list_remove_track(|i| with_ctx(|c| c.list_remove_track(i.max(0) as usize)));
    app.on_account_action(|id| with_ctx(|c| c.account_action(&id)));
    app.on_setting(|id| with_ctx(|c| c.setting(&id)));
    app.on_toast_open(|collection| {
        with_ctx(|c| {
            if collection {
                c.navigate(Page::Collection, None, true);
            } else {
                let target = c.ui().global::<App>().get_toast_target().to_string();
                c.navigate(Page::List, Some(target), true);
            }
        })
    });
    app.on_open_grid(|block, title| {
        with_ctx(|c| {
            if matches!(block.as_str(), "label-releases" | "label-artists") {
                let key = {
                    let st = c.st.borrow();
                    let Some(id) = st.grid_key.as_deref().and_then(|key| key.strip_prefix("label:")) else { return };
                    format!("{block}:{id}")
                };
                let label = c.ui().global::<App>().get_grid_title();
                c.st.borrow_mut().grid_titles.insert(key.clone(), format!("{title} {label}"));
                c.navigate(Page::Grid, Some(key), true);
                return;
            }
            // Полки исполнителя запоминают его id: страница должна открываться и из истории.
            let key = match c.current_artist() {
                Some((id, _)) if block.starts_with("ar-") => format!("{block}:{id}"),
                _ => block.to_string(),
            };
            c.st.borrow_mut().grid_titles.insert(key.clone(), title.to_string());
            c.navigate(Page::Grid, Some(key), true);
        })
    });
    app.on_share_label(|| {
        with_ctx(|c| {
            let url = {
                let st = c.st.borrow();
                let Some(id) = st.grid_key.as_deref().and_then(|key| key.strip_prefix("label:")) else { return };
                format!("https://music.yandex.ru/label/{id}")
            };
            sys::copy_text(&url);
            c.toast("Ссылка скопирована");
        });
    });
    app.on_open_label_sort(|x, y| {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            let by_popularity = app.get_grid_label_popular();
            let mut popular = c.menu_entry("label-sort-popular", "По популярности", Image::default(), false);
            popular.checked = by_popularity;
            let mut date = c.menu_entry("label-sort-date", "По дате выхода", Image::default(), false);
            date.checked = !by_popularity;
            c.show_menu(vec![popular, date], x, y, true);
        });
    });
    app.on_select_grid_tab(|i| {
        with_ctx(|c| {
            c.st.borrow_mut().grid_tab = i.max(0) as usize;
            c.show_grid_tab();
        })
    });
    app.on_open_cover(|what| {
        with_ctx(|c| {
            let uri = match what.as_str() {
                "artist" => c.st.borrow().artist_shown.clone().and_then(|d| match &*d {
                    Data::Artist(a) => a.cover.clone(),
                    _ => None,
                }),
                _ => c.list().and_then(|d| match &*d {
                    Data::List(l) => l.covers.first().cloned(),
                    _ => None,
                }),
            };
            let Some(uri) = uri else { return };
            let ui = c.ui();
            let app = ui.global::<App>();
            app.set_cover_view(Image::default());
            app.set_cover_open(true);
            let size = c.size_for(600.0);
            let w = c.ui.clone();
            c.images.get(&crate::api::pic(&uri, size), size, move |img| {
                if let Some(ui) = w.upgrade() {
                    ui.global::<App>().set_cover_view(img.clone());
                }
            });
        })
    });
    app.on_toggle_navbar(|| {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            let v = !app.get_nav_collapsed();
            app.set_nav_collapsed(v);
            let mut st = c.st.borrow_mut();
            st.cfg.navbar_collapsed = v;
            st.cfg.save();
        })
    });
    app.on_menu_action(|id| with_ctx(|c| c.menu_action(&id)));
    app.on_login_start(|| with_ctx(|c| c.login_start()));
    app.on_switch_source(|vk| with_ctx(|c| c.switch_source(vk)));
    app.on_vk_qr_start(|| with_ctx(|c| c.vk_qr_start()));
    app.on_vk_qr_submit_otp(|code| with_ctx(|c| c.vk_qr_submit_otp(code.to_string())));
    app.on_open_card_menu(|block, i, x, y| with_ctx(|c| c.open_card_menu(&block, i.max(0) as usize, x, y)));
    app.on_list_open_artist(|i| {
        with_ctx(|c| {
            let Some(data) = c.list() else { return };
            let Data::List(l) = &*data else { return };
            let artist = l.album.as_ref().and_then(|a| a.artist_list.get(i.max(0) as usize)).cloned();
            if let Some(a) = artist {
                c.open_artist(&a);
            }
        })
    });
    app.on_login_open(|| sys::open_url("https://ya.ru/device"));
    app.on_login_copy(|| {
        with_ctx(|c| {
            sys::copy_text(&c.ui().global::<App>().get_login_code());
            c.toast("Код скопирован");
        })
    });
    app.on_menu_playlist(|i| with_ctx(|c| c.menu_playlist(i.max(0) as usize)));
    app.on_jump_queue(|i| with_ctx(|c| c.player.send(Cmd::Jump(i.max(0) as usize))));
    app.on_open_current_album(|| {
        with_ctx(|c| {
            // Как у оригинала: страница альбома и справа карточка играющего трека (#188).
            let Some(t) = c.player.state().track else { return };
            if let Some(a) = t.album_id.clone() {
                c.ui().global::<App>().set_fullscreen(false);
                c.navigate(Page::List, Some(format!("album:{a}")), true);
                c.open_track_card(t);
            }
        })
    });
    app.on_open_current_artist(|i| {
        with_ctx(|c| {
            if let Some(a) = c.player.state().track.and_then(|t| t.artist_list.get(i.max(0) as usize).cloned()) {
                c.open_artist(&a);
            }
        })
    });
    app.on_seek_lyric(|i| {
        with_ctx(|c| {
            let t = c.st.borrow().lyrics.get(i.max(0) as usize).map(|l| l.from);
            if let Some(t) = t.filter(|t| *t >= 0.0) {
                c.player.send(Cmd::Seek(t + 0.01));
                c.st.borrow_mut().lyrics_wheel_timer = None;
                c.ui().global::<App>().set_lyrics_scrolled(false);
                c.update_lyric_current(t + 0.01);
            }
        })
    });
    app.on_lyrics_wheel(|| with_ctx(|c| c.lyrics_wheel()));
    app.on_lyrics_mouse(|| with_ctx(|c| c.lyrics_mouse()));

    app.on_search_edited(|text| {
        with_ctx(|c| {
            let text = text.to_string();
            if text.trim().is_empty() {
                c.st.borrow_mut().search_timer = None;
                c.search_now(String::new());
                return;
            }
            let t = Timer::default();
            t.start(TimerMode::SingleShot, Duration::from_millis(350), move || {
                with_ctx(|c| {
                    if c.ui().global::<App>().get_search_text().as_str() == text {
                        c.search_now(text.clone());
                    }
                });
            });
            c.st.borrow_mut().search_timer = Some(t);
        })
    });
    app.on_open_search_tracks(|| with_ctx(|c| c.navigate(Page::Search, Some(SEARCH_TRACK_KIND.into()), true)));
    app.on_open_suggest(|i| {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            if let Some(s) = app.get_search_suggest().row_data(i.max(0) as usize) {
                app.set_search_text(s.clone());
                c.search_now(s.to_string());
            }
        })
    });
    app.on_open_card(|block, i| with_ctx(|c| c.open_card(&block, i.max(0) as usize)));
    app.on_play_chart(|i| {
        with_ctx(|c| {
            let tracks = c.st.borrow().chart.clone();
            c.play_tracks(tracks, i.max(0) as usize, ListKind::Playlist, "414787002:1076", "Чарт");
        })
    });
    app.on_like_chart(|i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().chart.get(i.max(0) as usize).cloned() else { return };
            c.like(t);
        })
    });
    app.on_play_result(|i| {
        with_ctx(|c| {
            let tracks = c.st.borrow().results.clone();
            c.play_tracks(tracks, i.max(0) as usize, ListKind::Tracks, "search", "Поиск");
        })
    });
    app.on_like_result(|i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().results.get(i.max(0) as usize).cloned() else { return };
            c.like(t);
        })
    });

    app.on_artist_play(|| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            if c.ui().global::<App>().get_ar_source() {
                return c.player.send(Cmd::PlayPause);
            }
            if let Some(net) = c.st.borrow().net.clone() {
                net.play_artist(&c.player, &id, &name, None);
            }
            c.start();
        })
    });
    app.on_artist_play_track(|i| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            let Ok(i) = usize::try_from(i) else { return };
            let Some(track_id) = c.st.borrow().artist_tracks.get(i).map(|track| track.id.clone()) else { return };
            let state = c.player.state();
            if matches!(&state.source, Source::List { kind: ListKind::Artist, id: current, .. } if current == &id)
                && state.track.as_ref().is_some_and(|track| track.id == track_id) {
                return c.player.send(Cmd::PlayPause);
            }
            if let Some(net) = c.st.borrow().net.clone() {
                net.play_artist(&c.player, &id, &name, Some(track_id));
            }
            c.start();
        })
    });
    app.on_artist_like_track(|i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().artist_tracks.get(i.max(0) as usize).cloned() else { return };
            c.like(t);
        })
    });
    app.on_artist_like(|| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            let liked = !c.st.borrow().liked_artists.contains(&id);
            if liked {
                c.st.borrow_mut().liked_artists.insert(id.clone());
                if let Some(d) = c.st.borrow_mut().disliked_artists.as_mut() {
                    d.remove(&id);
                }
            } else {
                c.st.borrow_mut().liked_artists.remove(&id);
            }
            c.ui().global::<App>().set_ar_liked(liked);
            let Some(net) = c.st.borrow().net.clone() else { return };
            std::thread::spawn(move || {
                match net.api.like_entity(&net.uid, "artists", &id, !liked) {
                    Ok(()) if liked => net.say(format!("{name} в коллекции")),
                    Ok(()) => net.say(format!("{name} удалён из коллекции")),
                    Err(e) => net.say(format!("Не удалось сохранить: {e}")),
                }
            });
        })
    });
    app.on_artist_pin(|| {
        with_ctx(|c| {
            if let Some((id, _)) = c.current_artist() {
                c.toggle_pin(format!("artist:{id}"));
            }
        })
    });
    app.on_artist_familiar(|| {
        with_ctx(|c| {
            if let Some((id, _)) = c.current_artist() {
                c.navigate(Page::List, Some(format!("familiar:{id}")), true);
            }
        })
    });

    app.on_set_quality(|q| {
        with_ctx(|c| {
            c.st.borrow_mut().cfg.quality = q.clamp(0, 2) as u8;
            c.apply_eq();
        })
    });
    app.on_eq_toggle(|| {
        with_ctx(|c| {
            let on = !c.st.borrow().cfg.eq_on;
            c.st.borrow_mut().cfg.eq_on = on;
            c.apply_eq();
        })
    });
    app.on_eq_set_band(|i, v| {
        with_ctx(|c| {
            let gain = (v * 2.0).round() / 2.0;
            {
                let mut st = c.st.borrow_mut();
                let Some(g) = st.cfg.eq_gains.get_mut(i.max(0) as usize) else { return };
                if *g == gain {
                    return;
                }
                *g = gain;
                st.cfg.eq_preset = 0;
            }
            c.apply_eq();
        })
    });
    app.on_eq_set_preamp(|v| {
        with_ctx(|c| {
            let gain = (v * 20.0).round() / 20.0;
            if c.st.borrow().cfg.eq_preamp == gain {
                return;
            }
            c.st.borrow_mut().cfg.eq_preamp = gain;
            c.apply_eq();
        })
    });
    app.on_eq_select_preset(|i| {
        with_ctx(|c| {
            let i = (i.max(0) as usize).min(crate::eq::PRESETS.len() - 1);
            {
                let mut st = c.st.borrow_mut();
                st.cfg.eq_preset = i;
                if i > 0 {
                    st.cfg.eq_gains = crate::eq::PRESETS[i].1;
                    st.cfg.eq_preamp = 1.0;
                }
            }
            c.apply_eq();
        })
    });
    app.on_open_wave_settings(|| with_ctx(|c| c.open_wave_settings()));
    app.on_tune_wave(|group, option| {
        with_ctx(|c| {
            let settings = {
                let mut st = c.st.borrow_mut();
                let Some(entry) = st.wave_tune.get_mut(group.max(0) as usize) else { return };
                entry.1 = (option.max(0) as usize).min(entry.0.options.len().saturating_sub(1));
                st.wave_tune
                    .iter()
                    .filter_map(|(g, chosen, _)| g.options.get(*chosen))
                    .filter(|o| !o.any)
                    .map(|o| o.seed.clone())
                    .collect()
            };
            c.show_wave_settings();
            c.st.borrow_mut().trailer = None;
            c.player.send(Cmd::TuneWave(settings));
            c.start();
        })
    });
    app.on_reset_wave(|| {
        with_ctx(|c| {
            c.st.borrow_mut().trailer = None;
            if c.ui().global::<App>().get_vk_mode() {
                c.vk_play_mix();
            } else {
                c.player.send(Cmd::Wave(Source::Wave));
                c.start();
            }
        })
    });
    app.on_row_open_track(|block, i| {
        with_ctx(|c| {
            if let Some(t) = c.row_track(&block, i.max(0) as usize) {
                c.open_track_card(t);
            }
        })
    });
    app.on_track_card_action(|action| with_ctx(|c| c.track_card_action(&action)));
    app.on_track_card_row(|i, like| with_ctx(|c| c.track_card_row(i.max(0) as usize, like)));
    app.on_track_card_menu(|x, y| {
        with_ctx(|c| {
            if let Some(t) = c.track_card_track() {
                c.open_menu_for(t, x, y, true);
            }
        })
    });
    app.on_row_open_album(|block, i| {
        with_ctx(|c| {
            let Some(t) = c.row_track(&block, i.max(0) as usize) else { return };
            if let Some(a) = t.album_id {
                c.navigate(Page::List, Some(format!("album:{a}")), true);
            }
        })
    });
    app.on_row_open_artist(|block, i, j| {
        with_ctx(|c| {
            let Some(t) = c.row_track(&block, i.max(0) as usize) else { return };
            if let Some(a) = t.artist_list.get(j.max(0) as usize) {
                c.open_artist(a);
            }
        })
    });
    app.on_list_trailer(|| {
        with_ctx(|c| {
            let Some(data) = c.list() else { return };
            let Data::List(l) = &*data else { return };
            let path = match (&l.playlist, &l.album) {
                (Some(p), _) => format!("users/{}/playlists/{}", p.uid, p.kind),
                (_, Some(a)) => format!("albums/{}", a.id),
                _ => return,
            };
            c.play_trailer(path);
        })
    });
    app.on_artist_trailer(|| {
        with_ctx(|c| {
            if let Some((id, _)) = c.current_artist() {
                c.play_trailer(format!("artists/{id}"));
            }
        })
    });
    app.on_list_download(|| {
        with_ctx(|c| {
            let Some(data) = c.list() else { return };
            let Data::List(l) = &*data else { return };
            let (folder, naming) = list_dir(l.album.as_ref().map(|a| a.artists.as_str()), &l.title);
            c.download_tracks(folder, naming, l.tracks.clone());
        })
    });
    app.set_eq_presets(ModelRc::from(Rc::new(VecModel::from(
        crate::eq::PRESETS.iter().map(|p| SharedString::from(p.0)).collect::<Vec<_>>(),
    ))));
    with_ctx(|c| c.apply_eq());
}

#[cfg(test)]
#[test]
fn download_cancellation_belongs_to_the_selected_list() {
    let job = ListDownload { uid: "10".into(), list_key: "playlist:10:7".into(), stop: Arc::default() };
    // У плейлистов разных владельцев могут совпадать и название, и номер.
    assert!(job.stop_for("10", Some("playlist:20:7")).is_none());
    assert!(job.stop_for("10", Some("album:7")).is_none());
    assert!(job.stop_for("10", None).is_none());
    job.stop_for("10", Some("playlist:10:7")).unwrap().store(true, Ordering::Relaxed);
    assert!(job.stop.load(Ordering::Relaxed));

    // У «Мне нравится» ключ страницы одинаков для всех аккаунтов.
    let likes = ListDownload { list_key: ListDownload::key("10", "likes"), ..job };
    assert!(likes.stop_for("10", Some("playlist:10:3")).is_some());
    assert!(likes.stop_for("20", Some("likes")).is_none());
    assert!(likes.stop_for("10", Some("likes")).is_some());
}

#[cfg(test)]
#[test]
fn vk_logo_svg_loads() {
    let img = slint::Image::load_from_svg_data(VK_LOGO_MARK_SVG.as_bytes()).expect("valid VK SVG");
    assert_eq!((img.size().width, img.size().height), (48, 48));
    let mix = slint::Image::load_from_svg_data(NAV_VK_MIX_SVG.as_bytes()).expect("valid VK Mix SVG");
    assert_eq!((mix.size().width, mix.size().height), (24, 24));
}

#[cfg(test)]
#[test]
fn collection_header_distinguishes_its_playback_queue() {
    let mut list = ListData {
        kind: ListKind::Tracks, title: String::new(), covers: Vec::new(), tracks: Vec::new(),
        playlist: None, album: None, artist: None,
    };
    let dislikes = Ctx::list_id(&list, "dislikes");
    let episodes = Ctx::list_id(&list, "new-episodes");
    list.kind = ListKind::Likes;
    let likes = Ctx::list_id(&list, "likes");
    assert_ne!(dislikes, episodes);
    assert_ne!(dislikes, likes);
    assert_ne!(episodes, likes);
}
