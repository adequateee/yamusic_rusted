//! Фоновая загрузка и сборка страниц Яндекс Музыки и VK Музыки для Android.

use super::*;
use super::render::about_text;

// ---------- загрузка ----------

fn str_at<'a>(v: &'a Value, p: &str) -> &'a str {
    v.pointer(p).and_then(|x| x.as_str()).unwrap_or("")
}

fn lcard_from(c: &api::Card) -> LCard {
    LCard {
        title: c.title.clone(),
        subtitle: if c.year.is_empty() { c.subtitle.clone() } else { c.year.clone() },
        covers: c.covers.clone(),
        round: c.round,
        explicit: c.explicit,
        target: c.target.clone(),
        ..Default::default()
    }
}

/// Блок лендинга мобильного клиента → блок страницы.
fn landing_block(kind: &str, title: &str, more: bool, uri: &str, b: LBlock) -> Block {
    // В блоке только начало чарта подкастов, весь он — на `/chart/podcasts`.
    let uri = if kind == "PODCASTS_CHART_ALBUMS" { "/chart/podcasts" } else { uri };
    let more_key = more.then(|| Key::Block(kind.to_string(), uri.to_string(), title.to_string()));
    let mut out = match kind {
        "LIKES_AND_HISTORY" => Block::cards(PAIR, "", b.cards),
        "ALBUM_PROMO" | "SIMPLE_ALBUM_PROMO" => Block::cards(PROMO, title, b.cards),
        "SETS_BY_WAVES" | "WAVES" => {
            // Над названием волны её подпись: «Сет Моей волны под занятие».
            let header_on_top = |mut c: LCard| {
                c.subtitle = std::mem::take(&mut c.extra);
                c
            };
            let tabs = b.tabs.into_iter().map(|(t, _, c)| (t, c.into_iter().map(header_on_top).collect())).collect();
            Block { tabs, ..Block::new(VIBES, title) }
        }
        "IN_STYLE" => Block { tabs: b.tabs.into_iter().map(|(t, _, c)| (t, c)).collect(), ..Block::new(CARDS, title) },
        "NEW_RELEASES" | "EDITORIAL_NEW_RELEASES" => Block::cards(
            RELEASES,
            title,
            b.cards
                .into_iter()
                .map(|mut c| {
                    c.covers.reverse();
                    c
                })
                .collect(),
        ),
        "CONCERTS_PERSONAL" | "CONCERTS_TOP" | "VIEWED_CONCERTS" => Block::cards(CONCERTS, title, b.cards.into_iter().take(4).collect()),
        "SMART_OPEN_PLAYLIST" | "OPEN_PLAYLIST" | "NON_MUSIC_OPEN_PLAYLIST" => {
            let mut x = Block::tracks(title, b.tracks.into_iter().take(5).collect());
            if let Some(t) = b.target.as_ref().and_then(|t| t.strip_prefix("playlist:")).and_then(|t| t.split_once(':')) {
                x.more = Some(Key::Playlist(t.0.into(), t.1.into()));
            }
            return x;
        }
        "CHART_TRACKS" => {
            let pos = b.chart.iter().map(|(p, _)| p.to_string()).collect();
            return Block { pos, more: more_key, ..Block::tracks(title, b.tracks.into_iter().take(5).collect()) };
        }
        "DONATIONS" | "EDITORIAL_ARTISTS" => Block::cards(ARTISTS, title, b.cards),
        "EDITORIAL_PROMOTIONS" => Block::cards(BANNERS, title, b.cards),
        "SPECIAL" => match b.banner {
            // Платное промо с пометкой «Реклама» не показываем.
            Some(bn) if !bn.ad => Block::cards(
                BANNERS,
                title,
                vec![LCard { title: bn.title, subtitle: bn.subtitle, covers: bn.image.into_iter().collect(), target: format!("url:{}", bn.url), ..Default::default() }],
            ),
            _ => Block::default(),
        },
        "MIXES" | "MIXES_MUSIC" | "MIXES_GRID" => Block::cards(MIXES, if title.is_empty() { "Подборки музыки" } else { title }, b.cards),
        "CLIPS" | "EDITORIAL_CLIPS" | "DYNAMIC_BANNER" | "STATIC_DIV" | "NON_MUSIC_BANNER" | "KIDS_EASY_LOGIN_PROMO" => Block::default(),
        "HISTORY" => Block::cards(ROWS, title, b.cards),
        _ => {
            if !b.tracks.is_empty() {
                Block::tracks(title, b.tracks)
            } else {
                let all_round = !b.cards.is_empty() && b.cards.iter().all(|c| c.round);
                Block::cards(if all_round { ARTISTS } else { CARDS }, title, b.cards)
            }
        }
    };
    if out.more.is_none() {
        out.more = more_key;
    }
    out
}

