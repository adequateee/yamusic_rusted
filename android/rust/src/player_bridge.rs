//! Мост плеера, очереди, аудиовыхода и фонового сервиса (Веха 2).

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::Duration;

use yamusic_core::api::{self, links, Api, Lyrics, Track};
use yamusic_core::audio::analyze::TrackAnalysis;
use yamusic_core::audio::eq::EqParams;
use yamusic_core::audio::meter::AudioMeter;
use yamusic_core::config::{self, Config};
use yamusic_core::data::{covers, images};
use yamusic_core::player::{After, Cmd, ListKind, MixWaveCfg, Player, Repeat, Source, Status};
use yamusic_core::vk_api::{self, VkApi};

use crate::auth_bridge::BridgeError;

const DEFAULT_COVER_PX: u32 = 600;
const TRACK_COVER_PX: u32 = 400;
const TRACK_CACHE_MAX: usize = 4000;
const MAX_COVER_BYTES: usize = 10 * 1024 * 1024;
const REFRESH_MARGIN_SECS: u64 = 7 * 86_400;
const OBS_DEBOUNCE: Duration = Duration::from_millis(50);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(15);
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(15);

static PLAYER: OnceLock<Player> = OnceLock::new();
static NOTIFY_TX: OnceLock<Sender<()>> = OnceLock::new();
static OBSERVER: OnceLock<Mutex<Option<Arc<dyn PlayerObserver>>>> = OnceLock::new();
static COVER_API: OnceLock<Api> = OnceLock::new();
static COVER_LOADER: OnceLock<images::Loader> = OnceLock::new();
static LOOKUP_WAITERS: OnceLock<Mutex<HashMap<String, Vec<Sender<()>>>>> = OnceLock::new();
static TRACK_CACHE: OnceLock<Mutex<HashMap<String, Track>>> = OnceLock::new();
static YANDEX_API: OnceLock<RwLock<Option<Api>>> = OnceLock::new();
static VK_API: OnceLock<RwLock<Option<VkApi>>> = OnceLock::new();
static YANDEX_UID: OnceLock<RwLock<String>> = OnceLock::new();
static REMOTE_CONTROLLER: OnceLock<Mutex<Option<api::ynison::RemoteController>>> = OnceLock::new();
static REMOTE_OBSERVER: OnceLock<Mutex<Option<Arc<dyn RemoteObserver>>>> = OnceLock::new();
static REMOTE_LAST: OnceLock<Mutex<api::ynison::RemoteSnapshot>> = OnceLock::new();
static REMOTE_FETCHING: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();

fn remote_controller_slot() -> &'static Mutex<Option<api::ynison::RemoteController>> {
    REMOTE_CONTROLLER.get_or_init(|| Mutex::new(None))
}

fn remote_observer_slot() -> &'static Mutex<Option<Arc<dyn RemoteObserver>>> {
    REMOTE_OBSERVER.get_or_init(|| Mutex::new(None))
}

fn remote_last_slot() -> &'static Mutex<api::ynison::RemoteSnapshot> {
    REMOTE_LAST.get_or_init(|| Mutex::new(api::ynison::RemoteSnapshot::default()))
}

fn remote_fetching_slot() -> &'static Mutex<std::collections::HashSet<String>> {
    REMOTE_FETCHING.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

fn observer_slot() -> &'static Mutex<Option<Arc<dyn PlayerObserver>>> {
    OBSERVER.get_or_init(|| Mutex::new(None))
}

fn track_cache() -> &'static Mutex<HashMap<String, Track>> {
    TRACK_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn yandex_api_slot() -> &'static RwLock<Option<Api>> {
    YANDEX_API.get_or_init(|| RwLock::new(None))
}

fn vk_api_slot() -> &'static RwLock<Option<VkApi>> {
    VK_API.get_or_init(|| RwLock::new(None))
}

fn yandex_uid_slot() -> &'static RwLock<String> {
    YANDEX_UID.get_or_init(|| RwLock::new(String::new()))
}

pub(crate) fn set_yandex_api(api: Option<Api>) {
    covers::set_yandex_api(api.clone());
    *yandex_api_slot().write().unwrap_or_else(|e| e.into_inner()) = api;
}

pub(crate) fn set_vk_api(vk: Option<VkApi>) {
    *vk_api_slot().write().unwrap_or_else(|e| e.into_inner()) = vk;
}

pub(crate) fn set_yandex_uid(uid: String) {
    *yandex_uid_slot().write().unwrap_or_else(|e| e.into_inner()) = uid;
}

pub(crate) fn yandex_api() -> Option<Api> {
    if let Some(api) = yandex_api_slot()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return Some(api);
    }
    let cfg = Config::load();
    let tok = cfg.token.as_deref().map(str::trim).filter(|t| !t.is_empty())?;
    let api = Api::new(tok);
    set_yandex_api(Some(api.clone()));
    Some(api)
}

