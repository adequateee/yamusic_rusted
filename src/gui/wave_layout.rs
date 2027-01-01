//! Конструктор экрана «Моя волна»: пресеты, позиции и стили блоков, синхронизация с App.

use super::*;
use yamusic_core::config::WaveLayoutConfig;

impl Ctx {
    pub(super) fn sync_wave_layout(&self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let l = self.st.borrow().cfg.wave_layout.clone();
        app.set_wave_preset(l.preset.min(4) as i32);
        app.set_wave_wheel_pos(l.wheel_pos() as i32);
        app.set_wave_show_blob(l.blob_show);
        app.set_wave_blob_opacity(l.blob_opacity() as i32);
        app.set_wave_blob_scale(l.blob_scale() as i32);
        app.set_wave_cover_size(l.cover_size() as i32);
        app.set_wave_cover_radius(l.cover_radius() as i32);
        app.set_wave_cover_shadow(l.cover_shadow);
        app.set_wave_artist_scale(l.artist_scale() as i32);
        app.set_wave_artist_height(l.artist_height() as i32);
        app.set_wave_track_style(l.track_style() as i32);
        app.set_wave_track_width(l.track_width() as i32);
        app.set_wave_controls_scale(l.controls_scale() as i32);
        app.set_wave_controls_style(l.controls_style() as i32);
        app.set_wave_avoid_overlap(l.avoid_overlap);
        app.set_wave_constructor(l.constructor_enabled);

        let src = l.block(0);
        app.set_wave_src_vis(src.visible);
        app.set_wave_src_x(src.x);
        app.set_wave_src_y(src.y);

        let art = l.block(1);
        app.set_wave_art_vis(art.visible);
        app.set_wave_art_x(art.x);
        app.set_wave_art_y(art.y);

        let cov = l.block(2);
        app.set_wave_cov_vis(cov.visible);
        app.set_wave_cov_x(cov.x);
        app.set_wave_cov_y(cov.y);

        let trk = l.block(3);
        app.set_wave_trk_vis(trk.visible);
        app.set_wave_trk_x(trk.x);
        app.set_wave_trk_y(trk.y);

        let ctl = l.block(4);
        app.set_wave_ctl_vis(ctl.visible);
        app.set_wave_ctl_x(ctl.x);
        app.set_wave_ctl_y(ctl.y);

        let pil = l.block(5);
        app.set_wave_pil_vis(pil.visible);
        app.set_wave_pil_x(pil.x);
        app.set_wave_pil_y(pil.y);
        app.set_wave_layout_rev(app.get_wave_layout_rev().wrapping_add(1));
    }

    pub(super) fn wave_set_preset(&self, preset: i32) {
        let p = preset.clamp(0, 3) as u8;
        let (loaded_px, target_px) = {
            let mut st = self.st.borrow_mut();
            let ctor = st.cfg.wave_layout.constructor_enabled;
            let mut next = WaveLayoutConfig::from_preset(p);
            next.constructor_enabled = ctor;
            st.cfg.wave_layout = next;
            st.cfg.save();
            let css = st.cfg.wave_layout.cover_size().max(96) as f32;
            (st.loaded_cover_px, self.size_for(css))
        };
        self.sync_wave_layout();
        if loaded_px != target_px {
            self.reload_current_cover();
        }
    }

    pub(super) fn wave_move_block(&self, id: i32, x: f32, y: f32) {
        if !(0..=5).contains(&id) {
            return;
        }
        let ui = self.ui();
        let app = ui.global::<App>();
        let pos = {
            let mut st = self.st.borrow_mut();
            let l = &mut st.cfg.wave_layout;
            l.preset = 4;
            let b = l.block_mut(id as u8);
            b.x = if x.is_finite() { x.clamp(0.05, 0.95) } else { 0.5 };
            b.y = if y.is_finite() { y.clamp(0.05, 0.95) } else { 0.5 };
            *b
        };
        app.set_wave_preset(4);
        match id {
            0 => {
                app.set_wave_src_x(pos.x);
                app.set_wave_src_y(pos.y);
            }
            1 => {
                app.set_wave_art_x(pos.x);
                app.set_wave_art_y(pos.y);
            }
            2 => {
                app.set_wave_cov_x(pos.x);
                app.set_wave_cov_y(pos.y);
            }
            3 => {
                app.set_wave_trk_x(pos.x);
                app.set_wave_trk_y(pos.y);
            }
            4 => {
                app.set_wave_ctl_x(pos.x);
                app.set_wave_ctl_y(pos.y);
            }
            _ => {
                app.set_wave_pil_x(pos.x);
                app.set_wave_pil_y(pos.y);
            }
        }
        app.set_wave_layout_rev(app.get_wave_layout_rev().wrapping_add(1));
        self.save_cfg_soon();
    }

