//! Полноэкранный плеер и караоке-текст.

use super::*;

fn word_eq(a: &KineticWord, b: &kinetic::KineticWord) -> bool {
    a.role == b.role
        && a.font == b.font
        && a.deco == b.deco
        && (a.alpha - b.alpha).abs() < 1e-4
        && (a.x - b.x).abs() < 1e-4
        && (a.y - b.y).abs() < 1e-4
        && (a.rot - b.rot).abs() < 1e-3
        && (a.scale - b.scale).abs() < 1e-4
        && (a.hot - b.hot).abs() < 1e-3
        && a.text.as_str() == b.text.as_str()
}

fn to_slint_word(w: &kinetic::KineticWord) -> KineticWord {
    KineticWord {
        text: w.text.as_str().into(),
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

/// Обновляет `VecModel<KineticWord>` на месте и пропускает неизменившиеся/скрытые слоты.
fn sync_word_model(model: &VecModel<KineticWord>, next: &[kinetic::KineticWord]) {
    let cur_len = model.row_count();
    let common = cur_len.min(next.len());
    for (i, w) in next.iter().take(common).enumerate() {
        if model.row_data(i).is_some_and(|old| word_eq(&old, w)) {
            continue;
        }
        model.set_row_data(i, to_slint_word(w));
    }
    if next.len() > cur_len {
        for w in &next[cur_len..] {
            model.push(to_slint_word(w));
        }
    } else {
        for _ in next.len()..cur_len {
            model.remove(model.row_count() - 1);
        }
    }
}

/// Подпись выбранного режима композиций (38 стилей) для UI настроек.
fn kinetic_layout_label(mode: i32) -> String {
    match mode {
        -1 => "Авто (все 38)".into(),
        -2 => "Динамичные".into(),
        -3 => "Кино / плавные".into(),
        -4 => "Постерные".into(),
        i if (0..kinetic::LAYOUT_COUNT as i32).contains(&i) => {
            format!("{}/{} · {}", i + 1, kinetic::LAYOUT_COUNT, kinetic::LAYOUT_NAMES[i as usize])
        }
        _ => "Авто (все 38)".into(),
    }
}

/// Подпись выбранного режима переходов (22 стиля) для UI настроек.
fn kinetic_transition_label(mode: i32) -> String {
    match mode {
        -1 => "Микс (все 22)".into(),
        -2 => "Плавные".into(),
        -3 => "Ударные".into(),
        i if (0..kinetic::TRANSITION_COUNT as i32).contains(&i) => {
            format!("{}/{} · {}", i + 1, kinetic::TRANSITION_COUNT, kinetic::TRANSITION_NAMES[i as usize])
        }
        _ => "Микс (все 22)".into(),
    }
}

impl Ctx {
    pub(super) fn open_fullscreen(self: &Rc<Self>, mode: i32) {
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
        app.set_kinetic_settings_open(false);
        self.load_cover_big();
        self.sync_lyrics();
    }


    pub(super) fn load_cover_big(self: &Rc<Self>) {
        self.ui().global::<App>().set_cover_big(Image::default());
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
    pub(super) fn sync_lyrics(self: &Rc<Self>) {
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
                app.set_lyrics_synced(synced);
                app.set_lyrics(ModelRc::from(Rc::new(VecModel::from(
                    lines.iter().map(|l| LyricLine { text: l.text.clone().into(), time: l.from }).collect::<Vec<_>>(),
                ))));
                {
                    let mut st = self.st.borrow_mut();
                    st.lyrics = lines;
                    st.lyrics_static = !synced;
                    st.lyric_target = -1;
                    st.kinetic.reset();
                }
                app.set_lyrics_scrolled(!synced);
                app.set_lyrics_epoch(app.get_lyrics_epoch() + 1);
                let pos = self.player.state().position;
                self.update_lyric_current(pos);
                if app.get_lyrics_kinetic() {
                    self.update_kinetic();
                }
            }
        }
    }


    pub(super) fn reset_lyrics(&self) {
        let net = {
            let mut st = self.st.borrow_mut();
            st.lyrics_for = None;
            st.lyrics.clear();
            st.lyrics_static = false;
            st.lyrics_offset = 0.0;
            st.kinetic.reset();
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
        app.set_lyrics_synced(false);
        app.set_lyrics_offset_label("0.0 с".into());
        sync_word_model(&self.kinetic_words, &[]);
        sync_word_model(&self.kinetic_prev_words, &[]);
        app.set_kinetic_next_line(SharedString::default());
        app.set_kinetic_adlib(SharedString::default());
        app.set_kinetic_ghost_text(SharedString::default());
        app.set_kinetic_ghost_alpha(0.0);
        app.set_kinetic_running(false);
        app.set_lyric_current(-1);
        app.set_lyric_target(-1);
        app.set_lyrics_scrolled(false);
        app.set_lyrics_epoch(app.get_lyrics_epoch() + 1);
    }


    /// Переключает режим экрана текста «Лента ↔ Кинетика» и сохраняет выбор в конфиг.
    pub(super) fn toggle_lyrics_kinetic(&self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let next = !app.get_lyrics_kinetic();
        app.set_lyrics_kinetic(next);
        if !next {
            app.set_lyrics_kinetic_full(false);
            app.set_kinetic_settings_open(false);
        }
        {
            let mut st = self.st.borrow_mut();
            st.cfg.lyrics_kinetic = next;
            st.cfg.save();
            st.kinetic.reset();
        }
        if next {
            self.update_kinetic_inner(true);
        }
    }

    /// Переключает половинную и полноширинную кинетическую сцену с немедленной перестройкой слотов.
    pub(super) fn toggle_lyrics_kinetic_full(&self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let next = !app.get_lyrics_kinetic_full();
        app.set_lyrics_kinetic_full(next);
        if app.get_lyrics_kinetic() {
            self.update_kinetic_inner(true);
        }
    }

    /// Синхронизирует текст и кинетику сразу после ручной перемотки (в том числе на паузе).
    pub(super) fn after_lyric_seek(&self, pos: f32) {
        self.st.borrow_mut().kinetic.snap_clock();
        let ui = self.ui();
        let app = ui.global::<App>();
        if app.get_fullscreen() && app.get_fs_mode() == 2 {
            self.update_lyric_current(pos);
            if app.get_lyrics_kinetic() {
                self.update_kinetic_inner(true);
            }
        }
    }

    /// Синхронизирует `Config.kinetic` в свойства Slint-панели настроек.
    pub(super) fn sync_kinetic_cfg(&self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let k = self.st.borrow().cfg.kinetic.clone();
        app.set_kinetic_preset(k.preset as i32);
        app.set_kinetic_layout_mode(k.layout_mode);
        app.set_kinetic_layout_label(kinetic_layout_label(k.layout_mode).into());
        app.set_kinetic_transition_mode(k.transition_mode);
        app.set_kinetic_transition_label(kinetic_transition_label(k.transition_mode).into());
        app.set_kinetic_camera_mode(k.camera_mode as i32);
        app.set_kinetic_camera_amount(k.camera_amount);
        app.set_kinetic_reactivity(k.reactivity);
        app.set_kinetic_font_style(k.font_style as i32);
        app.set_kinetic_outline_accents(k.outline_accents);
        app.set_kinetic_palette(k.palette as i32);
        app.set_kinetic_font_scale(k.font_scale);
        app.set_kinetic_speed(k.speed);
        app.set_kinetic_glow(k.glow);
        app.set_kinetic_flashes(k.flashes);
        app.set_kinetic_show_next(k.show_next_line);
        app.set_kinetic_fps_mode(k.fps_mode as i32);
    }

    pub(super) fn kinetic_set_preset(self: &Rc<Self>, preset: i32) {
        {
            let mut st = self.st.borrow_mut();
            st.cfg.kinetic.apply_preset(preset.clamp(0, 4) as u8);
            st.kinetic.invalidate_layout();
        }
        self.sync_kinetic_cfg();
        self.save_cfg_soon();
        self.update_kinetic_inner(true);
    }

    pub(super) fn kinetic_step_layout(self: &Rc<Self>, dir: i32) {
        {
            let mut st = self.st.borrow_mut();
            let k = &mut st.cfg.kinetic;
            if dir == 0 {
                k.layout_mode = -1;
            } else {
                // Порядок циклического перебора: -1, -2, -3, -4, 0, 1, ..., 37
                let order: Vec<i32> = [-1, -2, -3, -4].into_iter().chain(0..kinetic::LAYOUT_COUNT as i32).collect();
                let pos = order.iter().position(|&v| v == k.layout_mode).unwrap_or(0) as isize;
                let next = (pos + dir.signum() as isize).rem_euclid(order.len() as isize) as usize;
                k.layout_mode = order[next];
            }
            k.preset = 5;
            st.kinetic.invalidate_layout();
        }
        self.sync_kinetic_cfg();
        self.save_cfg_soon();
        self.update_kinetic_inner(true);
    }

    pub(super) fn kinetic_step_transition(self: &Rc<Self>, dir: i32) {
        {
            let mut st = self.st.borrow_mut();
            let k = &mut st.cfg.kinetic;
            if dir == 0 {
                k.transition_mode = -1;
            } else {
                let order: Vec<i32> = [-1, -2, -3].into_iter().chain(0..kinetic::TRANSITION_COUNT as i32).collect();
                let pos = order.iter().position(|&v| v == k.transition_mode).unwrap_or(0) as isize;
                let next = (pos + dir.signum() as isize).rem_euclid(order.len() as isize) as usize;
                k.transition_mode = order[next];
            }
            k.preset = 5;
            st.kinetic.invalidate_layout();
        }
        self.sync_kinetic_cfg();
        self.save_cfg_soon();
        self.update_kinetic_inner(true);
    }

    pub(super) fn kinetic_set_int(self: &Rc<Self>, key: &str, val: i32) {
        let mut rebuild = false;
        {
            let mut st = self.st.borrow_mut();
            let k = &mut st.cfg.kinetic;
            match key {
                "camera" => {
                    k.camera_mode = val.clamp(0, 5) as u8;
                    k.preset = 5;
                }
                "font" => {
                    k.font_style = val.clamp(0, 6) as u8;
                    k.preset = 5;
                    rebuild = true;
                }
                "palette" => {
                    k.palette = val.clamp(0, 4) as u8;
                }
                "fps" => {
                    k.fps_mode = val.clamp(0, 2) as u8;
                }
                _ => return,
            }
            if rebuild {
                st.kinetic.invalidate_layout();
            }
        }
        self.sync_kinetic_cfg();
        self.save_cfg_soon();
        self.update_kinetic_inner(true);
    }

    pub(super) fn kinetic_set_float(self: &Rc<Self>, key: &str, val: f32) {
        if !val.is_finite() {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            let k = &mut st.cfg.kinetic;
            match key {
                "camera_amount" => {
                    k.camera_amount = (val * 20.0).round() / 20.0;
                    k.camera_amount = k.camera_amount.clamp(0.0, 2.0);
                    k.preset = 5;
                }
                "reactivity" => {
                    k.reactivity = (val * 20.0).round() / 20.0;
                    k.reactivity = k.reactivity.clamp(0.0, 2.0);
                    k.preset = 5;
                }
                "font_scale" => {
                    k.font_scale = (val * 20.0).round() / 20.0;
                    k.font_scale = k.font_scale.clamp(0.7, 1.5);
                    k.preset = 5;
                }
                "speed" => {
                    k.speed = (val * 20.0).round() / 20.0;
                    k.speed = k.speed.clamp(0.6, 1.6);
                    k.preset = 5;
                }
                _ => return,
            }
        }
        self.sync_kinetic_cfg();
        self.save_cfg_soon();
        self.update_kinetic_inner(true);
    }

    pub(super) fn kinetic_set_bool(self: &Rc<Self>, key: &str, val: bool) {
        let mut rebuild = false;
        {
            let mut st = self.st.borrow_mut();
            let k = &mut st.cfg.kinetic;
            match key {
                "outline_accents" => {
                    k.outline_accents = val;
                    k.preset = 5;
                    rebuild = true;
                }
                "glow" => {
                    k.glow = val;
                    k.preset = 5;
                }
                "flashes" => {
                    k.flashes = val;
                    k.preset = 5;
                }
                "show_next" => {
                    k.show_next_line = val;
                }
                _ => return,
            }
            if rebuild {
                st.kinetic.invalidate_layout();
            }
        }
        self.sync_kinetic_cfg();
        self.save_cfg_soon();
        self.update_kinetic_inner(true);
    }

    pub(super) fn kinetic_reset_settings(self: &Rc<Self>) {
        {
            let mut st = self.st.borrow_mut();
            st.cfg.kinetic = yamusic_core::config::KineticConfig::default();
            st.kinetic.invalidate_layout();
        }
        self.sync_kinetic_cfg();
        self.save_cfg_soon();
        self.update_kinetic_inner(true);
    }


    /// Сдвигает тайминг субтитров на `delta` секунд (`0.0` сбрасывает смещение в ноль).
    pub(super) fn nudge_lyrics_offset(&self, delta: f32) {
        let offset = {
            let mut st = self.st.borrow_mut();
            let next = if delta == 0.0 {
                0.0
            } else {
                ((st.lyrics_offset + delta) * 10.0).round() / 10.0
            };
            st.lyrics_offset = next.clamp(-5.0, 5.0);
            st.kinetic.snap_clock();
            st.lyrics_offset
        };
        let label = if offset.abs() < 0.05 {
            "0.0 с".to_string()
        } else {
            format!("{:+.1} с", offset)
        };
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_lyrics_offset_label(label.into());
        let (pos, _) = self.player.playback_clock();
        self.update_lyric_current(pos);
        if app.get_lyrics_kinetic() {
            self.update_kinetic_inner(true);
        }
    }


    /// Принудительно перезапрашивает текст текущего трека (сбрасывая локальный кэш `Net`).
    pub(super) fn reload_lyrics(self: &Rc<Self>) {
        let Some(t) = self.player.state().track else { return };
        let Some(net) = self.st.borrow().net.clone() else { return };
        let key = if crate::vk_api::is_vk_track(&t.id) { format!("vk:lyrics:{}", t.id) } else { format!("lyrics:{}", t.id) };
        {
            let mut st = self.st.borrow_mut();
            st.lyrics_for = None;
            st.kinetic.reset();
        }
        self.ui().global::<App>().set_lyrics_loading(true);
        net.refresh(&key);
    }


    /// VSync-хук из `WindowEvent::RedrawRequested`: обновляет кадр на родной частоте монитора (до 240+ Гц).
    pub(super) fn on_redraw_kinetic(&self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if app.get_window_hidden() || !app.get_fullscreen() || app.get_fs_mode() != 2 || !app.get_lyrics_kinetic() {
            return;
        }
        self.update_kinetic_inner(false);
    }

    pub(super) fn update_kinetic(&self) {
        self.update_kinetic_inner(true);
    }

    /// Один кадр кинетической сцены (VSync 60/120/240 Гц, только пока открыт экран кинетики).
    fn update_kinetic_inner(&self, force: bool) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let (raw_pos, playing) = self.player.playback_clock();
        let motion = !self.lite.get();
        let split_mode = !app.get_lyrics_kinetic_full();
        let frame = {
            let mut st = self.st.borrow_mut();
            if st.lyrics_static || st.lyrics.is_empty() {
                None
            } else {
                if !force && !st.kinetic.should_render_now(st.cfg.kinetic.fps_mode) {
                    return;
                }
                let pos = (raw_pos + st.lyrics_offset).max(0.0);
                let cfg = st.cfg.kinetic.clone();
                let lines = std::mem::take(&mut st.lyrics);
                let f = st.kinetic.tick(
                    pos,
                    playing,
                    motion,
                    kinetic::ViewportMode::from_split(split_mode),
                    &lines,
                    &self.player.meter,
                    &cfg,
                );
                st.lyrics = lines;
                Some(f)
            }
        };
        if let Some(f) = frame {
            sync_word_model(&self.kinetic_words, &f.words);
            sync_word_model(&self.kinetic_prev_words, &f.prev_words);
            if app.get_kinetic_next_line().as_str() != f.next_line.as_str() {
                app.set_kinetic_next_line(f.next_line.into());
            }
            if app.get_kinetic_adlib().as_str() != f.adlib.as_str() {
                app.set_kinetic_adlib(f.adlib.into());
            }
            if app.get_kinetic_ghost_text().as_str() != f.ghost_text.as_str() {
                app.set_kinetic_ghost_text(f.ghost_text.into());
            }
            if (app.get_kinetic_ghost_alpha() - f.ghost_alpha).abs() > 1e-4 {
                app.set_kinetic_ghost_alpha(f.ghost_alpha);
            }
            if (app.get_kinetic_ghost_offset() - f.ghost_offset).abs() > 1e-4 {
                app.set_kinetic_ghost_offset(f.ghost_offset);
            }
            if app.get_kinetic_ghost_font() != f.ghost_font {
                app.set_kinetic_ghost_font(f.ghost_font);
            }
            if app.get_kinetic_running() != f.running {
                app.set_kinetic_running(f.running);
            }
            let badge = format!("{} · {}", f.layout_name, f.transition_name);
            if app.get_kinetic_active_badge().as_str() != badge.as_str() {
                app.set_kinetic_active_badge(badge.into());
            }
            if (app.get_kinetic_cam_x() - f.cam_x).abs() > 1e-4 {
                app.set_kinetic_cam_x(f.cam_x);
            }
            if (app.get_kinetic_cam_y() - f.cam_y).abs() > 1e-4 {
                app.set_kinetic_cam_y(f.cam_y);
            }
            if (app.get_kinetic_cam_scale() - f.cam_scale).abs() > 1e-4 {
                app.set_kinetic_cam_scale(f.cam_scale);
            }
            if (app.get_kinetic_cam_rot() - f.cam_rot).abs() > 1e-3 {
                app.set_kinetic_cam_rot(f.cam_rot);
            }
            if (app.get_audio_beat() - f.beat).abs() > 1e-4 {
                app.set_audio_beat(f.beat);
            }
            if (app.get_audio_energy() - f.energy).abs() > 1e-4 {
                app.set_audio_energy(f.energy);
            }
            if (app.get_kinetic_flash() - f.flash).abs() > 1e-4 {
                app.set_kinetic_flash(f.flash);
            }
        } else {
            sync_word_model(&self.kinetic_words, &[]);
            sync_word_model(&self.kinetic_prev_words, &[]);
            if !app.get_kinetic_next_line().is_empty() {
                app.set_kinetic_next_line(SharedString::default());
            }
            if !app.get_kinetic_adlib().is_empty() {
                app.set_kinetic_adlib(SharedString::default());
            }
            if !app.get_kinetic_ghost_text().is_empty() {
                app.set_kinetic_ghost_text(SharedString::default());
            }
            if app.get_kinetic_ghost_alpha() != 0.0 {
                app.set_kinetic_ghost_alpha(0.0);
            }
            if app.get_kinetic_running() {
                app.set_kinetic_running(false);
            }
            if app.get_audio_beat() != 0.0 {
                app.set_audio_beat(0.0);
            }
            if app.get_audio_energy() != 0.0 {
                app.set_audio_energy(0.0);
            }
            if app.get_kinetic_flash() != 0.0 {
                app.set_kinetic_flash(0.0);
            }
        }
    }


    /// Стадия и текущая строка, как у SyncLyricsScroller: до первой строки — точки,
    /// за 3 с до неё — отсчёт, после конца последней — финал.
    pub(super) fn update_lyric_current(&self, pos: f32) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let mut st = self.st.borrow_mut();
        if st.lyrics_static || st.lyrics.is_empty() {
            app.set_lyric_state(2);
            app.set_lyric_current(-1);
            return;
        }
        let pos = (pos + st.lyrics_offset).max(0.0);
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
            st.lyrics
                .iter()
                .rposition(|l| pos >= l.from)
                .filter(|&i| st.lyrics[i].to.is_none_or(|to| to >= pos))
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
    pub(super) fn lyrics_wheel(self: &Rc<Self>) {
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
    pub(super) fn lyrics_mouse(self: &Rc<Self>) {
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

}
