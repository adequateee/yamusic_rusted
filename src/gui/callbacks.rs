//! Дополнительные колбэки окна Slint: поиск, исполнитель, полноэкранный плеер, меню, стемы и настройки звука.

use super::*;

/// Колбэки новых экранов: поиск, исполнитель, полноэкранный плеер, меню, настройки звука.
pub(super) fn register_extra(app: &App) {
    app.on_open_fullscreen(|m| with_ctx(|c| c.open_fullscreen(m)));
    app.on_open_track_menu(|x, y| with_ctx(|c| c.open_track_menu(x, y)));
    app.on_open_vibe_menu(|x, y| with_ctx(|c| c.open_vibe_menu(x, y)));
    app.on_open_current_artists(|x, y| with_ctx(|c| c.open_current_artists(x, y)));
    app.on_open_list_menu(|x, y| with_ctx(|c| c.open_list_menu(x, y)));
    app.on_row_menu(|block, i, x, y| {
        with_ctx(|c| {
            if let Some(t) = c.row_track(&block, i.max(0) as usize) {
                c.open_menu_for(t, x, y, true);
            }
        })
    });
    app.on_list_pin(|| {
        with_ctx(|c| {
            if let Some(t) = c.list_target() {
                c.toggle_pin(t);
            }
        })
    });
    app.on_list_like(|| with_ctx(|c| c.list_like()));
    app.on_list_save_title(|t| with_ctx(|c| c.list_save("name", t.to_string())));
    app.on_list_save_desc(|t| with_ctx(|c| c.list_save("description", t.to_string())));
    app.on_list_change_cover(|| with_ctx(|c| c.list_change_cover()));
    app.on_list_upload(|| with_ctx(|c| c.list_upload()));
    app.on_list_remove_track(|i| with_ctx(|c| c.list_remove_track(i.max(0) as usize)));
    app.on_account_action(|id| with_ctx(|c| c.account_action(&id)));
    app.on_setting(|id| with_ctx(|c| c.setting(&id)));
    app.on_toast_reveal(|| with_ctx(|c| sys::reveal_file(&c.ui().global::<App>().get_toast_path())));
    app.on_toast_open(|collection| {
        with_ctx(|c| {
            if collection {
                c.navigate(Page::Collection, None, true);
            } else {
                let target = c.ui().global::<App>().get_toast_target().to_string();
                c.navigate(Page::List, Some(target), true);
            }
        })
    });
    app.on_open_grid(|block, title| {
        with_ctx(|c| {
            if matches!(block.as_str(), "label-releases" | "label-artists") {
                let key = {
                    let st = c.st.borrow();
                    let Some(id) = st.grid_key.as_deref().and_then(|key| key.strip_prefix("label:")) else { return };
                    format!("{block}:{id}")
                };
                let label = c.ui().global::<App>().get_grid_title();
                c.st.borrow_mut().grid_titles.insert(key.clone(), format!("{title} {label}"));
                c.navigate(Page::Grid, Some(key), true);
                return;
            }
            // Полки исполнителя запоминают его id: страница должна открываться и из истории.
            let key = match c.current_artist() {
                Some((id, _)) if block.starts_with("ar-") => format!("{block}:{id}"),
                _ => block.to_string(),
            };
            c.st.borrow_mut().grid_titles.insert(key.clone(), title.to_string());
            c.navigate(Page::Grid, Some(key), true);
        })
    });
    app.on_share_label(|| {
        with_ctx(|c| {
            let url = {
                let st = c.st.borrow();
                let Some(id) = st.grid_key.as_deref().and_then(|key| key.strip_prefix("label:")) else { return };
                format!("https://music.yandex.ru/label/{id}")
            };
            sys::copy_text(&url);
            c.toast("Ссылка скопирована");
        });
    });
    app.on_open_label_sort(|x, y| {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            let by_popularity = app.get_grid_label_popular();
            let mut popular = c.menu_entry("label-sort-popular", "По популярности", Image::default(), false);
            popular.checked = by_popularity;
            let mut date = c.menu_entry("label-sort-date", "По дате выхода", Image::default(), false);
            date.checked = !by_popularity;
            c.show_menu(vec![popular, date], x, y, true);
        });
    });
    app.on_select_grid_tab(|i| {
        with_ctx(|c| {
            c.st.borrow_mut().grid_tab = i.max(0) as usize;
            c.show_grid_tab();
        })
    });
    app.on_open_cover(|what| {
        with_ctx(|c| {
            let uri = match what.as_str() {
                "artist" => c.st.borrow().artist_shown.clone().and_then(|d| match &*d {
                    Data::Artist(a) => a.cover.clone(),
                    _ => None,
                }),
                _ => c.list().and_then(|d| match &*d {
                    Data::List(l) => l.covers.first().cloned(),
                    _ => None,
                }),
            };
            let Some(uri) = uri else { return };
            let ui = c.ui();
            let app = ui.global::<App>();
            app.set_cover_view(Image::default());
            app.set_cover_open(true);
            let size = c.size_for(600.0);
            let gen = {
                let mut st = c.st.borrow_mut();
                st.cover_view_gen = st.cover_view_gen.wrapping_add(1);
                st.cover_view_gen
            };
            let w = c.ui.clone();
            c.images.get(&crate::api::pic(&uri, size), size, move |img| {
                with_ctx(|c| {
                    if c.st.borrow().cover_view_gen == gen {
                        if let Some(ui) = w.upgrade() {
                            if ui.global::<App>().get_cover_open() {
                                ui.global::<App>().set_cover_view(img.clone());
                            }
                        }
                    }
                });
            });
        })
    });
    app.on_toggle_navbar(|| {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            let v = !app.get_nav_collapsed();
            app.set_nav_collapsed(v);
            let mut st = c.st.borrow_mut();
            st.cfg.navbar_collapsed = v;
            st.cfg.save();
        })
    });
    app.on_text_menu(|| with_ctx(|c| c.open_copy_menu(None)));
    app.on_image_menu(|image| with_ctx(|c| c.open_copy_menu(Some(image))));
    app.on_menu_action(|id| with_ctx(|c| c.menu_action(&id)));
    app.on_login_start(|| with_ctx(|c| c.login_start()));
    app.on_switch_source(|vk| with_ctx(|c| c.switch_source(vk)));
    app.on_override_add_source(|url| with_ctx(|c| c.override_add_source(url.to_string())));
    app.on_override_remove_source(|i| with_ctx(|c| c.override_remove_source(i.max(0) as usize)));
    app.on_override_refresh(|| with_ctx(|c| c.override_refresh()));
    app.on_override_remove_local(|i| with_ctx(|c| c.override_remove_local_at(i.max(0) as usize)));
    app.on_vk_qr_start(|| with_ctx(|c| c.vk_qr_start()));
    app.on_vk_qr_submit_otp(|code| with_ctx(|c| c.vk_qr_submit_otp(code.to_string())));
    app.on_open_card_menu(|block, i, x, y| with_ctx(|c| c.open_card_menu(&block, i.max(0) as usize, x, y)));
    app.on_list_open_artist(|i| {
        with_ctx(|c| {
            let Some(data) = c.list() else { return };
            let Data::List(l) = &*data else { return };
            let is_vk = c.st.borrow().list_key.as_deref().is_some_and(|k| k.starts_with("vk:"));
            let artist = l
                .album
                .as_ref()
                .and_then(|a| a.artist_list.get(i.max(0) as usize))
                .filter(|a| is_vk || !a.id.is_empty())
                .cloned();
            if let Some(a) = artist {
                c.open_artist(&a);
            }
        })
    });
    app.on_login_open(|| sys::open_url("https://ya.ru/device"));
    app.on_login_copy(|| {
        with_ctx(|c| {
            sys::copy_text(&c.ui().global::<App>().get_login_code());
            c.toast("Код скопирован");
        })
    });
    app.on_menu_playlist(|i| with_ctx(|c| c.menu_playlist(i.max(0) as usize)));
    app.on_menu_new_playlist(|| with_ctx(|c| c.menu_new_playlist()));
    app.on_jump_queue(|i| with_ctx(|c| c.player.send(Cmd::Jump(i.max(0) as usize))));
    app.on_open_current_album(|| {
        with_ctx(|c| {
            // Как у оригинала: страница альбома и справа карточка играющего трека (#188).
            let Some(t) = c.player.state().track else { return };
            if let Some(a) = t.album_id.clone() {
                c.ui().global::<App>().set_fullscreen(false);
                c.navigate(Page::List, Some(Ctx::album_page_key(&a)), true);
                c.open_track_card(t);
            } else if crate::vk_api::is_vk_track(&t.id) {
                if let Some(first) = t.artist_list.first().cloned() {
                    c.open_artist(&first);
                } else if !t.artists.trim().is_empty() {
                    c.open_artist_by_name(&t.artists, true);
                }
            }
        })
    });
    app.on_open_current_artist(|i| {
        with_ctx(|c| {
            if let Some(t) = c.player.state().track {
                let is_vk = crate::vk_api::is_vk_track(&t.id);
                if let Some(a) = t.artist_list.get(i.max(0) as usize).filter(|a| is_vk || !a.id.is_empty()) {
                    c.open_artist(a);
                }
            }
        })
    });
    app.on_seek_lyric(|i| {
        with_ctx(|c| {
            let (t, offset) = {
                let st = c.st.borrow();
                (st.lyrics.get(i.max(0) as usize).map(|l| l.from), st.lyrics_offset)
            };
            if let Some(t) = t.filter(|t| *t >= 0.0) {
                let target = (t - offset + 0.01).max(0.0);
                c.player.send(Cmd::Seek(target));
                c.st.borrow_mut().lyrics_wheel_timer = None;
                c.ui().global::<App>().set_lyrics_scrolled(false);
                c.after_lyric_seek(target);
            }
        })
    });
    app.on_lyrics_wheel(|| with_ctx(|c| c.lyrics_wheel()));
    app.on_lyrics_mouse(|| with_ctx(|c| c.lyrics_mouse()));
    app.on_toggle_lyrics_kinetic(|| with_ctx(|c| c.toggle_lyrics_kinetic()));
    app.on_toggle_lyrics_kinetic_full(|| with_ctx(|c| c.toggle_lyrics_kinetic_full()));
    app.on_lyrics_offset_nudge(|delta| with_ctx(|c| c.nudge_lyrics_offset(delta)));
    app.on_lyrics_reload(|| with_ctx(|c| c.reload_lyrics()));
    app.on_kinetic_set_preset(|p| with_ctx(|c| c.kinetic_set_preset(p)));
    app.on_kinetic_step_layout(|d| with_ctx(|c| c.kinetic_step_layout(d)));
    app.on_kinetic_step_transition(|d| with_ctx(|c| c.kinetic_step_transition(d)));
    app.on_kinetic_set_int(|k, v| with_ctx(|c| c.kinetic_set_int(k.as_str(), v)));
    app.on_kinetic_set_float(|k, v| with_ctx(|c| c.kinetic_set_float(k.as_str(), v)));
    app.on_kinetic_set_bool(|k, v| with_ctx(|c| c.kinetic_set_bool(k.as_str(), v)));
    app.on_kinetic_reset_settings(|| with_ctx(|c| c.kinetic_reset_settings()));
    app.on_wave_set_preset(|p| with_ctx(|c| c.wave_set_preset(p)));
    app.on_wave_move_block(|id, x, y| with_ctx(|c| c.wave_move_block(id, x, y)));
    app.on_wave_toggle_block(|id| with_ctx(|c| c.wave_toggle_block(id)));
    app.on_wave_set_int(|k, v| with_ctx(|c| c.wave_set_int(k.as_str(), v)));
    app.on_wave_set_bool(|k, v| with_ctx(|c| c.wave_set_bool(k.as_str(), v)));
    app.on_wave_reset_layout(|| with_ctx(|c| c.wave_reset_layout()));
    app.on_resolve_wave_layout(|sx, sw, sh, hte, hctx, sp, pw, _rev| {
        CTX.with(|c| {
            c.borrow().as_ref().map_or_else(WaveResolved::default, |c| {
                c.resolve_wave_layout(sx, sw, sh, hte, hctx, sp, pw)
            })
        })
    });

    app.on_search_edited(|text| {
        with_ctx(|c| {
            let text = text.to_string();
            if text.trim().is_empty() {
                c.st.borrow_mut().search_timer = None;
                c.search_now(String::new());
                return;
            }
            let t = Timer::default();
            t.start(TimerMode::SingleShot, Duration::from_millis(350), move || {
                with_ctx(|c| {
                    if c.ui().global::<App>().get_search_text().as_str() == text {
                        c.search_now(text.clone());
                    }
                });
            });
            c.st.borrow_mut().search_timer = Some(t);
        })
    });
    app.on_open_search_tracks(|| with_ctx(|c| c.navigate(Page::Search, Some(SEARCH_TRACK_KIND.into()), true)));
    app.on_open_suggest(|i| {
        with_ctx(|c| {
            let ui = c.ui();
            let app = ui.global::<App>();
            if let Some(s) = app.get_search_suggest().row_data(i.max(0) as usize) {
                app.set_search_text(s.clone());
                c.search_now(s.to_string());
            }
        })
    });
    app.on_open_card(|block, i| with_ctx(|c| c.open_card(&block, i.max(0) as usize)));
    app.on_play_chart(|i| {
        with_ctx(|c| {
            let tracks = c.st.borrow().chart.clone();
            c.play_tracks(tracks, i.max(0) as usize, ListKind::Playlist, "414787002:1076", "Чарт");
        })
    });
    app.on_like_chart(|i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().chart.get(i.max(0) as usize).cloned() else { return };
            c.like(t);
        })
    });
    app.on_play_vk_section(|block, i| {
        with_ctx(|c| {
            let Some((title, tracks)) = c.st.borrow().vk_section_tracks.get(block.as_str()).cloned() else { return };
            c.play_tracks(tracks, i.max(0) as usize, ListKind::Tracks, block.as_str(), &title);
        })
    });
    app.on_like_vk_section(|block, i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().vk_section_tracks.get(block.as_str()).and_then(|(_, ts)| ts.get(i.max(0) as usize)).cloned() else { return };
            c.like(t);
        })
    });
    app.on_play_result(|i| {
        with_ctx(|c| {
            let tracks = c.st.borrow().results.clone();
            c.play_tracks(tracks, i.max(0) as usize, ListKind::Tracks, "search", "Поиск");
        })
    });
    app.on_like_result(|i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().results.get(i.max(0) as usize).cloned() else { return };
            c.like(t);
        })
    });
    app.on_play_search_history(|i| {
        with_ctx(|c| {
            let idx = i.max(0) as usize;
            let (tracks, pos) = {
                let st = c.st.borrow();
                let mut tracks = Vec::new();
                let mut pos = None;
                for (k, entry) in st.search_history.iter().enumerate() {
                    if let Some(t) = entry.track() {
                        if k == idx {
                            pos = Some(tracks.len());
                        }
                        tracks.push(t.clone());
                    }
                }
                (tracks, pos)
            };
            if let Some(pos) = pos {
                c.play_tracks(tracks, pos, ListKind::Tracks, "search-history", "История поиска");
            }
        })
    });
    app.on_like_search_history(|i| {
        with_ctx(|c| {
            let Some(t) = c
                .st
                .borrow()
                .search_history
                .get(i.max(0) as usize)
                .and_then(crate::api::SearchHistoryEntry::track)
                .cloned()
            else {
                return;
            };
            c.like(t);
        })
    });
    app.on_open_search_history(|i| {
        with_ctx(|c| {
            let Some(card) = c
                .st
                .borrow()
                .search_history
                .get(i.max(0) as usize)
                .map(crate::api::SearchHistoryEntry::to_card)
            else {
                return;
            };
            c.open_target(&card.target, &card.title);
        })
    });
    app.on_clear_search_history(|| {
        with_ctx(|c| {
            if c.ui().global::<App>().get_vk_mode() {
                c.clear_vk_search_history();
            } else if let Some(net) = c.st.borrow().net.clone() {
                net.clear_search_history();
            }
        })
    });
    app.on_recognize_toggle(|| with_ctx(|c| c.recognize_toggle()));
    app.on_recognize_switch_source(|mic| with_ctx(|c| c.recognize_switch_source(mic)));
    app.on_recognize_dismiss(|| with_ctx(|c| c.recognize_dismiss()));
    app.on_recognize_search_other(|| with_ctx(|c| c.recognize_search_other()));

    app.on_artist_play(|| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            if c.ui().global::<App>().get_ar_source() {
                return c.player.send(Cmd::PlayPause);
            }
            if let Some(net) = c.st.borrow().net.clone() {
                net.play_artist(&c.player, &id, &name, None);
            }
            c.start();
        })
    });
    app.on_artist_play_track(|i| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            let Ok(i) = usize::try_from(i) else { return };
            let Some(track_id) = c.st.borrow().artist_tracks.get(i).map(|track| track.id.clone()) else { return };
            let state = c.player.state();
            if matches!(&state.source, Source::List { kind: ListKind::Artist, id: current, .. } if current == &id)
                && state.track.as_ref().is_some_and(|track| track.id == track_id) {
                return c.player.send(Cmd::PlayPause);
            }
            if let Some(net) = c.st.borrow().net.clone() {
                net.play_artist(&c.player, &id, &name, Some(track_id));
            }
            c.start();
        })
    });
    app.on_artist_like_track(|i| {
        with_ctx(|c| {
            let Some(t) = c.st.borrow().artist_tracks.get(i.max(0) as usize).cloned() else { return };
            c.like(t);
        })
    });
    app.on_artist_like(|| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            let liked = !c.st.borrow().liked_artists.contains(&id);
            if liked {
                c.st.borrow_mut().liked_artists.insert(id.clone());
                if let Some(d) = c.st.borrow_mut().disliked_artists.as_mut() {
                    d.remove(&id);
                }
            } else {
                c.st.borrow_mut().liked_artists.remove(&id);
            }
            c.ui().global::<App>().set_ar_liked(liked);
            let Some(net) = c.st.borrow().net.clone() else { return };
            if let Some(raw) = id.strip_prefix("vk:").map(str::to_string) {
                let Some(vk) = net.vk() else {
                    net.say("Войдите в VK Музыку");
                    return;
                };
                std::thread::spawn(move || {
                    let res = if liked { vk.follow_artist(&raw) } else { vk.unfollow_artist(&raw) };
                    match res {
                        Ok(()) if liked => net.say(format!("Подписка на {name} оформлена")),
                        Ok(()) => net.say(format!("Вы отписались от {name}")),
                        Err(e) => net.say(format!("Не удалось сохранить: {e}")),
                    }
                });
                return;
            }
            std::thread::spawn(move || {
                match net.api.like_entity(&net.uid, "artists", &id, !liked) {
                    Ok(()) if liked => net.say(format!("{name} в коллекции")),
                    Ok(()) => net.say(format!("{name} удалён из коллекции")),
                    Err(e) => net.say(format!("Не удалось сохранить: {e}")),
                }
            });
        })
    });
    app.on_artist_pin(|| {
        with_ctx(|c| {
            if let Some((id, _)) = c.current_artist() {
                let target = match id.strip_prefix("vk:") {
                    Some(raw) => format!("vk:artist:{raw}"),
                    None => format!("artist:{id}"),
                };
                c.toggle_pin(target);
            }
        })
    });
    app.on_artist_find_other(|| {
        with_ctx(|c| {
            let Some((id, name)) = c.current_artist() else { return };
            if name.trim().is_empty() {
                return;
            }
            c.find_artist_in_service(&name, !id.starts_with("vk:"));
        })
    });
    app.on_artist_familiar(|| {
        with_ctx(|c| {
            if let Some((id, _)) = c.current_artist() {
                c.navigate(Page::List, Some(format!("familiar:{id}")), true);
            }
        })
    });

    app.on_set_quality(|q| {
        with_ctx(|c| {
            c.st.borrow_mut().cfg.quality = q.clamp(0, 2) as u8;
            c.apply_eq();
        })
    });
    app.on_eq_toggle(|| {
        with_ctx(|c| {
            let on = !c.st.borrow().cfg.eq_on;
            c.st.borrow_mut().cfg.eq_on = on;
            c.apply_eq();
        })
    });
    app.on_eq_set_band(|i, v| {
        with_ctx(|c| {
            let gain = (v * 2.0).round() / 2.0;
            {
                let mut st = c.st.borrow_mut();
                let Some(g) = st.cfg.eq_gains.get_mut(i.max(0) as usize) else { return };
                if *g == gain {
                    return;
                }
                *g = gain;
                st.cfg.eq_preset = 0;
            }
            c.apply_eq();
        })
    });
    app.on_eq_set_preamp(|v| {
        with_ctx(|c| {
            let gain = (v * 20.0).round() / 20.0;
            if c.st.borrow().cfg.eq_preamp == gain {
                return;
            }
            c.st.borrow_mut().cfg.eq_preamp = gain;
            c.apply_eq();
        })
    });
    app.on_eq_select_preset(|i| {
        with_ctx(|c| {
            let i = (i.max(0) as usize).min(crate::eq::PRESETS.len() - 1);
            {
                let mut st = c.st.borrow_mut();
                st.cfg.eq_preset = i;
                if i > 0 {
                    st.cfg.eq_gains = crate::eq::PRESETS[i].1;
                    st.cfg.eq_preamp = 1.0;
                }
            }
            c.apply_eq();
        })
    });
    app.on_stems_download(|| with_ctx(|c| c.player.send(Cmd::StemsDownload)));
    app.on_stems_cancel(|| with_ctx(|c| c.player.send(Cmd::StemsCancel)));
    app.on_stems_extract(|| with_ctx(|c| c.player.send(Cmd::StemsExtract)));
    app.on_stems_set_bypass(|b| with_ctx(|c| c.player.send(Cmd::StemsSetBypass(b))));
    app.on_stems_set_gain(|i, v| {
        if i >= 0 {
            with_ctx(|c| c.player.send(Cmd::StemsSetGain(i as usize, v)));
        }
    });
    app.on_stems_toggle_mute(|i| {
        if i >= 0 {
            with_ctx(|c| c.player.send(Cmd::StemsToggleMute(i as usize)));
        }
    });
    app.on_stems_toggle_solo(|i| {
        if i >= 0 {
            with_ctx(|c| c.player.send(Cmd::StemsToggleSolo(i as usize)));
        }
    });
    app.on_stems_reset_mix(|| with_ctx(|c| c.player.send(Cmd::StemsResetMix)));
    app.on_stems_preset(|p| {
        use yamusic_core::audio::stem_types::StemPreset;
        let preset = match p {
            1 => StemPreset::Karaoke,
            2 => StemPreset::Acapella,
            3 => StemPreset::NoDrums,
            _ => StemPreset::All,
        };
        with_ctx(|c| c.player.send(Cmd::StemsPreset(preset)));
    });
    app.on_stems_export(|i| {
        with_ctx(|c| {
            let base_dir = music_dir(&c.st.borrow().cfg);
            let stem = (i >= 0).then_some(i as usize);
            c.player.send(Cmd::StemsExport {
                base_dir,
                stem,
                on_done: Box::new(move |res| {
                    let _ = slint::invoke_from_event_loop(move || {
                        with_ctx(|c| match res {
                            Ok(path) => c.toast_saved(&path),
                            Err(e) => c.toast(format!("Не удалось сохранить стемы: {e}")),
                        });
                    });
                }),
            });
        })
    });
    app.on_open_wave_settings(|| with_ctx(|c| c.open_wave_settings()));
    app.on_tune_wave(|group, option| {
        with_ctx(|c| {
            let settings = {
                let mut st = c.st.borrow_mut();
                let Some(entry) = st.wave_tune.get_mut(group.max(0) as usize) else { return };
                entry.1 = (option.max(0) as usize).min(entry.0.options.len().saturating_sub(1));
                st.wave_tune
                    .iter()
                    .filter_map(|(g, chosen, _)| g.options.get(*chosen))
                    .filter(|o| !o.any)
                    .map(|o| o.seed.clone())
                    .collect()
            };
            c.show_wave_settings();
            c.st.borrow_mut().trailer = None;
            c.player.send(Cmd::TuneWave(settings));
            c.start();
        })
    });
    app.on_reset_wave(|| {
        with_ctx(|c| {
            c.st.borrow_mut().trailer = None;
            if c.ui().global::<App>().get_vk_mode() {
                c.vk_play_mix();
            } else {
                c.player.send(Cmd::Wave(Source::Wave));
                c.start();
            }
        })
    });
    app.on_open_wave_source(|| with_ctx(|c| c.open_wave_source()));
    app.on_row_open_track(|block, i| {
        with_ctx(|c| {
            if let Some(t) = c.row_track(&block, i.max(0) as usize) {
                c.open_track_card(t);
            }
        })
    });
    app.on_track_card_action(|action| with_ctx(|c| c.track_card_action(&action)));
    app.on_track_card_row(|i, like| with_ctx(|c| c.track_card_row(i.max(0) as usize, like)));
    app.on_track_card_menu(|x, y| {
        with_ctx(|c| {
            if let Some(t) = c.track_card_track() {
                c.open_menu_for(t, x, y, true);
            }
        })
    });
    app.on_row_open_album(|block, i| {
        with_ctx(|c| {
            let Some(t) = c.row_track(&block, i.max(0) as usize) else { return };
            if let Some(a) = t.album_id {
                c.navigate(Page::List, Some(Ctx::album_page_key(&a)), true);
            }
        })
    });
    app.on_row_open_artist(|block, i, j| {
        with_ctx(|c| {
            let Some(t) = c.row_track(&block, i.max(0) as usize) else { return };
            let is_vk = crate::vk_api::is_vk_track(&t.id);
            if let Some(a) = t.artist_list.get(j.max(0) as usize).filter(|a| is_vk || !a.id.is_empty()) {
                c.open_artist(a);
            }
        })
    });
    app.on_list_trailer(|| {
        with_ctx(|c| {
            let Some(data) = c.list() else { return };
            let Data::List(l) = &*data else { return };
            let path = match (&l.playlist, &l.album) {
                (Some(p), _) => format!("users/{}/playlists/{}", p.uid, p.kind),
                (_, Some(a)) => format!("albums/{}", a.id),
                _ => return,
            };
            c.play_trailer(path);
        })
    });
    app.on_artist_trailer(|| {
        with_ctx(|c| {
            if let Some((id, _)) = c.current_artist() {
                c.play_trailer(format!("artists/{id}"));
            }
        })
    });
    app.on_list_download(|| {
        with_ctx(|c| {
            let Some(data) = c.list() else { return };
            let Data::List(l) = &*data else { return };
            let (folder, naming) = list_dir(l.album.as_ref().map(|a| a.artists.as_str()), &l.title);
            c.download_tracks(folder, naming, l.tracks.clone());
        })
    });
    app.set_eq_presets(ModelRc::from(Rc::new(VecModel::from(
        crate::eq::PRESETS.iter().map(|p| SharedString::from(p.0)).collect::<Vec<_>>(),
    ))));
    with_ctx(|c| c.apply_eq());
}

