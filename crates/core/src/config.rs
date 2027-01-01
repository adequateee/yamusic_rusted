//! Настройки (config.json), папка данных приложения и лог.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Длина кроссфейда, когда его включают в настройках.
pub const CROSSFADE_SECS: u32 = 6;
/// Сколько секунд можно выбрать ползунком кроссфейда.
pub const CROSSFADE_RANGE: std::ops::RangeInclusive<u32> = 1..=10;
/// Шаг громкости перехваченным колесом клавиатуры по умолчанию, в процентах.
pub const VOLUME_KEYS_STEP_DEFAULT: u8 = 5;
/// Допустимый диапазон шага громкости для перехвата колеса клавиатуры, в процентах.
pub const VOLUME_KEYS_STEP_RANGE: std::ops::RangeInclusive<u8> = 1..=10;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    /// Токен OAuth в памяти. На диске лежит зашифрованным (`token_sealed`) или в `0o600`-файле (`token_plain`).
    #[serde(skip)]
    pub token: Option<String>,
    #[serde(skip)]
    pub refresh_token: Option<String>,
    /// Значения, реально прочитанные из `*_sealed`, чтобы отличать временный сбой keyring от нового токена.
    #[serde(skip)]
    token_from_sealed: Option<String>,
    #[serde(skip)]
    refresh_from_sealed: Option<String>,
    #[serde(skip)]
    vk_token_from_sealed: Option<String>,
    /// Токены под DPAPI или в связке ключей Linux (src/secret.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    token_sealed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_sealed: Option<String>,
    /// Токен открытым текстом: старый формат, Android или Linux без связки ключей. Как только
    /// спрятать есть куда, при запуске переносится в `*_sealed`.
    #[serde(rename = "token", skip_serializing_if = "Option::is_none")]
    token_plain: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_plain: Option<String>,
    /// Unix-время, когда токен истечёт.
    pub token_expires: Option<u64>,
    pub volume: f32,
    pub discord_enabled: bool,
    pub discord_app_id: String,
    /// system / light / dark
    pub theme: String,
    /// 0 превосходное, 1 оптимальное, 2 экономичное
    pub quality: u8,
    pub eq_on: bool,
    pub eq_preset: usize,
    pub eq_preamp: f32,
    pub eq_gains: [f32; 10],
    /// Язык интерфейса Яндекса: ru, en, uz, kk — уходит в Accept-Language.
    pub lang: String,
    pub navbar_collapsed: bool,
    pub hide_nav_trends: bool,
    pub hide_nav_concerts: bool,
    pub hide_nav_nonmusic: bool,
    /// smooth — все анимации, lite — без анимаций и с урезанными кэшами.
    pub mode: String,
    /// Рамка оконного окружения: на Linux — как у KDE, на Windows — стандартное окно. Иначе своя.
    pub system_frame: bool,
    /// Куда скачивать треки. Пусто — Музыка\Яндекс Музыка.
    pub download_dir: String,
    /// Скачивать FLAC, если он есть у трека.
    pub download_flac: bool,
    /// Громкость в децибелах, а не квадратом положения ползунка.
    pub log_volume: bool,
    /// Перехват колеса и клавиш громкости на Windows:
    /// 0 — выключено, 1 — всегда (Shift — системная), 2 — только при воспроизведении (Shift — системная),
    /// 3 — только с зажатым Shift.
    pub volume_keys_mode: u8,
    /// Шаг изменения громкости при перехвате колеса клавиатуры, в процентах (`1..=10`).
    pub volume_keys_step: u8,
    /// Блоки главной и «Книг и подкастов», которые скрыл пользователь.
    pub hidden_blocks: Vec<HiddenBlock>,
    /// Раз в полчаса спрашивать GitHub о новой версии.
    pub check_updates: bool,
    /// «Треки 18+» в меню профиля.
    pub allow_explicit: bool,
    /// Добавлять треки в конец плейлиста, а не в начало.
    pub add_to_end: bool,
    /// Пятно «Моей волны» движется. Выключено: анимация всё время тратит процессор.
    pub wave_motion: bool,
    /// Настройки конструктора экрана «Моя волна».
    pub wave_layout: WaveLayoutConfig,
    /// Прозрачный стеклянный фон (Acrylic на Windows 11).
    pub glass: bool,
    /// Цветной градиент обложки и волны поверх стеклянного фона.
    pub glass_gradient: bool,
    /// Сколько секунд треки перетекают друг в друга; ноль — без кроссфейда.
    pub crossfade_secs: u32,
    /// Длина кроссфейда с ползунка, запоминается и при выключенном.
    pub crossfade_len: u32,
    /// Обычное окно при выходе, в пикселях экрана. На Wayland места окна не узнать.
    pub window_pos: Option<[i32; 2]>,
    pub window_size: Option<[u32; 2]>,
    pub window_maximized: bool,
    /// Место мини-плеера при выходе.
    pub mini_pos: Option<[i32; 2]>,
    /// Горячие клавиши, которые поменял пользователь: действие → клавиши по ячейкам, "" — пусто.
    pub hotkeys: std::collections::BTreeMap<String, Vec<String>>,
    /// Токен VK в памяти. На Windows/Linux с keyring зашифрован, иначе хранится в 0o600 config.json.
    #[serde(skip)]
    pub vk_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vk_token_sealed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vk_token_plain: Option<String>,
    /// Клиент VK, которым получен токен ("android" | "web"), чтобы совпадал User-Agent.
    pub vk_client: String,
    pub vk_user_id: Option<String>,
    pub vk_name: Option<String>,
    /// Выбранные пользователем плейлисты VK в левом меню.
    pub vk_pins: Vec<crate::api::Pin>,
    /// Добирать отсутствующие обложки треков VK через Яндекс Музыку / Deezer / iTunes.
    pub vk_cover_lookup: bool,
    /// Поведение при смене режима «Яндекс ↔ VK», когда играет волна:
    /// 0 — переключить после текущего трека, 1 — сразу, 2 — вручную.
    pub vk_wave_switch: u8,
    /// Показывать кнопку переключения между Моей волной и VK Миксом на экране волны.
    pub show_wave_switch_btn: bool,
    /// Доля треков Яндекс Музыки в миксе волн («Яндекс + VK»), в процентах (`10..=90`).
    pub mix_wave_ratio: u8,
    /// Режим смешивания волн: 0 — чередование по балансу, 1 — блоками по 2, 2 — случайно.
    pub mix_wave_pattern: u8,
    /// Сохранять скачанные обложки на диске, чтобы не загружать их повторно.
    pub cover_disk_cache: bool,
    /// Режим кинетической типографики на экране текста трека (вместо обычной ленты).
    pub lyrics_kinetic: bool,
    /// Настройки кинетических текстов (композиции, переходы, камера, шрифты, реакция на бас, FPS).
    pub kinetic: KineticConfig,
    /// Глобальный переключатель подмены треков и внешних источников (включено по умолчанию).
    pub overrides_enabled: bool,
    /// Пользовательские HTTPS-ссылки на манифесты подмен (list_v2.json или flat list.json).
    pub override_sources: Vec<String>,
    /// Версия миграции стандартных источников подмен (`0` -> добавляет `FKCENSOR_S3_URL` один раз).
    pub override_sources_v: u8,
    /// Подменять аудиопоток из внешних источников.
    pub override_audio: bool,
    /// Подменять метаданные и обложки треков, альбомов и исполнителей.
    pub override_metadata: bool,
    /// Восстанавливать недоступные (`available: false`) треки и альбомы.
    pub override_albums: bool,
    /// Разрешать локальные замены аудиофайлов, заданные пользователем.
    pub override_local: bool,
    /// Автоматически искать замену недоступным трекам Яндекса в подключённом VK Музыке.
    pub override_vk_fallback: bool,
}

