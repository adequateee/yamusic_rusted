//! Мост кинетической типографики и синхронизированных текстов (Веха 4).

use std::sync::{Mutex, OnceLock};

use yamusic_core::api::SyncLine;
use yamusic_core::audio::meter::AudioMeter;
use yamusic_core::config::{Config, KineticConfig};
use yamusic_core::kinetic::{
    KineticEngine, KineticFrame, KineticWord, ViewportMode, LAYOUT_NAMES, TRANSITION_NAMES,
};

use crate::player_bridge::{self, SyncLineDto};

struct KineticState {
    engine: KineticEngine,
    lines: Vec<SyncLine>,
    cfg: KineticConfig,
}

static KINETIC: OnceLock<Mutex<KineticState>> = OnceLock::new();
static ZERO_METER: OnceLock<AudioMeter> = OnceLock::new();

fn kinetic_state() -> &'static Mutex<KineticState> {
    KINETIC.get_or_init(|| {
        Mutex::new(KineticState {
            engine: KineticEngine::new(),
            lines: Vec::new(),
            cfg: Config::load().kinetic,
        })
    })
}

fn zero_meter() -> &'static AudioMeter {
    ZERO_METER.get_or_init(AudioMeter::new)
}

fn finite_clamp(v: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        fallback
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct KineticWordDto {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub rot: f32,
    pub scale: f32,
    pub alpha: f32,
    pub hot: f32,
    pub role: i32,
    pub font: i32,
    pub deco: i32,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct KineticFrameDto {
    pub words: Vec<KineticWordDto>,
    pub prev_words: Vec<KineticWordDto>,
    pub next_line: String,
    pub adlib: String,
    pub ghost_text: String,
    pub ghost_alpha: f32,
    pub ghost_offset: f32,
    pub ghost_font: i32,
    pub running: bool,
    pub cam_x: f32,
    pub cam_y: f32,
    pub cam_scale: f32,
    pub cam_rot: f32,
    pub beat: f32,
    pub energy: f32,
    pub flash: f32,
    pub layout_name: String,
    pub transition_name: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct KineticConfigDto {
    pub preset: u8,
    pub layout_mode: i32,
    pub transition_mode: i32,
    pub camera_mode: u8,
    pub camera_amount: f32,
    pub reactivity: f32,
    pub font_style: u8,
    pub outline_accents: bool,
    pub palette: u8,
    pub font_scale: f32,
    pub speed: f32,
    pub glow: bool,
    pub flashes: bool,
    pub show_next_line: bool,
    pub fps_mode: u8,
}

impl From<&KineticConfig> for KineticConfigDto {
    fn from(c: &KineticConfig) -> Self {
        Self {
            preset: c.preset,
            layout_mode: c.layout_mode,
            transition_mode: c.transition_mode,
            camera_mode: c.camera_mode,
            camera_amount: c.camera_amount,
            reactivity: c.reactivity,
            font_style: c.font_style,
            outline_accents: c.outline_accents,
            palette: c.palette,
            font_scale: c.font_scale,
            speed: c.speed,
            glow: c.glow,
            flashes: c.flashes,
            show_next_line: c.show_next_line,
            fps_mode: c.fps_mode,
        }
    }
}

impl From<KineticConfigDto> for KineticConfig {
    fn from(c: KineticConfigDto) -> Self {
        Self {
            preset: c.preset,
            layout_mode: c.layout_mode,
            transition_mode: c.transition_mode,
            camera_mode: c.camera_mode,
            camera_amount: finite_clamp(c.camera_amount, 0.0, 2.0, 1.0),
            reactivity: finite_clamp(c.reactivity, 0.0, 2.0, 1.0),
            font_style: c.font_style,
            outline_accents: c.outline_accents,
            palette: c.palette,
            font_scale: finite_clamp(c.font_scale, 0.7, 1.5, 1.0),
            speed: finite_clamp(c.speed, 0.6, 1.6, 1.0),
            glow: c.glow,
            flashes: c.flashes,
            show_next_line: c.show_next_line,
            fps_mode: c.fps_mode,
        }
    }
}

fn word_to_dto(w: KineticWord) -> KineticWordDto {
    KineticWordDto {
        text: w.text,
        x: w.x,
        y: w.y,
        rot: w.rot,
        scale: w.scale,
        alpha: w.alpha,
        hot: w.hot,
        role: w.role,
        font: w.font,
        deco: w.deco,
    }
}

fn frame_to_dto(f: KineticFrame) -> KineticFrameDto {
    KineticFrameDto {
        words: f.words.into_iter().map(word_to_dto).collect(),
        prev_words: f.prev_words.into_iter().map(word_to_dto).collect(),
        next_line: f.next_line,
        adlib: f.adlib,
        ghost_text: f.ghost_text,
        ghost_alpha: f.ghost_alpha,
        ghost_offset: f.ghost_offset,
        ghost_font: f.ghost_font,
        running: f.running,
        cam_x: f.cam_x,
        cam_y: f.cam_y,
        cam_scale: f.cam_scale,
        cam_rot: f.cam_rot,
        beat: f.beat,
        energy: f.energy,
        flash: f.flash,
        layout_name: f.layout_name.to_string(),
        transition_name: f.transition_name.to_string(),
    }
}

/// Устанавливает строки синхронного текста для кинетического движка и сбрасывает сцену.
#[uniffi::export]
pub fn kinetic_set_lyrics(lines: Vec<SyncLineDto>) {
    let mut st = kinetic_state().lock().unwrap_or_else(|e| e.into_inner());
    st.lines = lines
        .into_iter()
        .map(|l| SyncLine {
            from: l.from_sec,
            to: None,
            text: l.text,
        })
        .collect();
    st.engine.reset();
}

/// Вычисляет очередной кадр кинетической типографики с учётом формата экрана и аудиометра.
#[uniffi::export]
pub fn kinetic_tick(
    pos_sec: f32,
    playing: bool,
    motion: bool,
    aspect_ratio: f32,
) -> KineticFrameDto {
    let meter_arc = player_bridge::audio_meter();
    let meter = match meter_arc.as_deref() {
        Some(m) => m,
        None => zero_meter(),
    };
    let viewport = ViewportMode::from_aspect(aspect_ratio);
    let mut st = kinetic_state().lock().unwrap_or_else(|e| e.into_inner());
    let KineticState {
        engine,
        lines,
        cfg,
    } = &mut *st;
    let frame = engine.tick(pos_sec, playing, motion, viewport, lines, meter, cfg);
    frame_to_dto(frame)
}

/// Сбрасывает внутреннее состояние кинетического движка.
#[uniffi::export]
pub fn kinetic_reset() {
    let mut st = kinetic_state().lock().unwrap_or_else(|e| e.into_inner());
    st.engine.reset();
}

/// Привязывает интерполированные часы движка к следующей позиции (при перемотке).
#[uniffi::export]
pub fn kinetic_snap_clock() {
    let mut st = kinetic_state().lock().unwrap_or_else(|e| e.into_inner());
    st.engine.snap_clock();
}

/// Возвращает названия всех композиций кинетической типографики.
#[uniffi::export]
pub fn kinetic_layout_names() -> Vec<String> {
    LAYOUT_NAMES.iter().map(|s| (*s).to_string()).collect()
}

/// Возвращает названия всех стилей переходов кинетической типографики.
#[uniffi::export]
pub fn kinetic_transition_names() -> Vec<String> {
    TRANSITION_NAMES.iter().map(|s| (*s).to_string()).collect()
}

/// Возвращает текущую конфигурацию кинетической типографики.
#[uniffi::export]
pub fn kinetic_get_config() -> KineticConfigDto {
    let cfg = Config::load().kinetic;
    if let Ok(mut st) = kinetic_state().lock() {
        st.cfg = cfg.clone();
    }
    KineticConfigDto::from(&cfg)
}

/// Сохраняет конфигурацию кинетической типографики и перестраивает текущую раскладку.
#[uniffi::export]
pub fn kinetic_set_config(cfg: KineticConfigDto) {
    let next: KineticConfig = cfg.into();
    let mut full = Config::load();
    full.kinetic = next.clone();
    full.save();

    let mut st = kinetic_state().lock().unwrap_or_else(|e| e.into_inner());
    st.cfg = next;
    st.engine.invalidate_layout();
}
