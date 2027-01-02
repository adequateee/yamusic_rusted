//! Контекстные меню треков, списков, карточек и исполнителей.

use super::*;
use crate::api::Named;

/// Исполнители трека, к которым можно перейти: у UGC-треков Яндекса id пустой, их пропускаем,
/// а для VK-треков без id разрешаем переход через поиск исполнителя по имени (сначала VK, потом Яндекс).
fn menu_artists(t: &Track) -> Vec<&Named> {
    fn push<'a>(list: &'a [Named], allow_empty_id: bool, out: &mut Vec<&'a Named>) {
        for a in list {
            if (allow_empty_id && !a.name.trim().is_empty()) || !a.id.is_empty() {
                out.push(a);
            }
            push(&a.decomposed, allow_empty_id, out);
        }
    }
    let mut out = Vec::new();
    push(&t.artist_list, crate::vk_api::is_vk_track(&t.id), &mut out);
    out
}

impl Ctx {
    pub(super) fn menu_entry(&self, id: &str, text: &str, icon: Image, submenu: bool) -> MenuEntry {
        MenuEntry { id: id.into(), text: crate::i18n::tr(text).into(), icon, submenu, ..Default::default() }
    }

    // ---------- карточки ----------


    /// Исполнители играющего трека под заголовком волны; одного открывает сразу.
    pub(super) fn open_current_artists(self: &Rc<Self>, x: f32, y: f32) {
        let Some(t) = self.player.state().track else { return };
        let artists = menu_artists(&t);
        if artists.is_empty() {
            return;
        }
        if artists.len() < 2 {
            self.open_artist(artists[0]);
            return;
        }
        let items = artists
            .iter()
            .enumerate()
            .map(|(i, a)| MenuEntry { id: format!("go-artist:{i}").into(), text: a.name.as_str().into(), ..Default::default() })
            .collect();
        self.st.borrow_mut().menu_track = Some(t);
        self.show_menu(items, x, y, true);
    }

    pub(super) fn open_track_menu(self: &Rc<Self>, x: f32, y: f32) {
        let Some(t) = self.player.state().track else { return };
        self.open_menu_for(t, x, y, false);
    }


    pub(super) fn open_menu_for(self: &Rc<Self>, t: Track, x: f32, y: f32, below: bool) {
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let is_vk = crate::vk_api::is_vk_track(&t.id);
        let liked = self.player.is_liked(&t.id);
        let current = self.player.state().track.is_some_and(|c| c.id == t.id);
        let mut items = vec![
            self.menu_entry("like", if liked { "Удалить из «Мне нравится»" } else { "Нравится" }, if liked { icons.get_m_liked() } else { icons.get_m_like() }, false),
        ];
        if !is_vk {
            items.push(self.menu_entry("trailer", "Трейлер", icons.get_m_trailer(), false));
            items.push(self.menu_entry("vibe", "Моя волна по треку", icons.get_m_vibe(), false));
        }
        items.push(self.menu_entry("download", "Скачать", icons.get_m_download(), false));
        items.push(self.menu_entry("next", "Играть следующим", icons.get_m_play_next(), false));
        items.push(self.menu_entry("last", "Добавить в конец очереди", icons.get_m_play_last(), false));
        if current {
            let entry = if self.player.state().disliked {
                self.menu_entry("dislike", "Убрать из «Не нравится»", icons.get_m_disliked(), false)
            } else {
                self.menu_entry("dislike", "Не нравится", icons.get_m_dislike(), false)
            };
            items.push(entry);
        }
        items.push(self.menu_entry("playlist", "Добавить в плейлист", icons.get_m_add_playlist(), true));
        if current && !t.is_nonmusic() {
            items.push(self.menu_entry("lyrics", "Показать текст песни", icons.get_m_lyrics(), false));
        }
        items.push(self.menu_entry("share", "Поделиться", icons.get_m_share(), true));
        if t.album_id.is_some() {
            items.push(self.menu_entry("album", "Перейти к альбому", icons.get_m_album(), false));
        }
        if !menu_artists(&t).is_empty() || (is_vk && !t.artists.is_empty()) {
            items.push(self.menu_entry("artist", "Перейти к исполнителю", icons.get_m_artist(), false));
        }
        // Заголовок по типу (`track-modal.*-title`): глава, выпуск или трек.
        let about = if t.is_chapter() { "О главе" } else if t.is_episode() { "О выпуске" } else { "О треке" };
        items.push(self.menu_entry("info", about, icons.get_m_info(), false));
        if !is_vk {
            items.push(self.menu_entry("complain", "Сообщить о проблеме", icons.get_m_complain(), false));
        }
        let local_ov_enabled = {
            let st = self.st.borrow();
            st.cfg.overrides_enabled && st.cfg.override_local
        };
        if local_ov_enabled {
            let has_ov = yamusic_core::data::overrides::has_local_override(&t.id);
            let label = if has_ov {
                "Заменить локальный аудиофайл…"
            } else {
                "Подменить локальным аудиофайлом…"
            };
            items.push(self.menu_entry("override-local-set", label, icons.get_upload(), false));
            if has_ov {
                items.push(self.menu_entry("override-local-clear", "Убрать локальную подмену", icons.get_bucket_small(), false));
            }
        }
        self.st.borrow_mut().menu_track = Some(t);
        self.show_menu(items, x, y, below);
        self.load_menu_playlists();
    }