/// Параметры нативного режима кинетической типографики.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct KineticConfig {
    /// Пресет: 0 — Сбалансированный, 1 — Драйв, 2 — Кино, 3 — Постер, 4 — Хаос, 5 — Свой.
    pub preset: u8,
    /// Композиция: -1 — авто (все 38), -2 — динамичные, -3 — кино, -4 — постерные, 0..37 — конкретная.
    pub layout_mode: i32,
    /// Переход: -1 — микс (все 22), -2 — плавные, -3 — ударные, 0..21 — конкретный.
    pub transition_mode: i32,
    /// Режим камеры: 0 — Авто, 1 — Слежение, 2 — Поток, 3 — Монтаж, 4 — Лёгкий, 5 — Выкл.
    pub camera_mode: u8,
    /// Интенсивность движения камеры (`0.0..=2.0`).
    pub camera_amount: f32,
    /// Реакция на бас и удары бита (`0.0..=2.0`).
    pub reactivity: f32,
    /// Шрифт: 0 — YS Headline, 1 — Контурный, 2 — Глянец-контур, 3 — Постерный, 4 — Антиква, 5 — Моно, 6 — Микс.
    pub font_style: u8,
    /// Выделять акцентные или второстепенные слова полым контурным шрифтом.
    pub outline_accents: bool,
    /// Палитра: 0 — Из обложки, 1 — Белоснежная, 2 — Неон, 3 — Кислота, 4 — Золото.
    pub palette: u8,
    /// Масштаб шрифта (`0.7..=1.5`).
    pub font_scale: f32,
    /// Скорость анимаций (`0.6..=1.6`).
    pub speed: f32,
    /// Фоновое басовое свечение.
    pub glow: bool,
    /// Световые вспышки на сильных ударах баса.
    pub flashes: bool,
    /// Показывать превью следующей строки внизу сцены.
    pub show_next_line: bool,
    /// Частота кадров: 0 — Авто (VSync, до 240 Гц), 1 — 120 Гц, 2 — 60 Гц.
    pub fps_mode: u8,
}

impl Default for KineticConfig {
    fn default() -> Self {
        Self {
            preset: 0,
            layout_mode: -1,
            transition_mode: -1,
            camera_mode: 0,
            camera_amount: 1.0,
            reactivity: 1.0,
            font_style: 6,
            outline_accents: true,
            palette: 0,
            font_scale: 1.0,
            speed: 1.0,
            glow: true,
            flashes: true,
            show_next_line: true,
            fps_mode: 0,
        }
    }
}

impl KineticConfig {
    /// Применяет один из готовых пресетов (`0..=4`), сохраняя `fps_mode` и `show_next_line`.
    pub fn apply_preset(&mut self, preset: u8) {
        self.preset = preset.min(4);
        match self.preset {
            // Сбалансированный
            0 => {
                self.layout_mode = -1;
                self.transition_mode = -1;
                self.camera_mode = 0;
                self.camera_amount = 1.0;
                self.reactivity = 1.0;
                self.font_style = 6;
                self.outline_accents = true;
                self.font_scale = 1.0;
                self.speed = 1.0;
                self.glow = true;
                self.flashes = true;
            }
            // Драйв / Хайп
            1 => {
                self.layout_mode = -2;
                self.transition_mode = -3;
                self.camera_mode = 3;
                self.camera_amount = 1.45;
                self.reactivity = 1.6;
                self.font_style = 3;
                self.outline_accents = true;
                self.font_scale = 1.12;
                self.speed = 1.25;
                self.glow = true;
                self.flashes = true;
            }
            // Кино / Спокойный
            2 => {
                self.layout_mode = -3;
                self.transition_mode = -2;
                self.camera_mode = 4;
                self.camera_amount = 0.65;
                self.reactivity = 0.65;
                self.font_style = 0;
                self.outline_accents = false;
                self.font_scale = 0.96;
                self.speed = 0.85;
                self.glow = true;
                self.flashes = false;
            }
            // Постер / Контур
            3 => {
                self.layout_mode = -4;
                self.transition_mode = -1;
                self.camera_mode = 1;
                self.camera_amount = 0.9;
                self.reactivity = 1.1;
                self.font_style = 1;
                self.outline_accents = true;
                self.font_scale = 1.08;
                self.speed = 1.05;
                self.glow = true;
                self.flashes = true;
            }
            // Хаос
            _ => {
                self.layout_mode = -1;
                self.transition_mode = -1;
                self.camera_mode = 3;
                self.camera_amount = 1.75;
                self.reactivity = 1.85;
                self.font_style = 6;
                self.outline_accents = true;
                self.font_scale = 1.15;
                self.speed = 1.35;
                self.glow = true;
                self.flashes = true;
            }
        }
    }
}

/// Положение и видимость одного блока конструктора экрана «Моя волна».
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct WaveBlockPos {
    pub visible: bool,
    /// Доля ширины рабочей области (`0.05..=0.95`).
    pub x: f32,
    /// Доля высоты рабочей области (`0.05..=0.95`).
    pub y: f32,
}

impl Default for WaveBlockPos {
    fn default() -> Self {
        Self::new(true, 0.5, 0.5)
    }
}