type SkeletonBlocks = (Vec<landing::BlockDef>, Vec<(String, Vec<landing::BlockDef>)>);

/// Скелет мобильного клиента: блоки над вкладками и блоки каждой вкладки.
fn skeleton(api: &Api, id: &str) -> Result<SkeletonBlocks, String> {
    let v = api.get_raw(&format!("/landing/skeleton/{id}?showWizard=false"))?;
    let sk = landing::parse_skeleton(&v, None);
    Ok((sk.head, sk.tabs.into_iter().map(|t| (t.title, t.blocks)).collect()))
}

/// Все блоки грузятся параллельно, порядок — как в скелете.
fn load_blocks(api: &Api, defs: &[landing::BlockDef]) -> Vec<Block> {
    std::thread::scope(|sc| {
        let handles: Vec<_> = defs
            .iter()
            .map(|d| {
                sc.spawn(move || {
                    let uri = d.uri.as_deref()?;
                    let v = api.get_raw(uri).map_err(|e| log(format!("блок {}: {e}", d.kind))).ok()?;
                    let b = landing_block(&d.kind, &d.title, d.more, uri, landing::parse_block(&d.kind, &v));
                    if b.is_empty() {
                        log(format!("пустой блок {} {uri}: {}", d.kind, v.to_string().chars().take(1500).collect::<String>()));
                    }
                    Some(b)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok().flatten()).filter(|b| !b.is_empty() && b.kind != 0).collect()
    })
}

fn shortcut(title: &str, icon: &str, target: &str, bg: [u8; 3], fg: [u8; 3]) -> LCard {
    LCard { title: title.into(), extra: format!("icon:{icon}"), target: target.into(), bg: Some(bg), fg: Some(fg), ..Default::default() }
}

pub fn tracks_word(n: u64) -> String {
    crate::net::tracks_word(n)
}

pub(super) fn fetch(api: Option<&Api>, vk: Option<&VkApi>, uid: &str, key: &Key) -> Result<PageData, String> {
    let mut d = match key {
        Key::VkHome => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку (раздел Профиль)".to_string())?;
            let recs = vk.recommendations(25).unwrap_or_default();
            let pls = vk.playlists_all().unwrap_or_default();
            let cards: Vec<LCard> = pls.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
            let head = vec![
                Block::tracks("Рекомендации VK", recs),
                Block::cards(CARDS, "Плейлисты VK", cards).more(Key::VkPlaylists),
            ];
            PageData { has_search: true, ..PageData::new("VK Музыка", head) }
        }
        Key::VkCollection => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку (раздел Профиль)".to_string())?;
            let (total, preview) = vk.my_audios_preview(8)?;
            let playlists = vk.playlists_all().unwrap_or_default();
            let likes = Block { subtitle: tracks_word(total), more: Some(Key::VkLikes), ..Block::new(LIKES_HEAD, "Мои аудиозаписи VK") };
            let preview_block = Block::tracks("", preview.into_iter().take(5).collect());
            let cards: Vec<LCard> = playlists.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
            let head = vec![
                likes,
                preview_block,
                Block::cards(ROWS, "Плейлисты VK", cards).more(Key::VkPlaylists),
            ];
            PageData { has_search: true, ..PageData::new("Коллекция VK", head) }
        }
        Key::VkLikes => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let tracks = vk.my_audios_all()?;
            PageData { has_search: true, ..PageData::new("Мои аудиозаписи VK", vec![Block::new(PLAY, ""), Block::tracks("", tracks)]) }
        }
        Key::VkPlaylists => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let pls = vk.playlists_all()?;
            let cards: Vec<LCard> = pls.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
            PageData { has_search: true, ..PageData::new("Плейлисты VK", vec![Block::cards(ROWS, "", cards)]) }
        }
        Key::VkPlaylist(owner, k) => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let (id, ak) = k.split_once(':').map_or((k.as_str(), None), |(id, ak)| (id, Some(ak)));
            let owner_clean = owner.strip_prefix("vk_").unwrap_or(owner);
            let tracks = vk.playlist_tracks(owner_clean, id, ak)?;
            let pl = vk.playlist_info(owner_clean, id, ak).ok();
            let title = pl.as_ref().map(|p| p.title.clone()).unwrap_or_else(|| "Плейлист VK".into());
            let cover = pl.and_then(|p| p.covers.into_iter().next()).or_else(|| tracks.first().and_then(|t| t.cover.clone()));
            let sub = tracks_word(tracks.len() as u64);
            let head = Block { subtitle: sub, image: cover, ..Block::new(LIST_HEAD, &title) };
            PageData { entity: Entity::Playlist(owner.clone(), k.clone()), ..PageData::new(&title, vec![head, Block::tracks("", tracks)]) }
        }
        Key::VkSearch => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let recs = vk.recommendations(12).unwrap_or_default();
            let mut head = Vec::new();
            if !recs.is_empty() {
                head.push(Block::tracks("Рекомендации VK", recs));
            }
            PageData::new("", head)
        }
        Key::VkResults(q) => {
            let vk = vk.ok_or_else(|| "Войдите в VK Музыку".to_string())?;
            let tracks = vk.search_audios(q, 80)?;
            let playlists = vk.search_playlists(q, 20).unwrap_or_default();
            let pl_cards: Vec<LCard> = playlists.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
            let mut head = vec![
                Block::tracks("Треки VK", tracks),
                Block::cards(CARDS, "Плейлисты VK", pl_cards),
            ];
            head.retain(|b| !b.is_empty());
            if head.is_empty() {
                head.push(Block { text: format!("По запросу «{q}» ничего не нашлось"), ..Block::new(EMPTY, "") });
            }
            PageData { head, ..Default::default() }
        }
        other => {
            let api = api.ok_or_else(|| "Войдите в Яндекс Музыку".to_string())?;
            match other {
        Key::Home => {
            let (_, tabs) = skeleton(api, "main")?;
            let defs = tabs.into_iter().next().map(|t| t.1).unwrap_or_default();
            let mut head = vec![Block::cards(
                SHORTCUTS,
                "",
                vec![
                    shortcut("Тренды", "chart", "landing:main:1", [0xff, 0x2d, 0x7a], [0xff, 0x8a, 0x3d]),
                    shortcut("Книги", "book", "landing:non_music:0", [0x2b, 0x8c, 0xff], [0x7a, 0xd3, 0xff]),
                    shortcut("Детям", "kids", "landing:kids:0", [0xff, 0x8a, 0x00], [0xff, 0xd0, 0x3d]),
                    shortcut("Подкасты", "podcast", "landing:non_music:1", [0x1f, 0xb5, 0x4a], [0x9b, 0xe8, 0x5a]),
                ],
            )];
            head.extend(load_blocks(api, &defs));
            PageData { has_search: true, ..PageData::new("Что послушать", head) }
        }
        Key::Landing(skel, tab, title) => {
            let (head_defs, tabs) = skeleton(api, skel)?;
            let mut head = load_blocks(api, &head_defs);
            let defs = tabs.get(*tab).or(tabs.first()).map(|t| t.1.clone()).unwrap_or_default();
            head.extend(load_blocks(api, &defs));
            PageData { has_search: true, ..PageData::new(title, head) }
        }
        Key::Concerts => {
            let v = api.get_raw(FEED)?;
            let b = landing::parse_block("CONCERTS_PERSONAL", &v);
            PageData { has_search: true, ..PageData::new("Концерты рядом", vec![Block::cards(CONCERTS, "Концерты для вас", b.cards)]) }
        }
        Key::Collection => collection(api, uid)?,
        Key::Search => {
            let sug = api.get_raw("/search/suggestions/q2v").unwrap_or_default();
            let suggest: Vec<LCard> = sug
                .get("items")
                .and_then(|i| i.as_array())
                .into_iter()
                .flatten()
                .filter_map(|x| x.get("query")?.as_str())
                .map(|q| LCard { title: q.into(), target: format!("query:{q}"), ..Default::default() })
                .collect();
            let (_, tabs) = skeleton(api, "Search")?;
            let mut d = PageData::new("", vec![Block::cards(SUGGEST, "", suggest)]);
            let titles: Vec<(String, Vec<LCard>)> = tabs.iter().map(|t| (t.0.clone(), Vec::new())).collect();
            d.head.push(Block { tabs: titles, ..Block::new(CHIPS, "") });
            d.tabs = tabs.iter().map(|(t, defs)| (t.clone(), load_blocks(api, defs))).collect();
            d
        }
        Key::Results(q) => search(api, q)?,
        Key::Artist(id) => artist(api, id)?,
        Key::ArtistTracks(id) => PageData::new("Все треки", vec![Block::new(PLAY, ""), Block::tracks("", api.artist_tracks(id)?)]),
        Key::ArtistAlbums(id) => {
            let cards = api.artist_albums(id, "direct-albums")?.iter().map(lcard_from).collect();
            PageData::new("Альбомы", vec![Block::cards(GRID, "", cards)])
        }
        Key::ArtistPlaylists(id) => {
            let v = api.get_raw(&format!("/artists/{id}/blocks/artist-playlists"))?;
            PageData::new("Плейлисты", vec![Block::cards(GRID, "", landing::parse_block("", &v).cards)])
        }
        Key::Similar(id) => {
            let cards = api.similar_artists(id)?.iter().map(lcard_from).collect();
            PageData::new("Похожие исполнители", vec![Block::cards(GRID, "", cards)])
        }
        Key::About(id) => {
            let v = api.get_raw(&format!("/artists/{id}/brief-info"))?;
            let text = str_at(&v, "/artist/description/text").to_string();
            let text = if text.is_empty() { "Описания пока нет.".to_string() } else { text };
            PageData::new("Об исполнителе", vec![Block { text, ..Block::new(TEXT, "") }])
        }
        Key::Album(id) => {
            let (a, tracks) = api.album(id)?;
            let year = a.year.map(|y| y.to_string()).unwrap_or_default();
            let sub = [a.artists.clone(), year.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let bg = tracks.iter().find_map(|t| t.color);
            // Карточка шапки несёт аватар исполнителя, а для просмотра обложки — исполнителей и год.
            let avatar = LCard { title: a.artists.clone(), subtitle: year, covers: a.artist_cover.iter().cloned().collect(), ..Default::default() };
            let liked = api.liked_album_ids(uid).is_ok_and(|ids| ids.contains(&a.id));
            let head = Block {
                subtitle: sub,
                image: a.cover.clone(),
                text: likes_text(a.likes),
                liked,
                bg,
                cards: vec![avatar],
                more: a.artist_list.iter().find(|ar| !ar.id.is_empty()).map(|ar| Key::Artist(ar.id.clone())),
                artists: a.artist_list.clone(),
                ..Block::new(ALBUM_HEAD, &a.title)
            };
            let pos = (1..=tracks.len()).map(|n| n.to_string()).collect();
            let podcast = a.kind == "podcast";
            let episodes = if podcast { crate::net::plural(tracks.len() as u64, "выпуск", "выпуска", "выпусков") } else { "Оглавление".into() };
            let list = Block { kind: NUMBERED, pos, subtitle: a.artists.clone(), dates: podcast, ..Block::tracks("", tracks) };
            let cover = LCard { covers: a.cover.iter().cloned().collect(), ..Default::default() };
            let wave = Block { subtitle: a.title.clone(), bg, cards: vec![cover], ..Block::new(WAVE, "Моя волна по альбому") };
            let mut d = PageData { overlay: true, has_search: true, entity: Entity::Album(a.id.clone()), ..PageData::new(&a.title, vec![head]) };
            match &a.about {
                Some(about) => {
                    let title = match a.kind.as_str() {
                        "podcast" => "О подкасте",
                        "audiobook" => "О книге",
                        _ => "О сказке",
                    };
                    let text = Block { text: about_text(&a, about), ..Block::new(TEXT, "") };
                    let tabs = vec![(episodes, vec![list, wave]), (title.to_string(), vec![text])];
                    d.head.push(Block { tabs: tabs.iter().map(|t| (t.0.clone(), Vec::new())).collect(), ..Block::new(CHIPS, "") });
                    d.tabs = tabs;
                }
                None => d.head.extend([list, wave].into_iter().filter(|b| !b.is_empty())),
            }
            d
        }
        Key::Playlist(u, k) => {
            let (p, tracks) = api.playlist(u, k)?;
            let sub = [p.owner.clone(), tracks_word(tracks.len() as u64)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            let liked = api.liked_playlist_keys(uid).is_ok_and(|keys| keys.contains(&format!("playlist:{u}:{k}")));
            let head = Block { subtitle: sub, image: p.covers.first().cloned(), text: likes_text(p.likes), liked, ..Block::new(LIST_HEAD, &p.title) };
            PageData { entity: Entity::Playlist(p.uid.clone(), p.kind.clone()), ..PageData::new(&p.title, vec![head, Block::tracks("", tracks)]) }
        }
        Key::Likes => {
            let tracks = api.liked_tracks(uid)?;
            PageData::new("Мне нравится", vec![Block::new(PLAY, ""), Block::tracks("", tracks)])
        }
        Key::LikedArtists => {
            let cards = api
                .liked_artists(uid)?
                .into_iter()
                .map(|a| LCard { title: a.name, covers: a.cover.into_iter().collect(), round: true, target: format!("artist:{}", a.id), ..Default::default() })
                .collect();
            PageData::new("Любимые исполнители", vec![Block::cards(GRID, "", cards)])
        }
        Key::Dislikes => {
            let v = api.get_raw(&format!("/users/{uid}/dislikes/tracks"))?;
            let ids: Vec<String> = v
                .pointer("/library/tracks")
                .and_then(|t| t.as_array())
                .into_iter()
                .flatten()
                .filter_map(|t| t.get("id").map(|id| id.as_str().map(String::from).unwrap_or_else(|| id.to_string())))
                .take(300)
                .collect();
            let tracks = if ids.is_empty() { Vec::new() } else { api.tracks(&ids)? };
            let artists = api
                .disliked_artists(uid)?
                .into_iter()
                .map(|a| LCard { title: a.name, covers: a.cover.into_iter().collect(), round: true, target: format!("artist:{}", a.id), ..Default::default() })
                .collect();
            let or_empty = |b: Block| if b.is_empty() { Block { text: "Здесь пока пусто".into(), ..Block::new(EMPTY, "") } } else { b };
            let tabs = vec![
                ("Треки".to_string(), vec![or_empty(Block::tracks("", tracks))]),
                ("Исполнители".to_string(), vec![or_empty(Block::cards(GRID, "", artists))]),
            ];
            let mut d = PageData::new("Ваши дизлайки", vec![]);
            d.head.push(Block { tabs: tabs.iter().map(|t| (t.0.clone(), Vec::new())).collect(), ..Block::new(CHIPS, "") });
            d.tabs = tabs;
            d
        }
        Key::Playlists | Key::Albums => {
            let (block, title, kind) = if *key == Key::Playlists {
                ("playlists-liked-and-playlists-created", "Плейлисты", ROWS)
            } else {
                ("albums-liked-and-albums-presaved", "Альбомы", GRID)
            };
            let tabs: Vec<(String, Vec<LCard>)> = api.collection_tabs(block)?.into_iter().map(|(t, c)| (t, c.iter().map(lcard_from).collect())).collect();
            let mut d = PageData::new(title, vec![]);
            d.head.push(Block { tabs: tabs.iter().map(|t| (t.0.clone(), Vec::new())).collect(), ..Block::new(CHIPS, "") });
            d.tabs = tabs.into_iter().map(|(t, c)| (t, vec![Block::cards(kind, "", c)])).collect();
            d
        }
        Key::Shelf => {
            let tabs: Vec<(String, Vec<LCard>)> = api.bookshelf()?.into_iter().map(|(t, c)| (t, c.iter().map(lcard_from).collect())).collect();
            let mut d = PageData::new("Моя полка", vec![]);
            d.head.push(Block { tabs: tabs.iter().map(|t| (t.0.clone(), Vec::new())).collect(), ..Block::new(CHIPS, "") });
            d.tabs = tabs
                .into_iter()
                .map(|(t, c)| {
                    let block = if c.is_empty() { Block { text: "Здесь пока пусто".into(), ..Block::new(EMPTY, "") } } else { Block::cards(GRID, "", c) };
                    (t, vec![block])
                })
                .collect();
            d
        }
        Key::NewEpisodes => {
            let (title, tracks) = api.new_episodes()?;
            let title = if title.is_empty() { "Новые выпуски" } else { &title };
            let head = if tracks.is_empty() { vec![] } else { vec![Block::new(PLAY, ""), Block::tracks("", tracks)] };
            PageData::new(title, head)
        }
        Key::History => {
            let days = crate::history::load(api)?;
            let blocks = days
                .iter()
                .map(|day| {
                    let cards = day
                        .groups
                        .iter()
                        .map(|g| LCard { title: g.title.clone(), subtitle: g.subtitle.clone(), covers: g.cover.iter().cloned().collect(), target: g.target.clone(), ..Default::default() })
                        .collect();
                    Block::cards(ROWS, &day.date, cards)
                })
                .collect();
            PageData::new("История", blocks)
        }
        Key::Block(kind, uri, title) => {
            let v = api.get_raw(uri)?;
            let b = landing::parse_block(kind, &v);
            let block = if !b.tracks.is_empty() {
                Block { pos: b.chart.iter().map(|(p, _)| p.to_string()).collect(), ..Block::tracks("", b.tracks) }
            } else if kind.contains("CONCERT") {
                Block::cards(CONCERTS, "", b.cards)
            } else {
                let mut cards = b.cards;
                if kind.contains("NEW_RELEASES") {
                    cards.iter_mut().for_each(|c| c.covers.reverse());
                }
                Block::cards(GRID, "", cards)
            };
            PageData::new(title, vec![block])
        }
        Key::VkHome | Key::VkCollection | Key::VkLikes | Key::VkPlaylists | Key::VkPlaylist(_, _) | Key::VkSearch | Key::VkResults(_) => unreachable!(),
            }
        }
    };
    if d.head.is_empty() && d.tabs.is_empty() {
        d.head.push(Block { text: "Здесь пока пусто".into(), ..Block::new(EMPTY, "") });
    }
    Ok(d)
}