    /// Меню «…» под волной (`VibeContextMenu` оригинала): закреп, повтор, звук и переходы.
    pub(super) fn open_vibe_menu(self: &Rc<Self>, x: f32, y: f32) {
        let s = self.player.state();
        let Some(t) = s.track.clone() else { return };
        let is_vk = crate::vk_api::is_vk_track(&t.id);
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let mut items = Vec::new();
        if let Source::Seed { station, .. } = &s.source {
            let pinned = self.is_pinned(&format!("station:{station}"));
            let (text, icon) = if pinned { ("Открепить Мою волну", icons.get_m_pin_filled()) } else { ("Закрепить Мою волну", icons.get_m_pin()) };
            items.push(self.menu_entry("wave-pin", text, icon, false));
        }
        if !is_vk && !t.is_nonmusic() {
            items.push(self.menu_entry("vibe", "Моя волна по треку", icons.get_m_vibe(), false));
        }
        let repeat_icon = if s.repeat == Repeat::One { icons.get_m_repeat_one() } else { icons.get_m_repeat() };
        let repeat = MenuEntry { divider: !items.is_empty(), lit: s.repeat != Repeat::Off, ..self.menu_entry("wave-repeat", "Повторять", repeat_icon, false) };
        items.push(repeat);
        if !t.is_nonmusic() {
            items.push(self.menu_entry("lyrics", "Показать текст песни", icons.get_m_sync_lyrics(), false));
        }
        items.push(self.menu_entry("queue", "Открыть очередь", icons.get_queue(), false));
        items.push(self.menu_entry("wave-sound", "Настройки звука", icons.get_m_settings(), false));
        items.push(self.menu_entry("wave-audio-info", "Анализ аудио", icons.get_m_info(), false));
        items.push(MenuEntry { divider: true, ..self.menu_entry("playlist", "Добавить в плейлист", icons.get_m_add_playlist(), true) });
        items.push(self.menu_entry("share", "Поделиться", icons.get_m_share(), true));
        if t.album_id.is_some() {
            items.push(self.menu_entry("album", "Перейти к альбому", icons.get_m_album(), false));
        }
        if !menu_artists(&t).is_empty() || (is_vk && !t.artists.is_empty()) {
            items.push(self.menu_entry("artist", "Перейти к исполнителю", icons.get_m_artist(), false));
        }
        self.st.borrow_mut().menu_track = Some(t);
        self.show_menu(items, x, y, false);
        self.load_menu_playlists();
    }

    /// Меню «…» в шапке альбома или плейлиста.
    pub(super) fn open_list_menu(self: &Rc<Self>, x: f32, y: f32) {
        let Some(data) = self.list() else { return };
        let Data::List(l) = &*data else { return };
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let app = ui.global::<App>();
        let is_vk = self.st.borrow().list_key.as_deref().is_some_and(|k| k.starts_with("vk:"));
        let pinned = self.list_target().is_some_and(|t| self.is_pinned(&t));
        let liked = app.get_list_liked();
        let likes = l.kind == ListKind::Likes;
        let mut items = vec![self.menu_entry(
            "list-pin",
            if pinned { "Открепить" } else { "Закрепить" },
            if pinned { icons.get_m_unpin() } else { icons.get_m_pin() },
            false,
        )];
        if !is_vk && !likes && !app.get_list_own() {
            items.push(self.menu_entry(
                "list-like",
                playlist_cards::like_label(l.album.as_ref().map(|a| a.kind.as_str()), liked),
                if liked { icons.get_m_liked() } else { icons.get_m_like() },
                false,
            ));
        }
        if !is_vk && !likes {
            items.push(self.menu_entry("list-trailer", "Трейлер", icons.get_m_trailer(), false));
        }
        if !is_vk && (l.playlist.is_some() || l.album.is_some() || likes) {
            let vibe = if l.album.is_some() { "Моя волна по альбому" } else { "Моя волна по плейлисту" };
            items.push(self.menu_entry("list-vibe", vibe, icons.get_m_vibe(), false));
        }
        if !is_vk && !l.tracks.is_empty() {
            items.push(self.menu_entry("list-playlist", "Добавить в плейлист", icons.get_m_add_playlist(), true));
        }
        if self.st.borrow().download_stop().is_some() {
            items.push(self.menu_entry("list-download-stop", "Отменить скачивание", icons.get_m_download(), false));
        } else if !l.tracks.is_empty() && !likes {
            // У «Мне нравится» скачивание вынесено кнопкой в шапку.
            items.push(self.menu_entry("list-download", "Скачать", icons.get_m_download(), false));
        }
        if !is_vk {
            items.push(self.menu_entry("list-share", "Поделиться", icons.get_m_share(), true));
        }
        if app.get_list_own() {
            items.push(self.menu_entry("list-rename", "Изменить название", icons.get_pencil(), false));
            let desc = if app.get_list_desc_raw().is_empty() { "Добавить описание" } else { "Изменить описание" };
            items.push(self.menu_entry("list-describe", desc, icons.get_edit(), false));
            let poster = if app.get_list_cover().size().width > 0 { "Изменить обложку" } else { "Добавить обложку" };
            items.push(self.menu_entry("list-cover", poster, icons.get_upload(), false));
            items.push(self.menu_entry("list-delete", "Удалить плейлист", icons.get_bucket_small(), false));
        }
        if !is_vk && (likes || app.get_list_own()) {
            let private = if likes { self.st.borrow().likes_private } else { l.playlist.as_ref().is_some_and(|p| p.private) };
            items.push(MenuEntry {
                toggle: true,
                checked: private,
                ..self.menu_entry("list-private", "Приватный плейлист", icons.get_m_private(), false)
            });
        }
        // Без трека menu_playlist добавит весь открытый список.
        self.st.borrow_mut().menu_track = None;
        self.show_menu(items, x, y, true);
        self.load_menu_playlists();
    }