pub(crate) fn vk_api() -> Option<VkApi> {
    if let Some(vk) = vk_api_slot()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return Some(vk);
    }
    let cfg = Config::load();
    let vk_tok = cfg
        .vk_token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())?;
    let vk = VkApi::new(
        vk_tok,
        &cfg.vk_client,
        cfg.vk_user_id.as_deref().unwrap_or(""),
    );
    set_vk_api(Some(vk.clone()));
    Some(vk)
}

pub(crate) fn yandex_uid() -> String {
    let cached = yandex_uid_slot()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if !cached.is_empty() {
        return cached;
    }
    if let Some(p) = PLAYER.get() {
        let uid = p.state().uid;
        if !uid.is_empty() {
            set_yandex_uid(uid.clone());
            return uid;
        }
    }
    String::new()
}

pub(crate) fn remember_tracks(tracks: &[Track]) {
    if tracks.is_empty() {
        return;
    }
    let mut cache = track_cache().lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() > TRACK_CACHE_MAX {
        cache.clear();
    }
    for t in tracks {
        cache.insert(t.id.clone(), t.clone());
    }
}

fn cached_track(track_id: &str) -> Option<Track> {
    track_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(track_id)
        .cloned()
}

pub(crate) fn find_track(track_id: &str) -> Option<Track> {
    cached_track(track_id).or_else(|| {
        PLAYER
            .get()
            .and_then(|p| p.state().track)
            .filter(|t| t.id == track_id)
    })
}

pub(crate) fn color_to_rgb(c: Option<[u8; 3]>) -> Option<u32> {
    c.map(|[r, g, b]| ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
}

fn cover_api() -> &'static Api {
    COVER_API.get_or_init(|| Api::new(""))
}

fn lookup_waiters() -> &'static Mutex<HashMap<String, Vec<Sender<()>>>> {
    LOOKUP_WAITERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cover_loader() -> &'static images::Loader {
    COVER_LOADER.get_or_init(|| {
        images::Loader::new(|key, _img| {
            let waiters = {
                let mut map = lookup_waiters().lock().unwrap_or_else(|e| e.into_inner());
                map.remove(&key)
            };
            if let Some(waiters) = waiters {
                for tx in waiters {
                    let _ = tx.send(());
                }
            }
        })
    })
}

fn ensure_player_inner() -> (&'static Player, bool) {
    let mut created = false;
    let player = PLAYER.get_or_init(|| {
        created = true;
        let (tx, rx) = mpsc::channel::<()>();
        let _ = NOTIFY_TX.set(tx.clone());
        let notify = Arc::new(move || {
            let _ = tx.send(());
        });
        let _ = thread::Builder::new()
            .name("player-obs".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    thread::sleep(OBS_DEBOUNCE);
                    while rx.try_recv().is_ok() {}
                    let obs = observer_slot()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                    if let Some(obs) = obs {
                        obs.on_state_changed(player_snapshot());
                    }
                }
            });
        Player::spawn(notify)
    });
    (player, created)
}

fn ensure_player() -> &'static Player {
    ensure_player_inner().0
}

pub(crate) fn init_player(cfg: &Config) {
    let (player, created) = ensure_player_inner();
    if !created {
        return;
    }

    api::QUALITY.store(cfg.quality, Ordering::Relaxed);
    api::ALLOW_EXPLICIT.store(cfg.allow_explicit, Ordering::Relaxed);
    api::ADD_TO_END.store(cfg.add_to_end, Ordering::Relaxed);
    api::set_lang(&cfg.lang);
    covers::set_enabled(cfg.vk_cover_lookup);
    images::set_disk_cache(cfg.cover_disk_cache);

    player.send(Cmd::AllowExplicit(cfg.allow_explicit));
    player.send(Cmd::Crossfade(cfg.crossfade()));
    player.send(Cmd::Volume(1.0));
    player.send(Cmd::MixWaveConfig(MixWaveCfg {
        ratio: cfg.mix_wave_ratio(),
        pattern: cfg.mix_wave_pattern,
    }));
    player.eq.set(cfg.eq_on, cfg.eq_preamp, &cfg.eq_gains);

    if let Some(tok) = cfg
        .token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        set_yandex_api(Some(Api::new(tok)));
        player.send(Cmd::Login(tok.to_string()));
        maybe_refresh_yandex_token(cfg);
    } else {
        set_yandex_api(None);
        set_yandex_uid(String::new());
    }

    if let Some(vk_tok) = cfg
        .vk_token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        let vk = VkApi::new(
            vk_tok,
            &cfg.vk_client,
            cfg.vk_user_id.as_deref().unwrap_or(""),
        );
        set_vk_api(Some(vk.clone()));
        player.send(Cmd::Vk(Some(vk)));
    } else {
        set_vk_api(None);
    }
}

