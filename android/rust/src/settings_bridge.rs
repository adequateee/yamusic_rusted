//! Мост настроек приложения, 10-полосного эквалайзера и проверки обновлений (Веха 4).

use std::sync::atomic::Ordering;

use yamusic_core::api;
use yamusic_core::audio::eq;
use yamusic_core::config::{self, Config};
use yamusic_core::data::{covers, images};
use yamusic_core::player::{Cmd, MixWaveCfg};
use yamusic_core::update::{self, AppInfo};

use crate::auth_bridge::BridgeError;
use crate::player_bridge;

const APP: AppInfo<'static> = AppInfo {
    name: "yamusic_rusted",
    version: env!("CARGO_PKG_VERSION"),
    repository: env!("CARGO_PKG_REPOSITORY"),
};

fn finite_clamp(v: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        fallback
    }
}

fn gains_to_array(gains: &[f32]) -> [f32; 10] {
    let mut out = [0.0f32; 10];
    for (slot, &val) in out.iter_mut().zip(gains.iter()) {
        *slot = finite_clamp(val, -12.0, 12.0, 0.0);
    }
    out
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct EqPresetDto {
    pub name: String,
    pub gains: Vec<f32>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct AppSettingsDto {
    pub theme: String,
    pub lang: String,
    pub quality: u8,
    pub allow_explicit: bool,
    pub add_to_end: bool,
    pub wave_motion: bool,
    pub crossfade_secs: u32,
    pub crossfade_len: u32,
    pub vk_cover_lookup: bool,
    pub cover_disk_cache: bool,
    pub mix_wave_ratio: u8,
    pub mix_wave_pattern: u8,
    pub check_updates: bool,
    pub eq_on: bool,
    pub eq_preset: u32,
    pub eq_preamp: f32,
    pub eq_gains: Vec<f32>,
    pub lyrics_kinetic: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct UpdateInfoDto {
    pub version: String,
    pub page_url: String,
    pub has_update: bool,
}

/// Возвращает текущие настройки приложения из `config.json`.
#[uniffi::export]
pub fn get_app_settings() -> AppSettingsDto {
    let cfg = Config::load();
    let crossfade_len = cfg.crossfade_len();
    let mix_wave_ratio = cfg.mix_wave_ratio();
    AppSettingsDto {
        theme: cfg.theme,
        lang: cfg.lang,
        quality: cfg.quality,
        allow_explicit: cfg.allow_explicit,
        add_to_end: cfg.add_to_end,
        wave_motion: cfg.wave_motion,
        crossfade_secs: cfg.crossfade_secs,
        crossfade_len,
        vk_cover_lookup: cfg.vk_cover_lookup,
        cover_disk_cache: cfg.cover_disk_cache,
        mix_wave_ratio,
        mix_wave_pattern: cfg.mix_wave_pattern,
        check_updates: cfg.check_updates,
        eq_on: cfg.eq_on,
        eq_preset: cfg.eq_preset as u32,
        eq_preamp: cfg.eq_preamp,
        eq_gains: cfg.eq_gains.to_vec(),
        lyrics_kinetic: cfg.lyrics_kinetic,
    }
}

/// Сохраняет настройки в `config.json` и применяет их на лету к API, кэшам и плееру.
#[uniffi::export]
pub fn save_app_settings(settings: AppSettingsDto) {
    let mut cfg = Config::load();
    let max_preset = eq::PRESETS.len().saturating_sub(1);
    let gains = gains_to_array(&settings.eq_gains);

    cfg.theme = settings.theme;
    cfg.lang = settings.lang;
    cfg.quality = settings.quality.min(2);
    cfg.allow_explicit = settings.allow_explicit;
    cfg.add_to_end = settings.add_to_end;
    cfg.wave_motion = settings.wave_motion;
    cfg.crossfade_secs = settings.crossfade_secs.min(*config::CROSSFADE_RANGE.end());
    cfg.crossfade_len = settings
        .crossfade_len
        .clamp(*config::CROSSFADE_RANGE.start(), *config::CROSSFADE_RANGE.end());
    cfg.vk_cover_lookup = settings.vk_cover_lookup;
    cfg.cover_disk_cache = settings.cover_disk_cache;
    cfg.mix_wave_ratio = settings.mix_wave_ratio.clamp(10, 90);
    cfg.mix_wave_pattern = settings.mix_wave_pattern.min(2);
    cfg.check_updates = settings.check_updates;
    cfg.eq_on = settings.eq_on;
    cfg.eq_preset = (settings.eq_preset as usize).min(max_preset);
    cfg.eq_preamp = finite_clamp(settings.eq_preamp, 0.5, 1.5, 1.0);
    cfg.eq_gains = gains;
    cfg.lyrics_kinetic = settings.lyrics_kinetic;
    cfg.save();

    api::QUALITY.store(cfg.quality, Ordering::Relaxed);
    api::ALLOW_EXPLICIT.store(cfg.allow_explicit, Ordering::Relaxed);
    api::ADD_TO_END.store(cfg.add_to_end, Ordering::Relaxed);
    api::set_lang(&cfg.lang);
    covers::set_enabled(cfg.vk_cover_lookup);
    images::set_disk_cache(cfg.cover_disk_cache);
    update::ENABLED.store(cfg.check_updates, Ordering::Relaxed);

    player_bridge::send_cmd(Cmd::AllowExplicit(cfg.allow_explicit));
    player_bridge::send_cmd(Cmd::Crossfade(cfg.crossfade()));
    player_bridge::send_cmd(Cmd::MixWaveConfig(MixWaveCfg {
        ratio: cfg.mix_wave_ratio(),
        pattern: cfg.mix_wave_pattern,
    }));
    if let Some(eq_p) = player_bridge::eq_params() {
        eq_p.set(cfg.eq_on, cfg.eq_preamp, &cfg.eq_gains);
    }
}

/// Мгновенно обновляет параметры эквалайзера в аудиопотоке без записи на диск.
#[uniffi::export]
pub fn set_eq_live(on: bool, preset: u32, preamp: f32, gains: Vec<f32>) {
    let _ = preset;
    let arr = gains_to_array(&gains);
    let preamp = finite_clamp(preamp, 0.5, 1.5, 1.0);
    if let Some(eq_p) = player_bridge::eq_params() {
        eq_p.set(on, preamp, &arr);
    }
}

/// Возвращает все 19 встроенных пресетов 10-полосного эквалайзера.
#[uniffi::export]
pub fn get_eq_presets() -> Vec<EqPresetDto> {
    eq::PRESETS
        .iter()
        .map(|(name, gains)| EqPresetDto {
            name: (*name).to_string(),
            gains: gains.to_vec(),
        })
        .collect()
}

/// Возвращает центральные частоты полос эквалайзера в герцах.
#[uniffi::export]
pub fn get_eq_freqs() -> Vec<f32> {
    eq::FREQS.to_vec()
}

/// Проверяет наличие новой версии APK в релизах GitHub.
#[uniffi::export]
pub fn check_app_update() -> Result<UpdateInfoDto, BridgeError> {
    match update::check(APP).map_err(BridgeError::msg)? {
        Some(rel) => Ok(UpdateInfoDto {
            version: rel.version,
            page_url: rel.page,
            has_update: true,
        }),
        None => Ok(UpdateInfoDto {
            version: env!("CARGO_PKG_VERSION").to_string(),
            page_url: String::new(),
            has_update: false,
        }),
    }
}