impl WaveBlockPos {
    pub const fn new(visible: bool, x: f32, y: f32) -> Self {
        Self { visible, x, y }
    }

    pub fn clamped(self) -> Self {
        Self {
            visible: self.visible,
            x: if self.x.is_finite() { self.x.clamp(0.05, 0.95) } else { 0.5 },
            y: if self.y.is_finite() { self.y.clamp(0.05, 0.95) } else { 0.5 },
        }
    }
}

/// Настройки конструктора экрана «Моя волна» (пресеты, позиции 6 блоков, стили элементов).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct WaveLayoutConfig {
    /// Пресет: 0 — Классика, 1 — Обложка в центре, 2 — Винил, 3 — Минимализм, 4 — Свой.
    pub preset: u8,
    /// Колесо вайбов: 0 — скрыто, 1 — слева, 2 — справа.
    pub wheel_pos: u8,
    /// Показывать фоновое световое пятно.
    pub blob_show: bool,
    /// Яркость пятна в процентах (`20..=100`).
    pub blob_opacity: u8,
    /// Масштаб пятна в процентах (`60..=160`).
    pub blob_scale: u16,
    /// Размер обложки в логических пикселях (`64..=320`).
    pub cover_size: u16,
    /// Скругление обложки в процентах от полустороны (`0..=100`, `100` = круг).
    pub cover_radius: u8,
    /// Мягкая тень под обложкой.
    pub cover_shadow: bool,
    /// Масштаб шрифта исполнителей в процентах (`50..=130`).
    pub artist_scale: u16,
    /// Максимальная высота блока исполнителей в логических пикселях (`120..=360`).
    pub artist_height: u16,
    /// Стиль блока трека: 0 — капсула, 1 — полоса со временем, 2 — компакт.
    pub track_style: u8,
    /// Ширина блока трека/прогресса в логических пикселях (`260..=560`).
    pub track_width: u16,
    /// Масштаб кнопок управления в процентах (`75..=140`).
    pub controls_scale: u16,
    /// Стиль кнопок управления: 0 — круг Play, 1 — минимализм.
    pub controls_style: u8,
    /// Автоматически раздвигать и адаптировать блоки, чтобы они не наслаивались.
    pub avoid_overlap: bool,
    /// Показывать кнопку конструктора в углу экрана «Моя волна».
    pub constructor_enabled: bool,
    /// Позиции и видимость блоков (0..=5).
    pub source: WaveBlockPos,
    pub artists: WaveBlockPos,
    pub cover: WaveBlockPos,
    pub track: WaveBlockPos,
    pub controls: WaveBlockPos,
    pub pills: WaveBlockPos,
}

impl Default for WaveLayoutConfig {
    fn default() -> Self {
        Self::from_preset(0)
    }
}

impl WaveLayoutConfig {
    pub fn from_preset(preset: u8) -> Self {
        match preset {
            // Обложка в центре
            1 => Self {
                preset: 1,
                wheel_pos: 0,
                blob_show: true,
                blob_opacity: 90,
                blob_scale: 115,
                cover_size: 240,
                cover_radius: 22,
                cover_shadow: true,
                artist_scale: 65,
                artist_height: 160,
                track_style: 1,
                track_width: 420,
                controls_scale: 100,
                controls_style: 0,
                avoid_overlap: true,
                constructor_enabled: false,
                source: WaveBlockPos::new(true, 0.50, 0.06),
                artists: WaveBlockPos::new(true, 0.50, 0.61),
                cover: WaveBlockPos::new(true, 0.50, 0.35),
                track: WaveBlockPos::new(true, 0.50, 0.73),
                controls: WaveBlockPos::new(true, 0.50, 0.85),
                pills: WaveBlockPos::new(true, 0.50, 0.94),
            },
            // Винил
            2 => Self {
                preset: 2,
                wheel_pos: 1,
                blob_show: true,
                blob_opacity: 85,
                blob_scale: 110,
                cover_size: 220,
                cover_radius: 100,
                cover_shadow: true,
                artist_scale: 70,
                artist_height: 160,
                track_style: 1,
                track_width: 380,
                controls_scale: 105,
                controls_style: 0,
                avoid_overlap: true,
                constructor_enabled: false,
                source: WaveBlockPos::new(true, 0.50, 0.06),
                artists: WaveBlockPos::new(true, 0.50, 0.60),
                cover: WaveBlockPos::new(true, 0.50, 0.35),
                track: WaveBlockPos::new(true, 0.50, 0.72),
                controls: WaveBlockPos::new(true, 0.50, 0.84),
                pills: WaveBlockPos::new(true, 0.50, 0.94),
            },
            // Минимализм
            3 => Self {
                preset: 3,
                wheel_pos: 0,
                blob_show: true,
                blob_opacity: 55,
                blob_scale: 90,
                cover_size: 160,
                cover_radius: 20,
                cover_shadow: true,
                artist_scale: 60,
                artist_height: 144,
                track_style: 2,
                track_width: 360,
                controls_scale: 95,
                controls_style: 1,
                avoid_overlap: true,
                constructor_enabled: false,
                source: WaveBlockPos::new(false, 0.50, 0.07),
                artists: WaveBlockPos::new(true, 0.50, 0.59),
                cover: WaveBlockPos::new(true, 0.50, 0.38),
                track: WaveBlockPos::new(true, 0.50, 0.70),
                controls: WaveBlockPos::new(true, 0.50, 0.82),
                pills: WaveBlockPos::new(false, 0.50, 0.92),
            },
            // Классика (0 и любой неизвестный индекс)
            _ => Self {
                preset: 0,
                wheel_pos: 1,
                blob_show: true,
                blob_opacity: 80,
                blob_scale: 100,
                cover_size: 96,
                cover_radius: 16,
                cover_shadow: false,
                artist_scale: 100,
                artist_height: 240,
                track_style: 0,
                track_width: 346,
                controls_scale: 100,
                controls_style: 0,
                avoid_overlap: true,
                constructor_enabled: false,
                source: WaveBlockPos::new(true, 0.50, 0.06),
                artists: WaveBlockPos::new(true, 0.50, 0.28),
                cover: WaveBlockPos::new(true, 0.50, 0.52),
                track: WaveBlockPos::new(true, 0.50, 0.67),
                controls: WaveBlockPos::new(true, 0.50, 0.79),
                pills: WaveBlockPos::new(true, 0.50, 0.90),
            },
        }
    }

