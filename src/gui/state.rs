//! Состояние интерфейса окна десктопа.

use super::*;

pub(super) const SEARCH_TRACK_KIND: &str = "track";

pub(super) struct ListDownload {
    pub(super) uid: String,
    pub(super) list_key: String,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) done: usize,
    pub(super) total: usize,
    pub(super) active_id: Option<String>,
}

impl ListDownload {
    pub(super) fn matches(&self, uid: &str, list_key: Option<&str>) -> bool {
        let Some(key) = list_key else { return false };
        self.uid == uid && self.list_key == Self::key(uid, key)
    }

    pub(super) fn stop_for(&self, uid: &str, list_key: Option<&str>) -> Option<&AtomicBool> {
        self.matches(uid, list_key).then_some(&self.stop)
    }

    pub(super) fn pct(&self) -> i32 {
        (self.done * 100).checked_div(self.total).map_or(0, |p| p.min(100) as i32)
    }

    pub(super) fn key(uid: &str, key: &str) -> String {
        if key == "likes" { format!("playlist:{uid}:3") } else { key.to_string() }
    }
}

pub(super) struct State {
    pub(super) cfg: Config,
    pub(super) dark: bool,
    pub(super) uid: String,
    /// Пока пользователь ничего не включил, плеер показывается пустым — как в официальном приложении.
    pub(super) started: bool,
    pub(super) plus_warned: bool,
    pub(super) likes_private: bool,
    pub(super) wheel: Vec<crate::api::WheelItem>,
    pub(super) liked_albums: std::collections::HashSet<String>,
    pub(super) liked_playlists: std::collections::HashSet<String>,
    pub(super) pending_playlist_likes: HashMap<String, Arc<()>>,
    pub(super) playlist_card_menu: Option<(String, String)>,
    pub(super) play_target_request: u64,
    /// «Смотреть всё»: ключ страницы, её вкладки и выбранная вкладка.
    pub(super) grid_key: Option<String>,
    pub(super) grid_titles: HashMap<String, String>,
    pub(super) grid: Vec<(String, Vec<Card>)>,
    pub(super) grid_tab: usize,
    pub(super) landing_key: Option<String>,
    pub(super) landing_titles: HashMap<String, String>,
    pub(super) net: Option<Net>,
    pub(super) ym_pins: Vec<Pin>,
    pub(super) pins: Vec<Pin>,
    pub(super) playlists: Vec<Playlist>,
    pub(super) albums: Vec<Album>,
    pub(super) coll_shown: Option<Arc<Data>>,
    pub(super) my_artists_top_shown: Option<Arc<Data>>,
    pub(super) pl_tab: usize,
    pub(super) album_tab: usize,
    pub(super) list_key: Option<String>,
    pub(super) list_shown: Option<Arc<Data>>,
    pub(super) list_covers_recent: covers::Recent,
    pub(super) view: Vec<usize>,
    pub(super) history: Vec<scroll_memory::Visit>,
    pub(super) forward: Vec<scroll_memory::Visit>,
    pub(super) track_id: Option<String>,
    pub(super) loaded_cover_px: u32,
    pub(super) toast_timer: Option<Timer>,
    pub(super) cfg_save_timer: Option<Timer>,
    pub(super) toast_cover_gen: u64,
    pub(super) cover_view_gen: u64,
    pub(super) cards: HashMap<String, Vec<Card>>,
    pub(super) search_shown: Option<Arc<Data>>,
    pub(super) results_key: Option<String>,
    pub(super) results_shown: Option<Arc<Data>>,
    pub(super) results: Vec<Track>,
    pub(super) search_timer: Option<Timer>,
    pub(super) recognize_cancel: Option<Arc<AtomicBool>>,
    pub(super) recognize_gen: u64,
    pub(super) recognize_paused_player: bool,
    pub(super) chart: Vec<Track>,
    pub(super) search_history: Vec<crate::api::SearchHistoryEntry>,
    pub(super) vk_section_tracks: HashMap<String, (String, Vec<Track>)>,
    pub(super) artist_key: Option<String>,
    pub(super) artist_shown: Option<Arc<Data>>,
    pub(super) artist_tracks: Vec<Track>,
    pub(super) liked_artists: std::collections::HashSet<String>,
    /// None, пока список не пришёл с сервера.
    pub(super) disliked_artists: Option<std::collections::HashSet<String>>,
    pub(super) menu_track: Option<Track>,
    /// Только что созданный плейлист: когда откроется, сразу править название.
    pub(super) rename_key: Option<String>,
    pub(super) menu_playlists: Vec<Playlist>,
    /// Картинка, у которой открыли меню «Скопировать изображение».
    pub(super) menu_image: Option<Image>,
    pub(super) lyrics_for: Option<String>,
    pub(super) lyrics_track: Option<String>,
    pub(super) lyrics: Vec<crate::api::SyncLine>,
    /// Текст без меток времени: все строки видны, прокрутка свободная.
    pub(super) lyrics_static: bool,
    /// Пользовательское смещение синхронных субтитров для текущего трека, секунды.
    pub(super) lyrics_offset: f32,
    pub(super) kinetic: kinetic::KineticEngine,
    pub(super) lyric_target: i32,
    pub(super) lyrics_wheel_timer: Option<Timer>,
    pub(super) lyrics_mouse_timer: Option<Timer>,
    pub(super) resize_rescale_timer: Option<Timer>,
    pub(super) queue_ids: Vec<String>,
    pub(super) blob_src: Option<SharedPixelBuffer<Rgba8Pixel>>,
    pub(super) blob_requested: bool,
    pub(super) vibe_key: Option<(bool, Option<[u8; 3]>)>,
    /// Анимация пятна: таймер есть, только пока волна играет на экране.
    pub(super) trailer: Option<yamusic_core::player::trailer::Trailer>,
    /// Настройки «Моей волны» с сервера, выбранный вариант в каждой группе и картинки вариантов.
    pub(super) wave_tune: Vec<(crate::api::WaveSettingGroup, usize, Vec<Image>)>,
    /// Аккаунт и ключ списка, для которого можно отменить загрузку.
    pub(super) download: Option<ListDownload>,
    /// Текущая QR-сессия VK для ввода 6-значного кода, если включится `status == 5` (`NEED_OTP`).
    pub(super) vk_qr_session: Option<crate::vk_auth::QrSession>,
    /// Кэш уже отправленного в UI анализа трека и формата, чтобы не обновлять модель каждые 200 мс.
    pub(super) analysis_shown: Option<(Option<crate::analyze::TrackAnalysis>, String)>,
    /// Кэш уже отправленного в UI состояния стемов и микшера.
    pub(super) stems_shown: Option<(
        yamusic_core::audio::stem_types::StemState,
        yamusic_core::audio::stem_types::StemMixSnapshot,
        bool,
        bool,
    )>,
    pub(super) plays_sent: u64,
}

impl State {
    pub(super) fn download_stop(&self) -> Option<&AtomicBool> {
        self.list_shown.as_ref()?;
        self.download.as_ref()?.stop_for(&self.uid, self.list_key.as_deref())
    }
}


