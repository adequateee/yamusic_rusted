//! Страница поиска.

use serde::{Deserialize, Serialize};

use super::super::*;

const VK_HISTORY_LIMIT: usize = 30;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct VkSearchHistoryItem {
    title: String,
    subtitle: String,
    cover: Option<String>,
    target: String,
}

fn vk_history_path() -> std::path::PathBuf {
    yamusic_core::config::dir().join("vk-search-history.json")
}

fn load_vk_history() -> Vec<VkSearchHistoryItem> {
    std::fs::read_to_string(vk_history_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_vk_history(items: &[VkSearchHistoryItem]) {
    if let Ok(json) = serde_json::to_string_pretty(items) {
        let _ = std::fs::write(vk_history_path(), json);
    }
}

fn push_vk_history(items: &mut Vec<VkSearchHistoryItem>, entry: VkSearchHistoryItem) {
    let key = entry.target.to_lowercase();
    items.retain(|x| x.target.to_lowercase() != key);
    items.insert(0, entry);
    if items.len() > VK_HISTORY_LIMIT {
        items.truncate(VK_HISTORY_LIMIT);
    }
}

fn vk_history_cards(items: &[VkSearchHistoryItem]) -> Vec<Card> {
    items
        .iter()
        .map(|h| Card {
            title: h.title.clone(),
            subtitle: h.subtitle.clone(),
            year: String::new(),
            likes: None,
            covers: h.cover.clone().into_iter().collect(),
            round: false,
            explicit: false,
            target: h.target.clone(),
            kind: String::new(),
        })
        .collect()
}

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
                if app.get_vk_mode() {
                    let hist = vk_history_cards(&load_vk_history());
                    app.set_search_history(self.card_model("search-history", &hist, 186.0));
                } else {
                    app.set_search_history(self.card_model("search-history", &l.history, 186.0));
                }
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
                if key.starts_with("vk:search:") && (!s.tracks.is_empty() || !s.playlists.is_empty()) {
                    let query = key.splitn(4, ':').nth(3).unwrap_or("").trim();
                    if query.chars().count() >= 2 {
                        let cover = s
                            .tracks
                            .iter()
                            .find_map(|t| t.cover.clone())
                            .or_else(|| s.playlists.iter().find_map(|p| p.covers.first().cloned()));
                        let mut hist = load_vk_history();
                        push_vk_history(
                            &mut hist,
                            VkSearchHistoryItem {
                                title: query.to_string(),
                                subtitle: "Поиск VK".into(),
                                cover,
                                target: format!("tag:{query}"),
                            },
                        );
                        save_vk_history(&hist);
                        let cards = vk_history_cards(&hist);
                        app.set_search_history(self.card_model("search-history", &cards, 186.0));
                    }
                }
            }
        }
    }

    // ---------- исполнитель ----------

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vk_search_history_deduplicates_and_caps() {
        let mut items = Vec::new();
        for i in 0..35 {
            push_vk_history(
                &mut items,
                VkSearchHistoryItem {
                    title: format!("Query {i}"),
                    subtitle: "Поиск VK".into(),
                    cover: None,
                    target: format!("tag:Query {i}"),
                },
            );
        }
        assert_eq!(items.len(), VK_HISTORY_LIMIT);
        assert_eq!(items[0].title, "Query 34");
        push_vk_history(
            &mut items,
            VkSearchHistoryItem {
                title: "query 20".into(),
                subtitle: "Поиск VK".into(),
                cover: None,
                target: "tag:query 20".into(),
            },
        );
        assert_eq!(items.len(), VK_HISTORY_LIMIT);
        assert_eq!(items[0].title, "query 20");
    }
}