    pub fn wheel_pos(&self) -> u8 { self.wheel_pos.min(2) }
    pub fn blob_opacity(&self) -> u8 { self.blob_opacity.clamp(20, 100) }
    pub fn blob_scale(&self) -> u16 { self.blob_scale.clamp(60, 160) }
    pub fn cover_size(&self) -> u16 { self.cover_size.clamp(64, 320) }
    pub fn cover_radius(&self) -> u8 { self.cover_radius.min(100) }
    pub fn artist_scale(&self) -> u16 { self.artist_scale.clamp(50, 130) }
    pub fn artist_height(&self) -> u16 { self.artist_height.clamp(120, 360) }
    pub fn track_style(&self) -> u8 { self.track_style.min(2) }
    pub fn track_width(&self) -> u16 { self.track_width.clamp(260, 560) }
    pub fn controls_scale(&self) -> u16 { self.controls_scale.clamp(75, 140) }
    pub fn controls_style(&self) -> u8 { self.controls_style.min(1) }

    pub fn block(&self, idx: u8) -> WaveBlockPos {
        let b = match idx {
            0 => self.source,
            1 => self.artists,
            2 => self.cover,
            3 => self.track,
            4 => self.controls,
            _ => self.pills,
        };
        b.clamped()
    }

    pub fn block_mut(&mut self, idx: u8) -> &mut WaveBlockPos {
        match idx {
            0 => &mut self.source,
            1 => &mut self.artists,
            2 => &mut self.cover,
            3 => &mut self.track,
            4 => &mut self.controls,
            _ => &mut self.pills,
        }
    }

    /// Вычисляет итоговые прямоугольники всех 6 блоков с учётом защиты от наложений.
    pub fn resolve(&self, input: WaveResolveInput) -> WaveResolvedLayout {
        let stage_x = input.stage_x;
        let stage_w = input.stage_w.max(320.0);
        let stage_h = input.stage_h.max(360.0);
        let margin = 14.0_f32;
        let mut gap = 12.0_f32;
        let avail_h = (stage_h - 2.0 * margin).max(200.0);

        let pos = [
            self.block(0),
            self.block(1),
            self.block(2),
            self.block(3),
            self.block(4),
            self.block(5),
        ];
        let active = [
            pos[0].visible && input.has_track_or_edit,
            pos[1].visible,
            pos[2].visible && input.has_track_or_edit,
            pos[3].visible && input.has_track_or_edit,
            pos[4].visible,
            pos[5].visible && input.show_pills,
        ];

        let col_width = |x: f32| -> f32 {
            if (x - 0.5).abs() < 0.05 {
                stage_w
            } else {
                (2.0 * x.min(1.0 - x) * stage_w).clamp(180.0, stage_w)
            }
        };

        let mut w = [0.0_f32; 6];
        let mut h = [0.0_f32; 6];

        w[0] = col_width(pos[0].x);
        h[0] = if input.has_context { 48.0 } else { 34.0 };

        w[1] = col_width(pos[1].x);
        h[1] = (self.artist_height() as f32).min(stage_h * 0.45);

        let cov_sz = (self.cover_size() as f32).min(stage_w - 32.0).min(stage_h * 0.55).max(64.0);
        w[2] = cov_sz;
        h[2] = cov_sz;

        let style = self.track_style();
        let trk_pad = if style == 0 { 208.0 } else { 16.0 };
        let inner_w = (self.track_width() as f32).min((stage_w - trk_pad).max(120.0)).max(120.0);
        w[3] = if style == 0 { 208.0 + inner_w } else { inner_w };
        h[3] = match style {
            0 => 64.0,
            1 => 76.0,
            _ => 54.0,
        };

        let sc = self.controls_scale() as f32 / 100.0;
        h[4] = 64.0 * sc;
        w[4] = 176.0 * sc;

        w[5] = input.pills_w.max(140.0).min(stage_w);
        h[5] = 40.0;

        let clamp_cx = |idx: usize, width: f32| -> f32 {
            let half = width * 0.5;
            (pos[idx].x * stage_w).clamp(half, (stage_w - half).max(half))
        };

        let mut cx = [0.0_f32; 6];
        for i in 0..6 {
            cx[i] = clamp_cx(i, w[i]);
        }

        let mut top = [0.0_f32; 6];
        for i in 0..6 {
            top[i] = (pos[i].y * stage_h - h[i] * 0.5).clamp(0.0, (stage_h - h[i]).max(0.0));
        }

        if self.avoid_overlap {
            let mut ord: Vec<usize> = (0..6).filter(|&i| active[i]).collect();
            ord.sort_by(|&a, &b| {
                pos[a].y.partial_cmp(&pos[b].y).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(&b))
            });

            let x_overlaps = |a: usize, b: usize, cx_arr: &[f32; 6], w_arr: &[f32; 6]| -> bool {
                let al = cx_arr[a] - w_arr[a] * 0.5;
                let ar = cx_arr[a] + w_arr[a] * 0.5;
                let bl = cx_arr[b] - w_arr[b] * 0.5;
                let br = cx_arr[b] + w_arr[b] * 0.5;
                al < br + 8.0 && bl < ar + 8.0
            };

            let max_chain = |ord: &[usize], cx_arr: &[f32; 6], w_arr: &[f32; 6], h_arr: &[f32; 6], g: f32| -> f32 {
                let mut dp = [0.0_f32; 6];
                let mut best = 0.0_f32;
                for (k, &u) in ord.iter().enumerate() {
                    let mut val = h_arr[u];
                    for (m, &prev) in ord.iter().enumerate().take(k) {
                        if x_overlaps(prev, u, cx_arr, w_arr) {
                            val = val.max(dp[m] + g + h_arr[u]);
                        }
                    }
                    dp[k] = val;
                    if val > best {
                        best = val;
                    }
                }
                best
            };

            // 1) Сначала ужимаем лишнюю высоту блока исполнителей до 96px.
            let mut chain = max_chain(&ord, &cx, &w, &h, gap);
            if chain > avail_h && active[1] && h[1] > 96.0 {
                let cut = (chain - avail_h).min(h[1] - 96.0);
                h[1] -= cut;
                chain = max_chain(&ord, &cx, &w, &h, gap);
            }

            // 2) Затем пропорционально сжимаем исполнителей (до 56px) и обложку (до 64px).
            if chain > avail_h {
                for _ in 0..4 {
                    let excess = chain - avail_h;
                    if excess <= 0.1 {
                        break;
                    }
                    let art_room = if active[1] { (h[1] - 56.0).max(0.0) } else { 0.0 };
                    let cov_room = if active[2] { (h[2] - 64.0).max(0.0) } else { 0.0 };
                    let total_room = art_room + cov_room;
                    if total_room <= 0.1 {
                        break;
                    }
                    let shrink = excess.min(total_room);
                    if active[1] && art_room > 0.0 {
                        h[1] -= shrink * (art_room / total_room);
                    }
                    if active[2] && cov_room > 0.0 {
                        h[2] -= shrink * (cov_room / total_room);
                        w[2] = h[2];
                        cx[2] = clamp_cx(2, w[2]);
                    }
                    chain = max_chain(&ord, &cx, &w, &h, gap);
                }
            }

            // 3) На экстремально низкой высоте сжимаем кнопки управления (до 48px) и зазор (до 4px).
            if chain > avail_h {
                if active[4] && h[4] > 48.0 {
                    let cut = (chain - avail_h).min(h[4] - 48.0);
                    h[4] -= cut;
                    w[4] = h[4] * 2.75;
                    cx[4] = clamp_cx(4, w[4]);
                    chain = max_chain(&ord, &cx, &w, &h, gap);
                }
                if chain > avail_h {
                    gap = 4.0;
                }
            }

            // Пересчитываем предпочтительные верхние края после возможного сжатия.
            for &u in &ord {
                top[u] = (pos[u].y * stage_h - h[u] * 0.5).clamp(margin, (stage_h - margin - h[u]).max(margin));
            }

            // Проход сверху вниз: раздвигаем пересекающиеся по X блоки вниз.
            for k in 0..ord.len() {
                let u = ord[k];
                let mut t = top[u].max(margin);
                for &prev in &ord[..k] {
                    if x_overlaps(prev, u, &cx, &w) {
                        t = t.max(top[prev] + h[prev] + gap);
                    }
                }
                top[u] = t;
            }

            // Проход снизу вверх: возвращаем цепочку в пределы [margin, stage_h - margin].
            for k in (0..ord.len()).rev() {
                let u = ord[k];
                let mut t = top[u].min((stage_h - margin - h[u]).max(margin));
                for &next in &ord[(k + 1)..] {
                    if x_overlaps(u, next, &cx, &w) {
                        t = t.min(top[next] - gap - h[u]);
                    }
                }
                top[u] = t;
            }

            for &u in &ord {
                top[u] = top[u].clamp(margin, (stage_h - margin - h[u]).max(margin));
            }
        }

