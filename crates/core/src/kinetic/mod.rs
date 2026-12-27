//! Нативный движок кинетической типографики для полноэкранного режима текста песен.
//!
//! Модули:
//! - `layouts.rs` — 38 процедурных типографических композиций, отделение эдлибов, декор и подбор шрифтов.
//! - `transitions.rs` — 22 стиля входа слов и ухода предыдущей строки.
//! - `mod.rs` — 60–240 Гц интерполированные часы, 6 режимов камеры, вспышки, эхо-слои и сборка кадра.

pub mod layouts;
pub mod transitions;

use std::time::Instant;

use crate::api::SyncLine;
use crate::audio::meter::AudioMeter;
use crate::config::KineticConfig;

use layouts::{build_line_slots, pick_layout, WordSlot};
use transitions::{enter_transform, exit_transform, pick_transition};

pub use layouts::{LAYOUT_COUNT, LAYOUT_NAMES};
pub use transitions::{TRANSITION_COUNT, TRANSITION_NAMES};

const BASE_EXIT_DURATION: f32 = 0.36;
const BASE_APPEAR_DURATION: f32 = 0.25;

/// Одно слово кинетической сцены (независимо от UI-фреймворка).
#[derive(Clone, Debug, PartialEq)]
pub struct KineticWord {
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

/// Формат области вывода кинетической сцены.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewportMode {
    Landscape,
    Split,
    Portrait,
}

impl ViewportMode {
    pub fn from_split(split_mode: bool) -> Self {
        if split_mode {
            Self::Split
        } else {
            Self::Landscape
        }
    }

    pub fn from_aspect(aspect: f32) -> Self {
        if aspect < 0.72 {
            Self::Portrait
        } else if aspect < 1.15 {
            Self::Split
        } else {
            Self::Landscape
        }
    }
}

#[derive(Clone, Debug)]
struct ExitingWord {
    text: String,
    x: f32,
    y: f32,
    rot: f32,
    scale: f32,
    alpha: f32,
    role: i32,
    font: i32,
    deco: i32,
}

/// Один вычисленный кадр кинетической сцены.
pub struct KineticFrame {
    pub words: Vec<KineticWord>,
    pub prev_words: Vec<KineticWord>,
    pub next_line: String,
    pub adlib: String,
    pub ghost_text: String,
    pub ghost_alpha: f32,
    pub ghost_offset: f32,
    pub ghost_font: i32,
    /// `true`, пока сцена реально анимируется (на паузе затухает в `false` и гасит VSync → 0% CPU/GPU).
    pub running: bool,
    pub cam_x: f32,
    pub cam_y: f32,
    pub cam_scale: f32,
    pub cam_rot: f32,
    pub beat: f32,
    pub energy: f32,
    pub flash: f32,
    pub layout_name: &'static str,
    pub transition_name: &'static str,
}

/// Состояние кинетического движка между кадрами.
pub struct KineticEngine {
    current_idx: Option<usize>,
    slots: Vec<WordSlot>,
    adlib: String,
    ghost_text: String,
    ghost_font: i32,
    last_rendered: Vec<KineticWord>,
    exiting: Vec<ExitingWord>,
    exit_elapsed: f32,
    exit_transition: usize,
    last_layout: usize,
    last_transition: usize,
    last_viewport: ViewportMode,
    cam_x: f32,
    cam_y: f32,
    cam_rot: f32,
    cut_kick: f32,
    flash: f32,
    smooth_energy: f32,
    smooth_beat: f32,
    clock_pos: f32,
    last_raw_pos: f32,
    clock_ready: bool,
    scene_time: f32,
    last_tick: Option<Instant>,
    dirty_layout: bool,
}

impl Default for KineticEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl KineticEngine {
    pub fn new() -> Self {
        Self {
            current_idx: None,
            slots: Vec::new(),
            adlib: String::new(),
            ghost_text: String::new(),
            ghost_font: 1,
            last_rendered: Vec::new(),
            exiting: Vec::new(),
            exit_elapsed: BASE_EXIT_DURATION,
            exit_transition: 0,
            last_layout: usize::MAX,
            last_transition: usize::MAX,
            last_viewport: ViewportMode::Split,
            cam_x: 0.0,
            cam_y: 0.0,
            cam_rot: 0.0,
            cut_kick: 0.0,
            flash: 0.0,
            smooth_energy: 0.0,
            smooth_beat: 0.0,
            clock_pos: 0.0,
            last_raw_pos: 0.0,
            clock_ready: false,
            scene_time: 0.0,
            last_tick: None,
            dirty_layout: false,
        }
    }