    pub(super) fn open_card_menu(self: &Rc<Self>, block: &str, i: usize, x: f32, y: f32) {
        let target = if block == "collection-playlists" {
            self.st.borrow().playlists.get(i).and_then(|p| {
                p.uid.starts_with("vk_").then(|| format!("vk:playlist:{}:{}", p.uid, p.kind))
            })
        } else {
            self.st.borrow().cards.get(block).and_then(|cs| cs.get(i)).and_then(|c| {
                c.target.starts_with("playlist:vk_").then(|| format!("vk:{}", c.target))
            })
        };
        let Some(target) = target else { return };
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let pinned = self.is_pinned(&target);
        let item = self.menu_entry(
            &format!("vkpin:{block}:{i}"),
            if pinned { "Открепить" } else { "Закрепить" },
            if pinned { icons.get_m_unpin() } else { icons.get_m_pin() },
            false,
        );
        self.show_menu(vec![item], x, y, true);
    }


    pub(super) fn open_artist_menu(self: &Rc<Self>, x: f32, y: f32) {
        let ui = self.ui();
        let icons = ui.global::<Icons>();
        let is_vk = self.current_artist().is_some_and(|(id, _)| id.starts_with("vk:"));
        let items = if is_vk {
            vec![self.menu_entry("artist-share", "Поделиться", icons.get_m_share(), false)]
        } else {
            let disliked = self.current_artist().is_some_and(|(id, _)| self.st.borrow().disliked_artists.as_ref().is_some_and(|d| d.contains(&id)));
            vec![
                self.menu_entry("artist-vibe", "Моя волна по исполнителю", icons.get_m_vibe(), false),
                if disliked {
                    self.menu_entry("artist-dislike", "Убрать из «Не нравится»", icons.get_m_disliked(), false)
                } else {
                    self.menu_entry("artist-dislike", "Не нравится", icons.get_m_dislike(), false)
                },
                self.menu_entry("artist-share", "Поделиться", icons.get_m_share(), false),
            ]
        };
        self.show_menu(items, x, y, false);
    }


    /// Меню у курсора: «Копировать» для выделенного текста или «Скопировать изображение».
    pub(super) fn open_copy_menu(self: &Rc<Self>, image: Option<Image>) {
        let (item, width) = if image.is_some() {
            (self.menu_entry("copy-image", "Скопировать изображение", Image::default(), false), 260.0)
        } else {
            (self.menu_entry("copy-text", "Копировать", Image::default(), false), 200.0)
        };
        self.st.borrow_mut().menu_image = image;
        let at = super::keys::cursor();
        self.show_menu(vec![item], at.x + width / 2.0, at.y, true);
        self.ui().global::<App>().set_menu_width(width);
    }

    /// Скопировать выделенный текст: Ctrl+C тексту, у которого фокус.
    fn copy_selection(&self) {
        use slint::platform::{Key, WindowEvent};
        let ui = self.ui();
        let window = ui.window();
        let (ctrl, c) = (SharedString::from(Key::Control), SharedString::from("c"));
        window.dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
        window.dispatch_event(WindowEvent::KeyPressed { text: c.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text: c });
        window.dispatch_event(WindowEvent::KeyReleased { text: ctrl });
    }

