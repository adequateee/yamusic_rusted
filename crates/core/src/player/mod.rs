//! Движок воспроизведения: очередь, сессия волны, предзагрузка и аудиопоток.

mod engine;
mod queue;
pub mod trailer;
mod wave_session;

use crate::api::{Account, Batch, Res, Track, WAVE};
use crate::audio::analyze::TrackAnalysis;
use crate::audio::decode::Decoded;
use crate::audio::eq::EqParams;
use crate::audio::stem_types::{StemExportDone, StemMixSnapshot, StemPreset, StemState};
#[cfg(feature = "stems")]
use crate::audio::stem_types::StemProvider;
use crate::audio::stream::{Buf, ReaderControl};
use std::collections::HashSet;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use engine::Engine;
use wave_session::Resume;

#[derive(Clone, PartialEq, Default, Debug)]
pub enum Status {
    #[default]
    LoggedOut,
    Connecting,
    Ready,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ListKind {
    Playlist,
    Album,
    Artist,
    Likes,
    Tracks,
}

/// Что сейчас играет.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Source {
    #[default]
    Wave,
    /// Волна по станции: `artist:ID`, `track:ID`, `album:ID`, `playlist:UID_KIND`.
    Seed { station: String, header: String, title: String },
    /// Бесконечный микс VK Музыки («VK Микс»).
    VkMix,
    /// Смешанная волна: чередование треков «Моей волны» Яндекса и «VK Микса».
    MixedWave,
    List { kind: ListKind, id: String, title: String },
}

/// Настройки микса волн Яндекса и VK.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MixWaveCfg {
    /// Доля треков Яндекса в процентах (`10..=90`).
    pub ratio: u8,
    /// Режим смешивания: 0 — по балансу, 1 — блоками по 2, 2 — случайно.
    pub pattern: u8,
}

impl Default for MixWaveCfg {
    fn default() -> Self {
        Self { ratio: 50, pattern: 0 }
    }
}

impl Source {
    pub fn station(&self) -> Option<&str> {
        match self {
            Source::Wave => Some(WAVE),
            Source::Seed { station, .. } => Some(station),
            Source::VkMix | Source::MixedWave | Source::List { .. } => None,
        }
    }

    /// Станция ротора Яндекса для отправки фидбека и контекста прослушивания.
    pub fn rotor_station(&self) -> Option<&str> {
        match self {
            Source::Wave | Source::MixedWave => Some(WAVE),
            Source::Seed { station, .. } => Some(station),
            Source::VkMix | Source::List { .. } => None,
        }
    }

    /// Бесконечный поток рекомендаций (Моя волна, VK Микс или их микс).
    pub fn is_infinite_wave(&self) -> bool {
        matches!(self, Source::Wave | Source::Seed { .. } | Source::VkMix | Source::MixedWave)
    }
}

/// Что играть, когда список закончится.
#[derive(Clone, Debug)]
pub enum After {
    Loop,
    Wave(Source),
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Default)]
pub struct Shared {
    pub status: Status,
    pub uid: String,
    pub login: String,
    pub has_plus: bool,
    pub track: Option<Track>,
    pub source: Source,
    pub upcoming: Vec<Track>,
    pub playing: bool,
    /// Пауза по воле слушателя, а не ожидание следующего трека.
    pub paused: bool,
    pub likes_revision: i32,
    /// Текущий трек в «Не нравится».
    pub disliked: bool,
    pub loading: bool,
    pub position: f32,
    pub(super) track_generation: u64,
    pub(super) seek_request: u64,
    pub duration: f32,
    pub volume: f32,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub error: Option<(String, Instant)>,
    /// Трек продолжен с того места, где его оставили в прошлый раз: плеер виден сразу, на паузе.
    pub resumed: bool,
    /// Формат играющего файла: «MP3 320», «AAC».
    pub format: String,
    /// Результат анализа BPM, тональности и хромаграммы текущего трека.
    pub analysis: Option<TrackAnalysis>,
    /// Состояние локального разделения трека на 6 стемов.
    pub stems_state: StemState,
    /// Текущие громкости и M/S 6-канального микшера стемов.
    pub stems_mix: StemMixSnapshot,
    /// Активен ли сейчас живой микшер стемов (готовые буферы и не включён байпас «Оригинал»).
    pub stems_active: bool,
    /// Сколько прослушиваний принял сервер: по нему обновляется история.
    pub plays_sent: u64,
}

/// Как положение ползунка громкости переводится в усиление.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Loudness {
    Square,
    /// 50 дБ на всю шкалу: каждый шаг ползунка на слух одинаковый (#44).
    Decibels,
}