/// «3 часа», «40 минут» — как подпись исполнителя в коллекции оригинала.
fn listened(seconds: u64) -> String {
    let word = |n: u64, forms: [&str; 3]| {
        let (m10, m100) = (n % 10, n % 100);
        let f = if m10 == 1 && m100 != 11 {
            forms[0]
        } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
            forms[1]
        } else {
            forms[2]
        };
        format!("{n} {f}")
    };
    if seconds >= 3600 {
        word(seconds / 3600, ["час", "часа", "часов"])
    } else {
        word((seconds / 60).max(1), ["минута", "минуты", "минут"])
    }
}

fn likes_text(n: u64) -> String {
    if n == 0 {
        String::new()
    } else {
        crate::net::group_digits(n)
    }
}

fn collection(api: &Api, uid: &str) -> Result<PageData, String> {
    let c = api.collection(uid)?;
    let sk = api.get_raw("/landing/skeleton/collection?showWizard=false").unwrap_or_default();
    let heart = sk
        .pointer("/blocks/0/data/tabs/0/blocks")
        .and_then(|b| b.as_array())
        .and_then(|a| a.iter().find(|b| b.get("type").and_then(|t| t.as_str()) == Some("COLLECTION_FAVOURITE_PLAYLIST")))
        .and_then(|b| b.pointer("/data/cover/uri"))
        .and_then(|u| u.as_str())
        .map(String::from);
    let likes = Block { subtitle: tracks_word(c.likes_count), image: heart, more: Some(Key::Likes), ..Block::new(LIKES_HEAD, "Мне нравится") };
    let preview = Block::tracks("", c.likes_preview.into_iter().take(3).collect());
    let first_names = |names: Vec<String>| names.into_iter().take(3).collect::<Vec<_>>().join(", ");
    let pls: Vec<_> = c.playlist_tabs.first().map(|t| t.1.clone()).unwrap_or_default();
    let als: Vec<_> = c.album_tabs.first().map(|t| t.1.clone()).unwrap_or_default();
    let tiles = vec![
        LCard {
            title: "Плейлисты".into(),
            subtitle: first_names(pls.iter().map(|p| p.title.clone()).collect()),
            covers: pls.first().and_then(|p| p.covers.first().cloned()).into_iter().collect(),
            target: "playlists".into(),
            ..Default::default()
        },
        LCard {
            title: "Альбомы".into(),
            subtitle: first_names(als.iter().map(|a| a.title.clone()).collect()),
            covers: als.first().and_then(|a| a.cover.clone()).into_iter().collect(),
            target: "albums".into(),
            ..Default::default()
        },
        LCard { title: "Клипы".into(), extra: "icon:clip".into(), ..Default::default() },
        LCard { title: "Книги".into(), extra: "icon:book".into(), target: "landing:non_music:0".into(), ..Default::default() },
        LCard { title: "Подкасты".into(), extra: "icon:podcast".into(), target: "landing:non_music:1".into(), ..Default::default() },
        LCard { title: "Детям".into(), extra: "icon:kids".into(), target: "landing:kids:0".into(), ..Default::default() },
    ];
    let mut head = vec![likes, preview];
    if !c.top_artists.is_empty() {
        let cards = c
            .top_artists
            .iter()
            .map(|t| LCard {
                title: t.artist.name.clone(),
                subtitle: format!("{} · {}", t.position, listened(t.seconds)),
                covers: t.artist.cover.iter().cloned().collect(),
                round: true,
                target: format!("artist:{}", t.artist.id),
                ..Default::default()
            })
            .collect();
        head.push(Block::cards(ARTISTS, "Любимые исполнители", cards).more(Key::LikedArtists));
    }
    head.push(Block::cards(TILES, "Ещё у вас в Коллекции", tiles));
    head.push(Block::new(HEADING, "Ваши дизлайки").more(Key::Dislikes));
    Ok(PageData { has_search: true, ..PageData::new("Коллекция", head) })
}