fn maybe_refresh_yandex_token(cfg: &Config) {
    let Some(expires_at) = cfg.token_expires else {
        return;
    };
    let Some(refresh_tok) = cfg
        .refresh_token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
    else {
        return;
    };
    let now = config::now_secs();
    if expires_at.saturating_sub(now) >= REFRESH_MARGIN_SECS {
        return;
    }
    let _ = thread::Builder::new()
        .name("yandex-refresh".into())
        .spawn(move || match api::auth::refresh(&refresh_tok) {
            Ok(tok) => {
                let mut latest = Config::load();
                if latest.refresh_token.as_deref().map(str::trim) != Some(refresh_tok.as_str()) {
                    return;
                }
                latest.token = Some(tok.access.clone());
                if let Some(new_ref) = tok.refresh {
                    latest.refresh_token = Some(new_ref);
                }
                latest.token_expires = tok
                    .expires_in
                    .map(|secs| config::now_secs().saturating_add(secs));
                latest.save();

                set_yandex_api(Some(Api::new(&tok.access)));
                send_cmd(Cmd::UpdateToken(tok.access));
            }
            Err(e) => {
                config::log(format!("yandex token refresh: {e}"));
            }
        });
}

pub(crate) fn send_cmd(cmd: Cmd) {
    ensure_player().send(cmd);
}

pub(crate) fn eq_params() -> Option<Arc<EqParams>> {
    PLAYER.get().map(|p| p.eq.clone())
}