pub enum Cmd {
    Login(String),
    /// Обновить токен доступа без сброса воспроизведения и очереди.
    UpdateToken(String),
    Logout,
    PlayPause,
    /// Поставить на паузу (если уже на паузе — ничего не делать).
    Pause,
    /// Снять с паузы (если уже играет — ничего не делать).
    Resume,
    Next,
    Prev,
    Seek(f32),
    Volume(f32),
    /// Временное приглушение выхода (audio ducking) без изменения громкости и отправки в Ynison.
    Duck(bool),
    /// Уровень мультимедиа на телефоне. Звук уже регулирует сама система.
    #[cfg(any(target_os = "android", test))]
    SystemVolume(i32, i32),
    Loudness(Loudness),
    LikeTrack(Track, Option<LikeCompleted>),
    Dislike(Option<LikeCompleted>),
    /// Дизлайк трека из меню или снять его, если уже стоит; трек не пропускается.
    DislikeTrack(Track, Option<LikeCompleted>),
    Wave(Source),
    VkMix,
    /// Запустить смешанную волну Яндекса и VK.
    MixedWave,
    /// Обновить пропорцию и режим смешивания волн на лету.
    MixWaveConfig(MixWaveCfg),
    /// Плавно переключиться на другую волну (Моя волна ↔ VK Микс) после текущего трека.
    QueueWave(Source),
    /// Заново начать «Мою волну» с настройками (seeds `setting…`).
    TuneWave(Vec<String>),
    PlayList { source: Source, tracks: Vec<Track>, start: usize, after: After },
    /// Перейти к треку из очереди (индекс в `upcoming`).
    Jump(usize),
    /// Переместить трек в очереди с позиции `from` на позицию `to`.
    MoveQueue { from: usize, to: usize },
    /// Удалить трек из очереди по индексу.
    RemoveQueue(usize),
    Repeat(Repeat),
    Shuffle(bool),
    /// «Играть следующим» (`next`) или «Добавить в конец очереди».
    Enqueue { tracks: Vec<Track>, next: bool },
    /// Переключатель «Треки 18+».
    AllowExplicit(bool),
    /// Сколько треки перетекают друг в друга; ноль — без кроссфейда.
    Crossfade(Duration),
    /// Приложение закрывается: записать в Ynison, где остановились, и ответить.
    Leave(Sender<()>),
    /// Временная остановка сервиса без завершения потока движка (например, `onDestroy` сервиса Android):
    /// поставить на паузу, освободить аудиовыход и закрыть сессию Ynison.
    Suspend(Sender<()>),
    /// Перевести воспроизведение на другое устройство (`Some(id)`) или забрать на это (`None`).
    #[allow(dead_code)]
    TransferDevice(Option<String>, Box<dyn FnOnce(Res<()>) + Send>),
    /// Добавить/обновить клиент VK Музыки в движке (не трогая Яндекс-сессию).
    Vk(Option<crate::vk_api::VkApi>),
    /// Скачать ONNX Runtime и модель BS-RoFormer-SW.
    StemsDownload,
    /// Отменить активное скачивание модели или разделение текущего трека.
    StemsCancel,
    /// Запустить разделение текущего трека на 6 стемов.
    StemsExtract,
    /// Переключить воспроизведение между «Стемы» (`false`) и «Оригинал» (`true`).
    StemsSetBypass(bool),
    /// Установить громкость стема (`0..6`, `0.0..=1.0`).
    StemsSetGain(usize, f32),
    /// Переключить Mute стема (`0..6`).
    StemsToggleMute(usize),
    /// Переключить Solo стема (`0..6`).
    StemsToggleSolo(usize),
    /// Сбросить микшер (все громкости 100%, снять M/S).
    StemsResetMix,
    /// Применить быстрый пресет микшера.
    StemsPreset(StemPreset),
    /// Экспортировать один стем (`Some(idx)`) или все 6 (`None`) в WAV.
    StemsExport {
        base_dir: std::path::PathBuf,
        stem: Option<usize>,
        on_done: StemExportDone,
    },
}

#[derive(Clone, PartialEq, Eq)]
struct PrefetchKey {
    id: String,
    quality: u8,
}

impl PrefetchKey {
    fn current(id: &str) -> Self {
        Self { id: id.to_owned(), quality: crate::api::QUALITY.load(std::sync::atomic::Ordering::Relaxed) }
    }

    fn matches(&self, id: &str) -> bool {
        self.id == id && self.quality == crate::api::QUALITY.load(std::sync::atomic::Ordering::Relaxed)
    }
}

type Audio = (Arc<Buf>, Decoded, Arc<ReaderControl>, String);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reaction {
    Like,
    Dislike,
}

