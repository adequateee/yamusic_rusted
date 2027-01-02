//! Страница исполнителя.

use super::super::*;

impl Ctx {
    pub(in crate::gui) fn refresh_artist(self: &Rc<Self>) {
        let ui = self.ui();
        let app = ui.global::<App>();
        let (net, key) = {
            let st = self.st.borrow();
            (st.net.clone(), st.artist_key.clone())
        };
        let (Some(net), Some(key)) = (net, key) else { return };
        match net.get(&key) {
            None => app.set_ar_loading(true),
            Some(Err(e)) => {
                app.set_ar_loading(false);
                self.toast(format!("Не удалось загрузить исполнителя: {e}"));
            }
            Some(Ok(data)) => {
                app.set_ar_loading(false);
                if self.st.borrow().artist_shown.as_ref().is_some_and(|d| Arc::ptr_eq(d, &data)) {
                    return;
                }
                self.st.borrow_mut().artist_shown = Some(data.clone());
                let Data::Artist(a) = &*data else { return };
                let is_vk = key.starts_with("vk:");
                app.set_ar_vk(is_vk);
                app.set_ar_name(a.name.clone().into());
                app.set_ar_listeners(a.listeners.map(crate::net::listeners_word).unwrap_or_default().into());
                app.set_ar_tint(a.color.map(|c| Color::from_argb_u8(178, c[0], c[1], c[2])).unwrap_or(Color::from_argb_u8(0, 0, 0, 0)));
                if is_vk {
                    let followed = if let Some(f) = a.followed {
                        let mut st = self.st.borrow_mut();
                        if f {
                            st.liked_artists.insert(a.id.clone());
                        } else {
                            st.liked_artists.remove(&a.id);
                        }
                        f
                    } else {
                        self.st.borrow().liked_artists.contains(&a.id)
                    };
                    app.set_ar_liked(followed);
                } else {
                    app.set_ar_liked(self.st.borrow().liked_artists.contains(&a.id));
                    self.load_disliked_artists();
                }
                app.set_ar_pinned(self.is_pinned(&key));
                app.set_ar_popular(self.track_model(&a.popular));
                let fam = if a.familiar_tracks > 0 {
                    let mut s = tracks_word(a.familiar_tracks);
                    if a.familiar_albums > 0 {
                        s.push_str(&format!(" • {} {}", a.familiar_albums, plural(a.familiar_albums, "альбом", "альбома", "альбомов")));
                    }
                    s
                } else {
                    String::new()
                };
                app.set_ar_familiar(fam.into());
                app.set_ar_release(self.card_model("ar-release", a.release.as_slice(), 204.0));
                app.set_ar_studio(self.card_model("ar-studio", &a.studio, 191.0));
                app.set_ar_albums(self.card_model("ar-albums", &a.albums, 191.0));
                app.set_ar_playlists(self.card_model("ar-playlists", &a.playlists, 191.0));
                app.set_ar_compilations(self.card_model("ar-compilations", &a.compilations, 191.0));
                app.set_ar_similar(self.card_model("ar-similar", &a.similar, 191.0));
                if let Some(uri) = &a.cover {
                    let size = self.size_for(204.0);
                    let w = self.ui.clone();
                    let k = key.clone();
                    self.images.get(&crate::api::pic(uri, size), size, move |img| {
                        with_ctx(|c| {
                            if c.st.borrow().artist_key.as_deref() == Some(k.as_str()) {
                                if let Some(ui) = w.upgrade() {
                                    ui.global::<App>().set_ar_cover(img.clone());
                                }
                            }
                        })
                    });
                }
                self.st.borrow_mut().artist_tracks = a.popular.clone();
                self.update_artist_current();
            }
        }
    }


    pub(in crate::gui) fn current_artist(&self) -> Option<(String, String)> {
        let data = self.st.borrow().artist_shown.clone()?;
        let Data::Artist(a) = &*data else { return None };
        Some((a.id.clone(), a.name.clone()))
    }


    pub(in crate::gui) fn update_artist_current(&self) {
        let s = self.player.state();
        let cur = s.track.as_ref().and_then(|t| self.st.borrow().artist_tracks.iter().position(|x| x.id == t.id));
        self.ui().global::<App>().set_ar_current(cur.map(|i| i as i32).unwrap_or(-1));
        self.update_source(&s.source);
    }

}