    fn copy_image(&self) {
        let Some(image) = self.st.borrow_mut().menu_image.take() else { return };
        if let Some(px) = image.to_rgba8() {
            sys::copy_image(px.width(), px.height(), px.as_bytes());
        } else if let Some(px) = image.to_rgb8() {
            let rgba: Vec<u8> = px.as_bytes().as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            sys::copy_image(px.width(), px.height(), &rgba);
        }
    }

    pub(super) fn show_menu(&self, mut items: Vec<MenuEntry>, x: f32, y: f32, below: bool) {
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_menu_width(275.0);
        app.set_menu_themed(app.get_page() != Page::Wave && !app.get_fullscreen());
        let mut height = 0.0;
        for m in &mut items {
            // Черта — 1 px и по 6 px сверху и снизу (`--ym-spacer-size-xxs`).
            if m.divider {
                height += 13.0;
            }
            m.y = height;
            height += 36.0;
        }
        app.set_menu_height(height);
        app.set_menu_below(below);
        app.set_menu_items(ModelRc::from(Rc::new(VecModel::from(items))));
        app.set_menu_x(x);
        app.set_menu_y(y);
        app.set_submenu_open(-1);
        app.set_menu_open(true);
    }


    /// Определяет, для какого сервиса открыто текущее контекстное меню — VK или Яндекс.
    fn menu_is_vk(&self) -> bool {
        let st = self.st.borrow();
        if let Some(t) = &st.menu_track {
            return crate::vk_api::is_vk_track(&t.id);
        }
        if let Some(k) = &st.list_key {
            if k.starts_with("vk:") {
                return true;
            }
        }
        drop(st);
        self.ui().global::<App>().get_vk_mode()
    }