pub(crate) fn audio_meter() -> Option<Arc<AudioMeter>> {
    PLAYER.get().map(|p| p.meter.clone())
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct TrackDto {
    pub id: String,
    pub title: String,
    pub version: String,
    pub artists: String,
    pub album_id: String,
    pub album_title: String,
    pub duration_ms: u64,
    pub cover_url: Option<String>,
    pub cutout_url: Option<String>,
    pub background_video_uri: Option<String>,
    pub mood_hue: Option<f32>,
    pub mood_energy: Option<f32>,
    pub explicit: bool,
    pub overridden: bool,
    pub is_vk: bool,
    pub color_rgb: Option<u32>,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum PlayerStatusDto {
    LoggedOut,
    Connecting,
    Ready,
    Failed { message: String },
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum SourceDto {
    Wave,
    Seed {
        station: String,
        header: String,
        title: String,
    },
    VkMix,
    MixedWave,
    List {
        kind: String,
        id: String,
        title: String,
    },
}

#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum RepeatDto {
    Off,
    All,
    One,
}

impl From<Repeat> for RepeatDto {
    fn from(value: Repeat) -> Self {
        match value {
            Repeat::Off => Self::Off,
            Repeat::All => Self::All,
            Repeat::One => Self::One,
        }
    }
}

impl From<RepeatDto> for Repeat {
    fn from(value: RepeatDto) -> Self {
        match value {
            RepeatDto::Off => Self::Off,
            RepeatDto::All => Self::All,
            RepeatDto::One => Self::One,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct TrackAnalysisDto {
    pub sample_rate: u32,
    pub channels: u16,
    pub bpm: Option<u16>,
    pub key_label: String,
    pub key_confidence: f32,
    pub chroma: Vec<f32>,
    pub analyzing: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct SyncLineDto {
    pub from_sec: f32,
    pub text: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct LyricsDto {
    pub track_id: String,
    pub lines: Vec<SyncLineDto>,
    pub plain_text: String,
    pub synced: bool,
    pub source: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct YnisonDeviceDto {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub active: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct RemoteStateDto {
    pub connected: bool,
    pub active: bool,
    pub device_id: String,
    pub device_title: String,
    pub device_kind: String,
    pub volume: f32,
    pub track: Option<TrackDto>,
    pub playing: bool,
    pub position_sec: f32,
    pub duration_sec: f32,
    pub repeat: RepeatDto,
    pub shuffled: bool,
    pub queue: Vec<TrackDto>,
    pub queue_index: u32,
    pub devices: Vec<YnisonDeviceDto>,
    pub updated_at_ms: u64,
}

#[uniffi::export(callback_interface)]
pub trait RemoteObserver: Send + Sync {
    fn on_remote_changed(&self, state: RemoteStateDto);
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct PlayerSnapshot {
    pub status: PlayerStatusDto,
    pub uid: String,
    pub login: String,
    pub has_plus: bool,
    pub track: Option<TrackDto>,
    pub source: SourceDto,
    pub upcoming: Vec<TrackDto>,
    pub playing: bool,
    pub paused: bool,
    pub loading: bool,
    pub liked: bool,
    pub disliked: bool,
    pub position_sec: f32,
    pub duration_sec: f32,
    pub repeat: RepeatDto,
    pub shuffle: bool,
    pub format: String,
    pub analysis: Option<TrackAnalysisDto>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct MeterSnapshot {
    pub energy: f32,
    pub bass: f32,
    pub beat: f32,
}

#[uniffi::export(callback_interface)]
pub trait PlayerObserver: Send + Sync {
    fn on_state_changed(&self, snapshot: PlayerSnapshot);
}

pub(crate) fn track_to_dto(t: &Track) -> TrackDto {
    TrackDto {
        id: t.id.clone(),
        title: t.title.clone(),
        version: t.version.clone(),
        artists: t.artists.clone(),
        album_id: t.album_id.clone().unwrap_or_default(),
        album_title: t.album_title.clone(),
        duration_ms: t.duration_ms,
        cover_url: covers::track_url(t, TRACK_COVER_PX),
        cutout_url: t.cutout_url(),
        background_video_uri: t.background_video_uri.clone(),
        mood_hue: t.mood.map(|m| m.hue),
        mood_energy: t.mood.map(|m| m.energy),
        explicit: t.explicit,
        overridden: yamusic_core::data::overrides::is_track_overridden(&t.id),
        is_vk: vk_api::is_vk_track(&t.id),
        color_rgb: color_to_rgb(t.color),
    }
}

fn status_to_dto(status: Status) -> PlayerStatusDto {
    match status {
        Status::LoggedOut => PlayerStatusDto::LoggedOut,
        Status::Connecting => PlayerStatusDto::Connecting,
        Status::Ready => PlayerStatusDto::Ready,
        Status::Failed(message) => PlayerStatusDto::Failed { message },
    }
}

fn source_to_dto(source: Source) -> SourceDto {
    match source {
        Source::Wave => SourceDto::Wave,
        Source::Seed {
            station,
            header,
            title,
        } => SourceDto::Seed {
            station,
            header,
            title,
        },
        Source::VkMix => SourceDto::VkMix,
        Source::MixedWave => SourceDto::MixedWave,
        Source::List { kind, id, title } => SourceDto::List {
            kind: match kind {
                ListKind::Playlist => "playlist",
                ListKind::Album => "album",
                ListKind::Artist => "artist",
                ListKind::Likes => "likes",
                ListKind::Tracks => "tracks",
            }
            .to_string(),
            id,
            title,
        },
    }
}

/// Устанавливает наблюдатель состояния плеера и сразу отправляет текущий снапшот.
#[uniffi::export]
pub fn set_player_observer(observer: Option<Box<dyn PlayerObserver>>) {
    let arc = observer.map(Arc::from);
    *observer_slot().lock().unwrap_or_else(|e| e.into_inner()) = arc.clone();
    if let Some(obs) = arc {
        obs.on_state_changed(player_snapshot());
    }
}

/// Возвращает текущий снапшот состояния плеера и очереди.
#[uniffi::export]
pub fn player_snapshot() -> PlayerSnapshot {
    let Some(p) = PLAYER.get() else {
        return PlayerSnapshot {
            status: PlayerStatusDto::LoggedOut,
            uid: String::new(),
            login: String::new(),
            has_plus: false,
            track: None,
            source: SourceDto::Wave,
            upcoming: Vec::new(),
            playing: false,
            paused: false,
            loading: false,
            liked: false,
            disliked: false,
            position_sec: 0.0,
            duration_sec: 0.0,
            repeat: RepeatDto::Off,
            shuffle: false,
            format: String::new(),
            analysis: None,
            error: None,
        };
    };

    let s = p.state();
    if !s.uid.is_empty() {
        set_yandex_uid(s.uid.clone());
    }
    if let Some(ref t) = s.track {
        remember_tracks(std::slice::from_ref(t));
    }
    remember_tracks(&s.upcoming);
    let liked = s.track.as_ref().is_some_and(|t| p.is_liked(&t.id));
    let disliked = s.disliked || s.track.as_ref().is_some_and(|t| p.is_disliked(&t.id));
    let track = s.track.as_ref().map(|t| {
        let mut dto = track_to_dto(t);
        if !dto.is_vk && s.format.starts_with("VK ") {
            dto.overridden = true;
        }
        dto
    });
    let upcoming = s.upcoming.iter().map(track_to_dto).collect();
    let analysis = s.analysis.as_ref().map(analysis_to_dto);

    PlayerSnapshot {
        status: status_to_dto(s.status),
        uid: s.uid,
        login: s.login,
        has_plus: s.has_plus,
        track,
        source: source_to_dto(s.source),
        upcoming,
        playing: s.playing,
        paused: s.paused,
        loading: s.loading,
        liked,
        disliked,
        position_sec: s.position,
        duration_sec: s.duration,
        repeat: s.repeat.into(),
        shuffle: s.shuffle,
        format: s.format,
        analysis,
        error: s.error.map(|(msg, _)| msg),
    }
}

fn analysis_to_dto(a: &TrackAnalysis) -> TrackAnalysisDto {
    TrackAnalysisDto {
        sample_rate: a.sample_rate,
        channels: a.channels,
        bpm: a.bpm,
        key_label: a.key_label(),
        key_confidence: a.key_confidence,
        chroma: a.chroma.to_vec(),
        analyzing: a.analyzing,
    }
}

/// Возвращает уровни энергии, баса и бита текущего аудиопотока.
#[uniffi::export]
pub fn player_meter() -> MeterSnapshot {
    let (energy, bass, beat) = PLAYER
        .get()
        .map_or((0.0, 0.0, 0.0), |p| p.meter.snapshot());
    MeterSnapshot { energy, bass, beat }
}

#[uniffi::export]
pub fn player_play_pause() {
    send_cmd(Cmd::PlayPause);
}

#[uniffi::export]
pub fn player_play() {
    send_cmd(Cmd::Resume);
}

#[uniffi::export]
pub fn player_pause() {
    send_cmd(Cmd::Pause);
}

#[uniffi::export]
pub fn player_next() {
    send_cmd(Cmd::Next);
}

#[uniffi::export]
pub fn player_prev() {
    send_cmd(Cmd::Prev);
}

#[uniffi::export]
pub fn player_seek(seconds: f32) -> Option<f32> {
    PLAYER.get()?.seek(seconds)
}

#[uniffi::export]
pub fn player_duck(ducked: bool) {
    send_cmd(Cmd::Duck(ducked));
}

#[uniffi::export]
pub fn player_set_system_volume(level: i32, max: i32) {
    #[cfg(any(target_os = "android", test))]
    send_cmd(Cmd::SystemVolume(level, max));
    #[cfg(not(any(target_os = "android", test)))]
    let _ = (level, max);
}

#[uniffi::export]
pub fn player_toggle_like() {
    let Some(p) = PLAYER.get() else { return };
    if let Some(track) = p.state().track {
        p.send(Cmd::LikeTrack(track, None));
    }
}

#[uniffi::export]
pub fn player_toggle_dislike() {
    send_cmd(Cmd::Dislike(None));
}

#[uniffi::export]
pub fn player_start_wave() {
    send_cmd(Cmd::Wave(Source::Wave));
}

#[uniffi::export]
pub fn player_start_vk_mix() {
    send_cmd(Cmd::VkMix);
}

#[uniffi::export]
pub fn player_start_mixed_wave() {
    send_cmd(Cmd::QueueWave(Source::MixedWave));
}

#[uniffi::export]
pub fn player_play_list(
    kind: String,
    id: String,
    title: String,
    track_ids: Vec<String>,
    start_index: u32,
) {
    let list_kind = match kind.as_str() {
        "playlist" => ListKind::Playlist,
        "album" => ListKind::Album,
        "artist" => ListKind::Artist,
        "likes" => ListKind::Likes,
        _ => ListKind::Tracks,
    };
    let tracks: Vec<Track> = {
        let cache = track_cache().lock().unwrap_or_else(|e| e.into_inner());
        track_ids
            .iter()
            .filter_map(|tid| cache.get(tid).cloned())
            .collect()
    };
    if tracks.is_empty() {
        return;
    }
    let start = (start_index as usize).min(tracks.len().saturating_sub(1));
    send_cmd(Cmd::PlayList {
        source: Source::List {
            kind: list_kind,
            id,
            title,
        },
        tracks,
        start,
        after: After::Loop,
    });
}

#[uniffi::export]
pub fn player_enqueue_track(track_id: String, play_next: bool) {
    let Some(track) = cached_track(&track_id) else {
        return;
    };
    send_cmd(Cmd::Enqueue {
        tracks: vec![track],
        next: play_next,
    });
}

#[uniffi::export]
pub fn player_start_seed(station: String, header: String, title: String) {
    send_cmd(Cmd::Wave(Source::Seed {
        station,
        header,
        title,
    }));
}

#[uniffi::export]
pub fn player_tune_wave(seeds: Vec<String>) {
    send_cmd(Cmd::TuneWave(seeds));
}

#[uniffi::export]
pub fn player_like_track_id(track_id: String) {
    let Some(track) = cached_track(&track_id) else {
        return;
    };
    send_cmd(Cmd::LikeTrack(track, None));
}

#[uniffi::export]
pub fn player_dislike_track_id(track_id: String) {
    let Some(track) = cached_track(&track_id) else {
        return;
    };
    send_cmd(Cmd::DislikeTrack(track, None));
}

#[uniffi::export]
pub fn player_is_liked(track_id: String) -> bool {
    PLAYER.get().is_some_and(|p| p.is_liked(&track_id))
}

#[uniffi::export]
pub fn player_share_url(target_type: String, id: String, extra: String) -> String {
    match target_type.as_str() {
        "track" => cached_track(&id)
            .map(|t| links::track_link(&t))
            .unwrap_or_else(|| format!("https://music.yandex.ru/track/{id}")),
        "album" => {
            if id.starts_with("vk:") {
                links::vk_album_link(&id)
            } else {
                format!("https://music.yandex.ru/album/{id}")
            }
        }
        "artist" => {
            if id.starts_with("vk:") {
                links::vk_artist_link(&id)
            } else {
                format!("https://music.yandex.ru/artist/{id}")
            }
        }
        "playlist" => format!("https://music.yandex.ru/users/{id}/playlists/{extra}"),
        "vk_playlist" => links::vk_playlist_link(&id, &extra),
        _ => String::new(),
    }
}

#[uniffi::export]
pub fn player_set_repeat(repeat: RepeatDto) {
    send_cmd(Cmd::Repeat(repeat.into()));
}

#[uniffi::export]
pub fn player_set_shuffle(enabled: bool) {
    send_cmd(Cmd::Shuffle(enabled));
}

#[uniffi::export]
pub fn player_jump_queue(index: u32) {
    send_cmd(Cmd::Jump(index as usize));
}

#[uniffi::export]
pub fn player_move_queue(from: u32, to: u32) {
    send_cmd(Cmd::MoveQueue {
        from: from as usize,
        to: to as usize,
    });
}

#[uniffi::export]
pub fn player_remove_queue(index: u32) {
    send_cmd(Cmd::RemoveQueue(index as usize));
}

/// Приостанавливает плеер и освобождает аудиовыход/Ynison при остановке сервиса Android,
/// не завершая поток движка (процесс `App` и `PLAYER` остаются живыми).
#[uniffi::export]
pub fn player_leave() {
    if let Some(p) = PLAYER.get() {
        let _ = p.suspend();
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_lookup_part(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_lookup_uri(src: &str) -> Option<(String, String)> {
    let rest = src.strip_prefix(covers::LOOKUP_PREFIX)?;
    let (artist, title) = rest.split_once('\t')?;
    Some((decode_lookup_part(artist), decode_lookup_part(title)))
}

fn fetch_http_cover(url: &str) -> Option<Vec<u8>> {
    if let Some(cached) = images::disk_read(url) {
        if cached.len() <= MAX_COVER_BYTES {
            return Some(cached);
        }
    }
    let bytes = cover_api().fetch_bytes(url).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return None;
    }
    images::disk_write(url, &bytes);
    Some(bytes)
}

fn resolve_lookup_url(lookup_uri: &str, size_px: u32) -> Option<String> {
    let (artist, title) = parse_lookup_uri(lookup_uri)?;
    let dummy = Track::external(
        "vk:0_0".to_string(),
        title,
        artist,
        Vec::new(),
        0,
        None,
        false,
        false,
        String::new(),
    );

    let first = covers::track_url(&dummy, size_px)?;
    if first.starts_with("https://") || first.starts_with("http://") {
        return Some(first);
    }
    if !first.starts_with(covers::LOOKUP_PREFIX) {
        return None;
    }

    let key = format!("{first}#{size_px}");
    let (tx, rx) = mpsc::channel();
    {
        let mut map = lookup_waiters().lock().unwrap_or_else(|e| e.into_inner());
        map.entry(key.clone()).or_default().push(tx);
    }
    if let Some(dropped) = cover_loader().enqueue(key.clone(), size_px, images::Ask::Never) {
        let waiters = {
            let mut map = lookup_waiters().lock().unwrap_or_else(|e| e.into_inner());
            map.remove(&dropped)
        };
        if let Some(waiters) = waiters {
            for waiter in waiters {
                let _ = waiter.send(());
            }
        }
    }
    let _ = rx.recv_timeout(LOOKUP_TIMEOUT);

    let resolved = covers::track_url(&dummy, size_px)?;
    (resolved.starts_with("https://") || resolved.starts_with("http://")).then_some(resolved)
}

/// Загружает сырые байты обложки (`https://`, `http://` или `cover-lookup://`) с лимитом 10 МБ.
#[uniffi::export]
pub fn player_cover_bytes(cover_url: String, size_px: u32) -> Option<Vec<u8>> {
    let size = if size_px == 0 {
        DEFAULT_COVER_PX
    } else {
        size_px
    };
    if cover_url.starts_with(covers::LOOKUP_PREFIX) {
        let resolved = resolve_lookup_url(&cover_url, size)?;
        return fetch_http_cover(&resolved);
    }
    if cover_url.starts_with("https://") || cover_url.starts_with("http://") {
        return fetch_http_cover(&cover_url);
    }
    None
}

fn track_for_lyrics(track_id: &str) -> Option<Track> {
    cached_track(track_id).or_else(|| {
        PLAYER
            .get()
            .and_then(|p| p.state().track)
            .filter(|t| t.id == track_id)
    })
}

fn merge_lrclib_fallback(track_id: &str, primary: Result<Lyrics, String>) -> Result<Lyrics, String> {
    let need_lrclib = match &primary {
        Ok(l) => l.synced.is_empty(),
        Err(_) => true,
    };
    if !need_lrclib {
        return primary;
    }
    let lrclib = track_for_lyrics(track_id)
        .and_then(|t| api::lrclib::fetch(&t.artists, &t.title, t.duration_ms));
    match (primary, lrclib) {
        (Ok(p), Some(l)) if !l.synced.is_empty() => Ok(Lyrics {
            synced: l.synced,
            source: l.source,
            text: if p.text.is_empty() { l.text } else { p.text },
            writers: if p.writers.is_empty() {
                l.writers
            } else {
                p.writers
            },
        }),
        (Ok(p), Some(l)) if p.text.is_empty() => Ok(l),
        (Ok(p), _) => Ok(p),
        (Err(_), Some(l)) => Ok(l),
        (Err(e), None) => Err(e),
    }
}

fn lyrics_to_dto(track_id: String, lyrics: Lyrics) -> LyricsDto {
    let synced = !lyrics.synced.is_empty();
    let lines = lyrics
        .synced
        .into_iter()
        .map(|l| SyncLineDto {
            from_sec: l.from,
            text: l.text,
        })
        .collect();
    let plain_text = lyrics.text.join("\n");
    LyricsDto {
        track_id,
        lines,
        plain_text,
        synced,
        source: lyrics.source,
    }
}

/// Загружает текст трека (Яндекс Музыка или VK) с фолбэком синхронного текста на LRCLIB.
#[uniffi::export]
pub fn fetch_lyrics(track_id: String) -> Result<LyricsDto, BridgeError> {
    let primary = if vk_api::is_vk_track(&track_id) {
        let vk = vk_api().ok_or_else(|| BridgeError::msg("Нет входа в VK Музыку"))?;
        vk.lyrics(&track_id)
    } else {
        let api = yandex_api().ok_or_else(|| BridgeError::msg("Нет входа в Яндекс Музыку"))?;
        api.lyrics(&track_id)
    };
    merge_lrclib_fallback(&track_id, primary)
        .map(|lyrics| lyrics_to_dto(track_id, lyrics))
        .map_err(BridgeError::msg)
}

/// Возвращает список других доступных устройств Ynison в аккаунте Яндекса.
#[uniffi::export]
pub fn fetch_ynison_devices() -> Result<Vec<YnisonDeviceDto>, BridgeError> {
    let api = yandex_api().ok_or_else(|| BridgeError::msg("Нет входа в Яндекс Музыку"))?;
    let token = api.token();
    if token.trim().is_empty() {
        return Err(BridgeError::msg("Нет входа в Яндекс Музыку"));
    }
    let my_id = api::ynison::device_id();
    let list = api::ynison::devices(&token, &my_id).map_err(BridgeError::msg)?;
    Ok(list
        .into_iter()
        .map(|d| YnisonDeviceDto {
            id: d.id,
            title: d.title,
            kind: d.kind,
            active: d.active,
        })
        .collect())
}

/// Переводит воспроизведение на указанное устройство Ynison (`None` — забрать на это устройство).
#[uniffi::export]
pub fn transfer_to_device(device_id: Option<String>) -> Result<(), BridgeError> {
    let Some(player) = PLAYER.get() else {
        return Err(BridgeError::msg("Плеер не инициализирован"));
    };
    let (tx, rx) = mpsc::channel();
    player.send(Cmd::TransferDevice(
        device_id,
        Box::new(move |res| {
            let _ = tx.send(res);
        }),
    ));
    match rx.recv_timeout(TRANSFER_TIMEOUT) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(BridgeError::msg(e)),
        Err(_) => Err(BridgeError::msg("Таймаут передачи воспроизведения")),
    }
}

fn empty_remote_state() -> RemoteStateDto {
    RemoteStateDto {
        connected: false,
        active: false,
        device_id: String::new(),
        device_title: String::new(),
        device_kind: String::new(),
        volume: 1.0,
        track: None,
        playing: false,
        position_sec: 0.0,
        duration_sec: 0.0,
        repeat: RepeatDto::Off,
        shuffled: false,
        queue: Vec::new(),
        queue_index: 0,
        devices: Vec::new(),
        updated_at_ms: 0,
    }
}

fn build_remote_state_dto(snap: &api::ynison::RemoteSnapshot) -> RemoteStateDto {
    let devices = snap
        .devices
        .iter()
        .map(|d| YnisonDeviceDto {
            id: d.id.clone(),
            title: d.title.clone(),
            kind: d.kind.clone(),
            active: d.active,
        })
        .collect();

    let Some(ref dev) = snap.active_device else {
        return RemoteStateDto {
            connected: snap.connected,
            devices,
            updated_at_ms: snap.observed_at_ms,
            ..empty_remote_state()
        };
    };

    let mut queue = Vec::new();
    let mut track = None;
    let mut playing = false;
    let mut position_sec = 0.0f32;
    let mut duration_sec = (snap.duration_ms as f32) / 1000.0;
    let mut repeat = RepeatDto::Off;
    let mut shuffled = false;
    let mut queue_index = 0u32;

    if let Some(ref p) = snap.playing {
        playing = !p.paused;
        position_sec = (p.progress_ms as f32) / 1000.0;
        repeat = p.repeat.into();
        shuffled = p.shuffle_indices.is_some();
        queue_index = p.index as u32;

        // Строим очередь из кэшированных метаданных (без сетевых запросов на горячем пути).
        for tid in &p.track_ids {
            if let Some(t) = cached_track(tid) {
                queue.push(track_to_dto(&t));
            }
        }
        if let Some(tid) = p.track_id() {
            if let Some(t) = cached_track(tid) {
                if duration_sec <= 0.0 && t.duration_ms > 0 {
                    duration_sec = (t.duration_ms as f32) / 1000.0;
                }
                track = Some(track_to_dto(&t));
            }
        }
    }

    RemoteStateDto {
        connected: snap.connected,
        active: true,
        device_id: dev.id.clone(),
        device_title: dev.title.clone(),
        device_kind: dev.kind.clone(),
        volume: snap.active_volume,
        track,
        playing,
        position_sec,
        duration_sec,
        repeat,
        shuffled,
        queue,
        queue_index,
        devices,
        updated_at_ms: snap.observed_at_ms,
    }
}

fn emit_remote_snapshot(snap: &api::ynison::RemoteSnapshot) {
    let obs = remote_observer_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(obs) = obs {
        obs.on_remote_changed(build_remote_state_dto(snap));
    }
}

fn maybe_fetch_missing_remote_tracks(snap: &api::ynison::RemoteSnapshot) {
    let Some(ref p) = snap.playing else { return };
    if p.track_ids.is_empty() {
        return;
    }
    let missing: Vec<String> = {
        let mut fetching = remote_fetching_slot().lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        // Сначала текущий трек, затем ближайшие до 30 штук.
        if let Some(cur) = p.track_id() {
            if cached_track(cur).is_none() && fetching.insert(cur.to_string()) {
                out.push(cur.to_string());
            }
        }
        let start = p.index.saturating_sub(2);
        let end = (p.index + 25).min(p.track_ids.len());
        for tid in &p.track_ids[start..end] {
            if cached_track(tid).is_none() && fetching.insert(tid.clone()) {
                out.push(tid.clone());
            }
        }
        out
    };
    if missing.is_empty() {
        return;
    }
    let Some(api) = yandex_api() else {
        let mut fetching = remote_fetching_slot().lock().unwrap_or_else(|e| e.into_inner());
        for id in &missing {
            fetching.remove(id);
        }
        return;
    };
    let _ = thread::Builder::new()
        .name("ynison-tracks".into())
        .spawn(move || {
            let res = api.tracks(&missing);
            {
                let mut fetching = remote_fetching_slot().lock().unwrap_or_else(|e| e.into_inner());
                for id in &missing {
                    fetching.remove(id);
                }
            }
            if let Ok(tracks) = res {
                if !tracks.is_empty() {
                    remember_tracks(&tracks);
                    let latest = remote_last_slot()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                    emit_remote_snapshot(&latest);
                }
            }
        });
}

pub(crate) fn stop_ynison_remote() {
    let old = remote_controller_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(ctrl) = old {
        ctrl.stop();
    }
    let empty = api::ynison::RemoteSnapshot::default();
    *remote_last_slot().lock().unwrap_or_else(|e| e.into_inner()) = empty.clone();
    emit_remote_snapshot(&empty);
}

/// Устанавливает наблюдатель удалённого состояния Ynison и сразу отправляет текущий снимок.
#[uniffi::export]
pub fn set_remote_observer(observer: Option<Box<dyn RemoteObserver>>) {
    let arc = observer.map(Arc::from);
    *remote_observer_slot().lock().unwrap_or_else(|e| e.into_inner()) = arc.clone();
    if let Some(obs) = arc {
        let snap = remote_last_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        obs.on_remote_changed(build_remote_state_dto(&snap));
    }
}

/// Включает или выключает живой теневой WebSocket-пульт Ynison (при открытии/сворачивании приложения).
#[uniffi::export]
pub fn ynison_remote_set_foreground(foreground: bool) {
    if !foreground {
        stop_ynison_remote();
        return;
    }
    let Some(api) = yandex_api() else {
        stop_ynison_remote();
        return;
    };
    let token = api.token();
    if token.trim().is_empty() {
        stop_ynison_remote();
        return;
    }
    let mut slot = remote_controller_slot().lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_some() {
        return;
    }
    let my_id = api::ynison::device_id();
    let ctrl = api::ynison::RemoteController::start(
        token,
        my_id,
        Arc::new(|snap| {
            *remote_last_slot().lock().unwrap_or_else(|e| e.into_inner()) = snap.clone();
            maybe_fetch_missing_remote_tracks(&snap);
            emit_remote_snapshot(&snap);
        }),
    );
    *slot = Some(ctrl);
}

/// Возвращает актуальный снимок удалённого состояния Ynison.
#[uniffi::export]
pub fn ynison_remote_state() -> RemoteStateDto {
    let snap = remote_last_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    build_remote_state_dto(&snap)
}

fn send_remote_cmd(cmd: api::ynison::RemoteCmd) {
    if let Some(ctrl) = remote_controller_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        ctrl.send(cmd);
    }
}

#[uniffi::export]
pub fn ynison_remote_play_pause() {
    send_remote_cmd(api::ynison::RemoteCmd::PlayPause);
}

#[uniffi::export]
pub fn ynison_remote_next() {
    send_remote_cmd(api::ynison::RemoteCmd::Next);
}

#[uniffi::export]
pub fn ynison_remote_prev() {
    send_remote_cmd(api::ynison::RemoteCmd::Prev);
}

#[uniffi::export]
pub fn ynison_remote_seek(seconds: f32) {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    send_remote_cmd(api::ynison::RemoteCmd::Seek(ms));
}

#[uniffi::export]
pub fn ynison_remote_jump_queue(index: u32) {
    send_remote_cmd(api::ynison::RemoteCmd::JumpIndex(index as usize));
}

#[uniffi::export]
pub fn ynison_remote_set_repeat(repeat: RepeatDto) {
    send_remote_cmd(api::ynison::RemoteCmd::SetRepeat(repeat.into()));
}

#[uniffi::export]
pub fn ynison_remote_set_shuffle(enabled: bool) {
    send_remote_cmd(api::ynison::RemoteCmd::SetShuffle(enabled));
}

#[uniffi::export]
pub fn ynison_remote_set_volume(device_id: String, volume: f32) {
    send_remote_cmd(api::ynison::RemoteCmd::SetVolume { device_id, volume });
}