    pub(super) fn wave_toggle_block(&self, id: i32) {
        if !(0..=5).contains(&id) {
            return;
        }
        {
            let mut st = self.st.borrow_mut();
            let l = &mut st.cfg.wave_layout;
            l.preset = 4;
            let b = l.block_mut(id as u8);
            b.visible = !b.visible;
            st.cfg.save();
        }
        self.sync_wave_layout();
    }

    pub(super) fn wave_set_int(&self, key: &str, val: i32) {
        let changed = {
            let mut st = self.st.borrow_mut();
            let l = &mut st.cfg.wave_layout;
            let mut ok = true;
            match key {
                "wheel-pos" => l.wheel_pos = (val.clamp(0, 2)) as u8,
                "blob-opacity" => l.blob_opacity = (val.clamp(20, 100)) as u8,
                "blob-scale" => l.blob_scale = (val.clamp(60, 160)) as u16,
                "cover-size" => l.cover_size = (val.clamp(64, 320)) as u16,
                "cover-radius" => l.cover_radius = (val.clamp(0, 100)) as u8,
                "artist-scale" => l.artist_scale = (val.clamp(50, 130)) as u16,
                "artist-height" => l.artist_height = (val.clamp(120, 360)) as u16,
                "track-style" => l.track_style = (val.clamp(0, 2)) as u8,
                "track-width" => l.track_width = (val.clamp(260, 560)) as u16,
                "controls-scale" => l.controls_scale = (val.clamp(75, 140)) as u16,
                "controls-style" => l.controls_style = (val.clamp(0, 1)) as u8,
                _ => ok = false,
            }
            if ok {
                l.preset = 4;
            }
            ok
        };
        if changed {
            self.sync_wave_layout();
            self.save_cfg_soon();
        }
    }

    pub(super) fn wave_set_bool(&self, key: &str, val: bool) {
        if key == "constructor-enabled" {
            {
                let mut st = self.st.borrow_mut();
                st.cfg.wave_layout.constructor_enabled = val;
                st.cfg.save();
            }
            let ui = self.ui();
            let app = ui.global::<App>();
            app.set_wave_constructor(val);
            if !val {
                app.set_wave_edit_mode(false);
            }
            return;
        }
        let changed = {
            let mut st = self.st.borrow_mut();
            let l = &mut st.cfg.wave_layout;
            let mut ok = true;
            match key {
                "blob-show" => l.blob_show = val,
                "cover-shadow" => l.cover_shadow = val,
                "avoid-overlap" => l.avoid_overlap = val,
                _ => ok = false,
            }
            if ok {
                l.preset = 4;
                st.cfg.save();
            }
            ok
        };
        if changed {
            self.sync_wave_layout();
        }
    }

    pub(super) fn wave_reset_layout(&self) {
        let (loaded_px, target_px) = {
            let mut st = self.st.borrow_mut();
            let ctor = st.cfg.wave_layout.constructor_enabled;
            let next = WaveLayoutConfig {
                constructor_enabled: ctor,
                ..WaveLayoutConfig::default()
            };
            st.cfg.wave_layout = next;
            st.cfg.wave_motion = true;
            st.cfg.save();
            let css = st.cfg.wave_layout.cover_size().max(96) as f32;
            (st.loaded_cover_px, self.size_for(css))
        };
        self.ui().global::<App>().set_wave_motion(true);
        self.sync_wave_layout();
        if loaded_px != target_px {
            self.reload_current_cover();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn resolve_wave_layout(
        &self,
        stage_x: f32,
        stage_w: f32,
        stage_h: f32,
        has_track_or_edit: bool,
        has_context: bool,
        show_pills: bool,
        pills_w: f32,
    ) -> WaveResolved {
        let res = self.st.borrow().cfg.wave_layout.resolve(yamusic_core::config::WaveResolveInput {
            stage_x,
            stage_w,
            stage_h,
            has_track_or_edit,
            has_context,
            show_pills,
            pills_w,
        });
        let b = res.blocks;
        WaveResolved {
            src_x: b[0].x, src_y: b[0].y, src_w: b[0].w, src_h: b[0].h,
            art_x: b[1].x, art_y: b[1].y, art_w: b[1].w, art_h: b[1].h,
            cov_x: b[2].x, cov_y: b[2].y, cov_size: b[2].w,
            trk_x: b[3].x, trk_y: b[3].y, trk_w: b[3].w, trk_h: b[3].h,
            ctl_x: b[4].x, ctl_y: b[4].y, ctl_w: b[4].w, ctl_h: b[4].h,
            pil_x: b[5].x, pil_y: b[5].y, pil_w: b[5].w, pil_h: b[5].h,
        }
    }
}