        let mut blocks = [WaveRect::default(); 6];
        for i in 0..6 {
            blocks[i] = WaveRect {
                x: stage_x + cx[i] - w[i] * 0.5,
                y: top[i],
                w: w[i],
                h: h[i],
            };
        }
        WaveResolvedLayout { blocks }
    }
}

/// Прямоугольник блока экрана «Моя волна» в логических пикселях.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaveRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Параметры текущей сцены для вычисления раскладки без наложений.
#[derive(Clone, Copy, Debug)]
pub struct WaveResolveInput {
    pub stage_x: f32,
    pub stage_w: f32,
    pub stage_h: f32,
    pub has_track_or_edit: bool,
    pub has_context: bool,
    pub show_pills: bool,
    pub pills_w: f32,
}

/// Итоговые позиции и размеры всех 6 блоков экрана «Моя волна».
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaveResolvedLayout {
    pub blocks: [WaveRect; 6],
}

/// Блок запоминается по id из скелета: он постоянный («recommended_playlists»), а заголовок
/// меняется («Летняя» → «Осенняя»). Заголовок — только чтобы показать список в настройках.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct HiddenBlock {
    pub id: String,
    pub title: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            token: None,
            refresh_token: None,
            token_from_sealed: None,
            refresh_from_sealed: None,
            vk_token_from_sealed: None,
            token_sealed: None,
            refresh_sealed: None,
            token_plain: None,
            refresh_plain: None,
            token_expires: None,
            volume: 0.6,
            discord_enabled: true,
            discord_app_id: String::new(),
            theme: "system".into(),
            quality: 0,
            eq_on: false,
            eq_preset: 1,
            eq_preamp: 1.0,
            eq_gains: [0.0; 10],
            lang: "ru".into(),
            navbar_collapsed: false,
            hide_nav_trends: false,
            hide_nav_concerts: false,
            hide_nav_nonmusic: false,
            mode: "smooth".into(),
            system_frame: false,
            download_dir: String::new(),
            download_flac: false,
            log_volume: false,
            volume_keys_mode: 0,
            volume_keys_step: VOLUME_KEYS_STEP_DEFAULT,
            hidden_blocks: Vec::new(),
            check_updates: true,
            allow_explicit: true,
            add_to_end: false,
            wave_motion: true,
            wave_layout: WaveLayoutConfig::default(),
            glass: cfg!(windows),
            glass_gradient: true,
            crossfade_secs: 0,
            crossfade_len: CROSSFADE_SECS,
            window_pos: None,
            window_size: None,
            window_maximized: false,
            mini_pos: None,
            hotkeys: Default::default(),
            vk_token: None,
            vk_token_sealed: None,
            vk_token_plain: None,
            vk_client: "android".into(),
            vk_user_id: None,
            vk_name: None,
            vk_pins: Vec::new(),
            vk_cover_lookup: true,
            vk_wave_switch: 0,
            show_wave_switch_btn: true,
            mix_wave_ratio: 50,
            mix_wave_pattern: 0,
            cover_disk_cache: true,
            lyrics_kinetic: false,
            kinetic: KineticConfig::default(),
            overrides_enabled: true,
            override_sources: crate::data::overrides::default_sources(),
            override_sources_v: 0,
            override_audio: true,
            override_metadata: true,
            override_albums: true,
            override_local: true,
            override_vk_fallback: false,
        }
    }
}

/// Платформенный адаптер хранилища секретов.
#[derive(Clone, Copy)]
pub struct Secrets {
    pub open: fn(&str) -> Option<String>,
    pub seal: fn(&str, &str) -> Option<String>,
    pub forget: fn(&str),
}

struct Env {
    dir: PathBuf,
    cache_dir: PathBuf,
    secrets: Secrets,
}

static ENV: OnceLock<Env> = OnceLock::new();
static SAVE_LOCK: Mutex<()> = Mutex::new(());
static SAVE_SEQ: AtomicU64 = AtomicU64::new(0);