fn search(api: &Api, q: &str) -> Result<PageData, String> {
    let r = api.search(q, "all")?;
    let artists = r.artists.iter().map(|a| LCard { title: a.name.clone(), covers: a.cover.iter().cloned().collect(), round: true, target: format!("artist:{}", a.id), ..Default::default() }).collect();
    let albums = r.albums.iter().map(|a| lcard_from(&api::album_card(a))).collect();
    let playlists = r.playlists.iter().map(|p| lcard_from(&api::playlist_card(p))).collect();
    let podcasts = r.podcasts.iter().map(|a| lcard_from(&api::album_card(a))).collect();
    let mut head = vec![
        Block::tracks("Треки", r.tracks.into_iter().take(10).collect()),
        Block::cards(ARTISTS, "Исполнители", artists),
        Block::cards(CARDS, "Альбомы", albums),
        Block::cards(CARDS, "Плейлисты", playlists),
        Block::cards(CARDS, "Подкасты и книги", podcasts),
        Block::tracks("Выпуски", r.podcast_episodes.into_iter().take(10).collect()),
    ];
    head.retain(|b| !b.is_empty());
    if head.is_empty() {
        head.push(Block { text: format!("По запросу «{q}» ничего не нашлось"), ..Block::new(EMPTY, "") });
    }
    Ok(PageData { head, ..Default::default() })
}