impl Reaction {
    fn applied(self, saved: Option<Self>, remove: bool) -> Option<Self> {
        if remove { saved.filter(|old| *old != self) } else { Some(self) }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum ReactionOwner {
    Yandex(String),
    Vk(u64),
}

enum Msg {
    Cmd(Cmd),
    Seek { seconds: f32, track_generation: u64, request: u64 },
    Account { gen: u64, res: Res<Account> },
    Likes(ReactionOwner, Res<Vec<String>>),
    Dislikes(ReactionOwner, Res<Vec<String>>),
    ReactionFinished { owner: ReactionOwner, id: String, seq: u64, kind: Reaction, remove: bool, result: Res<()> },
    Batch { res: Res<Batch>, replace: bool, gen: u64, sent_feedbacks: usize },
    VkMix { res: Res<Vec<Track>>, replace: bool, gen: u64 },
    MixedYmBatch { res: Res<Batch>, gen: u64, sent_feedbacks: usize },
    MixedVkBatch { res: Res<Vec<Track>>, gen: u64 },
    Audio { gen: u64, res: Res<Audio> },
    Prefetch { request: u64, key: PrefetchKey, res: Res<Audio> },
    Analysis { id: String, res: Option<TrackAnalysis> },
    #[cfg(feature = "stems")]
    StemsDownloadProgress { gen: u64, stage: String, done: u64, total: u64 },
    #[cfg(feature = "stems")]
    StemsDownloadFinished { gen: u64, res: Result<StemProvider, String> },
    #[cfg(feature = "stems")]
    StemsExtractProgress { extract_gen: u64, track_id: String, stage: String, done_chunks: usize, total_chunks: usize, progress: f32 },
    #[cfg(feature = "stems")]
    StemsExtractFinished {
        gen: u64,
        extract_gen: u64,
        track_id: String,
        res: Result<(Arc<crate::audio::stems::StemBuffers>, StemProvider), String>,
    },
    Resume { account_gen: u64, track_gen: u64, res: Res<Option<Resume>> },
    Remote { request: u64, paused: bool, res: Res<Option<Resume>> },
    TransferOut,
    Claimed { res: Res<Option<Resume>>, done: Box<dyn FnOnce(Res<()>) + Send> },
    PlaySent,
    Shutdown,
}

struct ShutdownGuard(Sender<Msg>);

impl Drop for ShutdownGuard {
    fn drop(&mut self) {
        let _ = self.0.send(Msg::Shutdown);
    }
}

type Notify = Arc<dyn Fn() + Send + Sync>;
pub type LikeCompleted = Box<dyn FnOnce(&Track, bool, &Res<()>) + Send>;
type Job = Box<dyn FnOnce() + Send>;
pub type Likes = Arc<Mutex<HashSet<String>>>;

#[derive(Clone)]
pub struct Player {
    tx: Sender<Msg>,
    shared: Arc<Mutex<Shared>>,
    likes: Likes,
    dislikes: Likes,
    pub eq: Arc<EqParams>,
    pub meter: Arc<crate::audio::meter::AudioMeter>,
    _guard: Arc<ShutdownGuard>,
}

impl Player {
    pub fn spawn(notify: Notify) -> Player {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Shared { volume: 0.6, ..Default::default() }));
        let likes: Likes = Default::default();
        let eq: Arc<EqParams> = Default::default();
        let meter = Arc::new(crate::audio::meter::AudioMeter::new());
        let dislikes: Likes = Default::default();
        let guard = Arc::new(ShutdownGuard(tx.clone()));
        let p = Player {
            tx: tx.clone(),
            shared: shared.clone(),
            likes: likes.clone(),
            dislikes: dislikes.clone(),
            eq: eq.clone(),
            meter: meter.clone(),
            _guard: guard,
        };
        thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let mut engine = Engine::new(tx, shared, likes, notify, eq);
                engine.dislikes = dislikes;
                engine.meter = meter;
                engine.run(rx)
            })
            .expect("audio thread");
        p
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(Msg::Cmd(c));
    }

    /// Перед выходом: дождаться, пока Ynison запишет, где остановились, но не дольше 3 секунд.
    pub fn leave(&self) {
        let (done, wait) = mpsc::channel();
        self.send(Cmd::Leave(done));
        let _ = wait.recv_timeout(Duration::from_secs(3));
    }

    /// Приостановить воспроизведение, освободить аудиовыход и закрыть Ynison, оставив поток движка живым.
    pub fn suspend(&self) -> mpsc::Receiver<()> {
        let (done, wait) = mpsc::channel();
        self.send(Cmd::Suspend(done));
        wait
    }

    /// Сразу запоминаем выбранное время, иначе бегунок на миг вернётся к старой позиции.
    pub fn seek(&self, seconds: f32) -> Option<f32> {
        let mut s = self.shared.lock().unwrap();
        if !seconds.is_finite() || s.loading || s.track.is_none() || s.duration <= 0.0 {
            return None;
        }
        let seconds = seconds.clamp(0.0, s.duration);
        let request = s.seek_request.wrapping_add(1);
        self.tx.send(Msg::Seek { seconds, track_generation: s.track_generation, request }).ok()?;
        s.seek_request = request;
        s.position = seconds;
        Some(seconds)
    }

    pub fn state(&self) -> Shared {
        self.shared.lock().unwrap().clone()
    }

    /// Быстрое чтение `(position, playing)` без клонирования очереди и метаданных (для 60 FPS анимаций).
    pub fn playback_clock(&self) -> (f32, bool) {
        let s = self.shared.lock().unwrap();
        (s.position, s.playing)
    }

    pub fn is_liked(&self, id: &str) -> bool {
        self.likes.lock().unwrap().contains(id)
    }

    pub fn is_disliked(&self, id: &str) -> bool {
        self.dislikes.lock().unwrap().contains(id)
    }
}
