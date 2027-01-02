//! Страница «Коллекция», «Смотреть всё» и «Мои исполнители».

use super::super::*;

impl Ctx {
    pub(in crate::gui) fn sync_pins(self: &Rc<Self>) {
        let vk_mode = self.ui().global::<App>().get_vk_mode();
        let pins = {
            let st = self.st.borrow();
            if vk_mode { st.cfg.vk_pins.clone() } else { st.ym_pins.clone() }
        };
        self.set_pins(pins);
    }


    pub(in crate::gui) fn set_pins(self: &Rc<Self>, pins: Vec<Pin>) {
        let items: Vec<PinItem> = pins
            .iter()
            .map(|p| PinItem { title: p.title.clone().into(), subtitle: p.subtitle.clone().into(), cover: Image::default(), round: p.round })
            .collect();
        let model = Rc::new(VecModel::from(items));
        self.ui().global::<App>().set_pins(ModelRc::from(model.clone()));
        let size = self.size_for(40.0);
        for (i, p) in pins.iter().enumerate() {
            if let Some(uri) = &p.cover {
                let m = model.clone();
                self.images.get(&crate::api::pic(uri, size), size, move |img| {
                    if let Some(mut row) = m.row_data(i) {
                        row.cover = img.clone();
                        m.set_row_data(i, row);
                    }
                });
            }
        }
        self.st.borrow_mut().pins = pins;
        self.update_playlist_cards();
    }


