//! Навигация, история переходов и открытие сущностей.

use super::*;

impl Ctx {
    pub(super) fn navigate(self: &Rc<Self>, page: Page, key: Option<String>, remember: bool) {
        self.open_page(page, key, remember, None);
    }


    /// `back` — «Назад» или «Вперёд»: страница встанет, где была.
    pub(super) fn open_page(self: &Rc<Self>, page: Page, key: Option<String>, remember: bool, back: Option<scroll_memory::Spot>) {
        let key = match key {
            Some(k) if page == Page::List && k.strip_prefix("playlist:").and_then(|s| s.strip_suffix(":3")) == Some(self.st.borrow().uid.as_str()) => Some("likes".into()),
            key => key,
        };
        let ui = self.ui();
        let app = ui.global::<App>();
        // Поле ввода старой страницы исчезает вместе с ней и о потере фокуса не сообщает.
        app.set_text_focused(false);
        let from = app.get_page();
        let cur = self.here();
        let moved = cur.0 != page || cur.1 != key;
        if remember {
            let mut st = self.st.borrow_mut();
            if moved && st.history.last().map(|v| &v.0) != Some(&cur) {
                st.history.push((cur, scroll_memory::take(&app)));
                if st.history.len() > 100 {
                    st.history.remove(0);
                }
            }
            st.forward.clear();
        }
        if moved {
            app.set_track_card_open(false);
            app.set_track_about_open(false);
            app.set_eq_open(false);
            app.set_audio_info_open(false);
            app.set_wave_settings_open(false);
            app.set_wave_edit_mode(false);
            app.set_vibe_invite_open(false);
            scroll_memory::show(&app, back);
        }
        if page != Page::List {
            self.images.cancel_pending();
        }
        app.set_menu_open(false);
        app.set_page(page);
        app.set_hint_open(false);
        app.set_cover_open(false);
        if from != page {
            self.release_page(from);
        }
        app.set_can_back(!self.st.borrow().history.is_empty());
        app.set_can_forward(!self.st.borrow().forward.is_empty());
        ui.global::<Theme>().set_dark(self.effective_dark(page));
        sync_titlebar(&ui);
        match page {
            Page::List => {
                if let Some(k) = key {
                    let same = self.st.borrow().list_key.as_deref() == Some(k.as_str());
                    if !same {
                        self.images.cancel_pending();
                        let mut st = self.st.borrow_mut();
                        st.list_key = Some(k);
                        st.list_shown = None;
                        st.list_covers_recent.clear();
                        st.view.clear();
                        drop(st);
                        self.tracks.set_vec(Vec::new());
                        self.images.trim();
                        if self.lite.get() {
                            sys::release_memory();
                        }
                        app.set_list_disks(ModelRc::default());
                        app.set_list_filter(SharedString::new());
                        app.set_list_edit(0);
                        app.set_list_desc_raw(SharedString::new());
                        app.set_list_title(SharedString::new());
                        app.set_list_desc(SharedString::new());
                        app.set_list_meta(SharedString::new());
                        app.set_list_cover(Image::default());
                        app.set_list_label(SharedString::new());
                        app.set_list_label_id(SharedString::new());
                        // Другой подкаст открывается на вкладке «О подкасте», как у оригинала.
                        app.set_list_tab(0);
                        app.set_list_tabs(ModelRc::default());
                        app.set_list_about(ModelRc::default());
                        app.set_list_downloading(false);
                        app.set_list_download_pct(0);
                    }
                }
                self.refresh_list();
            }
            Page::Collection => self.refresh_collection(),
            Page::Search => {
                let text = app.get_search_text();
                let tracks_only = key.as_deref() == Some(SEARCH_TRACK_KIND) && !text.trim().is_empty();
                self.refresh_search();
                if app.get_search_tracks_only() != tracks_only {
                    app.set_search_tracks_only(tracks_only);
                    self.search_now(text.to_string());
                } else {
                    self.refresh_results();
                }
            }
            Page::Artist => {
                if let Some(k) = key {
                    if self.st.borrow().artist_key.as_deref() != Some(k.as_str()) {
                        let is_vk = k.starts_with("vk:");
                        self.images.cancel_pending();
                        let mut st = self.st.borrow_mut();
                        st.artist_key = Some(k);
                        st.artist_shown = None;
                        drop(st);
                        app.set_ar_vk(is_vk);
                        app.set_ar_liked(false);
                        app.set_ar_pinned(false);
                        app.set_ar_name(SharedString::new());
                        app.set_ar_listeners(SharedString::new());
                        app.set_ar_cover(Image::default());
                        app.set_ar_familiar(SharedString::new());
                        app.set_ar_popular(ModelRc::default());
                        for f in [App::set_ar_release, App::set_ar_studio, App::set_ar_albums, App::set_ar_playlists, App::set_ar_compilations, App::set_ar_similar] {
                            f(&app, ModelRc::default());
                        }
                        app.set_ar_tint(Color::from_argb_u8(0, 0, 0, 0));
                    }
                }
                self.refresh_artist();
            }
            Page::Artists => self.refresh_my_artists(),
            Page::Trends | Page::Concerts | Page::Nonmusic => self.refresh_landing(),
            Page::Landing => {
                if let Some(k) = key {
                    let prev = self.st.borrow_mut().landing_key.replace(k.clone());
                    if prev.as_deref() != Some(k.as_str()) {
                        self.release_landing();
                    }
                }
                self.refresh_landing();
            }
            Page::Chart => self.refresh_chart(),
            Page::History => self.enter_history(),
            Page::Grid => {
                if let Some(k) = key {
                    let previous = self.st.borrow_mut().grid_key.replace(k.clone());
                    if previous.as_ref() != Some(&k) {
                        app.set_grid_label_popular(false);
                    }
                }
                self.refresh_grid();
            }
            Page::Settings => self.sync_overrides_ui(),
            _ => {}
        }
    }


