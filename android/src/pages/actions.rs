//! Обработчики кликов, меню, шапок, чипов и поиска на страницах Android.

use super::*;
use super::render::{color, prow};

pub(super) fn part(shown: i32) -> (usize, usize) {
    let shown = shown as usize;
    with(|s| s.part(shown)).unwrap_or((shown, 0))
}

pub(super) fn card(b: usize, i: usize) {
    let target = with(|s| {
        let block = s.block(b)?;
        let c = block.shown_cards().get(i)?.clone();
        Some((c.target, c.title))
    })
    .flatten();
    if let Some((target, title)) = target {
        open_target(&target, &title);
    }
}

/// Открыть страницу поверх волны или плеера: album:ID, artist:ID, playlists.
pub fn open(target: &str) {
    open_target(target, "");
}

pub(super) fn open_target(target: &str, title: &str) {
    let (kind, arg) = target.split_once(':').unwrap_or((target, ""));
    let key = match kind {
        "album" => Key::Album(arg.into()),
        "playlist" => match arg.split_once(':') {
            Some((u, k)) if u.starts_with("vk_") => Key::VkPlaylist(u.into(), k.into()),
            Some((u, k)) => Key::Playlist(u.into(), k.into()),
            None => return,
        },
        "vk" => match arg {
            "likes" => Key::VkLikes,
            "playlists" => Key::VkPlaylists,
            "collection" => Key::VkCollection,
            _ => return,
        },
        "artist" if !arg.is_empty() => Key::Artist(arg.into()),
        "likes" => Key::Likes,
        "history" => Key::History,
        "playlists" => Key::Playlists,
        "albums" => Key::Albums,
        "shelf" => Key::Shelf,
        "new-episodes" => Key::NewEpisodes,
        "landing" => {
            let mut p = arg.splitn(2, ':');
            let skel = p.next().unwrap_or("main").to_string();
            let tab = p.next().and_then(|t| t.parse().ok()).unwrap_or(0);
            Key::Landing(skel, tab, title.into())
        }
        "tag" | "query" => {
            let q = if kind == "query" { arg } else { title };
            with(|s| {
                let search_key = if s.vk_mode || s.api.is_none() { Key::VkSearch } else { Key::Search };
                s.open(search_key);
                if let Some(ui) = s.ui.upgrade() {
                    ui.global::<Pages>().set_query(q.into());
                }
            });
            search_edited(q.to_string(), Duration::ZERO);
            return;
        }
        "station" => {
            with(|s| {
                s.player.send(Cmd::Wave(Source::Seed { station: arg.into(), header: "Моя волна".into(), title: title.into() }));
                s.player.send(Cmd::Resume);
            });
            return;
        }
        "url" => return sys::open_url(arg),
        "concert" => return sys::open_url(&format!("https://music.yandex.ru/concert/{arg}")),
        _ => return,
    };
    push(key);
}

pub(super) fn track(b: usize, i: usize) {
    with(|s| {
        let Some(block) = s.block(b) else { return };
        let current = s.player.state().track.map(|t| t.id);
        if current.is_some() && block.tracks.get(i).map(|t| &t.id) == current.as_ref() {
            s.player.send(Cmd::PlayPause);
            return;
        }
        let (kind, id, title) = s.list_source();
        let title = if title.is_empty() { block.title.clone() } else { title };
        s.play(block.tracks, i, kind, id, title);
    });
}