    /// «Смотреть всё»: всё содержимое блока, у коллекции — с вкладками.
    pub(in crate::gui) fn refresh_grid(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let Some(key) = self.st.borrow().grid_key.clone() else { return };
        let title = self.st.borrow().grid_titles.get(&key).cloned().unwrap_or_default();
        let label_overview = key.starts_with("label:");
        let label_releases = key.starts_with("label-releases:");
        let by_popularity = app.get_grid_label_popular();
        app.set_grid_title(title.into());
        app.set_grid_tabs(ModelRc::default());
        app.set_grid_cards(ModelRc::default());
        app.set_grid_create(false);
        app.set_grid_label(label_overview);
        app.set_grid_label_sortable(label_releases);
        app.set_grid_label_releases(ModelRc::default());
        app.set_grid_label_artists(ModelRc::default());
        {
            let mut st = self.st.borrow_mut();
            st.grid.clear();
            st.grid_tab = 0;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let vk_mode = app.get_vk_mode();
        let cached = self.st.borrow().cards.get(key.split(':').next().unwrap_or("")).cloned().unwrap_or_default();
        std::thread::spawn(move || {
            let (block, arg) = key.split_once(':').unwrap_or((key.as_str(), ""));
            let one = |r: Result<Vec<Card>, String>| r.map(|c| vec![(String::new(), c)]);
            let mut title = None;
            let res = match block {
                "playlists" if vk_mode => match net.vk() {
                    Some(vk) => vk.playlists_all().map(|pls| {
                        let cards: Vec<Card> = pls.iter().map(card_from_playlist).collect();
                        vec![("Плейлисты VK".into(), cards)]
                    }),
                    None => Err("Войдите в VK Музыку".into()),
                },
                "nm-category" => one(net.api.nonmusic_category(arg).map(|(t, c)| {
                    title = Some(t).filter(|t| !t.is_empty());
                    c
                })),
                "shelf" => net.api.bookshelf(),
                "playlists" => net.api.collection_tabs("playlists-liked-and-playlists-created"),
                "albums" => net.api.collection_tabs("albums-liked-and-albums-presaved"),
                "label" => (|| {
                    Ok(vec![
                        (String::new(), net.api.label_albums(arg, 12, false)?),
                        (String::new(), net.api.label_artists(arg, 12)?),
                    ])
                })(),
                "label-releases" => one(net.api.label_albums(arg, 100, by_popularity)),
                "label-artists" => one(net.api.label_artists(arg, 100)),
                // Как у оригинала: «Студийные альбомы» ведут на discography-albums, а не на все альбомы.
                "ar-studio" | "ar-albums" | "ar-compilations" | "ar-playlists" if arg.starts_with("vk:") => {
                    if matches!(block, "ar-playlists" | "ar-compilations") && !cached.is_empty() {
                        Ok(vec![(String::new(), cached)])
                    } else if let Some(vk) = net.vk() {
                        match vk.artist_albums(arg, 100, 0) {
                            Ok(list) if !list.is_empty() => Ok(vec![(String::new(), list)]),
                            Ok(_) => Ok(vec![(String::new(), cached)]),
                            Err(e) if !cached.is_empty() => {
                                let _ = e;
                                Ok(vec![(String::new(), cached)])
                            }
                            Err(e) => Err(e),
                        }
                    } else {
                        Ok(vec![(String::new(), cached)])
                    }
                }
                "ar-similar" if arg.starts_with("vk:") => {
                    if let Some(vk) = net.vk() {
                        match vk.related_artists(arg, 50) {
                            Ok(list) if !list.is_empty() => Ok(vec![(String::new(), list)]),
                            Ok(_) => Ok(vec![(String::new(), cached)]),
                            Err(e) if !cached.is_empty() => {
                                let _ = e;
                                Ok(vec![(String::new(), cached)])
                            }
                            Err(e) => Err(e),
                        }
                    } else {
                        Ok(vec![(String::new(), cached)])
                    }
                }
                "ar-studio" => one(net.api.artist_albums(arg, "discography-albums")),
                "ar-albums" => one(net.api.artist_albums(arg, "direct-albums")),
                "ar-compilations" => one(net.api.artist_albums(arg, "also-albums")),
                "ar-similar" => one(net.api.similar_artists(arg)),
                "entities" => one(net.api.block_entities(arg)),
                "podcasts-chart" => one(net.api.get_raw("/chart/podcasts").map(|v| {
                    crate::landing::parse_block("PODCASTS_CHART_ALBUMS", &v)
                        .cards
                        .into_iter()
                        .map(|c| Card {
                            title: c.title,
                            subtitle: c.subtitle,
                            year: c.sub2,
                            likes: c.likes,
                            covers: c.covers,
                            round: c.round,
                            explicit: c.explicit,
                            target: c.target,
                            kind: c.kind,
                        })
                        .collect()
                })),
                "liked-nonmusic" => one(net.api.liked_nonmusic(&net.uid)),
                "disliked-artists" => one(net.api.disliked_artists(&net.uid).map(|list| list.iter().map(crate::api::artist_card).collect())),
                _ => Ok(vec![(String::new(), cached)]),
            };
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    let ui = c.ui();
                    let app = ui.global::<App>();
                    if app.get_page() != Page::Grid || c.st.borrow().grid_key.as_deref() != Some(key.as_str())
                        || (label_releases && app.get_grid_label_popular() != by_popularity) {
                        return;
                    }
                    if let Some(title) = title {
                        c.st.borrow_mut().grid_titles.insert(key.clone(), title.clone());
                        app.set_grid_title(title.into());
                    }
                    match res {
                        Ok(tabs) if label_overview => {
                            let mut cards = tabs.into_iter().map(|(_, cards)| cards);
                            app.set_grid_label_releases(c.card_model("label-releases", &cards.next().unwrap_or_default(), 191.0));
                            app.set_grid_label_artists(c.card_model("label-artists", &cards.next().unwrap_or_default(), 191.0));
                        }
                        Ok(tabs) => {
                            c.st.borrow_mut().grid = tabs;
                            c.show_grid_tab();
                        }
                        Err(e) => c.toast(format!("Не удалось загрузить: {e}")),
                    }
                })
            });
        });
    }


    pub(in crate::gui) fn show_grid_tab(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let (names, cards, tab, playlists) = {
            let st = self.st.borrow();
            let tab = st.grid_tab.min(st.grid.len().saturating_sub(1));
            // Счётчик — только у выбранной вкладки: «Альбомы • 54».
            let names: Vec<SharedString> = st
                .grid
                .iter()
                .enumerate()
                .map(|(i, (t, items))| if i == tab { format!("{t} • {}", items.len()) } else { t.clone() }.into())
                .collect();
            let cards = st.grid.get(tab).map(|t| t.1.clone()).unwrap_or_default();
            (names, cards, tab, st.grid_key.as_deref() == Some("playlists"))
        };
        app.set_grid_tabs(ModelRc::from(Rc::new(VecModel::from(names))));
        app.set_grid_tab(tab as i32);
        app.set_grid_create(!app.get_vk_mode() && playlists && tab == 0);
        let model = self.card_model("grid", &cards, 204.0);
        app.set_grid_cards(model);
    }


    /// «Исполнители»: топ месяца из коллекции и понравившиеся — отдельным запросом.
    pub(in crate::gui) fn refresh_my_artists(self: &Rc<Self>) {
        self.show_my_top();
        let Some(net) = self.st.borrow().net.clone() else { return };
        let uid = self.st.borrow().uid.clone();
        std::thread::spawn(move || match net.api.liked_artists(&uid) {
            Ok(list) => {
                let _ = slint::invoke_from_event_loop(move || {
                    with_ctx(|c| {
                        if c.st.borrow().uid != uid {
                            return;
                        }
                        c.st.borrow_mut().liked_artists = list.iter().map(|a| a.id.clone()).collect();
                        if c.ui().global::<App>().get_page() != Page::Artists {
                            return;
                        }
                        let cards: Vec<Card> = list
                            .iter()
                            .map(|a| Card {
                                title: a.name.clone(),
                                subtitle: String::new(),
                                year: String::new(),
                                likes: None,
                                covers: a.cover.iter().cloned().collect(),
                                round: true,
                                explicit: false,
                                target: format!("artist:{}", a.id),
                                kind: String::new(),
                            })
                            .collect();
                        let model = c.card_model("my-artists", &cards, 178.0);
                        c.ui().global::<App>().set_my_artists(model);
                    })
                });
            }
            Err(e) => net.say(format!("Не удалось загрузить исполнителей: {e}")),
        });
    }


    pub(in crate::gui) fn show_my_top(self: &Rc<Self>) {
        let Some(data) = self.collection() else { return };
        if self.st.borrow().my_artists_top_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
            return;
        }
        self.st.borrow_mut().my_artists_top_shown = Some(data.clone());
        if let Data::Collection(c) = &*data {
            self.set_top_artists(c);
        }
    }


    pub(in crate::gui) fn refresh_collection(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if app.get_vk_mode() && app.get_vk_logged_out() {
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let key = if app.get_vk_mode() { "vk:collection" } else { "collection" };
        match net.get(key) {
            None => app.set_coll_loading(true),
            Some(Err(e)) => {
                app.set_coll_loading(false);
                self.toast(format!("Не удалось загрузить коллекцию: {e}"));
            }
            Some(Ok(data)) => {
                app.set_coll_loading(false);
                if self.st.borrow().coll_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                    return;
                }
                let previous = self.st.borrow_mut().coll_shown.replace(data.clone());
                if let Data::Collection(c) = &*data {
                    self.show_likes_preview(c);
                    if let Some(Data::Collection(old)) = previous.as_deref() {
                        if old.likes_cover == c.likes_cover && Arc::ptr_eq(&old.top_artists, &c.top_artists)
                            && Arc::ptr_eq(&old.playlist_tabs, &c.playlist_tabs) && Arc::ptr_eq(&old.album_tabs, &c.album_tabs) {
                            return;
                        }
                    }
                    self.show_collection(c);
                }
            }
        }
    }


    pub(in crate::gui) fn collection(&self) -> Option<Arc<Data>> {
        if let Some(d) = self.st.borrow().coll_shown.clone() {
            return Some(d);
        }
        let net = self.st.borrow().net.clone()?;
        let key = if self.ui().global::<App>().get_vk_mode() { "vk:collection" } else { "collection" };
        net.get(key)?.ok()
    }


    pub(in crate::gui) fn show_likes_preview(&self, c: &Collection) {
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_likes_subtitle(tracks_word(c.likes_count).into());
        let preview = Rc::new(VecModel::from(c.likes_preview.iter().map(|t| self.track_item(t)).collect::<Vec<_>>()));
        app.set_likes_preview(ModelRc::from(preview.clone()));
        for (i, t) in c.likes_preview.iter().enumerate() {
            let uri = crate::covers::track_uri(t);
            self.load_cover(&preview, i, uri.as_deref(), 40.0, |r, img| r.cover = img);
        }
        let stash_tracks = c.stash.as_ref().map(|b| &b.tracks[..b.tracks.len().min(8)]).unwrap_or_default();
        let stash = Rc::new(VecModel::from(stash_tracks.iter().map(|t| self.track_item(t)).collect::<Vec<_>>()));
        app.set_stash_tracks(ModelRc::from(stash.clone()));
        for (i, t) in stash_tracks.iter().enumerate() {
            self.load_cover(&stash, i, t.cover.as_deref(), 40.0, |r, img| r.cover = img);
        }
        if app.get_vibe_invite_pic().size().width == 0 {
            let size = self.size_for(174.0);
            let w = self.ui.clone();
            let uri = "avatars.mds.yandex.net/get-music-misc/28052/img.6a58b7c30bdb737c087aeab4/%%";
            self.images.get(&crate::api::pic(uri, size), size, move |img| {
                if let Some(ui) = w.upgrade() {
                    ui.global::<App>().set_vibe_invite_pic(img.clone());
                }
            });
        }
        let rooms = Rc::new(VecModel::from(
            c.vibe_rooms.iter().map(|r| VibeRoomItem { name: r.name.as_str().into(), ..Default::default() }).collect::<Vec<_>>(),
        ));
        app.set_vibe_rooms(ModelRc::from(rooms.clone()));
        for (i, r) in c.vibe_rooms.iter().enumerate() {
            self.load_cover(&rooms, i, r.avatars.first().cloned().flatten().as_deref(), 148.0, |r, img| r.first = img);
            self.load_cover(&rooms, i, r.avatars.get(1).cloned().flatten().as_deref(), 148.0, |r, img| r.second = img);
        }
        if let Some(uri) = c.stash.as_ref().and_then(|b| b.cover.as_deref()) {
            let size = self.size_for(58.0);
            let w = self.ui.clone();
            let expected = self.st.borrow().coll_shown.clone();
            self.images.get(&crate::api::pic(uri, size), size, move |img| {
                with_ctx(|c| {
                    let same = match (&c.st.borrow().coll_shown, &expected) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    };
                    if same {
                        if let Some(ui) = w.upgrade() {
                            ui.global::<App>().set_stash_cover(img.clone());
                        }
                    }
                });
            });
        }
        self.update_likes_current();
    }


    pub(in crate::gui) fn update_likes_current(&self) {
        let s = self.player.state();
        let cur = (|| {
            let data = self.st.borrow().coll_shown.clone()?;
            let Data::Collection(c) = &*data else { return None };
            let id = &s.track.as_ref()?.id;
            Some((c.likes_preview.iter().position(|x| x.id == *id), c.stash.as_ref().and_then(|b| b.tracks.iter().position(|x| x.id == *id))))
        })();
        let room = (|| {
            let Source::Seed { station, .. } = &s.source else { return None };
            let data = self.st.borrow().coll_shown.clone()?;
            let Data::Collection(c) = &*data else { return None };
            c.vibe_rooms.iter().position(|r| r.station() == *station)
        })();
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_likes_current(cur.and_then(|(l, _)| l).map(|i| i as i32).unwrap_or(-1));
        app.set_stash_current(cur.and_then(|(_, s)| s).map(|i| i as i32).unwrap_or(-1));
        app.set_vibe_room_current(room.map(|i| i as i32).unwrap_or(-1));
    }


    pub(in crate::gui) fn show_collection(self: &Rc<Self>, c: &Collection) {
        let ui = self.ui();
        let app = ui.global::<App>();
        if let Some(uri) = &c.likes_cover {
            let size = self.size_for(58.0);
            let w = self.ui.clone();
            let expected = self.st.borrow().coll_shown.clone();
            self.images.get(&crate::api::pic(uri, size), size, move |img| {
                with_ctx(|c| {
                    let same = match (&c.st.borrow().coll_shown, &expected) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    };
                    if same {
                        if let Some(ui) = w.upgrade() {
                            ui.global::<App>().set_likes_cover(img.clone());
                        }
                    }
                });
            });
        }

        self.set_top_artists(c);

        let names = |tabs: Vec<SharedString>| ModelRc::from(Rc::new(VecModel::from(tabs)));
        app.set_playlist_tabs(names(c.playlist_tabs.iter().map(|t| SharedString::from(t.0.as_str())).collect()));
        app.set_album_tabs(names(c.album_tabs.iter().map(|t| SharedString::from(t.0.as_str())).collect()));
        self.show_playlist_tab();
        self.show_album_tab();
    }


    pub(in crate::gui) fn set_top_artists(self: &Rc<Self>, c: &crate::api::Collection) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let top = Rc::new(VecModel::from(
            c.top_artists
                .iter()
                .map(|a| TopArtistItem {
                    name: a.artist.name.clone().into(),
                    cover: Image::default(),
                    rank: a.position.to_string().into(),
                    trend: match (a.position, a.progress.as_str()) {
                        (1, _) => 0,
                        (_, "up") => 2,
                        (_, "down") => 3,
                        (_, "new") => 4,
                        _ => 1,
                    },
                    time: listen_time(a.seconds).into(),
                })
                .collect::<Vec<_>>(),
        ));
        app.set_top_artists(ModelRc::from(top.clone()));
        for (i, a) in c.top_artists.iter().enumerate() {
            self.load_cover(&top, i, a.artist.cover.as_deref(), 191.0, |r, img| r.cover = img);
        }
    }


    pub(in crate::gui) fn show_playlist_tab(self: &Rc<Self>) {
        let Some(data) = self.collection() else { return };
        let Data::Collection(c) = &*data else { return };
        let tab = self.st.borrow().pl_tab.min(c.playlist_tabs.len().saturating_sub(1));
        let pls = c.playlist_tabs.get(tab).map(|t| t.1.clone()).unwrap_or_default();
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_playlist_tab(tab as i32);
        let model = Rc::new(VecModel::from(
            pls.iter()
                .map(|p| CardItem {
                    title: p.title.clone().into(),
                    playlist_target: playlist_cards::card_target(&format!("playlist:{}:{}", p.uid, p.kind), ""),
                    ..Default::default()
                })
                .collect::<Vec<_>>(),
        ));
        app.set_playlists(ModelRc::from(model.clone()));
        for (i, p) in pls.iter().enumerate() {
            self.load_cover(&model, i, p.covers.first().map(|s| s.as_str()), 186.0, |r, img| r.cover = img);
        }
        self.st.borrow_mut().playlists = pls;
    }


    pub(in crate::gui) fn show_album_tab(self: &Rc<Self>) {
        let Some(data) = self.collection() else { return };
        let Data::Collection(c) = &*data else { return };
        let tab = self.st.borrow().album_tab.min(c.album_tabs.len().saturating_sub(1));
        let albums = c.album_tabs.get(tab).map(|t| t.1.clone()).unwrap_or_default();
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_album_tab(tab as i32);
        let model = Rc::new(VecModel::from(
            albums
                .iter()
                .map(|a| CardItem { title: a.title.clone().into(), subtitle: a.artists.clone().into(), ..Default::default() })
                .collect::<Vec<_>>(),
        ));
        app.set_albums(ModelRc::from(model.clone()));
        for (i, a) in albums.iter().enumerate() {
            self.load_cover(&model, i, a.cover.as_deref(), 186.0, |r, img| r.cover = img);
        }
        self.st.borrow_mut().albums = albums;
    }

}