fn noop_open(_: &str) -> Option<String> {
    None
}

fn noop_seal(_: &str, _: &str) -> Option<String> {
    None
}

fn noop_forget(_: &str) {}

const NOOP_SECRETS: Secrets = Secrets { open: noop_open, seal: noop_seal, forget: noop_forget };

impl Secrets {
    /// Заглушка хранилища секретов для платформ с изолированной папкой данных.
    pub const fn noop() -> Self {
        NOOP_SECRETS
    }
}

/// Задать папки настроек, кэша и хранилище секретов до первого обращения к конфигу.
pub fn init(dir: PathBuf, cache_dir: PathBuf, secrets: Secrets) {
    let _ = ENV.set(Env { dir, cache_dir, secrets });
}

fn secrets() -> Secrets {
    ENV.get().map_or(NOOP_SECRETS, |e| e.secrets)
}

/// Папка настроек внутри `base` с тихим переносом старых имён (`yamusic-lite`, `yawave`).
pub fn resolve_app_dir(base: &Path) -> PathBuf {
    let dir = base.join("yamusic_rusted");
    if !dir.exists() {
        if let Some(old) = ["yamusic-lite", "yawave"].iter().map(|n| base.join(n)).find(|p| p.exists()) {
            if std::fs::rename(&old, &dir).is_err() {
                return old;
            }
        }
    }
    dir
}

/// Папка данных приложения (%APPDATA%\yamusic_rusted или ~/.config/yamusic_rusted).
pub fn dir() -> PathBuf {
    ENV.get().map(|e| e.dir.clone()).unwrap_or_else(|| std::env::temp_dir().join("yamusic_rusted"))
}

/// Папка кэша скачанных шрифтов и значков.
pub fn cache_dir() -> PathBuf {
    ENV.get().map(|e| e.cache_dir.clone()).unwrap_or_else(|| std::env::temp_dir().join("yamusic_rusted"))
}

impl Config {
    /// Длина кроссфейда.
    pub fn crossfade(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.crossfade_secs.into())
    }

    /// Длина кроссфейда с ползунка в допустимых пределах.
    pub fn crossfade_len(&self) -> u32 {
        self.crossfade_len.clamp(*CROSSFADE_RANGE.start(), *CROSSFADE_RANGE.end())
    }

    /// Шаг громкости для перехвата колеса клавиатуры в допустимых пределах (`1..=10`%).
    pub fn volume_keys_step(&self) -> u8 {
        self.volume_keys_step.clamp(*VOLUME_KEYS_STEP_RANGE.start(), *VOLUME_KEYS_STEP_RANGE.end())
    }

    /// Доля треков Яндекс Музыки в миксе волн в допустимых пределах (`10..=90`%).
    pub fn mix_wave_ratio(&self) -> u8 {
        self.mix_wave_ratio.clamp(10, 90)
    }

    pub fn load() -> Self {
        let path = dir().join("config.json");
        let mut c = match std::fs::read_to_string(&path) {
            Ok(s) => Self::parse(&s).unwrap_or_else(|| {
                // Испорченный файл не затираем молча: копия остаётся рядом с правами 0o600.
                let _ = write_private(&dir().join("config.json.bad"), s.as_bytes());
                let (c, bad) = Self::parse_by_field(&s);
                log(format!("config.json не читается целиком, сброшены: {}; копия в config.json.bad", bad.join(", ")));
                c
            }),
            Err(_) => Config::default(),
        };
        let sec = secrets();
        let mut need_save = false;

        let load_secret = |sealed: &mut Option<String>, plain: &mut Option<String>, name: &str| -> (Option<String>, Option<String>, bool) {
            let from_sealed = sealed.as_deref().and_then(sec.open);
            let plain_val = plain.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
            let value = from_sealed.clone().or_else(|| plain_val.clone());
            // Сохраняем при загрузке только если на диске лежит открытый токен И его реально можно убрать (уже запечатан или seal() сработал).
            match (&from_sealed, &plain_val) {
                (Some(_), Some(_)) => {
                    *plain = None;
                    (value, from_sealed, true)
                }
                (None, Some(t)) => {
                    if let Some(s) = (sec.seal)(name, t) {
                        *sealed = Some(s);
                        *plain = None;
                        (value, Some(t.clone()), true)
                    } else {
                        (value, None, false)
                    }
                }
                _ => (value, from_sealed, false),
            }
        };

        let (tok, tok_from, tok_mig) = load_secret(&mut c.token_sealed, &mut c.token_plain, "token");
        c.token = tok;
        c.token_from_sealed = tok_from;
        need_save |= tok_mig;

        let (ref_tok, ref_from, ref_mig) = load_secret(&mut c.refresh_sealed, &mut c.refresh_plain, "refresh");
        c.refresh_token = ref_tok;
        c.refresh_from_sealed = ref_from;
        need_save |= ref_mig;

        let (vk_tok, vk_from, vk_mig) = load_secret(&mut c.vk_token_sealed, &mut c.vk_token_plain, "vk_token");
        c.vk_token = vk_tok;
        c.vk_token_from_sealed = vk_from;
        need_save |= vk_mig;

        if c.token.is_none() && c.token_sealed.is_some() {
            log("сохранённый токен не прочитался (другая учётная запись, связка ключей заперта или в ней нет записи?) — нужно войти заново");
        }
        if need_save {
            c.save();
        }
        c
    }

    fn parse(s: &str) -> Option<Self> {
        serde_json::from_str(s).ok()
    }

    /// Настройки по одной: одно нечитаемое значение (например, `null` вместо числа после NaN)
    /// сбрасывает только себя, а не весь файл вместе со входом. Второе — имена сброшенных.
    fn parse_by_field(s: &str) -> (Self, Vec<String>) {
        let Ok(serde_json::Value::Object(file)) = serde_json::from_str(s) else { return (Config::default(), vec!["всё".into()]) };
        let Ok(mut merged) = serde_json::to_value(Config::default()) else { return (Config::default(), vec!["всё".into()]) };
        let mut c = Config::default();
        let mut bad = Vec::new();
        for (key, value) in file {
            let mut probe = merged.clone();
            probe[key.as_str()] = value;
            if let Ok(parsed) = serde_json::from_value::<Config>(probe.clone()) {
                merged = probe;
                c = parsed;
            } else {
                bad.push(key);
            }
        }
        (c, bad)
    }

    pub fn save(&mut self) {
        let _guard = SAVE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = std::fs::create_dir_all(dir());
        let sec = secrets();
        Self::prepare_secret_for_disk(
            &sec,
            "token",
            &self.token,
            &mut self.token_from_sealed,
            &mut self.token_sealed,
            &mut self.token_plain,
        );
        Self::prepare_secret_for_disk(
            &sec,
            "refresh",
            &self.refresh_token,
            &mut self.refresh_from_sealed,
            &mut self.refresh_sealed,
            &mut self.refresh_plain,
        );
        Self::prepare_secret_for_disk(
            &sec,
            "vk_token",
            &self.vk_token,
            &mut self.vk_token_from_sealed,
            &mut self.vk_token_sealed,
            &mut self.vk_token_plain,
        );
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let path = dir().join("config.json");
            let seq = SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp = dir().join(format!("config.json.{}.{seq}.tmp", std::process::id()));
            if write_private(&tmp, s.as_bytes()).is_ok() {
                if std::fs::rename(&tmp, &path).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    fn prepare_secret_for_disk(
        sec: &Secrets,
        name: &str,
        value: &Option<String>,
        from_sealed: &mut Option<String>,
        sealed: &mut Option<String>,
        plain: &mut Option<String>,
    ) {
        match value {
            Some(t) => {
                if from_sealed.as_deref() == Some(t.as_str()) && sealed.is_some() {
                    // Этот токен уже запечатан в текущей сессии или при загрузке.
                    *plain = None;
                } else if let Some(s) = (sec.seal)(name, t) {
                    *sealed = Some(s);
                    *from_sealed = Some(t.clone());
                    *plain = None;
                } else {
                    // Новый токен, а спрятать некуда: сбрасываем устаревший sealed и пишем в 0o600 plain.
                    *sealed = None;
                    *from_sealed = None;
                    *plain = Some(t.clone());
                }
            }
            None => {
                // Токен не прочитался (keyring заперт) — sealed не трогаем; очищают только forget_*.
                *plain = None;
            }
        }
    }

    /// Выход или токен отозван: убрать и из памяти, и с диска.
    pub fn forget_token(&mut self) {
        self.token = None;
        self.token_from_sealed = None;
        self.token_sealed = None;
        self.token_plain = None;
        (secrets().forget)("token");
    }

    pub fn forget_refresh(&mut self) {
        self.refresh_token = None;
        self.refresh_from_sealed = None;
        self.refresh_sealed = None;
        self.refresh_plain = None;
        (secrets().forget)("refresh");
    }

    pub fn forget_vk_token(&mut self) {
        self.vk_token = None;
        self.vk_token_from_sealed = None;
        self.vk_token_sealed = None;
        self.vk_token_plain = None;
        self.vk_user_id = None;
        self.vk_name = None;
        (secrets().forget)("vk_token");
    }
}

/// На Linux без связки ключей токен лежит открытым текстом, поэтому файл сразу создаётся
/// только для владельца, а не получает права после записи.
fn write_private(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
        // Права задаются только новому файлу, у оставшегося старого .tmp они бы не поменялись.
        let _ = std::fs::remove_file(path);
    }
    o.open(path)?.write_all(data)
}