pub(super) fn menu(b: usize, i: usize) {
    with(|s| {
        let Some(t) = s.block(b).and_then(|b| b.tracks.get(i).cloned()) else { return };
        let Some(ui) = s.ui.upgrade() else { return };
        let pages = ui.global::<Pages>();
        let mut row = prow(&t, None);
        let expected_id = t.id.clone();
        pages.set_menu_track(row.clone());
        pages.set_menu_liked(s.player.is_liked(&t.id));
        pages.set_menu_open(true);
        let px = ((80.0 * ui.window().scale_factor()).round() as u32).min(1000);
        if let Some(url) = crate::covers::track_url(&t, px) {
            let weak = s.ui.clone();
            IMAGES.with(|images| {
                images.get(&url, px, move |img| {
                    // Без обращения к ST: при cache-hit колбэк вызывается синхронно внутри with().
                    if let Some(ui) = weak.upgrade() {
                        let p = ui.global::<Pages>();
                        if p.get_menu_open() && p.get_menu_track().id.as_str() == expected_id {
                            row.cover = img.clone();
                            p.set_menu_track(row.clone());
                        }
                    }
                })
            });
        }
        s.menu_track = Some(t);
    });
}

pub(super) fn menu_action(n: i32) {
    let Some((t, player, _api)) = with(|s| s.menu_track.clone().map(|t| (t, s.player.clone(), s.api.clone()))).flatten() else { return };
    let is_vk = crate::vk_api::is_vk_track(&t.id);
    match n {
        0 => {
            if is_vk {
                player.send(Cmd::VkMix);
                player.send(Cmd::Resume);
            } else {
                player.send(Cmd::Wave(Source::Seed { station: format!("track:{}", t.id), header: "Моя волна по треку".into(), title: t.title.clone() }));
                player.send(Cmd::Resume);
            }
        }
        1 => {
            let liked = !player.is_liked(&t.id);
            player.send(Cmd::LikeTrack(t, None));
            with(|s| {
                if let Some(ui) = s.ui.upgrade() {
                    ui.global::<Pages>().set_menu_liked(liked);
                }
            });
        }
        2 | 3 => player.send(Cmd::Enqueue { tracks: vec![t], next: n == 2 }),
        4 => sys::share(&crate::track_link(&t)),
        6 => {
            if !is_vk {
                if let Some(a) = &t.album_id {
                    open(&format!("album:{a}"));
                }
            }
        }
        7 => open_artists(&t.artist_list, is_vk),
        8 => player.send(Cmd::DislikeTrack(t, None)),
        _ => {}
    }
}

pub(super) fn pick(i: usize) {
    let Some((t, api)) = with(|s| s.menu_track.clone().map(|t| (t, s.api.clone()))).flatten() else { return };
    if crate::vk_api::is_vk_track(&t.id) {
        toast("Добавление треков VK в плейлисты Яндекса недоступно");
        return;
    }
    let Some(api) = api else { return };
    let Some((uid, list)) = now::playlist(i) else { return };
    std::thread::spawn(move || match api.add_to_playlist(&uid, &list.kind, &[t]) {
        Ok(()) => {
            toast(format!("Добавлено в «{}»", list.title));
            let _ = slint::invoke_from_event_loop(now::reload_playlists);
        }
        Err(e) => log(format!("добавить в плейлист: {e}")),
    });
}

pub(super) fn more(b: usize) {
    if let Some(key) = with(|s| s.block(b).and_then(|b| b.more)).flatten() {
        push(key);
    }
}

pub(super) fn chip(b: usize, i: usize) {
    with(|s| {
        let Some(e) = s.stack.last_mut() else { return };
        let Some(d) = e.data.as_mut() else { return };
        let Some(block) = d.visible_mut(b) else { return };
        if block.kind == CHIPS {
            // Вкладки всей страницы: блоки ниже полосы меняются целиком.
            block.chip = i;
            d.tab = i;
            s.show();
            return;
        }
        block.chip = i;
        s.rebuild_block(b);
    });
}