    pub fn reset(&mut self) {
        self.current_idx = None;
        self.slots.clear();
        self.adlib.clear();
        self.ghost_text.clear();
        self.last_rendered.clear();
        self.exiting.clear();
        self.exit_elapsed = BASE_EXIT_DURATION;
        self.last_layout = usize::MAX;
        self.last_transition = usize::MAX;
        self.cam_x = 0.0;
        self.cam_y = 0.0;
        self.cam_rot = 0.0;
        self.cut_kick = 0.0;
        self.flash = 0.0;
        self.smooth_energy = 0.0;
        self.smooth_beat = 0.0;
        self.clock_pos = 0.0;
        self.last_raw_pos = 0.0;
        self.clock_ready = false;
        self.scene_time = 0.0;
        self.last_tick = None;
        self.dirty_layout = false;
    }

    pub fn invalidate_layout(&mut self) {
        self.dirty_layout = true;
    }

    /// Мгновенно привязывает интерполированные часы к следующей позиции (при сдвиге смещения или перемотке).
    pub fn snap_clock(&mut self) {
        self.clock_ready = false;
    }

    /// Проверка лимита FPS (`0` = Авто/VSync до 240 Гц, `1` = 120 Гц, `2` = 60 Гц).
    pub fn should_render_now(&self, fps_mode: u8) -> bool {
        let min_dt = match fps_mode {
            1 => 1.0 / 122.0,
            2 => 1.0 / 62.0,
            _ => 1.0 / 245.0,
        };
        self.last_tick.is_none_or(|prev| prev.elapsed().as_secs_f32() >= min_dt)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        pos: f32,
        playing: bool,
        motion: bool,
        viewport: ViewportMode,
        lines: &[SyncLine],
        meter: &AudioMeter,
        cfg: &KineticConfig,
    ) -> KineticFrame {
        let now = Instant::now();
        let dt = self
            .last_tick
            .replace(now)
            .map_or(1.0 / 120.0, |prev| prev.elapsed().as_secs_f32().clamp(0.0005, 0.1));

        self.step(pos, dt, playing, motion, viewport, lines, meter.snapshot(), cfg)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        raw_pos: f32,
        dt: f32,
        playing: bool,
        motion: bool,
        viewport: ViewportMode,
        lines: &[SyncLine],
        audio: (f32, f32, f32),
        cfg: &KineticConfig,
    ) -> KineticFrame {
        let speed = cfg.speed.clamp(0.6, 1.6);
        let react = cfg.reactivity.clamp(0.0, 2.0);
        let cam_amt = cfg.camera_amount.clamp(0.0, 2.0);
        let appear_dur = (BASE_APPEAR_DURATION / speed).clamp(0.10, 0.45);
        let exit_dur = (BASE_EXIT_DURATION / speed).clamp(0.16, 0.60);

        if viewport != self.last_viewport {
            self.last_viewport = viewport;
            self.dirty_layout = true;
        }

        // Интерполируем позицию между 200-мс тиками плеера для плавных 120–240 FPS.
        if !self.clock_ready || !playing {
            self.clock_pos = raw_pos;
            self.last_raw_pos = raw_pos;
            self.clock_ready = true;
        } else {
            self.clock_pos += dt;
            let raw_changed = (raw_pos - self.last_raw_pos).abs() > 1e-4;
            if raw_changed {
                self.last_raw_pos = raw_pos;
                let err = raw_pos - self.clock_pos;
                if err.abs() > 0.35 {
                    self.clock_pos = raw_pos;
                } else {
                    self.clock_pos += err * 0.28;
                }
            } else if (self.clock_pos - raw_pos) > 0.35 {
                self.clock_pos = raw_pos + 0.35;
            }
        }
        let pos = self.clock_pos.max(0.0);

        let (audio_energy, _audio_bass, audio_beat) = audio;
        let (target_e, target_b) = if playing {
            ((audio_energy * react).clamp(0.0, 1.5), (audio_beat * react).clamp(0.0, 1.5))
        } else {
            (0.0, 0.0)
        };
        let e_rate = if target_e > self.smooth_energy { 20.0 } else { 8.0 };
        let b_rate = if target_b > self.smooth_beat { 38.0 } else { 11.0 };
        self.smooth_energy += (target_e - self.smooth_energy) * (1.0 - (-e_rate * dt).exp());
        self.smooth_beat += (target_b - self.smooth_beat) * (1.0 - (-b_rate * dt).exp());
        if !playing && self.smooth_energy < 0.005 {
            self.smooth_energy = 0.0;
        }
        if !playing && self.smooth_beat < 0.005 {
            self.smooth_beat = 0.0;
        }

        if motion && cfg.flashes && playing && target_b > 0.62 {
            let punch = ((target_b - 0.55) * 1.1).clamp(0.0, 1.0);
            if punch > self.flash {
                self.flash = punch;
            }
        }
        self.flash *= (-8.0 * dt).exp();
        if self.flash < 0.004 {
            self.flash = 0.0;
        }
        self.cut_kick *= (-9.0 * dt).exp();
        if self.cut_kick < 0.004 {
            self.cut_kick = 0.0;
        }

        if playing {
            self.scene_time += dt * (0.75 + 0.25 * speed);
        }
        if !self.exiting.is_empty() {
            self.exit_elapsed += dt;
            if self.exit_elapsed >= exit_dur {
                self.exiting.clear();
            }
        }

        let active_idx = find_active_line(lines, pos);
        if active_idx != self.current_idx {
            self.transition_line(active_idx, lines, cfg, viewport);
        } else if self.dirty_layout {
            self.dirty_layout = false;
            self.rebuild_current_slots(lines, cfg, viewport);
        }

        let beat = if motion { self.smooth_beat.min(1.3) } else { 0.0 };
        let energy = if motion { self.smooth_energy.min(1.2) } else { 0.0 };
        let cur_layout = if self.last_layout < LAYOUT_COUNT { self.last_layout } else { 0 };
        let cur_trans = if self.last_transition < TRANSITION_COUNT { self.last_transition } else { 0 };
        let (x_lo, x_hi) = if viewport == ViewportMode::Portrait { (0.06, 0.94) } else { (0.04, 0.96) };

        let mut words = Vec::with_capacity(self.slots.len());
        let mut focus_x = 0.50f32;
        let mut focus_y = 0.48f32;
        let mut line_appear = 0.0f32;

        if let Some(idx) = self.current_idx {
            if let Some(line) = lines.get(idx) {
                let line_dur = line_duration(lines, idx);
                let elapsed = (pos - line.from).max(0.0);
                let progress = (elapsed / line_dur).clamp(0.0, 1.0);
                line_appear = (elapsed / (appear_dur * 1.4)).clamp(0.0, 1.0);
                let is_wave = cur_layout == 8;
                let total_slots = self.slots.len();

                for (slot_i, slot) in self.slots.iter().enumerate() {
                    let word_start_sec = slot.t_start * line_dur;
                    let word_age = elapsed - word_start_sec;
                    if word_age < -0.015 {
                        words.push(KineticWord {
                            text: slot.text.clone(),
                            x: slot.x.clamp(0.06, 0.94),
                            y: slot.y.clamp(0.08, 0.90),
                            rot: slot.rot,
                            scale: slot.base_scale,
                            alpha: 0.0,
                            hot: 0.0,
                            role: slot.role,
                            font: slot.font,
                            deco: slot.deco,
                        });
                        continue;
                    }

                    let appear = if !motion {
                        1.0
                    } else {
                        ((word_age + 0.015) / appear_dur).clamp(0.0, 1.0)
                    };

                    let in_span = progress >= slot.t_start && progress <= slot.t_end + 0.06;
                    if in_span {
                        focus_x = slot.x;
                        focus_y = slot.y;
                    }
                    let hot = if in_span {
                        let span = (slot.t_end - slot.t_start).max(0.05);
                        let local = ((progress - slot.t_start) / span).clamp(0.0, 1.0);
                        (1.0 - local * 0.42).clamp(0.48, 1.0)
                    } else if progress > slot.t_end {
                        0.12
                    } else {
                        0.0
                    };

                    let (enter_dx, enter_dy, enter_scale, enter_rot, alpha) = if !motion {
                        (0.0, 0.0, 1.0, 0.0, 1.0)
                    } else {
                        enter_transform(cur_trans, appear, slot_i, total_slots, slot.col_frac)
                    };

                    let wave_dy = if motion && is_wave {
                        (self.scene_time * 3.1 + slot.phase).sin() * (0.014 + energy * 0.016)
                    } else if motion {
                        (self.scene_time * 1.8 + slot.phase).sin() * 0.003
                    } else {
                        0.0
                    };

                    let beat_kick = beat * (0.04 + hot * 0.11) + energy * 0.025;
                    let hot_boost = if in_span { 1.0 + hot * 0.07 } else { 1.0 };

                    let final_scale = (slot.base_scale * enter_scale * hot_boost * (1.0 + beat_kick)).clamp(0.35, 2.25);
                    let final_rot = slot.rot
                        + enter_rot
                        + if motion {
                            (self.scene_time * 1.2 + slot.phase).cos() * 0.50 * (0.5 + beat * 0.6)
                        } else {
                            0.0
                        };

                    words.push(KineticWord {
                        text: slot.text.clone(),
                        x: (slot.x + enter_dx).clamp(x_lo, x_hi),
                        y: (slot.y + enter_dy + wave_dy).clamp(0.06, 0.92),
                        rot: final_rot,
                        scale: final_scale,
                        alpha: alpha.clamp(0.0, 1.0),
                        hot,
                        role: slot.role,
                        font: slot.font,
                        deco: slot.deco,
                    });
                }
            }
        }
        self.last_rendered = words.clone();

        // Уходящая предыдущая строка.
        let mut prev_words = Vec::with_capacity(self.exiting.len());
        if motion && !self.exiting.is_empty() {
            let t = (self.exit_elapsed / exit_dur).clamp(0.0, 1.0);
            let total_exit = self.exiting.len();
            for (i, w) in self.exiting.iter().enumerate() {
                let (dx, dy, sm, dr, am) = exit_transform(self.exit_transition, t, i, total_exit, w.x);
                let a = (w.alpha * am).clamp(0.0, 1.0);
                if a <= 0.01 {
                    continue;
                }
                prev_words.push(KineticWord {
                    text: w.text.clone(),
                    x: (w.x + dx).clamp(-0.2, 1.2),
                    y: (w.y + dy).clamp(-0.2, 1.2),
                    rot: w.rot + dr,
                    scale: (w.scale * sm).clamp(0.2, 2.4),
                    alpha: a,
                    hot: 0.0,
                    role: w.role,
                    font: w.font,
                    deco: w.deco,
                });
            }
        }

        let next_line = if cfg.show_next_line {
            next_line_preview(lines, pos, self.current_idx)
        } else {
            String::new()
        };

        let (cam_x, cam_y, cam_scale, cam_rot) = self.compute_camera(dt, motion, cfg.camera_mode, cam_amt, beat, energy, focus_x, focus_y);

        // Призрачные контурные эхо-дубли позади плотной однострочной сцены (лёгкий фоновый шёпот).
        let ghost_alpha = if !self.ghost_text.is_empty() && self.current_idx.is_some() {
            (line_appear * (0.10 + beat * 0.08 + energy * 0.04)).clamp(0.0, 0.20)
        } else {
            0.0
        };
        let ghost_offset = if motion {
            1.0 + beat * 0.28 + (self.scene_time * 1.4).sin() * 0.08
        } else {
            1.0
        };

        // `running` становится `false` на паузе после затухания эффектов — гасит 240 Гц VSync в 0% CPU/GPU.
        let running = playing
            || !self.exiting.is_empty()
            || self.flash > 0.005
            || self.smooth_beat > 0.008
            || self.smooth_energy > 0.008
            || self.cut_kick > 0.008;

        KineticFrame {
            words,
            prev_words,
            next_line,
            adlib: if self.current_idx.is_some() { self.adlib.clone() } else { String::new() },
            ghost_text: if ghost_alpha > 0.01 { self.ghost_text.clone() } else { String::new() },
            ghost_alpha,
            ghost_offset,
            ghost_font: self.ghost_font,
            running,
            cam_x,
            cam_y,
            cam_scale,
            cam_rot,
            beat: beat.clamp(0.0, 1.0),
            energy: energy.clamp(0.0, 1.0),
            flash: self.flash.clamp(0.0, 1.0),
            layout_name: LAYOUT_NAMES[cur_layout],
            transition_name: TRANSITION_NAMES[cur_trans],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_camera(
        &mut self,
        dt: f32,
        motion: bool,
        mode: u8,
        amt: f32,
        beat: f32,
        energy: f32,
        focus_x: f32,
        focus_y: f32,
    ) -> (f32, f32, f32, f32) {
        if !motion || mode == 5 || amt <= 0.01 {
            return (0.0, 0.0, 1.0, 0.0);
        }
        let t = self.scene_time;
        let eff_mode = if mode == 0 {
            match self.current_idx.unwrap_or(0) % 4 {
                0 => 1,
                1 => 2,
                2 => 3,
                _ => 4,
            }
        } else {
            mode
        };

        let (tx, ty, trot, scale_add) = match eff_mode {
            1 => (
                (0.50 - focus_x) * 0.12 * amt + (t * 0.6).sin() * 0.008 * amt,
                (0.48 - focus_y) * 0.10 * amt + (t * 0.45).cos() * 0.007 * amt,
                (0.50 - focus_x) * 3.8 * amt,
                beat * 0.045 * amt + energy * 0.02 * amt,
            ),
            2 => (
                (t * 0.72).sin() * 0.022 * amt,
                (t * 0.54).cos() * 0.016 * amt - beat * 0.006 * amt,
                (t * 0.48).sin() * 2.0 * amt,
                beat * 0.04 * amt + energy * 0.025 * amt + self.cut_kick * 0.03 * amt,
            ),
            3 => (
                (t * 1.15).sin() * 0.015 * amt + (0.50 - focus_x) * 0.07 * amt,
                (t * 0.92).cos() * 0.012 * amt - beat * 0.012 * amt,
                (t * 0.85).sin() * 2.4 * amt + self.cut_kick * 2.0 * amt,
                beat * 0.072 * amt + energy * 0.03 * amt + self.cut_kick * 0.075 * amt,
            ),
            _ => (
                (t * 0.42).sin() * 0.009 * amt,
                (t * 0.34).cos() * 0.007 * amt,
                (t * 0.28).sin() * 0.8 * amt,
                beat * 0.025 * amt + energy * 0.012 * amt,
            ),
        };

        let follow = 1.0 - (-8.5 * dt).exp();
        self.cam_x += (tx - self.cam_x) * follow;
        self.cam_y += (ty - self.cam_y) * follow;
        self.cam_rot += (trot - self.cam_rot) * follow;

        (
            self.cam_x.clamp(-0.09, 0.09),
            self.cam_y.clamp(-0.07, 0.07),
            (1.0 + scale_add).clamp(0.92, 1.22),
            self.cam_rot.clamp(-6.0, 6.0),
        )
    }

    fn transition_line(&mut self, next_idx: Option<usize>, lines: &[SyncLine], cfg: &KineticConfig, viewport: ViewportMode) {
        let visible_prev: Vec<&KineticWord> = self.last_rendered.iter().filter(|w| w.alpha > 0.02).collect();
        if !visible_prev.is_empty() {
            self.exit_transition = if self.last_transition < TRANSITION_COUNT { self.last_transition } else { 0 };
            self.exiting = visible_prev
                .into_iter()
                .map(|w| ExitingWord {
                    text: w.text.clone(),
                    x: w.x,
                    y: w.y,
                    rot: w.rot,
                    scale: w.scale,
                    alpha: w.alpha,
                    role: w.role,
                    font: w.font,
                    deco: w.deco,
                })
                .collect();
            self.exit_elapsed = 0.0;
        } else {
            self.exiting.clear();
        }

        self.current_idx = next_idx;
        self.slots.clear();
        self.adlib.clear();
        self.ghost_text.clear();
        self.dirty_layout = false;
        self.cut_kick = 1.0;

        let Some(idx) = next_idx else { return };
        let Some(line) = lines.get(idx) else { return };
        let layout = pick_layout(idx, &line.text, self.last_layout, cfg.layout_mode);
        let trans = pick_transition(idx, &line.text, self.last_transition, cfg.transition_mode);
        self.last_layout = layout;
        self.last_transition = trans;
        let built = build_line_slots(&line.text, layout, idx, cfg.font_style, cfg.outline_accents, viewport);
        self.slots = built.slots;
        self.adlib = built.adlib;
        self.ghost_text = built.ghost_text;
        self.ghost_font = built.ghost_font;
    }

    fn rebuild_current_slots(&mut self, lines: &[SyncLine], cfg: &KineticConfig, viewport: ViewportMode) {
        let Some(idx) = self.current_idx else { return };
        let Some(line) = lines.get(idx) else { return };
        let layout = pick_layout(idx, &line.text, usize::MAX, cfg.layout_mode);
        let trans = pick_transition(idx, &line.text, usize::MAX, cfg.transition_mode);
        self.last_layout = layout;
        self.last_transition = trans;
        let built = build_line_slots(&line.text, layout, idx, cfg.font_style, cfg.outline_accents, viewport);
        self.slots = built.slots;
        self.adlib = built.adlib;
        self.ghost_text = built.ghost_text;
        self.ghost_font = built.ghost_font;
    }
}

fn find_active_line(lines: &[SyncLine], pos: f32) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    let start = lines[0].from;
    let end = lines.last().and_then(|l| l.to);
    if (start > 0.0 && pos < start) || end.is_some_and(|e| pos > e) {
        return None;
    }
    lines
        .iter()
        .rposition(|l| pos >= l.from)
        .filter(|&i| lines[i].to.is_none_or(|to| to >= pos))
}

fn line_duration(lines: &[SyncLine], idx: usize) -> f32 {
    let line = &lines[idx];
    let raw = line
        .to
        .or_else(|| lines.get(idx + 1).map(|n| n.from))
        .map_or(3.2, |to| to - line.from);
    raw.clamp(0.75, 7.5)
}

fn next_line_preview(lines: &[SyncLine], pos: f32, active: Option<usize>) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let start_idx = match active {
        Some(i) => i + 1,
        None => lines.iter().position(|l| l.from > pos).unwrap_or(lines.len()),
    };
    lines
        .get(start_idx..)
        .and_then(|tail| tail.iter().find(|l| !l.text.trim().is_empty()))
        .map(|l| l.text.clone())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use layouts::{split_adlibs, tokenize_line};

