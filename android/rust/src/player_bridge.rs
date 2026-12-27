//! Мост плеера, очереди, аудиовыхода и фонового сервиса (Веха 2).

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use yamusic_core::api::{self, Api, Track};
use yamusic_core::config::{self, Config};
use yamusic_core::data::{covers, images};
use yamusic_core::player::{Cmd, ListKind, MixWaveCfg, Player, Repeat, Source, Status};
use yamusic_core::vk_api::{self, VkApi};

const DEFAULT_COVER_PX: u32 = 600;
const MAX_COVER_BYTES: usize = 10 * 1024 * 1024;
const REFRESH_MARGIN_SECS: u64 = 7 * 86_400;
const OBS_DEBOUNCE: Duration = Duration::from_millis(50);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(15);

static PLAYER: OnceLock<Player> = OnceLock::new();
static NOTIFY_TX: OnceLock<Sender<()>> = OnceLock::new();
static OBSERVER: OnceLock<Mutex<Option<Arc<dyn PlayerObserver>>>> = OnceLock::new();
static COVER_API: OnceLock<Api> = OnceLock::new();
static COVER_LOADER: OnceLock<images::Loader> = OnceLock::new();
static LOOKUP_WAITERS: OnceLock<Mutex<HashMap<String, Vec<Sender<()>>>>> = OnceLock::new();

fn observer_slot() -> &'static Mutex<Option<Arc<dyn PlayerObserver>>> {
    OBSERVER.get_or_init(|| Mutex::new(None))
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
        covers::set_yandex_api(Some(Api::new(tok)));
        player.send(Cmd::Login(tok.to_string()));
        maybe_refresh_yandex_token(cfg);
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
        player.send(Cmd::Vk(Some(vk)));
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

                covers::set_yandex_api(Some(Api::new(&tok.access)));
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
    pub explicit: bool,
    pub is_vk: bool,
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

fn track_to_dto(t: &Track) -> TrackDto {
    TrackDto {
        id: t.id.clone(),
        title: t.title.clone(),
        version: t.version.clone(),
        artists: t.artists.clone(),
        album_id: t.album_id.clone().unwrap_or_default(),
        album_title: t.album_title.clone(),
        duration_ms: t.duration_ms,
        cover_url: covers::track_url(t, DEFAULT_COVER_PX),
        explicit: t.explicit,
        is_vk: vk_api::is_vk_track(&t.id),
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
            error: None,
        };
    };

    let s = p.state();
    let liked = s.track.as_ref().is_some_and(|t| p.is_liked(&t.id));
    let disliked = s.disliked || s.track.as_ref().is_some_and(|t| p.is_disliked(&t.id));
    let track = s.track.as_ref().map(track_to_dto);
    let upcoming = s.upcoming.iter().map(track_to_dto).collect();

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
        error: s.error.map(|(msg, _)| msg),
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
    send_cmd(Cmd::MixedWave);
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

#[uniffi::export]
pub fn player_leave() {
    if let Some(p) = PLAYER.get() {
        p.leave();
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