pub(super) fn action(b: usize, n: i32) {
    with(|s| {
        let Some(e) = s.top() else { return };
        let Some(d) = e.data.clone() else { return };
        let Some(block) = d.visible().get(b).map(|b| (*b).clone()) else { return };
        match (n, &d.entity) {
            // «Моя волна по исполнителю» и «Слушать» у исполнителя.
            (_, Entity::Album(id)) if block.kind == WAVE => {
                s.player.send(Cmd::Wave(Source::Seed { station: format!("album:{id}"), header: "Моя волна по альбому".into(), title: d.title.clone() }));
                s.player.send(Cmd::Resume);
            }
            (4, _) => {
                let Some(ui) = s.ui.upgrade() else { return };
                let pages = ui.global::<Pages>();
                let info = block.cards.first().cloned().unwrap_or_default();
                pages.set_viewer_title(block.title.clone().into());
                pages.set_viewer_artist(info.title.into());
                pages.set_viewer_year(info.subtitle.into());
                pages.set_viewer_bg(color(block.bg, Color::from_rgb_u8(0x55, 0x55, 0x55)));
                pages.set_viewer(Image::default());
                pages.set_viewer_open(true);
                let gen = VIEWER_GEN.with(|g| {
                    let next = g.get().wrapping_add(1);
                    g.set(next);
                    next
                });
                if let Some(uri) = &block.image {
                    let weak = s.ui.clone();
                    IMAGES.with(|images| {
                        images.get(&api::pic(uri, 1000), 1000, move |img| {
                            if VIEWER_GEN.with(|g| g.get()) == gen {
                                if let Some(ui) = weak.upgrade() {
                                    let p = ui.global::<Pages>();
                                    if p.get_viewer_open() {
                                        p.set_viewer(img.clone());
                                    }
                                }
                            }
                        })
                    });
                }
            }
            (5, Entity::Album(_)) if block.artists.iter().filter(|a| !a.id.is_empty()).count() > 1 => open_artists(&block.artists, false),
            (5, _) => {
                if let Some(key) = block.more.clone() {
                    s.open(key);
                }
            }
            (_, Entity::Artist(id)) if block.kind == WAVE || n == 2 => {
                let name = d.title.clone();
                s.player.send(Cmd::Wave(Source::Seed { station: format!("artist:{id}"), header: "Моя волна по исполнителю".into(), title: name }));
                s.player.send(Cmd::Resume);
            }
            (0, Entity::Artist(id)) => {
                now::toggle_artist(id);
                let (liked, disliked) = (now::artist_liked(id), now::artist_disliked(id));
                let mut cached_update = None;
                if let Some(e) = s.stack.last_mut() {
                    if let Some(d) = e.data.as_mut() {
                        if let Some(bl) = d.visible_mut(b) {
                            bl.liked = liked;
                            bl.disliked = disliked;
                        }
                        cached_update = Some((e.key.clone(), d.clone()));
                    }
                }
                if let Some((k, d)) = cached_update {
                    s.cache_put(k, d);
                }
                s.rebuild_block(b);
            }
            (1, Entity::Artist(id)) => {
                let Some(api) = s.api.clone() else { return };
                let p = s.player.clone();
                let id = id.clone();
                std::thread::spawn(move || match api.trailer(&format!("artists/{id}")) {
                    Ok((title, tracks)) => {
                        p.send(Cmd::PlayList { source: Source::List { kind: ListKind::Artist, id, title }, tracks, start: 0, after: After::Wave(Source::Wave) })
                    }
                    Err(e) => log(format!("трейлер: {e}")),
                });
            }
            (2, _) => {
                // Уже играет очередь с этой страницы: кнопка ставит на паузу и снимает с неё (#267).
                if d.is_playing(&s.player.state()) {
                    s.player.send(Cmd::PlayPause);
                    return;
                }
                let tracks = d.tracks().to_vec();
                let (kind, id, title) = s.list_source();
                s.play(tracks, 0, kind, id, title);
            }
            (0, entity @ (Entity::Album(_) | Entity::Playlist(_, _))) => {
                if matches!(&entity, Entity::Playlist(u, _) if u.starts_with("vk_")) {
                    return;
                }
                let (what, key) = match &entity {
                    Entity::Album(id) => ("albums", id.clone()),
                    Entity::Playlist(u, id) => ("playlists", format!("{u}:{id}")),
                    _ => unreachable!(),
                };
                let Some(api) = s.api.clone() else { return };
                let remove = block.liked;
                let uid = now::uid();
                std::thread::spawn(move || {
                    if let Err(e) = api.like_entity(&uid, what, &key, remove) {
                        log(format!("лайк: {e}"));
                    }
                });
                let mut cached_update = None;
                if let Some(e) = s.stack.last_mut() {
                    if let Some(d) = e.data.as_mut() {
                        if let Some(bl) = d.visible_mut(b) {
                            bl.liked = !remove;
                        }
                        cached_update = Some((e.key.clone(), d.clone()));
                    }
                }
                if let Some((k, d)) = cached_update {
                    s.cache_put(k, d);
                }
                s.rebuild_block(b);
            }
            (6, _) => {
                let tracks = d.tracks().to_vec();
                let artist = matches!(d.entity, Entity::Album(_)).then(|| {
                    d.head
                        .first()
                        .map(|h| h.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "))
                        .unwrap_or_default()
                });
                let has_yandex = tracks.iter().any(|t| !crate::vk_api::is_vk_track(&t.id));
                let (folder, naming) = list_dir(artist.as_deref(), &d.title);
                crate::download::start(s.api.clone(), s.vk.clone(), &folder, naming, tracks);
                if has_yandex {
                    crate::warn_no_plus(&s.player.state());
                }
            }
            (3, Entity::Artist(id)) => sys::share(&format!("https://music.yandex.ru/artist/{id}")),
            (3, Entity::Album(id)) => sys::share(&format!("https://music.yandex.ru/album/{id}")),
            (3, Entity::Playlist(u, k)) if u.starts_with("vk_") => {
                let owner = u.strip_prefix("vk_").unwrap_or(u);
                let (pid, _) = k.split_once(':').unwrap_or((k.as_str(), ""));
                sys::share(&format!("https://vk.com/music/playlist/{owner}_{pid}"));
            }
            (3, Entity::Playlist(u, k)) => sys::share(&format!("https://music.yandex.ru/users/{u}/playlists/{k}")),
            _ => {}
        }
    });
}

// ---------- поиск ----------

pub(super) fn search_edited(text: String, delay: Duration) {
    let immediate = with(|s| {
        s.search_seq += 1;
        let seq = s.search_seq;
        let text = text.trim().to_string();
        if text.is_empty() {
            s.search_timer.stop();
            if let Some(e) = s.stack.last_mut().filter(|e| matches!(e.key, Key::Search | Key::VkSearch)) {
                e.data = s.cache.get(&e.key).cloned();
                e.error.clear();
                s.show();
            }
            return None;
        }
        let is_vk = s.stack.last().is_some_and(|e| e.key == Key::VkSearch) || s.vk_mode || s.api.is_none();
        let run = move || {
            let Some((api, vk)) = with(|s| (s.api.clone(), s.vk.clone())) else { return };
            let text = text.clone();
            std::thread::spawn(move || {
                let res_key = if is_vk { Key::VkResults(text) } else { Key::Results(text) };
                let res = fetch(api.as_deref(), vk.as_ref(), "", &res_key);
                let _ = slint::invoke_from_event_loop(move || {
                    with(|s| {
                        if s.search_seq != seq {
                            return;
                        }
                        let Some(e) = s.stack.last_mut().filter(|e| matches!(e.key, Key::Search | Key::VkSearch)) else { return };
                        match res {
                            Ok(d) => {
                                e.data = Some(d);
                                e.error.clear();
                            }
                            Err(err) => {
                                e.data = None;
                                e.error = format!("Поиск не удался: {err}");
                            }
                        }
                        e.scroll = 0.0;
                        s.show();
                    });
                });
            });
        };
        if delay.is_zero() {
            s.search_timer.stop();
            Some(run)
        } else {
            s.search_timer.start(slint::TimerMode::SingleShot, delay, run);
            None
        }
    })
    .flatten();
    if let Some(run) = immediate {
        run();
    }
}

// ---------- модели для Slint ----------