/// Ошибка вместе с причинами. reqwest сам пишет только «error sending request», а что
/// случилось на самом деле (DNS, TLS, прокси, таймаут), лежит в source().
pub fn chain(e: &dyn std::error::Error) -> String {
    let mut s = e.to_string();
    let mut src = e.source();
    while let Some(x) = src {
        s.push_str(": ");
        s.push_str(&x.to_string());
        src = x.source();
    }
    s
}

/// Лог в log.txt папки настроек.
pub fn log(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    #[cfg(debug_assertions)]
    eprintln!("{msg}");
    let _ = std::fs::create_dir_all(dir());
    let path = dir().join("log.txt");
    if std::fs::metadata(&path).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{t}] {msg}");
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}


#[cfg(test)]
#[test]
fn bad_value_resets_only_itself() {
    let s = r#"{"volume": null, "theme": "dark", "crossfade_secs": 6, "eq_gains": [1.0]}"#;
    assert!(Config::parse(s).is_none());
    let (c, mut bad) = Config::parse_by_field(s);
    bad.sort();
    assert_eq!(bad, ["eq_gains", "volume"]);
    assert_eq!(c.theme, "dark");
    assert_eq!(c.crossfade_secs, 6);
    assert_eq!(c.volume, Config::default().volume);
    assert_eq!(c.eq_gains, Config::default().eq_gains);
}

#[cfg(test)]
#[test]
fn prepare_secret_does_not_keep_stale_sealed_for_new_token() {
    let sec = Secrets::noop();
    let mut from_sealed = Some("same".to_string());
    let mut sealed = Some("old_sealed".to_string());
    let mut plain = None;
    // Тот же токен, что был прочитан из sealed → при временном сбое seal() оставляем sealed.
    Config::prepare_secret_for_disk(&sec, "token", &Some("same".into()), &mut from_sealed, &mut sealed, &mut plain);
    assert_eq!(sealed.as_deref(), Some("old_sealed"));
    assert_eq!(plain, None);
    // Новый токен, а seal() недоступен → старый sealed сбрасывается, пишется plain.
    Config::prepare_secret_for_disk(&sec, "token", &Some("new".into()), &mut from_sealed, &mut sealed, &mut plain);
    assert_eq!(sealed, None);
    assert_eq!(from_sealed, None);
    assert_eq!(plain.as_deref(), Some("new"));
}

#[cfg(test)]
#[test]
fn prepare_secret_updates_in_memory_sealed_state_after_fresh_seal() {
    let working = Secrets {
        open: |_| None,
        seal: |_name, val| Some(format!("sealed:{val}")),
        forget: |_| {},
    };
    let mut from_sealed = None;
    let mut sealed = None;
    let mut plain = None;
    Config::prepare_secret_for_disk(&working, "token", &Some("fresh".into()), &mut from_sealed, &mut sealed, &mut plain);
    assert_eq!(sealed.as_deref(), Some("sealed:fresh"));
    assert_eq!(from_sealed.as_deref(), Some("fresh"));
    assert_eq!(plain, None);
    // Последующее сохранение при временном сбое keyring не должно откатываться в plain.
    let failing = Secrets::noop();
    Config::prepare_secret_for_disk(&failing, "token", &Some("fresh".into()), &mut from_sealed, &mut sealed, &mut plain);
    assert_eq!(sealed.as_deref(), Some("sealed:fresh"));
    assert_eq!(plain, None);
}