    pub(super) fn refresh(self: &Rc<Self>) {
        let said = self.st.borrow().net.as_ref().and_then(|n| n.toast.lock().unwrap().take());
        if let Some((msg, _)) = said {
            self.toast(msg);
        }
        match self.ui().global::<App>().get_page() {
            Page::List => self.refresh_list(),
            Page::Collection => self.refresh_collection(),
            Page::Search => {
                self.refresh_search();
                self.refresh_results();
            }
            Page::Artist => self.refresh_artist(),
            Page::Artists => self.show_my_top(),
            Page::Trends | Page::Concerts | Page::Nonmusic | Page::Landing => self.refresh_landing(),
            Page::Chart => self.refresh_chart(),
            Page::History => self.refresh_history(),
            _ => {}
        }
        if self.ui().global::<App>().get_menu_open() {
            self.load_menu_playlists();
        }
        if let Some(tid) = self.st.borrow().track_id.clone() {
            if !self.ui().global::<App>().get_has_lyrics() {
                if let Some(net) = self.st.borrow().net.clone() {
                    let key = if crate::vk_api::is_vk_track(&tid) {
                        format!("vk:lyrics:{tid}")
                    } else {
                        format!("lyrics:{tid}")
                    };
                    if net.peek(&key).is_some() {
                        if let Some(Ok(data)) = net.get(&key) {
                            if let Data::Lyrics(l) = &*data {
                                if !l.synced.is_empty() || !l.text.is_empty() {
                                    self.ui().global::<App>().set_has_lyrics(true);
                                }
                            }
                        }
                    }
                }
            }
        }
    }


    pub(in crate::gui) fn album_page_key(album_id: &str) -> String {
        if album_id.starts_with("vk:album:") {
            return album_id.to_string();
        }
        if let Some(rest) = album_id.strip_prefix("vk:") {
            let mut parts = rest.splitn(3, '_');
            if let (Some(owner), Some(id)) = (parts.next(), parts.next()) {
                return match parts.next().filter(|s| !s.is_empty()) {
                    Some(ak) => format!("vk:album:{owner}:{id}:{ak}"),
                    None => format!("vk:album:{owner}:{id}"),
                };
            }
        }
        format!("album:{album_id}")
    }

    pub(super) fn open_pin(self: &Rc<Self>, i: usize) {
        let Some(pin) = self.st.borrow().pins.get(i).cloned() else { return };
        if pin.target.starts_with("vk:artist:") {
            self.navigate(Page::Artist, Some(pin.target.clone()), true);
            return;
        }
        if pin.target.starts_with("vk:") {
            self.navigate(Page::List, Some(pin.target.clone()), true);
            return;
        }
        let (kind, arg) = pin.target.split_once(':').unwrap_or(("", ""));
        match kind {
            "album" | "playlist" => self.navigate(Page::List, Some(pin.target.clone()), true),
            "station" => {
                self.player.send(Cmd::Wave(Source::Seed { station: arg.to_string(), header: pin.subtitle.clone(), title: pin.title.clone() }));
                self.start();
                self.navigate(Page::Wave, None, true);
            }
            "artist" => self.navigate(Page::Artist, Some(pin.target.clone()), true),
            _ => {}
        }
    }


