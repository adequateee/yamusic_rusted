//! Управление подменой треков и внешними источниками на десктопе.

use std::path::Path;

use yamusic_core::data::overrides::{self, LocalOverride, OverrideStatus};

use super::*;

fn format_status(st: &OverrideStatus) -> String {
    let mut parts = Vec::new();
    if st.sources_total > 0 {
        parts.push(format!("Источники: {}/{}", st.sources_loaded, st.sources_total));
    }
    if st.audio_count > 0 || st.metadata_count > 0 || st.album_count > 0 {
        parts.push(format!(
            "аудио: {}, мета: {}, альбомы: {}",
            st.audio_count, st.metadata_count, st.album_count
        ));
    }
    if st.local_count > 0 {
        parts.push(format!("локальных: {}", st.local_count));
    }
    let summary = if parts.is_empty() {
        "Источники не загружены".to_string()
    } else {
        parts.join(" · ")
    };
    if st.last_error.is_empty() {
        summary
    } else {
        format!("{summary} · ошибка: {}", st.last_error)
    }
}

fn format_local_item(item: &LocalOverride) -> String {
    let name = Path::new(&item.audio_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&item.audio_path);
    format!("{} · {name}", item.track_id)
}

impl Ctx {
    pub(super) fn sync_overrides_ui(&self) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let (enabled, audio, metadata, albums, local, vk_fallback, sources) = {
            let st = self.st.borrow();
            let c = &st.cfg;
            (
                c.overrides_enabled,
                c.override_audio,
                c.override_metadata,
                c.override_albums,
                c.override_local,
                c.override_vk_fallback,
                c.override_sources.clone(),
            )
        };
        app.set_overrides_enabled(enabled);
        app.set_override_audio(audio);
        app.set_override_metadata(metadata);
        app.set_override_albums(albums);
        app.set_override_local(local);
        app.set_override_vk_fallback(vk_fallback);
        let src_models: Vec<SharedString> = sources
            .into_iter()
            .map(|raw| overrides::validate_https_url(&raw).unwrap_or(raw))
            .map(Into::into)
            .collect();
        app.set_override_sources(ModelRc::from(Rc::new(VecModel::from(src_models))));
        let local_models: Vec<SharedString> = overrides::list_local_overrides()
            .iter()
            .map(format_local_item)
            .map(Into::into)
            .collect();
        app.set_override_local_items(ModelRc::from(Rc::new(VecModel::from(local_models))));
        app.set_overrides_status(format_status(&overrides::status()).into());
    }

    pub(super) fn override_toggle(self: &Rc<Self>, id: &str) {
        let need_sync = {
            let mut st = self.st.borrow_mut();
            let c = &mut st.cfg;
            let mut turning_on = false;
            match id {
                "overrides-enabled" => {
                    turning_on = !c.overrides_enabled;
                    c.overrides_enabled = turning_on;
                    if turning_on {
                        let mut normalized = Vec::new();
                        for raw in c.override_sources.drain(..) {
                            if let Some(url) = overrides::validate_https_url(&raw) {
                                if !normalized.contains(&url) {
                                    normalized.push(url);
                                }
                            }
                        }
                        c.override_sources = normalized;
                        overrides::ensure_default_source(c);
                    }
                }
                "overrides-audio" => c.override_audio = !c.override_audio,
                "overrides-metadata" => c.override_metadata = !c.override_metadata,
                "overrides-albums" => c.override_albums = !c.override_albums,
                "overrides-local" => c.override_local = !c.override_local,
                "overrides-vk-fallback" => c.override_vk_fallback = !c.override_vk_fallback,
                _ => return,
            }
            c.save();
            overrides::apply_config(c);
            let need = turning_on && !c.override_sources.is_empty();
            st.list_shown = None;
            st.artist_shown = None;
            need
        };
        self.sync_overrides_ui();
        if need_sync {
            self.override_refresh();
        }
    }

    pub(super) fn override_add_source(self: &Rc<Self>, raw: String) {
        let Some(url) = overrides::validate_https_url(&raw) else {
            self.toast("Укажите корректную HTTPS-ссылку");
            return;
        };
        let added = {
            let mut st = self.st.borrow_mut();
            if st.cfg.override_sources.iter().any(|s| s == &url) {
                false
            } else {
                st.cfg.override_sources.push(url);
                st.cfg.save();
                overrides::apply_config(&st.cfg);
                true
            }
        };
        if !added {
            self.toast("Источник уже добавлен");
            return;
        }
        self.sync_overrides_ui();
        self.override_refresh();
    }

    pub(super) fn override_remove_source(self: &Rc<Self>, index: usize) {
        let has_remaining = {
            let mut st = self.st.borrow_mut();
            if index >= st.cfg.override_sources.len() {
                return;
            }
            st.cfg.override_sources.remove(index);
            st.cfg.save();
            overrides::apply_config(&st.cfg);
            st.list_shown = None;
            st.artist_shown = None;
            !st.cfg.override_sources.is_empty()
        };
        self.sync_overrides_ui();
        if has_remaining {
            self.override_refresh();
        }
    }

    pub(super) fn override_refresh(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if app.get_overrides_syncing() {
            return;
        }
        app.set_overrides_syncing(true);
        std::thread::spawn(move || {
            let status = overrides::sync_sources();
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    let ui = c.ui();
                    let app = ui.global::<App>();
                    app.set_overrides_syncing(false);
                    {
                        let mut st = c.st.borrow_mut();
                        st.list_shown = None;
                        st.artist_shown = None;
                    }
                    c.sync_overrides_ui();
                    if status.last_error.is_empty() {
                        c.toast(format!(
                            "Источники обновлены: {}/{} (аудио: {})",
                            status.sources_loaded, status.sources_total, status.audio_count
                        ));
                    } else {
                        c.toast(format!("Ошибка обновления источников: {}", status.last_error));
                    }
                });
            });
        });
    }

    pub(super) fn override_set_local_for(self: &Rc<Self>, t: Track) {
        let files = sys::pick_audio(
            self.ui().window(),
            &crate::i18n::tr("Выберите аудиофайл для подмены"),
        );
        let Some(path) = files.into_iter().next() else {
            return;
        };
        match overrides::set_local_override(t.id.clone(), path, None, None, None) {
            Ok(()) => {
                self.sync_overrides_ui();
                self.toast(format!("Локальная подмена установлена для «{}»", t.title));
            }
            Err(e) => {
                self.toast(format!("Не удалось задать подмену: {e}"));
            }
        }
    }

    pub(super) fn override_clear_local_for(self: &Rc<Self>, track_id: &str) {
        match overrides::remove_local_override(track_id) {
            Ok(()) => {
                self.sync_overrides_ui();
                self.toast("Локальная подмена удалена");
            }
            Err(e) => self.toast(format!("Не удалось удалить подмену: {e}")),
        }
    }

    pub(super) fn override_remove_local_at(self: &Rc<Self>, index: usize) {
        let items = overrides::list_local_overrides();
        let Some(item) = items.get(index) else {
            return;
        };
        self.override_clear_local_for(&item.track_id);
    }
}