#[cfg(test)]
#[test]
fn volume_keys_defaults_and_clamping() {
    let mut cfg = Config::default();
    assert_eq!(cfg.volume_keys_mode, 0);
    assert_eq!(cfg.volume_keys_step(), VOLUME_KEYS_STEP_DEFAULT);
    cfg.volume_keys_step = 0;
    assert_eq!(cfg.volume_keys_step(), 1);
    cfg.volume_keys_step = 50;
    assert_eq!(cfg.volume_keys_step(), 10);
}

#[cfg(test)]
#[test]
fn wave_layout_presets_and_clamping() {
    for p in 0..=3 {
        let layout = WaveLayoutConfig::from_preset(p);
        assert_eq!(layout.preset, p);
        assert_eq!(layout.cover_size(), layout.cover_size);
        let json = serde_json::to_string(&layout).unwrap();
        let parsed: WaveLayoutConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, layout);
    }
    let mut cfg = WaveLayoutConfig::default();
    assert_eq!(cfg.preset, 0);
    assert_eq!(cfg.cover_size(), 96);
    assert_eq!(cfg.wheel_pos(), 1);

    cfg.wheel_pos = 9;
    cfg.blob_opacity = 1;
    cfg.blob_scale = 500;
    cfg.cover_size = 1000;
    cfg.cover_radius = 200;
    cfg.artist_scale = 10;
    cfg.artist_height = 50;
    cfg.track_style = 9;
    cfg.track_width = 900;
    cfg.controls_scale = 10;
    cfg.controls_style = 9;
    assert_eq!(cfg.wheel_pos(), 2);
    assert_eq!(cfg.blob_opacity(), 20);
    assert_eq!(cfg.blob_scale(), 160);
    assert_eq!(cfg.cover_size(), 320);
    assert_eq!(cfg.cover_radius(), 100);
    assert_eq!(cfg.artist_scale(), 50);
    assert_eq!(cfg.artist_height(), 120);
    assert_eq!(cfg.track_style(), 2);
    assert_eq!(cfg.track_width(), 560);
    assert_eq!(cfg.controls_scale(), 75);
    assert_eq!(cfg.controls_style(), 1);

    *cfg.block_mut(2) = WaveBlockPos::new(false, 2.0, -1.0);
    assert_eq!(cfg.block(2), WaveBlockPos::new(false, 0.95, 0.05));
    *cfg.block_mut(5) = WaveBlockPos::new(true, f32::NAN, 0.42);
    assert_eq!(cfg.block(5), WaveBlockPos::new(true, 0.5, 0.42));
}

#[cfg(test)]
fn rects_overlap(a: WaveRect, b: WaveRect) -> bool {
    a.x < b.x + b.w - 0.5 && b.x < a.x + a.w - 0.5 && a.y < b.y + b.h - 0.5 && b.y < a.y + a.h - 0.5
}

#[cfg(test)]
#[test]
fn wave_layout_no_overlaps_at_min_window_and_large_cover() {
    let mut cfg = WaveLayoutConfig::from_preset(0);
    cfg.cover_size = 320;
    let res = cfg.resolve(WaveResolveInput {
        stage_x: 24.0,
        stage_w: 700.0,
        stage_h: 600.0,
        has_track_or_edit: true,
        has_context: false,
        show_pills: true,
        pills_w: 180.0,
    });
    for (i, &r) in res.blocks.iter().enumerate() {
        assert!(r.y >= -0.1 && r.y + r.h <= 600.1, "block {i} out of bounds: {r:?}");
        for (j, &other) in res.blocks.iter().enumerate().skip(i + 1) {
            assert!(!rects_overlap(r, other), "blocks {i} and {j} overlap: {r:?} vs {other:?}");
        }
    }
}

#[cfg(test)]
#[test]
fn wave_layout_all_presets_overlap_free() {
    for p in 0..=3 {
        let cfg = WaveLayoutConfig::from_preset(p);
        for &h in &[640.0_f32, 800.0, 1080.0] {
            let res = cfg.resolve(WaveResolveInput {
                stage_x: 24.0,
                stage_w: 720.0,
                stage_h: h,
                has_track_or_edit: true,
                has_context: false,
                show_pills: true,
                pills_w: 180.0,
            });
            let active: Vec<usize> = (0..6)
                .filter(|&i| cfg.block(i as u8).visible)
                .collect();
            for &i in &active {
                let r = res.blocks[i];
                assert!(r.y >= -0.1 && r.y + r.h <= h + 0.1, "preset {p} h={h} block {i} out: {r:?}");
            }
            for (idx, &i) in active.iter().enumerate() {
                for &j in &active[(idx + 1)..] {
                    assert!(!rects_overlap(res.blocks[i], res.blocks[j]), "preset {p} h={h} {i}/{j} overlap");
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn wave_layout_side_by_side_blocks_stay_aligned() {
    let mut cfg = WaveLayoutConfig::from_preset(0);
    cfg.cover_size = 160;
    cfg.track_style = 2;
    cfg.track_width = 280;
    cfg.cover = WaveBlockPos::new(true, 0.25, 0.60);
    cfg.track = WaveBlockPos::new(true, 0.75, 0.60);
    let res = cfg.resolve(WaveResolveInput {
        stage_x: 0.0,
        stage_w: 900.0,
        stage_h: 720.0,
        has_track_or_edit: true,
        has_context: false,
        show_pills: true,
        pills_w: 160.0,
    });
    let cov_cy = res.blocks[2].y + res.blocks[2].h * 0.5;
    let trk_cy = res.blocks[3].y + res.blocks[3].h * 0.5;
    assert!((cov_cy - trk_cy).abs() < 1.0, "expected side-by-side alignment, got {cov_cy} vs {trk_cy}");
}

#[cfg(test)]
#[test]
fn wave_layout_overlap_allowed_when_disabled() {
    let mut cfg = WaveLayoutConfig::from_preset(0);
    cfg.avoid_overlap = false;
    cfg.cover_size = 240;
    cfg.cover = WaveBlockPos::new(true, 0.50, 0.50);
    cfg.track = WaveBlockPos::new(true, 0.50, 0.50);
    let res = cfg.resolve(WaveResolveInput {
        stage_x: 0.0,
        stage_w: 800.0,
        stage_h: 700.0,
        has_track_or_edit: true,
        has_context: false,
        show_pills: true,
        pills_w: 160.0,
    });
    assert!(rects_overlap(res.blocks[2], res.blocks[3]));
}