    pub(super) fn load_menu_playlists(self: &Rc<Self>) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        let is_vk = self.menu_is_vk();
        if is_vk {
            let vk_uid = net.vk().map(|v| v.uid().to_string()).unwrap_or_default();
            if let Some(Ok(data)) = net.get("vk:playlists") {
                if let Data::Playlists(pls) = &*data {
                    let own_prefix = format!("vk_{vk_uid}");
                    let own: Vec<Playlist> = if vk_uid.is_empty() {
                        pls.clone()
                    } else {
                        pls.iter().filter(|p| p.uid == own_prefix).cloned().collect()
                    };
                    let names: Vec<SharedString> = own.iter().map(|p| SharedString::from(p.title.as_str())).collect();
                    let ui = self.ui();
                    let app = ui.global::<App>();
                    app.set_menu_playlist_has(ModelRc::from(Rc::new(VecModel::from(vec![false; own.len()]))));
                    app.set_menu_playlists(ModelRc::from(Rc::new(VecModel::from(names))));
                    self.st.borrow_mut().menu_playlists = own;
                    return;
                }
            }
            // Пока плейлисты VK грузятся, не показываем старый список из Яндекса.
            let ui = self.ui();
            let app = ui.global::<App>();
            app.set_menu_playlist_has(ModelRc::default());
            app.set_menu_playlists(ModelRc::default());
            self.st.borrow_mut().menu_playlists.clear();
            return;
        }
        let uid = self.st.borrow().uid.clone();
        if let Some(Ok(data)) = net.get("playlists") {
            if let Data::Playlists(pls) = &*data {
                let own: Vec<Playlist> = pls.iter().filter(|p| p.uid == uid).cloned().collect();
                let names: Vec<SharedString> = own.iter().map(|p| SharedString::from(p.title.as_str())).collect();
                let ui = self.ui();
                let app = ui.global::<App>();
                app.set_menu_playlist_has(ModelRc::from(Rc::new(VecModel::from(vec![false; own.len()]))));
                app.set_menu_playlists(ModelRc::from(Rc::new(VecModel::from(names))));
                let kinds: Vec<String> = own.iter().map(|p| p.kind.clone()).collect();
                self.st.borrow_mut().menu_playlists = own;
                if let Some(t) = self.st.borrow().menu_track.clone() {
                    Self::mark_menu_playlists(net, uid, kinds, t.id);
                }
                return;
            }
        }
        let ui = self.ui();
        let app = ui.global::<App>();
        app.set_menu_playlist_has(ModelRc::default());
        app.set_menu_playlists(ModelRc::default());
        self.st.borrow_mut().menu_playlists.clear();
    }


    /// Галочки у плейлистов, где трек уже есть.
    pub(super) fn mark_menu_playlists(net: Net, uid: String, kinds: Vec<String>, track_id: String) {
        std::thread::spawn(move || {
            let has = match net.api.playlists_with_track(&uid, &kinds, &track_id) {
                Ok(has) => has,
                Err(e) => return log(format!("плейлисты с треком {track_id}: {e}")),
            };
            let _ = slint::invoke_from_event_loop(move || {
                with_ctx(|c| {
                    let st = c.st.borrow();
                    if st.menu_track.as_ref().is_none_or(|t| t.id != track_id) {
                        return;
                    }
                    let marks: Vec<bool> = st.menu_playlists.iter().map(|p| has.contains(&p.kind)).collect();
                    c.ui().global::<App>().set_menu_playlist_has(ModelRc::from(Rc::new(VecModel::from(marks))));
                });
            });
        });
    }


    pub(super) fn menu_action(self: &Rc<Self>, id: &str) {
        match id {
            "copy-text" => return self.copy_selection(),
            "copy-image" => return self.copy_image(),
            "wave-pin" => {
                if let Source::Seed { station, .. } = self.player.state().source {
                    self.toggle_pin(format!("station:{station}"));
                }
                return;
            }
            "wave-repeat" => return self.ui().global::<App>().invoke_cycle_repeat(),
            "wave-sound" => {
                let ui = self.ui();
                let app = ui.global::<App>();
                app.set_audio_info_open(false);
                app.set_eq_open(true);
                return;
            }
            "wave-audio-info" => {
                let ui = self.ui();
                let app = ui.global::<App>();
                app.set_eq_open(false);
                app.set_audio_info_open(true);
                return;
            }
            _ => {}
        }
        if let Some(idx) = id.strip_prefix("go-artist:").and_then(|s| s.parse::<usize>().ok()) {
            let artist = self.st.borrow().menu_track.as_ref().and_then(|t| menu_artists(t).get(idx).copied().cloned());
            if let Some(a) = artist {
                self.open_artist(&a);
            }
            return;
        }
        if let Some(action) = id.strip_prefix("playlist-card-") {
            self.playlist_card_menu_action(action);
            return;
        }
        if matches!(id, "label-sort-popular" | "label-sort-date") {
            let ui = self.ui();
            let app = ui.global::<App>();
            let by_popularity = id == "label-sort-popular";
            if app.get_page() == Page::Grid && app.get_grid_label_sortable()
                && app.get_grid_label_popular() != by_popularity {
                app.set_grid_label_popular(by_popularity);
                self.refresh_grid();
            }
            return;
        }
        if let Some(rest) = id.strip_prefix("vkpin:") {
            if let Some((block, idx)) = rest.rsplit_once(':') {
                if let Ok(i) = idx.parse::<usize>() {
                    self.toggle_vk_card_pin(block, i);
                }
            }
            return;
        }
        if let Some(room) = id.strip_prefix("vibe-room-exit:") {
            let Some(net) = self.st.borrow().net.clone() else { return };
            let room = room.to_owned();
            std::thread::spawn(move || match net.api.exit_vibe_room(&room) {
                Ok(()) => net.refresh("collection"),
                Err(e) => net.say(format!("Не удалось покинуть Мою волну для двоих: {e}")),
            });
            return;
        }
        if let Some(target) = id.strip_prefix("unpin:") {
            if self.is_pinned(target) { self.toggle_pin(target.to_owned()); }
            return;
        }
        if let Some(rest) = id.strip_prefix("artist-") {
            let Some((aid, name)) = self.current_artist() else { return };
            match rest {
                "vibe" => {
                    self.player.send(Cmd::Wave(Source::Seed { station: format!("artist:{aid}"), header: "Моя волна по исполнителю".into(), title: name }));
                    self.start();
                }
                "dislike" => self.toggle_artist_dislike(aid, name),
                "share" => {
                    let url = if aid.starts_with("vk:") {
                        yamusic_core::api::links::vk_artist_link(&aid)
                    } else {
                        format!("https://music.yandex.ru/artist/{aid}")
                    };
                    sys::copy_text(&url);
                    self.toast("Ссылка скопирована");
                }
                _ => {}
            }
            return;
        }
        if let Some(rest) = id.strip_prefix("list-") {
            match rest {
                "pin" => {
                    if let Some(t) = self.list_target() {
                        self.toggle_pin(t);
                    }
                }
                "like" => self.list_like(),
                "trailer" => self.ui().global::<App>().invoke_list_trailer(),
                "download" => self.ui().global::<App>().invoke_list_download(),
                "download-stop" => {
                    if let Some(stop) = self.st.borrow().download_stop() {
                        stop.store(true, Ordering::Relaxed);
                    }
                }
                "vibe" => {
                    let Some(data) = self.list() else { return };
                    let Data::List(l) = &*data else { return };
                    let is_vk = self.st.borrow().list_key.as_deref().is_some_and(|k| k.starts_with("vk:"));
                    if is_vk {
                        return;
                    }
                    let (station, header) = match (&l.playlist, &l.album) {
                        (Some(p), _) => (p.seed(), "Моя волна по плейлисту"),
                        (_, Some(a)) => (format!("album:{}", a.id), "Моя волна по альбому"),
                        _ if l.kind == ListKind::Likes => {
                            let uid = self.st.borrow().uid.clone();
                            if uid.is_empty() {
                                return;
                            }
                            (format!("playlist:{uid}_3"), "Моя волна по плейлисту")
                        }
                        _ => return,
                    };
                    self.player.send(Cmd::Wave(Source::Seed { station, header: header.into(), title: l.title.clone() }));
                    self.start();
                }
                "private" => self.toggle_list_private(),
                "rename" => self.ui().global::<App>().set_list_edit_request(1),
                "describe" => self.ui().global::<App>().set_list_edit_request(2),
                "cover" => self.list_change_cover(),
                "delete" => self.list_delete(),
                "share-link" | "share-html" => {
                    if let Some(s) = self.list_link(rest == "share-html") {
                        sys::copy_text(&s);
                        self.toast(if rest == "share-html" { "HTML-код скопирован" } else { "Ссылка скопирована" });
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(t) = self.st.borrow().menu_track.clone() else { return };
        let net = self.st.borrow().net.clone();
        match id {
            "like" => self.like(t),
            "trailer" => self.play_trailer(format!("tracks/{}", t.id)),
            "vibe" => {
                self.player.send(Cmd::Wave(Source::Seed { station: format!("track:{}", t.id), header: "Моя волна по треку".into(), title: t.title.clone() }));
                self.start();
            }
            "download" => {
                let Some(net) = net else { return };
                let dir = music_dir(&self.st.borrow().cfg);
                let tid = t.id.clone();
                if crate::vk_api::is_vk_track(&t.id) {
                    let Some(vk) = net.vk() else {
                        self.toast("Войдите в VK Музыку");
                        return;
                    };
                    self.set_track_dl_state(&tid, 2);
                    self.toast(format!("Скачиваем «{}»", t.title));
                    std::thread::spawn(move || {
                        match save_vk_track(&vk, &dir, &t, Naming::Plain, &AtomicBool::new(false)) {
                            Ok(p) => {
                                let _ = slint::invoke_from_event_loop(move || {
                                    with_ctx(|c| {
                                        c.set_track_dl_state(&tid, 1);
                                        c.toast_saved(&p);
                                    })
                                });
                            }
                            Err(e) => {
                                let saved = saved_already(&dir, &t, Naming::Plain);
                                let _ = slint::invoke_from_event_loop(move || with_ctx(|c| c.set_track_dl_state(&tid, i32::from(saved))));
                                net.say(format!("Не удалось скачать: {e}"));
                            }
                        }
                    });
                    return;
                }
                let api = net.api.clone();
                let flac = self.st.borrow().cfg.download_flac;
                self.set_track_dl_state(&tid, 2);
                self.toast(format!("Скачиваем «{}»", t.title));
                self.warn_no_plus();
                std::thread::spawn(move || {
                    match save_track(&api, &dir, &t, Naming::Plain, flac, &AtomicBool::new(false)) {
                        Ok(p) => {
                            let _ = slint::invoke_from_event_loop(move || {
                                with_ctx(|c| {
                                    c.set_track_dl_state(&tid, 1);
                                    c.toast_saved(&p);
                                })
                            });
                        }
                        Err(e) => {
                            let saved = saved_already(&dir, &t, Naming::Plain);
                            let _ = slint::invoke_from_event_loop(move || with_ctx(|c| c.set_track_dl_state(&tid, i32::from(saved))));
                            net.say(format!("Не удалось скачать: {e}"));
                        }
                    }
                });
            }
            "next" => {
                self.player.send(Cmd::Enqueue { tracks: vec![t], next: true });
                self.toast("Трек будет следующим");
            }
            "last" => {
                self.player.send(Cmd::Enqueue { tracks: vec![t], next: false });
                self.toast("Трек добавлен в конец очереди");
            }
            "dislike" => self.dislike(),
            "lyrics" => self.open_fullscreen(2),
            "share-link" => {
                sys::copy_text(&track_link(&t));
                self.toast("Ссылка скопирована");
            }
            "share-html" => {
                if crate::vk_api::is_vk_track(&t.id) {
                    let url = escape_html(&track_link(&t));
                    let label = if t.artists.is_empty() { t.title.clone() } else { format!("{} — {}", t.artists, t.title) };
                    sys::copy_text(&format!("<a href=\"{url}\">{}</a>", escape_html(&label)));
                    self.toast("HTML-код скопирован");
                    return;
                }
                let frame = match &t.album_id {
                    Some(a) => format!("album/{a}/track/{}", t.id),
                    None => format!("track/{}", t.id),
                };
                let mut msg = format!("<a href=\"{}\">{}</a>", escape_html(&track_link(&t)), escape_html(&t.title));
                if let Some(a) = t.artist_list.first().filter(|a| !a.id.is_empty()) {
                    msg += &format!(" — <a href=\"https://music.yandex.ru/artist/{}\">{}</a>", escape_html(&a.id), escape_html(&a.name));
                }
                sys::copy_text(&iframe_code(&frame, 614, 244, &msg));
                self.toast("HTML-код скопирован");
            }
            "album" => {
                if let Some(a) = &t.album_id {
                    self.ui().global::<App>().set_fullscreen(false);
                    self.navigate(Page::List, Some(Ctx::album_page_key(a)), true);
                }
            }
            "artist" => {
                if let Some(a) = menu_artists(&t).first() {
                    self.open_artist(a);
                } else if crate::vk_api::is_vk_track(&t.id) && !t.artists.is_empty() {
                    self.open_artist_by_name(&t.artists, true);
                }
            }
            "info" => self.open_track_about(t),
            "complain" => sys::open_url("https://yandex.ru/support/music/"),
            "override-local-set" => self.override_set_local_for(t),
            "override-local-clear" => self.override_clear_local_for(&t.id),
            _ => {}
        }
    }


    pub(super) fn menu_playlist(self: &Rc<Self>, i: usize) {
        let (t, pl, net) = {
            let st = self.st.borrow();
            (st.menu_track.clone(), st.menu_playlists.get(i).cloned(), st.net.clone())
        };
        let (Some(pl), Some(net)) = (pl, net) else { return };
        if pl.uid.starts_with("vk_") {
            let Some(vk) = net.vk() else {
                self.toast("Войдите в VK Музыку");
                return;
            };
            let (ids, label) = if let Some(t) = t {
                if !crate::vk_api::is_vk_track(&t.id) {
                    self.toast("В плейлист VK можно добавлять только треки из VK Музыки");
                    return;
                }
                (vec![t.id], format!("Трек «{}» добавлен в плейлист «{}»", t.title, pl.title))
            } else {
                let Some(data) = self.list() else { return };
                let Data::List(l) = &*data else { return };
                let ids: Vec<String> = l.tracks.iter().filter(|t| crate::vk_api::is_vk_track(&t.id)).map(|t| t.id.clone()).collect();
                if ids.is_empty() {
                    return;
                }
                (ids, format!("Треки из «{}» добавлены в плейлист «{}»", l.title, pl.title))
            };
            let list_key = format!("vk:playlist:{}:{}", pl.uid, pl.kind);
            std::thread::spawn(move || {
                match vk.add_to_playlist(&pl.uid, &pl.kind, &ids) {
                    Ok(()) => {
                        net.say(label);
                        net.refresh("vk:playlists");
                        net.refresh("vk:collection");
                        net.refresh(&list_key);
                    }
                    Err(e) => net.say(format!("Не удалось добавить в плейлист VK: {e}")),
                }
            });
            return;
        }
        if let Some(t) = t {
            let has = self.ui().global::<App>().get_menu_playlist_has().row_data(i).unwrap_or(false);
            if !has {
                let title = t.title.clone();
                net.add_to_playlist(&pl, vec![t], title);
                return;
            }
            // Как у оригинала: повторный выбор плейлиста убирает из него трек.
            let t = t.detached();
            std::thread::spawn(move || {
                match net.api.remove_from_playlist(&pl.uid, &pl.kind, &t) {
                    Ok(()) => net.say(format!("Трек «{}» удален из плейлиста «{}»", t.title, pl.title)),
                    Err(e) => net.say(format!("{}: {e}", crate::i18n::tr("Не удалось удалить трек из плейлиста"))),
                }
                Self::refresh_playlist(&net, &pl.uid, &pl.kind);
            });
            return;
        }
        // Меню открыто у альбома или плейлиста — добавляем все его треки.
        let Some(data) = self.list() else { return };
        let Data::List(l) = &*data else { return };
        if !l.tracks.is_empty() {
            net.add_to_playlist(&pl, l.tracks.clone(), l.title.clone());
        }
    }
    /// Переключить приватность открытого плейлиста («Мне нравится» или своего).
    fn toggle_list_private(self: &Rc<Self>) {
        if self.st.borrow().list_key.as_deref().is_some_and(|k| k.starts_with("vk:")) {
            return;
        }
        let Some(net) = self.st.borrow().net.clone() else { return };
        let Some(data) = self.list() else { return };
        let Data::List(l) = &*data else { return };
        let likes = l.kind == ListKind::Likes;
        let (uid, kind) = if likes {
            (self.st.borrow().uid.clone(), "3".to_string())
        } else if let Some(p) = l.playlist.as_ref().filter(|p| p.uid == self.st.borrow().uid) {
            (p.uid.clone(), p.kind.clone())
        } else {
            return;
        };
        if uid.is_empty() {
            return;
        }
        let ui = self.ui();
        let items = ui.global::<App>().get_menu_items();
        let row = (0..items.row_count()).find(|&i| items.row_data(i).is_some_and(|m| m.id == "list-private"));
        let next = !row
            .and_then(|i| items.row_data(i))
            .map(|m| m.checked)
            .unwrap_or_else(|| if likes { self.st.borrow().likes_private } else { l.playlist.as_ref().is_some_and(|p| p.private) });
        if likes {
            self.st.borrow_mut().likes_private = next;
        }
        Self::set_menu_checked(&ui, "list-private", next);
        std::thread::spawn(move || {
            match net.api.set_playlist_visibility(&uid, &kind, next) {
                Ok(()) if !likes => Self::refresh_playlist(&net, &uid, &kind),
                Ok(()) => {}
                Err(e) => {
                    log(format!("приватность плейлиста {uid}:{kind}: {e}"));
                    net.say(crate::i18n::tr("Не удалось изменить настройки приватности"));
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ctx(|c| {
                            if likes {
                                c.st.borrow_mut().likes_private = !next;
                            }
                            Self::set_menu_checked(&c.ui(), "list-private", !next);
                        })
                    });
                }
            }
        });
    }

    fn set_menu_checked(ui: &super::AppWindow, id: &str, checked: bool) {
        let items = ui.global::<App>().get_menu_items();
        if let Some(i) = (0..items.row_count()).find(|&i| items.row_data(i).is_some_and(|m| m.id == id)) {
            if let Some(mut m) = items.row_data(i) {
                m.checked = checked;
                items.set_row_data(i, m);
            }
        }
    }

    /// «Создать плейлист» в подменю: новый плейлист с треком или всем списком и сразу ввод названия (#302).
    pub(super) fn menu_new_playlist(self: &Rc<Self>) {
        let Some(net) = self.st.borrow().net.clone() else { return };
        let is_vk = self.menu_is_vk();
        let track = self.st.borrow().menu_track.clone();
        let tracks = match track {
            Some(t) => vec![t],
            None => match self.list().as_deref() {
                Some(Data::List(l)) => l.tracks.clone(),
                _ => return,
            },
        };
        let title = crate::i18n::tr("Новый плейлист");
        if is_vk {
            let Some(vk) = net.vk() else {
                self.toast("Войдите в VK Музыку");
                return;
            };
            let ids: Vec<String> = tracks.iter().filter(|t| crate::vk_api::is_vk_track(&t.id)).map(|t| t.id.clone()).collect();
            std::thread::spawn(move || {
                let res = vk.create_playlist(&title).and_then(|pl| {
                    if !ids.is_empty() {
                        vk.add_to_playlist(&pl.uid, &pl.kind, &ids)?;
                    }
                    Ok(pl)
                });
                match res {
                    Ok(pl) => {
                        net.refresh("vk:playlists");
                        net.refresh("vk:collection");
                        let key = format!("vk:playlist:{}:{}", pl.uid, pl.kind);
                        let _ = slint::invoke_from_event_loop(move || {
                            with_ctx(|c| {
                                c.ui().global::<App>().set_fullscreen(false);
                                c.navigate(Page::List, Some(key), true);
                            })
                        });
                    }
                    Err(e) => net.say(format!("Не удалось создать плейлист VK: {e}")),
                }
            });
            return;
        }
        std::thread::spawn(move || {
            let res = net.api.create_playlist(&net.uid, &title).and_then(|pl| net.api.add_to_playlist(&net.uid, &pl.kind, &tracks).map(|()| pl));
            match res {
                Ok(pl) => {
                    net.refresh("playlists");
                    net.refresh("collection");
                    let key = format!("playlist:{}:{}", pl.uid, pl.kind);
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ctx(|c| {
                            c.ui().global::<App>().set_fullscreen(false);
                            c.st.borrow_mut().rename_key = Some(key.clone());
                            c.navigate(Page::List, Some(key), true);
                        })
                    });
                }
                Err(e) => net.say(format!("{}: {e}", crate::i18n::tr("Не удалось создать плейлист"))),
            }
        });
    }

}

#[cfg(test)]
#[test]
fn menu_artists_skips_empty_ids() {
    let ugc = yamusic_core::api::parse_track(&serde_json::json!({
        "id": "1",
        "title": "UGC",
        "artists": [{"name": "Local"}]
    }))
    .unwrap();
    assert!(menu_artists(&ugc).is_empty());

    let mixed = yamusic_core::api::parse_track(&serde_json::json!({
        "id": "2",
        "title": "Mix",
        "artists": [{"name": "Local"}, {"id": 42, "name": "Real"}]
    }))
    .unwrap();
    assert_eq!(menu_artists(&mixed).iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), vec!["42"]);

    let vk = Track::external(
        "vk:1_2".into(),
        "VK".into(),
        "Artist".into(),
        vec![Named { id: String::new(), name: "Artist".into(), cover: None, cutout: None, decomposed: Vec::new(), various: false }],
        180_000,
        None,
        false,
        false,
        String::new(),
    );
    assert_eq!(menu_artists(&vk).iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), vec!["Artist"]);
}