    pub(super) fn open_artist(self: &Rc<Self>, a: &crate::api::Named) {
        if let Some(raw) = a.id.strip_prefix("vk:") {
            if !raw.is_empty() {
                self.ui().global::<App>().set_fullscreen(false);
                self.navigate(Page::Artist, Some(format!("vk:artist:{raw}")), true);
                return;
            }
        } else if !a.id.is_empty() {
            self.ui().global::<App>().set_fullscreen(false);
            self.navigate(Page::Artist, Some(format!("artist:{}", a.id)), true);
            return;
        }
        self.open_artist_by_name(&a.name, true);
    }


    fn artist_name_candidates(query: &str) -> Vec<String> {
        let mut candidates = vec![query.to_string()];
        if let Some((first, _)) = query.split_once(',').or_else(|| query.split_once(" feat.")).or_else(|| query.split_once(" & ")) {
            let f = first.trim();
            if !f.is_empty() && !f.eq_ignore_ascii_case(query) {
                candidates.push(f.to_string());
            }
        }
        candidates
    }

    pub(super) fn find_artist_in_service(self: &Rc<Self>, name: &str, vk_target: bool) {
        let raw = name.trim();
        if raw.is_empty() {
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else {
            self.toast(if vk_target { "Войдите в VK Музыку" } else { "Войдите в Яндекс Музыку" });
            return;
        };
        let query = raw.to_string();
        if vk_target {
            let Some(vk) = net.vk() else {
                self.toast("Войдите в VK Музыку");
                return;
            };
            std::thread::spawn(move || {
                for q in Self::artist_name_candidates(&query) {
                    if let Ok(Some(raw_id)) = vk.search_artist_id(&q) {
                        let _ = slint::invoke_from_event_loop(move || {
                            with_ctx(|c| {
                                c.ui().global::<App>().set_fullscreen(false);
                                c.navigate(Page::Artist, Some(format!("vk:artist:{raw_id}")), true);
                            });
                        });
                        return;
                    }
                }
                net.say(format!("Исполнитель «{query}» не найден в VK Музыке"));
            });
        } else {
            if self.ui().global::<App>().get_logged_out() {
                self.toast("Войдите в Яндекс Музыку");
                return;
            }
            std::thread::spawn(move || {
                for q in Self::artist_name_candidates(&query) {
                    if let Ok(res) = net.api.search(&q, "artist") {
                        if !res.artists.is_empty() {
                            let q_low = q.to_lowercase();
                            let picked = res
                                .artists
                                .iter()
                                .find(|a| a.name.to_lowercase() == q_low)
                                .unwrap_or(&res.artists[0]);
                            let id = picked.id.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                with_ctx(|c| {
                                    c.ui().global::<App>().set_fullscreen(false);
                                    c.navigate(Page::Artist, Some(format!("artist:{id}")), true);
                                });
                            });
                            return;
                        }
                    }
                }
                net.say(format!("Исполнитель «{query}» не найден в Яндекс Музыке"));
            });
        }
    }

    pub(super) fn open_artist_by_name(self: &Rc<Self>, name: &str, prefer_vk: bool) {
        let raw = name.trim();
        if raw.is_empty() {
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else {
            self.toast("Войдите в аккаунт для открытия профиля исполнителя");
            return;
        };
        let query = raw.to_string();
        std::thread::spawn(move || {
            let candidates = Self::artist_name_candidates(&query);
            if prefer_vk {
                if let Some(vk) = net.vk() {
                    for q in &candidates {
                        if let Ok(Some(raw_id)) = vk.search_artist_id(q) {
                            let _ = slint::invoke_from_event_loop(move || {
                                with_ctx(|c| {
                                    c.ui().global::<App>().set_fullscreen(false);
                                    c.navigate(Page::Artist, Some(format!("vk:artist:{raw_id}")), true);
                                });
                            });
                            return;
                        }
                    }
                }
            }
            let mut found_id: Option<String> = None;
            for q in &candidates {
                match net.api.search(q, "artist") {
                    Ok(res) if !res.artists.is_empty() => {
                        let q_low = q.to_lowercase();
                        let picked = res
                            .artists
                            .iter()
                            .find(|a| a.name.to_lowercase() == q_low)
                            .unwrap_or(&res.artists[0]);
                        found_id = Some(picked.id.clone());
                        break;
                    }
                    _ => {}
                }
            }
            match found_id {
                Some(id) => {
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ctx(|c| {
                            c.ui().global::<App>().set_fullscreen(false);
                            c.navigate(Page::Artist, Some(format!("artist:{id}")), true);
                        });
                    });
                }
                None => net.say(format!("Исполнитель «{query}» не найден")),
            }
        });
    }

    pub(super) fn open_target(self: &Rc<Self>, target: &str, title: &str) {
        if target.starts_with("vk:artist:") {
            self.navigate(Page::Artist, Some(target.to_string()), true);
            return;
        }
        if let Some(raw) = target.strip_prefix("artist:vk:") {
            self.navigate(Page::Artist, Some(format!("vk:artist:{raw}")), true);
            return;
        }
        if target.starts_with("vk:album:")
            || target.starts_with("vk:playlist:")
            || target.starts_with("vk:artist-tracks:")
            || target == "vk:likes"
        {
            self.navigate(Page::List, Some(target.to_string()), true);
            return;
        }
        if let Some(rest) = target.strip_prefix("album:vk:") {
            self.navigate(Page::List, Some(Self::album_page_key(&format!("vk:{rest}"))), true);
            return;
        }
        let (kind, arg) = target.split_once(':').unwrap_or((target, ""));
        match kind {
            "album" | "playlist" | "new-episodes" => {
                let key = if target.starts_with("playlist:vk_") {
                    format!("vk:{target}")
                } else {
                    target.to_string()
                };
                self.navigate(Page::List, Some(key), true);
            }
            "shelf" | "nm-category" => {
                self.st.borrow_mut().grid_titles.entry(target.to_string()).or_insert_with(|| title.to_string());
                self.navigate(Page::Grid, Some(target.to_string()), true);
            }
            "artist" => self.navigate(Page::Artist, Some(target.to_string()), true),
            "landing" if !arg.is_empty() => {
                if !title.is_empty() {
                    self.st.borrow_mut().landing_titles.entry(arg.to_string()).or_insert_with(|| title.to_string());
                }
                self.navigate(Page::Landing, Some(arg.to_string()), true);
            }
            "tag" => {
                let ui = self.ui();
                let app = ui.global::<App>();
                app.set_search_text(title.into());
                self.navigate(Page::Search, None, true);
                self.search_now(title.to_string());
            }
            "track" => self.play_track_card(arg),
            _ => {}
        }
    }


    pub(super) fn open_card(self: &Rc<Self>, block: &str, i: usize) {
        match block {
            "chart" => return self.navigate(Page::Chart, None, true),
            "dislikes" => return self.navigate(Page::List, Some("dislikes".into()), true),
            "artist-tracks" => {
                if let Some((id, _)) = self.current_artist() {
                    let key = match id.strip_prefix("vk:") {
                        Some(raw) => format!("vk:artist-tracks:{raw}"),
                        None => format!("artist-tracks:{id}"),
                    };
                    self.navigate(Page::List, Some(key), true);
                }
                return;
            }
            "artist-more" => {
                let (x, y) = (self.ui().window().size().width as f32 / self.ui().window().scale_factor() / 2.0, 300.0);
                return self.open_artist_menu(x, y);
            }
            _ => {}
        }
        let card = self.st.borrow().cards.get(block).and_then(|c| c.get(i).cloned());
        if let Some(c) = card {
            self.open_target(&c.target, &c.title);
        }
    }

    // ---------- поиск ----------


    /// Где мы сейчас: страница и её ключ — для истории переходов.
    pub(super) fn here(&self) -> (Page, Option<String>) {
        let st = self.st.borrow();
        let ui = self.ui();
        let app = ui.global::<App>();
        match app.get_page() {
            Page::Artist => (Page::Artist, st.artist_key.clone()),
            Page::List => (Page::List, st.list_key.clone()),
            Page::Grid => (Page::Grid, st.grid_key.clone()),
            Page::Landing => (Page::Landing, st.landing_key.clone()),
            Page::Search if app.get_search_tracks_only() => (Page::Search, Some(SEARCH_TRACK_KIND.into())),
            p => (p, None),
        }
    }


    pub(super) fn go_back(self: &Rc<Self>) {
        let Some((prev, spot)) = self.st.borrow_mut().history.pop() else { return };
        let cur = (self.here(), scroll_memory::take(&self.ui().global::<App>()));
        self.st.borrow_mut().forward.push(cur);
        self.open_page(prev.0, prev.1, false, Some(spot));
    }


    pub(super) fn go_forward(self: &Rc<Self>) {
        let Some((next, spot)) = self.st.borrow_mut().forward.pop() else { return };
        let cur = (self.here(), scroll_memory::take(&self.ui().global::<App>()));
        self.st.borrow_mut().history.push(cur);
        self.open_page(next.0, next.1, false, Some(spot));
    }


    /// Ушли со страницы: отдать её модели и обложки. Данные остаются в кэше сети,
    /// при возврате страница собирается заново.
    pub(super) fn release_page(&self, page: Page) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let mut st = self.st.borrow_mut();
        match page {
            Page::List => {
                st.list_shown = None;
                st.list_covers_recent.clear();
                st.view.clear();
                drop(st);
                self.tracks.set_vec(Vec::new());
                app.set_list_disks(ModelRc::default());
                app.set_list_cover(Image::default());
                app.set_list_artist_cover(Image::default());
            }
            Page::Artist => {
                st.artist_shown = None;
                drop(st);
                app.set_ar_cover(Image::default());
                app.set_ar_popular(ModelRc::default());
                for f in [App::set_ar_release, App::set_ar_studio, App::set_ar_albums, App::set_ar_playlists, App::set_ar_compilations, App::set_ar_similar] {
                    f(&app, ModelRc::default());
                }
            }
            Page::Search => {
                st.search_shown = None;
                st.results_shown = None;
                st.search_history.clear();
                st.vk_section_tracks.clear();
                drop(st);
                for f in [App::set_search_mixes, App::set_search_missed, App::set_search_newpl, App::set_search_history, App::set_sr_artists, App::set_sr_albums, App::set_sr_playlists] {
                    f(&app, ModelRc::default());
                }
                app.set_search_history_rows(ModelRc::default());
                app.set_search_chart(ModelRc::default());
                app.set_vk_search_sections(ModelRc::default());
                app.set_sr_tracks(ModelRc::default());
            }
            Page::Collection => {
                st.coll_shown = None;
                drop(st);
                app.set_likes_cover(Image::default());
                app.set_stash_cover(Image::default());
                app.set_likes_preview(ModelRc::default());
                app.set_top_artists(ModelRc::default());
                app.set_playlists(ModelRc::default());
                app.set_albums(ModelRc::default());
            }
            Page::Trends | Page::Concerts | Page::Nonmusic | Page::Landing => {
                drop(st);
                self.release_landing();
            }
            Page::Grid => {
                st.grid.clear();
                st.cards.remove("label-releases");
                st.cards.remove("label-artists");
                drop(st);
                app.set_grid_cards(ModelRc::default());
                app.set_grid_tabs(ModelRc::default());
                app.set_grid_label_releases(ModelRc::default());
                app.set_grid_label_artists(ModelRc::default());
            }
            Page::Chart => {
                drop(st);
                self.release_chart();
            }
            Page::History => {
                drop(st);
                self.release_history();
            }
            Page::Artists => {
                st.my_artists_top_shown = None;
                drop(st);
                app.set_top_artists(ModelRc::default());
                app.set_my_artists(ModelRc::default());
            }
            _ => {}
        }
        self.images.trim();
        if self.lite.get() {
            sys::release_memory();
        }
    }

}

#[cfg(test)]
mod vk_nav_tests {
    use super::Ctx;

    #[test]
    fn album_page_key_maps_vk_and_yandex_ids() {
        assert_eq!(Ctx::album_page_key("12345"), "album:12345");
        assert_eq!(Ctx::album_page_key("vk:-2000111_222_secret"), "vk:album:-2000111:222:secret");
        assert_eq!(Ctx::album_page_key("vk:-2000111_222"), "vk:album:-2000111:222");
        assert_eq!(Ctx::album_page_key("vk:album:-2000111:222:secret"), "vk:album:-2000111:222:secret");
    }
}