fn artist(api: &Api, id: &str) -> Result<PageData, String> {
    let a = api.artist_full(id)?;
    let brief = api.get_raw(&format!("/artists/{id}/brief-info")).unwrap_or_default();
    let likes = brief.pointer("/artist/likesCount").and_then(|x| x.as_u64()).unwrap_or(0);
    let about = str_at(&brief, "/artist/description/text").to_string();
    let photo = a.cover.clone();
    let head = Block {
        subtitle: a.listeners.map(|n| format!("{} за месяц", crate::net::group_digits(n))).unwrap_or_default(),
        image: photo.clone(),
        bg: a.color,
        text: likes_text(likes),
        liked: false,
        ..Block::new(ARTIST_HEAD, &a.name)
    };
    let mut blocks = vec![
        head,
        Block::tracks("Популярные треки", a.popular.clone()).more(Key::ArtistTracks(id.into())),
        Block { subtitle: a.name.clone(), ..Block::new(WAVE, "Моя волна по артисту") },
    ];
    let albums: Vec<LCard> = if a.albums.is_empty() { &a.studio } else { &a.albums }.iter().map(lcard_from).collect();
    blocks.push(Block::cards(CARDS, "Популярные альбомы", albums).more(Key::ArtistAlbums(id.into())));
    if let Some(r) = &a.release {
        blocks.push(Block::cards(CARDS, "Новый релиз", vec![lcard_from(r)]));
    }
    if !a.playlists.is_empty() {
        blocks.push(Block { subtitle: a.name.clone(), ..Block::new(LINK, "Плейлисты, где встречается") }.more(Key::ArtistPlaylists(id.into())));
    }
    if !about.is_empty() {
        blocks.push(Block { image: photo, ..Block::new(ABOUT, "Об исполнителе") }.more(Key::About(id.into())));
    }
    if !a.compilations.is_empty() {
        blocks.push(Block::cards(CARDS, "Сборники", a.compilations.iter().map(lcard_from).collect()));
    }
    blocks.push(Block::cards(ARTISTS, "Похожие исполнители", a.similar.iter().map(lcard_from).collect()).more(Key::Similar(id.into())));
    Ok(PageData { overlay: true, has_search: true, entity: Entity::Artist(id.into()), ..PageData::new(&a.name, blocks) })
}

