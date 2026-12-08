//! Страница поиска.

use super::super::*;

impl Ctx {
    pub(in crate::gui) fn refresh_search(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let Some(net) = self.st.borrow().net.clone() else { return };
        let key = if app.get_vk_mode() { "vk:search-landing" } else { "search-landing" };
        match net.get(key) {
            None => app.set_search_loading(true),
            Some(Err(e)) => {
                app.set_search_loading(false);
                self.toast(format!("Не удалось загрузить поиск: {e}"));
            }
            Some(Ok(data)) => {
                app.set_search_loading(false);
                if self.st.borrow().search_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                    return;
                }
                self.st.borrow_mut().search_shown = Some(data.clone());
                let Data::SearchLanding(l) = &*data else { return };
                app.set_search_suggest(ModelRc::from(Rc::new(VecModel::from(l.suggestions.iter().map(|s| SharedString::from(s.as_str())).collect::<Vec<_>>()))));
                app.set_search_mixes(self.card_model("search-mixes", &l.mixes, 112.0));
                app.set_search_missed(self.card_model("search-missed", &l.missed, 186.0));
                app.set_search_newpl(self.card_model("search-newpl", &l.new_playlists, 186.0));
                app.set_search_history(self.card_model("search-history", &l.history, 186.0));
                let tracks: Vec<Track> = l.chart.iter().map(|c| c.track.clone()).collect();
                let rows = Rc::new(VecModel::from(
                    l.chart
                        .iter()
                        .map(|c| ChartRow {
                            item: self.track_item(&c.track),
                            pos: c.position.to_string().into(),
                            trend: match c.progress.as_str() {
                                "up" => 2,
                                "down" => 3,
                                "new" => 4,
                                _ => 1,
                            },
                        })
                        .collect::<Vec<_>>(),
                ));
                for (i, t) in tracks.iter().enumerate() {
                    let Some(uri) = t.cover.as_deref() else { continue };
                    let size = self.size_for(40.0);
                    let m = rows.clone();
                    self.images.get(&crate::api::pic(uri, size), size, move |img| {
                        if let Some(mut r) = m.row_data(i) {
                            r.item.cover = img.clone();
                            m.set_row_data(i, r);
                        }
                    });
                }
                app.set_search_chart(ModelRc::from(rows));
                self.st.borrow_mut().chart = tracks;

                // Секции «Обзора» VK Музыки.
                self.st.borrow_mut().vk_section_tracks.clear();
                let mut vk_secs = Vec::with_capacity(l.sections.len());
                for (idx, sec) in l.sections.iter().enumerate() {
                    let block = format!("vk-sec-{idx}");
                    let cards = if sec.cards.is_empty() {
                        ModelRc::default()
                    } else {
                        self.card_model(&block, &sec.cards, 186.0)
                    };
                    let track_model = if sec.tracks.is_empty() {
                        ModelRc::default()
                    } else {
                        let items: Vec<TrackItem> = sec.tracks.iter().map(|t| self.track_item(t)).collect();
                        let m = Rc::new(VecModel::from(items));
                        let size = self.size_for(40.0);
                        for (ti, t) in sec.tracks.iter().enumerate() {
                            let Some(uri) = t.cover.as_deref() else { continue };
                            let mc = m.clone();
                            self.images.get(&crate::api::pic(uri, size), size, move |img| {
                                if let Some(mut row) = mc.row_data(ti) {
                                    row.cover = img.clone();
                                    mc.set_row_data(ti, row);
                                }
                            });
                        }
                        self.st.borrow_mut().vk_section_tracks.insert(block.clone(), (sec.title.clone(), sec.tracks.clone()));
                        ModelRc::from(m)
                    };
                    vk_secs.push(VkSearchSection {
                        title: sec.title.clone().into(),
                        block: block.into(),
                        cards,
                        tracks: track_model,
                    });
                }
                app.set_vk_search_sections(ModelRc::from(Rc::new(VecModel::from(vk_secs))));
            }
        }
    }


    pub(in crate::gui) fn search_now(self: &Rc<Self>, text: String) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let text = text.trim().to_string();
        app.set_searching(!text.is_empty());
        if text.is_empty() {
            app.set_search_tracks_only(false);
        }
        let kind = if app.get_search_tracks_only() { SEARCH_TRACK_KIND } else { "all" };
        let prefix = if app.get_vk_mode() { "vk:search" } else { "search" };
        let key = (!text.is_empty()).then(|| format!("{prefix}:{kind}:{text}"));
        {
            let mut st = self.st.borrow_mut();
            if st.results_key == key {
                return;
            }
            st.results_key = key;
            st.results_shown = None;
            st.results.clear();
            for block in ["sr-artists", "sr-albums", "sr-playlists"] {
                st.cards.remove(block);
            }
        }
        app.set_sr_tracks(ModelRc::default());
        for set_cards in [App::set_sr_artists, App::set_sr_albums, App::set_sr_playlists] {
            set_cards(&app, ModelRc::default());
        }
        app.set_results_loading(false);
        if !text.is_empty() {
            self.refresh_results();
        }
    }


    pub(in crate::gui) fn refresh_results(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let (net, key) = {
            let st = self.st.borrow();
            (st.net.clone(), st.results_key.clone())
        };
        let (Some(net), Some(key)) = (net, key) else { return };
        match net.get(&key) {
            None => app.set_results_loading(true),
            Some(Err(e)) => {
                app.set_results_loading(false);
                self.toast(format!("Поиск не удался: {e}"));
            }
            Some(Ok(data)) => {
                app.set_results_loading(false);
                if self.st.borrow().results_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                    return;
                }
                self.st.borrow_mut().results_shown = Some(data.clone());
                let Data::Search(s) = &*data else { return };
                app.set_sr_tracks(self.track_model(&s.tracks));
                let artists: Vec<Card> = s.artists.iter().map(card_from_artist).collect();
                let albums: Vec<Card> = s.albums.iter().map(card_from_album).collect();
                let pls: Vec<Card> = s.playlists.iter().map(card_from_playlist).collect();
                app.set_sr_artists(self.card_model("sr-artists", &artists, 186.0));
                app.set_sr_albums(self.card_model("sr-albums", &albums, 186.0));
                app.set_sr_playlists(self.card_model("sr-playlists", &pls, 186.0));
                self.st.borrow_mut().results = s.tracks.clone();
            }
        }
    }

    // ---------- исполнитель ----------

}