    fn sample_lines() -> Vec<SyncLine> {
        vec![
            SyncLine { from: 2.0, to: Some(5.0), text: "(Опа! А-а-а) А я пойду работать в понедельник (В понедельник)".into() },
            SyncLine { from: 5.0, to: Some(8.5), text: "Бежим сквозь город до зари".into() },
            SyncLine { from: 8.5, to: Some(12.0), text: "Включай громче этот бит!".into() },
        ]
    }

    #[test]
    fn adlibs_in_parentheses_are_separated_cleanly() {
        let (main, adlib) = split_adlibs("(Опа! А-а-а—) А я пойду работать в понедельник (В понедельник)");
        assert_eq!(main, "А я пойду работать в понедельник");
        assert!(adlib.contains("ОПА! А-А-А—"));
        assert!(adlib.contains("В ПОНЕДЕЛЬНИК"));

        let (only_main, no_adlib) = split_adlibs("(У-у-у-у)");
        assert_eq!(only_main, "У-у-у-у");
        assert!(no_adlib.is_empty());
    }

    #[test]
    fn all_38_layouts_produce_bounded_slots_for_full_and_split() {
        let samples = [
            "Бум",
            "Ночной город",
            "(Опа!) А я пойду работать в понедельник (В понедельник)",
            "и вот мы снова летим сквозь неоновый дождь под бит",
        ];
        for viewport in [ViewportMode::Landscape, ViewportMode::Split] {
            for layout in 0..LAYOUT_COUNT {
                for (li, text) in samples.iter().enumerate() {
                    let built = build_line_slots(text, layout, li, 6, true, viewport);
                    assert!(!built.slots.is_empty(), "композиция {layout} дала пустой список для '{text}'");
                    // Контурное фоновое эхо никогда не рисуется поверх контурных слов (нет каши).
                    if !built.ghost_text.is_empty() {
                        assert!(
                            built.slots.iter().all(|s| s.font != 1 && s.font != 2),
                            "layout {layout} смешал контурное эхо с контурным шрифтом для '{text}'"
                        );
                    }
                    for s in &built.slots {
                        assert!(s.x.is_finite() && (0.04..=0.96).contains(&s.x), "layout {layout} x={}", s.x);
                        assert!(s.y.is_finite() && (0.12..=0.86).contains(&s.y), "layout {layout} y={}", s.y);
                        assert!(s.base_scale.is_finite() && (0.36..=1.70).contains(&s.base_scale));
                    }
                    // Проверяем отсутствие наслоения слов друг на друга.
                    for i in 0..built.slots.len() {
                        let (hwi, hhi) = layouts::slot_half_extents(&built.slots[i], viewport);
                        for j in (i + 1)..built.slots.len() {
                            let (hwj, hhj) = layouts::slot_half_extents(&built.slots[j], viewport);
                            let ox = (hwi + hwj) - (built.slots[j].x - built.slots[i].x).abs();
                            let oy = (hhi + hhj) - (built.slots[j].y - built.slots[i].y).abs();
                            assert!(
                                ox <= 0.005 || oy <= 0.005,
                                "наслоение в layout {layout} ({viewport:?}) для '{text}': '{}' и '{}' (ox={ox:.3}, oy={oy:.3})",
                                built.slots[i].text,
                                built.slots[j].text
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn all_38_layouts_stay_bounded_and_finite_in_portrait() {
        let samples = [
            "Бум",
            "Ночной город",
            "(Опа!) А я пойду работать в понедельник (В понедельник)",
            "и вот мы снова летим сквозь неоновый дождь под бит",
        ];
        for layout in 0..LAYOUT_COUNT {
            for (li, text) in samples.iter().enumerate() {
                let built = build_line_slots(text, layout, li, 6, true, ViewportMode::Portrait);
                assert!(!built.slots.is_empty(), "portrait layout {layout} пуст для '{text}'");
                if !built.ghost_text.is_empty() {
                    assert!(
                        built.slots.iter().all(|s| s.font != 1 && s.font != 2),
                        "portrait layout {layout} смешал контурное эхо с контурным шрифтом для '{text}'"
                    );
                }
                for s in &built.slots {
                    assert!(
                        s.x.is_finite() && (0.06..=0.94).contains(&s.x),
                        "portrait layout {layout} x={} для '{}' ({text})",
                        s.x,
                        s.text
                    );
                    assert!(
                        s.y.is_finite() && (0.12..=0.86).contains(&s.y),
                        "portrait layout {layout} y={} для '{}' ({text})",
                        s.y,
                        s.text
                    );
                    assert!(s.rot.is_finite() && s.base_scale.is_finite() && (0.36..=1.70).contains(&s.base_scale));
                }
            }
        }
        assert_eq!(ViewportMode::from_split(true), ViewportMode::Split);
        assert_eq!(ViewportMode::from_split(false), ViewportMode::Landscape);
        assert_eq!(ViewportMode::from_aspect(0.5), ViewportMode::Portrait);
        assert_eq!(ViewportMode::from_aspect(1.0), ViewportMode::Split);
        assert_eq!(ViewportMode::from_aspect(1.77), ViewportMode::Landscape);
    }

    #[test]
    fn all_22_transitions_are_finite_and_converge_at_one() {
        for tr in 0..TRANSITION_COUNT {
            for t in [0.0, 0.25, 0.5, 0.85, 1.0] {
                let (dx, dy, sm, dr, am) = enter_transform(tr, t, 1, 5, 0.4);
                assert!(dx.is_finite() && dy.is_finite() && sm.is_finite() && dr.is_finite() && am.is_finite());
                let (ex, ey, esm, edr, eam) = exit_transform(tr, t, 1, 5, 0.4);
                assert!(ex.is_finite() && ey.is_finite() && esm.is_finite() && edr.is_finite() && eam.is_finite());
            }
            let (dx, dy, sm, dr, am) = enter_transform(tr, 1.0, 0, 4, 0.5);
            assert_eq!((dx, dy, sm, dr, am), (0.0, 0.0, 1.0, 0.0, 1.0));
        }
    }

    #[test]
    fn layouts_and_transitions_never_repeat_consecutively() {
        let mut prev_l = usize::MAX;
        let mut prev_t = usize::MAX;
        for i in 0..60 {
            let l = pick_layout(i, "Одинаковая строка припева", prev_l, -1);
            let t = pick_transition(i, "Одинаковая строка припева", prev_t, -1);
            assert!(l < LAYOUT_COUNT && l != prev_l);
            assert!(t < TRANSITION_COUNT && t != prev_t);
            prev_l = l;
            prev_t = t;
        }
    }

    #[test]
    fn pause_decays_running_flag_to_false_to_stop_vsync() {
        let lines = sample_lines();
        let cfg = KineticConfig::default();
        let mut eng = KineticEngine::new();

        let playing_frame = eng.step(2.6, 0.016, true, true, ViewportMode::Landscape, &lines, (0.5, 0.5, 0.9), &cfg);
        assert!(playing_frame.running);
        assert!(!playing_frame.adlib.is_empty());

        let mut last = playing_frame;
        for _ in 0..80 {
            last = eng.step(2.6, 0.025, false, true, ViewportMode::Landscape, &lines, (0.0, 0.0, 0.0), &cfg);
        }
        assert!(!last.running, "на паузе после затухания running должен стать false и остановить VSync");
    }

    #[test]
    fn clock_interpolates_smoothly_at_240hz_between_player_ticks() {
        let lines = sample_lines();
        let cfg = KineticConfig::default();
        let mut eng = KineticEngine::new();
        let audio = (0.35, 0.4, 0.85);
        let dt_240 = 1.0 / 240.0;

        let f0 = eng.step(2.0, dt_240, true, true, ViewportMode::Landscape, &lines, audio, &cfg);
        let a0 = f0.words[0].alpha;
        let mut last = a0;
        for _ in 0..24 {
            let f = eng.step(2.0, dt_240, true, true, ViewportMode::Landscape, &lines, audio, &cfg);
            assert!(f.words[0].alpha >= last);
            last = f.words[0].alpha;
        }
        assert!(last > a0);
        assert!(eng.flash > 0.0);
    }

    #[test]
    fn long_rap_line_compacts_to_manageable_tokens() {
        let tokens = tokenize_line("и вот мы снова на бите в ночи под светом ярких фар летим вперёд");
        assert!(tokens.len() <= 8);
        assert!(!tokens.is_empty());
    }

    #[test]
    fn snap_clock_applies_small_offset_nudge_immediately() {
        let lines = vec![
            SyncLine { from: 2.0, to: Some(5.0), text: "Первая строка".into() },
            SyncLine { from: 5.0, to: Some(8.0), text: "Вторая строка".into() },
        ];
        let cfg = KineticConfig::default();
        let mut eng = KineticEngine::new();
        let _ = eng.step(4.95, 1.0 / 60.0, true, true, ViewportMode::Landscape, &lines, (0.2, 0.2, 0.0), &cfg);
        assert_eq!(eng.current_idx, Some(0));

        // Без snap_clock сдвиг +0.1 с сгладился бы (28%) и не переключил строку сразу.
        eng.snap_clock();
        let _ = eng.step(5.05, 1.0 / 60.0, true, true, ViewportMode::Landscape, &lines, (0.2, 0.2, 0.0), &cfg);
        assert_eq!(eng.current_idx, Some(1));
    }
}
