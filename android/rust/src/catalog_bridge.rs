//! Мост каталога, поиска, ленты, плейлистов и обложек (Веха 3).

use std::collections::HashSet;
use std::thread;

use yamusic_core::api::landing::{self, BlockDef, LCard};
use yamusic_core::api::{
    self, history, links, Album, Api, Artist, Card, ExploreSection, Playlist, Track,
};
use yamusic_core::config;
use yamusic_core::data::covers;
use yamusic_core::fmt;
use yamusic_core::vk_api::VkApi;

use crate::player_bridge::{self, TrackDto};
use crate::BridgeError;

const COVER_PX: u32 = 400;
const HOME_BLOCK_LIMIT: usize = 12;

#[derive(Clone, Debug, uniffi::Record)]
pub struct WheelItemDto {
    pub name: String,
    pub description: String,
    pub cover_url: Option<String>,
    pub round: bool,
    pub control_accent: bool,
    pub color_rgb: Option<u32>,
    pub seeds: Vec<String>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct WaveOptionDto {
    pub name: String,
    pub seed: String,
    pub image_url: Option<String>,
    pub is_any: bool,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct WaveSettingGroupDto {
    pub name: String,
    pub options: Vec<WaveOptionDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CardDto {
    pub title: String,
    pub subtitle: String,
    pub extra: String,
    pub cover_url: Option<String>,
    pub secondary_cover_url: Option<String>,
    pub round: bool,
    pub explicit: bool,
    pub bg_rgb: Option<u32>,
    pub bg2_rgb: Option<u32>,
    pub fg_rgb: Option<u32>,
    pub target: String,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct SectionTabDto {
    pub title: String,
    pub cards: Vec<CardDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct SectionDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub cards: Vec<CardDto>,
    pub tabs: Vec<SectionTabDto>,
    pub tracks: Vec<TrackDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct PlayerTrackExtrasDto {
    pub artist_id: Option<String>,
    pub artist_name: String,
    pub artist_cover_url: Option<String>,
    pub artist_listeners: Option<u64>,
    pub similar_tracks: Vec<TrackDto>,
    pub user_playlists: Vec<CardDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct HomeFeedDto {
    pub sections: Vec<SectionDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct SearchResultDto {
    pub query: String,
    pub best_card: Option<CardDto>,
    pub tracks: Vec<TrackDto>,
    pub albums: Vec<CardDto>,
    pub artists: Vec<CardDto>,
    pub playlists: Vec<CardDto>,
    pub vk_tracks: Vec<TrackDto>,
    pub vk_artists: Vec<CardDto>,
    pub vk_playlists: Vec<CardDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct SearchExploreDto {
    pub history: Vec<String>,
    pub yandex_sections: Vec<SectionDto>,
    pub vk_sections: Vec<SectionDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CollectionDto {
    pub likes_count: u64,
    pub likes_cover: Option<String>,
    pub likes_preview: Vec<TrackDto>,
    pub yandex_playlists: Vec<CardDto>,
    pub yandex_albums: Vec<CardDto>,
    pub yandex_artists: Vec<CardDto>,
    pub vk_audios_count: u64,
    pub vk_audios_preview: Vec<TrackDto>,
    pub vk_playlists: Vec<CardDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct TrackListPageDto {
    pub key: String,
    pub kind: String,
    pub title: String,
    pub subtitle: String,
    pub cover_url: Option<String>,
    pub accent_rgb: Option<u32>,
    pub share_url: String,
    pub tracks: Vec<TrackDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct ArtistPageDto {
    pub id: String,
    pub name: String,
    pub cover_url: Option<String>,
    pub accent_rgb: Option<u32>,
    pub share_url: String,
    pub is_vk: bool,
    pub followed: Option<bool>,
    pub popular_tracks: Vec<TrackDto>,
    pub albums: Vec<CardDto>,
    pub singles: Vec<CardDto>,
    pub similar_artists: Vec<CardDto>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct HistoryDayDto {
    pub title: String,
    pub subtitle: String,
    pub tracks: Vec<TrackDto>,
}

fn require_yandex_api() -> Result<Api, BridgeError> {
    player_bridge::yandex_api().ok_or_else(|| BridgeError::msg("Войдите в Яндекс Музыку"))
}

fn require_vk_api() -> Result<VkApi, BridgeError> {
    player_bridge::vk_api().ok_or_else(|| BridgeError::msg("Войдите в VK Музыку"))
}

fn resolve_yandex_uid(api: &Api) -> Result<String, BridgeError> {
    let cached = player_bridge::yandex_uid();
    if !cached.is_empty() {
        return Ok(cached);
    }
    let acc = api.account().map_err(BridgeError::msg)?;
    if !acc.uid.is_empty() {
        player_bridge::set_yandex_uid(acc.uid.clone());
    }
    Ok(acc.uid)
}

fn resolve_cover_url(raw: Option<&str>) -> Option<String> {
    let s = raw.map(str::trim).filter(|s| !s.is_empty())?;
    if s.starts_with("http://") || s.starts_with("https://") {
        if s.contains("%%") {
            Some(api::pic_wide(s))
        } else {
            Some(s.to_string())
        }
    } else if s.contains("/get-music-feed-promotion/") {
        Some(api::pic_wide(s))
    } else {
        Some(api::pic(s, COVER_PX))
    }
}

fn first_cover(covers: &[String]) -> Option<String> {
    covers.iter().find_map(|c| resolve_cover_url(Some(c.as_str())))
}

fn parse_vk_album_parts(raw: &str) -> Option<(&str, &str, Option<&str>)> {
    if let Some(rest) = raw.strip_prefix("vk:album:") {
        let mut parts = rest.splitn(3, ':');
        let owner = parts.next()?.trim();
        let id = parts.next()?.trim();
        let ak = parts.next().map(str::trim).filter(|s| !s.is_empty());
        return (!owner.is_empty() && !id.is_empty()).then_some((owner, id, ak));
    }
    let rest = raw.strip_prefix("vk:").unwrap_or(raw);
    let mut parts = rest.splitn(3, '_');
    let owner = parts.next()?.trim();
    let id = parts.next()?.trim();
    let ak = parts.next().map(str::trim).filter(|s| !s.is_empty());
    (!owner.is_empty() && !id.is_empty()).then_some((owner, id, ak))
}

fn artist_name_candidates(query: &str) -> Vec<String> {
    let mut candidates = vec![query.to_string()];
    if let Some((first, _)) = query
        .split_once(',')
        .or_else(|| query.split_once(" feat."))
        .or_else(|| query.split_once(" & "))
    {
        let f = first.trim();
        if !f.is_empty() && !f.eq_ignore_ascii_case(query) {
            candidates.push(f.to_string());
        }
    }
    candidates
}

fn normalize_card_target(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("artist:vk:") {
        return format!("vk:artist:{rest}");
    }
    if let Some(rest) = raw.strip_prefix("album:vk:") {
        if rest.contains(':') {
            return format!("vk:album:{rest}");
        }
        if let Some((owner, id, ak)) = parse_vk_album_parts(&format!("vk:{rest}")) {
            return match ak {
                Some(k) => format!("vk:album:{owner}:{id}:{k}"),
                None => format!("vk:album:{owner}:{id}"),
            };
        }
    }
    if let Some(rest) = raw.strip_prefix("playlist:vk_") {
        let mut parts = rest.splitn(3, ':');
        let owner = parts.next().unwrap_or("");
        let id = parts.next().unwrap_or("");
        let ak = parts.next().unwrap_or("");
        if !owner.is_empty() && !id.is_empty() {
            return format!("vk:playlist:{owner}:{id}:{ak}");
        }
    }
    raw.to_string()
}

fn vk_playlist_target(pl: &Playlist) -> String {
    let owner = pl.uid.strip_prefix("vk_").unwrap_or(&pl.uid);
    let (id, ak) = pl.kind.split_once(':').unwrap_or((&pl.kind, ""));
    format!("vk:playlist:{owner}:{id}:{ak}")
}

fn tracks_to_dtos(tracks: &[Track]) -> Vec<TrackDto> {
    player_bridge::remember_tracks(tracks);
    tracks.iter().map(player_bridge::track_to_dto).collect()
}

fn card_to_dto(c: &Card) -> CardDto {
    let subtitle = if !c.subtitle.is_empty() {
        c.subtitle.clone()
    } else {
        c.year.clone()
    };
    CardDto {
        title: c.title.clone(),
        subtitle,
        extra: String::new(),
        cover_url: first_cover(&c.covers),
        secondary_cover_url: c.covers.get(1).and_then(|s| resolve_cover_url(Some(s.as_str()))),
        round: c.round,
        explicit: c.explicit,
        bg_rgb: None,
        bg2_rgb: None,
        fg_rgb: None,
        target: normalize_card_target(&c.target),
    }
}

fn lcard_to_dto(c: &LCard) -> CardDto {
    let subtitle = if !c.subtitle.is_empty() {
        c.subtitle.clone()
    } else if !c.sub2.is_empty() {
        c.sub2.clone()
    } else {
        c.extra.clone()
    };
    CardDto {
        title: c.title.clone(),
        subtitle,
        extra: c.extra.clone(),
        cover_url: first_cover(&c.covers),
        secondary_cover_url: c.covers.get(1).and_then(|s| resolve_cover_url(Some(s.as_str()))),
        round: c.round,
        explicit: c.explicit,
        bg_rgb: player_bridge::color_to_rgb(c.bg),
        bg2_rgb: player_bridge::color_to_rgb(c.bg2),
        fg_rgb: player_bridge::color_to_rgb(c.fg),
        target: normalize_card_target(&c.target),
    }
}

fn album_to_card(a: &Album) -> CardDto {
    card_to_dto(&api::album_card(a))
}

fn artist_to_card(a: &Artist) -> CardDto {
    card_to_dto(&api::artist_card(a))
}

fn playlist_to_card(p: &Playlist) -> CardDto {
    let subtitle = if !p.owner.is_empty() {
        p.owner.clone()
    } else if p.track_count > 0 {
        fmt::tracks_word(p.track_count)
    } else {
        String::new()
    };
    CardDto {
        title: p.title.clone(),
        subtitle,
        extra: String::new(),
        cover_url: first_cover(&p.covers),
        secondary_cover_url: None,
        round: false,
        explicit: false,
        bg_rgb: None,
        bg2_rgb: None,
        fg_rgb: None,
        target: normalize_card_target(&format!("playlist:{}:{}", p.uid, p.kind)),
    }
}

fn vk_playlist_to_card(p: &Playlist) -> CardDto {
    let subtitle = if !p.owner.is_empty() {
        p.owner.clone()
    } else if p.track_count > 0 {
        fmt::tracks_word(p.track_count)
    } else {
        "VK Музыка".to_string()
    };
    CardDto {
        title: p.title.clone(),
        subtitle,
        extra: String::new(),
        cover_url: first_cover(&p.covers),
        secondary_cover_url: None,
        round: false,
        explicit: false,
        bg_rgb: None,
        bg2_rgb: None,
        fg_rgb: None,
        target: vk_playlist_target(p),
    }
}

fn explore_sections_to_dtos(prefix: &str, sections: Vec<ExploreSection>) -> Vec<SectionDto> {
    sections
        .into_iter()
        .enumerate()
        .filter_map(|(i, sec)| {
            let cards: Vec<CardDto> = sec.cards.iter().map(card_to_dto).collect();
            let tracks = tracks_to_dtos(&sec.tracks);
            if cards.is_empty() && tracks.is_empty() {
                return None;
            }
            Some(SectionDto {
                id: format!("{prefix}_{i}"),
                kind: "EXPLORE".into(),
                title: sec.title,
                cards,
                tabs: Vec::new(),
                tracks,
            })
        })
        .collect()
}

fn fetch_yandex_landing_fallback(api: &Api) -> Result<Vec<SectionDto>, String> {
    let sl = api.search_landing()?;
    Ok(search_landing_sections(sl).1)
}

fn search_landing_sections(sl: api::SearchLanding) -> (Vec<String>, Vec<SectionDto>) {
    let mut history_seen = HashSet::new();
    let mut history_titles = Vec::new();
    let mut history_tracks = Vec::new();
    for entry in sl.history {
        let title = if let Some(t) = entry.track() {
            history_tracks.push(t.clone());
            t.title.clone()
        } else {
            entry.to_card().title
        };
        let trimmed = title.trim().to_string();
        if !trimmed.is_empty() && history_seen.insert(trimmed.clone()) {
            history_titles.push(trimmed);
        }
    }
    if !history_tracks.is_empty() {
        player_bridge::remember_tracks(&history_tracks);
    }

    let mut sections = Vec::new();
    let mixes: Vec<CardDto> = sl.mixes.iter().map(card_to_dto).collect();
    if !mixes.is_empty() {
        sections.push(SectionDto {
            id: "ym_mixes".into(),
            kind: "MIXES".into(),
            title: "Подборки".into(),
            cards: mixes,
            tabs: Vec::new(),
            tracks: Vec::new(),
        });
    }
    let new_playlists: Vec<CardDto> = sl.new_playlists.iter().map(card_to_dto).collect();
    if !new_playlists.is_empty() {
        sections.push(SectionDto {
            id: "ym_new_playlists".into(),
            kind: "PLAYLISTS".into(),
            title: "Новые плейлисты".into(),
            cards: new_playlists,
            tabs: Vec::new(),
            tracks: Vec::new(),
        });
    }
    let missed: Vec<CardDto> = sl.missed.iter().map(card_to_dto).collect();
    if !missed.is_empty() {
        sections.push(SectionDto {
            id: "ym_missed".into(),
            kind: "EDITORIAL".into(),
            title: "Редакция рекомендует".into(),
            cards: missed,
            tabs: Vec::new(),
            tracks: Vec::new(),
        });
    }
    let chart_tracks: Vec<Track> = sl.chart.into_iter().map(|ct| ct.track).collect();
    if !chart_tracks.is_empty() {
        sections.push(SectionDto {
            id: "ym_chart".into(),
            kind: "CHART_TRACKS".into(),
            title: "Чарт".into(),
            cards: Vec::new(),
            tabs: Vec::new(),
            tracks: tracks_to_dtos(&chart_tracks),
        });
    }
    (history_titles, sections)
}

fn fetch_yandex_home(api: &Api) -> Result<Vec<SectionDto>, String> {
    let raw_sk = api.get_raw("/landing/skeleton/main?showWizard=false")?;
    let tabs = raw_sk
        .pointer("/blocks")
        .and_then(|b| b.as_array())
        .and_then(|a| {
            a.iter().find_map(|b| {
                b.pointer("/data/source/uri")
                    .and_then(|u| u.as_str())
                    .filter(|u| u.ends_with("/tabs"))
            })
        })
        .and_then(|u| api.get_raw(u).ok());
    let sk = landing::parse_skeleton(&raw_sk, tabs.as_ref());

    let mut defs: Vec<BlockDef> = sk.head;
    if !sk.tabs.is_empty() {
        let sel = sk.selected.min(sk.tabs.len() - 1);
        defs.extend(sk.tabs[sel].blocks.clone());
    }
    let fetch_defs: Vec<BlockDef> = defs
        .into_iter()
        .filter(|d| {
            d.uri.is_some()
                && !matches!(
                    d.kind.as_str(),
                    "TABS" | "OVERVIEW" | "SPECIAL" | "DONATIONS" | "CONCERTS_PERSONAL" | "CONCERTS_TOP" | "VIEWED_CONCERTS"
                )
        })
        .take(HOME_BLOCK_LIMIT)
        .collect();

    let fetched: Vec<Option<SectionDto>> = thread::scope(|scope| {
        let handles: Vec<_> = fetch_defs
            .iter()
            .map(|def| {
                scope.spawn(move || {
                    let uri = def.uri.as_deref()?;
                    let raw = api.get_raw(uri).ok()?;
                    let block = landing::parse_block(&def.kind, &raw);
                    let cards: Vec<CardDto> = block
                        .cards
                        .iter()
                        .filter(|c| !c.title.is_empty() && !c.target.is_empty())
                        .map(lcard_to_dto)
                        .collect();
                    let tabs: Vec<SectionTabDto> = block
                        .tabs
                        .iter()
                        .filter_map(|(tab_title, _, tab_cards)| {
                            let tc: Vec<CardDto> = tab_cards
                                .iter()
                                .filter(|c| !c.title.is_empty() && !c.target.is_empty())
                                .map(lcard_to_dto)
                                .collect();
                            if tc.is_empty() {
                                None
                            } else {
                                Some(SectionTabDto {
                                    title: tab_title.clone(),
                                    cards: tc,
                                })
                            }
                        })
                        .collect();
                    let tracks = tracks_to_dtos(&block.tracks);
                    if cards.is_empty() && tabs.is_empty() && tracks.is_empty() {
                        return None;
                    }
                    let title = def.title.clone();
                    Some(SectionDto {
                        id: if def.id.is_empty() {
                            format!("ym_{}", def.kind.to_lowercase())
                        } else {
                            format!("ym_{}", def.id)
                        },
                        kind: def.kind.clone(),
                        title,
                        cards,
                        tabs,
                        tracks,
                    })
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().ok().flatten())
            .collect()
    });

    let sections: Vec<SectionDto> = fetched.into_iter().flatten().collect();
    if sections.is_empty() {
        return fetch_yandex_landing_fallback(api);
    }
    Ok(sections)
}

fn dedup_cards(cards: Vec<CardDto>) -> Vec<CardDto> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(cards.len());
    for c in cards {
        if c.target.is_empty() || seen.insert(c.target.clone()) {
            out.push(c);
        }
    }
    out
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn history_day_title(date: &str) -> String {
    let mut parts = date
        .get(..10)
        .unwrap_or(date)
        .split('-')
        .map(|p| p.parse::<i64>().ok());
    let (Some(Some(y)), Some(Some(m)), Some(Some(d))) =
        (parts.next(), parts.next(), parts.next())
    else {
        return date.to_string();
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return date.to_string();
    }
    let today_days = (config::now_secs() as i64).div_euclid(86_400);
    let day_num = days_from_civil(y, m as u32, d as u32);
    let base = fmt::date_ru(date);
    match today_days - day_num {
        0 => format!("Сегодня, {base}"),
        1 => format!("Вчера, {base}"),
        2 => format!("Позавчера, {base}"),
        _ => base,
    }
}

/// Загружает карточки колеса вайбов для текущих `seeds`.
#[uniffi::export]
pub fn fetch_wave_wheel(seeds: Vec<String>) -> Result<Vec<WheelItemDto>, BridgeError> {
    let api = require_yandex_api()?;
    let items = api.wheel(&seeds).map_err(BridgeError::msg)?;
    Ok(items
        .into_iter()
        .map(|it| WheelItemDto {
            name: it.name,
            description: it.description,
            cover_url: resolve_cover_url(it.cover.as_deref()),
            round: it.round,
            control_accent: it.control_accent,
            color_rgb: player_bridge::color_to_rgb(it.color),
            seeds: it.seeds,
        })
        .collect())
}

/// Загружает группы настроек «Моей волны».
#[uniffi::export]
pub fn fetch_wave_settings() -> Result<Vec<WaveSettingGroupDto>, BridgeError> {
    let api = require_yandex_api()?;
    let groups = api.wave_setting_groups().map_err(BridgeError::msg)?;
    Ok(groups
        .into_iter()
        .map(|g| WaveSettingGroupDto {
            name: g.name,
            options: g
                .options
                .into_iter()
                .map(|o| WaveOptionDto {
                    name: o.name,
                    seed: o.seed,
                    image_url: resolve_cover_url(o.image.as_deref()),
                    is_any: o.any,
                })
                .collect(),
        })
        .collect())
}

/// Возвращает активные настройки (`setting…`) последней сессии «Моей волны».
#[uniffi::export]
pub fn fetch_active_wave_seeds() -> Vec<String> {
    player_bridge::yandex_api()
        .map(|api| api.wave_settings())
        .unwrap_or_default()
}

/// Загружает главную ленту из подключённых источников (Яндекс и/или VK).
#[uniffi::export]
pub fn fetch_home_feed() -> Result<HomeFeedDto, BridgeError> {
    let ym = player_bridge::yandex_api();
    let vk = player_bridge::vk_api();
    if ym.is_none() && vk.is_none() {
        return Err(BridgeError::msg("Войдите в Яндекс Музыку или VK"));
    }

    let (ym_res, vk_res) = thread::scope(|scope| {
        let ym_h = ym.as_ref().map(|api| scope.spawn(move || fetch_yandex_home(api)));
        let vk_h = vk.as_ref().map(|v| {
            scope.spawn(move || {
                v.explore_sections()
                    .map(|secs| explore_sections_to_dtos("vk_home", secs))
            })
        });
        let ym_out = ym_h.map(|h| h.join().unwrap_or_else(|_| Err("сбой потока Яндекс".into())));
        let vk_out = vk_h.map(|h| h.join().unwrap_or_else(|_| Err("сбой потока VK".into())));
        (ym_out, vk_out)
    });

    let mut sections = Vec::new();
    let mut errors = Vec::new();

    if let Some(res) = ym_res {
        match res {
            Ok(secs) => sections.extend(secs),
            Err(e) => errors.push(format!("Яндекс: {e}")),
        }
    }
    if let Some(res) = vk_res {
        match res {
            Ok(secs) => sections.extend(secs),
            Err(e) => errors.push(format!("VK: {e}")),
        }
    }

    if sections.is_empty() && !errors.is_empty() {
        return Err(BridgeError::msg(errors.join("; ")));
    }
    Ok(HomeFeedDto { sections })
}

/// Загружает историю поиска и обзорные секции для пустого экрана поиска.
#[uniffi::export]
pub fn fetch_search_explore() -> Result<SearchExploreDto, BridgeError> {
    let ym = player_bridge::yandex_api();
    let vk = player_bridge::vk_api();
    if ym.is_none() && vk.is_none() {
        return Err(BridgeError::msg("Войдите в Яндекс Музыку или VK"));
    }

    let (ym_res, vk_res) = thread::scope(|scope| {
        let ym_h = ym.as_ref().map(|api| {
            scope.spawn(move || api.search_landing().map(search_landing_sections))
        });
        let vk_h = vk.as_ref().map(|v| {
            scope.spawn(move || {
                v.explore_sections()
                    .map(|secs| explore_sections_to_dtos("vk_explore", secs))
            })
        });
        let ym_out = ym_h.map(|h| h.join().unwrap_or_else(|_| Err("сбой потока Яндекс".into())));
        let vk_out = vk_h.map(|h| h.join().unwrap_or_else(|_| Err("сбой потока VK".into())));
        (ym_out, vk_out)
    });

    let mut history = Vec::new();
    let mut yandex_sections = Vec::new();
    let mut vk_sections = Vec::new();
    let mut ok_any = false;
    let mut errors = Vec::new();

    if let Some(res) = ym_res {
        match res {
            Ok((h, secs)) => {
                history = h;
                yandex_sections = secs;
                ok_any = true;
            }
            Err(e) => errors.push(format!("Яндекс: {e}")),
        }
    }
    if let Some(res) = vk_res {
        match res {
            Ok(secs) => {
                vk_sections = secs;
                ok_any = true;
            }
            Err(e) => errors.push(format!("VK: {e}")),
        }
    }

    if !ok_any && !errors.is_empty() {
        return Err(BridgeError::msg(errors.join("; ")));
    }

    Ok(SearchExploreDto {
        history,
        yandex_sections,
        vk_sections,
    })
}

/// Выполняет параллельный поиск по каталогам Яндекса и VK.
#[uniffi::export]
pub fn search_catalog(query: String) -> Result<SearchResultDto, BridgeError> {
    let trimmed = query.trim().to_string();
    if trimmed.is_empty() {
        return Ok(SearchResultDto {
            query,
            best_card: None,
            tracks: Vec::new(),
            albums: Vec::new(),
            artists: Vec::new(),
            playlists: Vec::new(),
            vk_tracks: Vec::new(),
            vk_artists: Vec::new(),
            vk_playlists: Vec::new(),
        });
    }

    let ym = player_bridge::yandex_api();
    let vk = player_bridge::vk_api();
    if ym.is_none() && vk.is_none() {
        return Err(BridgeError::msg("Войдите в Яндекс Музыку или VK"));
    }

    let q_ref = trimmed.as_str();
    let (ym_res, vk_res) = thread::scope(|scope| {
        let ym_h = ym.as_ref().map(|api| scope.spawn(move || api.search(q_ref, "all")));
        let vk_h = vk.as_ref().map(|v| {
            scope.spawn(move || {
                let tracks_res = v.search_audios(q_ref, 50);
                let artists_res = v.search_artists(q_ref, 12);
                let playlists_res = v.search_playlists(q_ref, 20);
                let ok_any = tracks_res.is_ok() || artists_res.is_ok() || playlists_res.is_ok();
                if ok_any {
                    Ok((
                        tracks_res.unwrap_or_default(),
                        artists_res.unwrap_or_default(),
                        playlists_res.unwrap_or_default(),
                    ))
                } else {
                    Err(tracks_res
                        .err()
                        .or_else(|| artists_res.err())
                        .or_else(|| playlists_res.err())
                        .unwrap_or_else(|| "ошибка поиска VK".into()))
                }
            })
        });
        let ym_out = ym_h.map(|h| h.join().unwrap_or_else(|_| Err("сбой потока Яндекс".into())));
        let vk_out = vk_h.map(|h| h.join().unwrap_or_else(|_| Err("сбой потока VK".into())));
        (ym_out, vk_out)
    });

    let mut result = SearchResultDto {
        query: trimmed,
        best_card: None,
        tracks: Vec::new(),
        albums: Vec::new(),
        artists: Vec::new(),
        playlists: Vec::new(),
        vk_tracks: Vec::new(),
        vk_artists: Vec::new(),
        vk_playlists: Vec::new(),
    };
    let mut ok_any = false;
    let mut errors = Vec::new();

    if let Some(res) = ym_res {
        match res {
            Ok(s) => {
                ok_any = true;
                result.tracks = tracks_to_dtos(&s.tracks);
                result.albums = s.albums.iter().map(album_to_card).collect();
                result.artists = s.artists.iter().map(artist_to_card).collect();
                result.playlists = s.playlists.iter().map(playlist_to_card).collect();
                result.best_card = result
                    .artists
                    .first()
                    .or_else(|| result.albums.first())
                    .or_else(|| result.playlists.first())
                    .cloned();
            }
            Err(e) => errors.push(format!("Яндекс: {e}")),
        }
    }

    if let Some(res) = vk_res {
        match res {
            Ok((tr, ar, pl)) => {
                ok_any = true;
                result.vk_tracks = tracks_to_dtos(&tr);
                result.vk_artists = ar.iter().map(artist_to_card).collect();
                result.vk_playlists = pl.iter().map(vk_playlist_to_card).collect();
                if result.best_card.is_none() {
                    result.best_card = result
                        .vk_artists
                        .first()
                        .or_else(|| result.vk_playlists.first())
                        .cloned();
                }
            }
            Err(e) => errors.push(format!("VK: {e}")),
        }
    }

    if !ok_any && !errors.is_empty() {
        return Err(BridgeError::msg(errors.join("; ")));
    }
    Ok(result)
}

struct YandexCollectionPart {
    likes_count: u64,
    likes_cover: Option<String>,
    likes_preview: Vec<TrackDto>,
    playlists: Vec<CardDto>,
    albums: Vec<CardDto>,
    artists: Vec<CardDto>,
}

struct VkCollectionPart {
    audios_count: u64,
    audios_preview: Vec<TrackDto>,
    playlists: Vec<CardDto>,
}

fn fetch_yandex_collection(api: &Api) -> Result<YandexCollectionPart, String> {
    let uid = resolve_yandex_uid(api).map_err(|e| e.to_string())?;
    let mut ok_any = false;
    let mut first_err: Option<String> = None;

    let (likes_count, likes_preview) = match api.collection_likes() {
        Ok((cnt, preview)) => {
            ok_any = true;
            (cnt, tracks_to_dtos(&preview))
        }
        Err(e) => {
            first_err.get_or_insert(e);
            (0, Vec::new())
        }
    };

    let likes_cover = resolve_cover_url(api.likes_cover(&uid).as_deref())
        .or_else(|| likes_preview.first().and_then(|t| t.cover_url.clone()));

    let playlists = match api.collection_tabs("playlists-liked-and-playlists-created") {
        Ok(tabs) => {
            ok_any = true;
            let flat: Vec<CardDto> = tabs
                .into_iter()
                .flat_map(|(_, items)| items.into_iter().map(|c| card_to_dto(&c)))
                .collect();
            dedup_cards(flat)
        }
        Err(e) => match api.playlists(&uid) {
            Ok(pls) => {
                ok_any = true;
                pls.iter().map(playlist_to_card).collect()
            }
            Err(_) => {
                first_err.get_or_insert(e);
                Vec::new()
            }
        },
    };

    let albums = match api.collection_tabs("albums-liked-and-albums-presaved") {
        Ok(tabs) => {
            ok_any = true;
            let flat: Vec<CardDto> = tabs
                .into_iter()
                .flat_map(|(_, items)| items.into_iter().map(|c| card_to_dto(&c)))
                .collect();
            dedup_cards(flat)
        }
        Err(e) => {
            first_err.get_or_insert(e);
            Vec::new()
        }
    };

    let artists = match api.liked_artists(&uid) {
        Ok(arts) => {
            ok_any = true;
            arts.iter().map(artist_to_card).collect()
        }
        Err(e) => {
            first_err.get_or_insert(e);
            Vec::new()
        }
    };

    if !ok_any {
        return Err(first_err.unwrap_or_else(|| "не удалось загрузить коллекцию Яндекса".into()));
    }

    Ok(YandexCollectionPart {
        likes_count,
        likes_cover,
        likes_preview,
        playlists,
        albums,
        artists,
    })
}

fn fetch_vk_collection(vk: &VkApi) -> Result<VkCollectionPart, String> {
    let mut ok_any = false;
    let mut first_err: Option<String> = None;

    let (audios_count, audios_preview) = match vk.my_audios_preview(8) {
        Ok((cnt, preview)) => {
            ok_any = true;
            (cnt, tracks_to_dtos(&preview))
        }
        Err(e) => {
            first_err.get_or_insert(e);
            (0, Vec::new())
        }
    };

    let playlists = match vk.playlists_all() {
        Ok(pls) => {
            ok_any = true;
            pls.iter().map(vk_playlist_to_card).collect()
        }
        Err(e) => {
            first_err.get_or_insert(e);
            Vec::new()
        }
    };

    if !ok_any {
        return Err(first_err.unwrap_or_else(|| "не удалось загрузить коллекцию VK".into()));
    }

    Ok(VkCollectionPart {
        audios_count,
        audios_preview,
        playlists,
    })
}

/// Загружает коллекцию пользователя параллельно из Яндекса и VK.
#[uniffi::export]
pub fn fetch_collection() -> Result<CollectionDto, BridgeError> {
    let ym = player_bridge::yandex_api();
    let vk = player_bridge::vk_api();
    if ym.is_none() && vk.is_none() {
        return Err(BridgeError::msg("Войдите в Яндекс Музыку или VK"));
    }

    let (ym_res, vk_res) = thread::scope(|scope| {
        let ym_h = ym.as_ref().map(|api| scope.spawn(move || fetch_yandex_collection(api)));
        let vk_h = vk.as_ref().map(|v| scope.spawn(move || fetch_vk_collection(v)));
        let ym_out = ym_h.map(|h| h.join().unwrap_or_else(|_| Err("сбой потока Яндекс".into())));
        let vk_out = vk_h.map(|h| h.join().unwrap_or_else(|_| Err("сбой потока VK".into())));
        (ym_out, vk_out)
    });

    let mut out = CollectionDto {
        likes_count: 0,
        likes_cover: None,
        likes_preview: Vec::new(),
        yandex_playlists: Vec::new(),
        yandex_albums: Vec::new(),
        yandex_artists: Vec::new(),
        vk_audios_count: 0,
        vk_audios_preview: Vec::new(),
        vk_playlists: Vec::new(),
    };
    let mut ok_any = false;
    let mut errors = Vec::new();

    if let Some(res) = ym_res {
        match res {
            Ok(part) => {
                ok_any = true;
                out.likes_count = part.likes_count;
                out.likes_cover = part.likes_cover;
                out.likes_preview = part.likes_preview;
                out.yandex_playlists = part.playlists;
                out.yandex_albums = part.albums;
                out.yandex_artists = part.artists;
            }
            Err(e) => errors.push(format!("Яндекс: {e}")),
        }
    }

    if let Some(res) = vk_res {
        match res {
            Ok(part) => {
                ok_any = true;
                out.vk_audios_count = part.audios_count;
                out.vk_audios_preview = part.audios_preview;
                out.vk_playlists = part.playlists;
            }
            Err(e) => errors.push(format!("VK: {e}")),
        }
    }

    if !ok_any && !errors.is_empty() {
        return Err(BridgeError::msg(errors.join("; ")));
    }
    Ok(out)
}

/// Загружает страницу «Мне нравится» Яндекса.
#[uniffi::export]
pub fn fetch_likes_page() -> Result<TrackListPageDto, BridgeError> {
    let api = require_yandex_api()?;
    let uid = resolve_yandex_uid(&api)?;
    let tracks = api.liked_tracks(&uid).map_err(BridgeError::msg)?;
    let cover_url = resolve_cover_url(api.likes_cover(&uid).as_deref())
        .or_else(|| tracks.first().and_then(|t| covers::track_url(t, COVER_PX)));
    let accent_rgb = tracks
        .first()
        .and_then(|t| player_bridge::color_to_rgb(t.color));
    let track_dtos = tracks_to_dtos(&tracks);
    Ok(TrackListPageDto {
        key: "likes".into(),
        kind: "likes".into(),
        title: "Мне нравится".into(),
        subtitle: fmt::tracks_word(track_dtos.len() as u64),
        cover_url,
        accent_rgb,
        share_url: format!("https://music.yandex.ru/users/{uid}/playlists/3"),
        tracks: track_dtos,
    })
}

/// Загружает все аудиозаписи пользователя VK.
#[uniffi::export]
pub fn fetch_vk_audios_page() -> Result<TrackListPageDto, BridgeError> {
    let vk = require_vk_api()?;
    let tracks = vk.my_audios_all().map_err(BridgeError::msg)?;
    let cover_url = tracks.first().and_then(|t| covers::track_url(t, COVER_PX));
    let track_dtos = tracks_to_dtos(&tracks);
    Ok(TrackListPageDto {
        key: "vk:my_audios".into(),
        kind: "tracks".into(),
        title: "Мои аудиозаписи VK".into(),
        subtitle: fmt::tracks_word(track_dtos.len() as u64),
        cover_url,
        accent_rgb: None,
        share_url: String::new(),
        tracks: track_dtos,
    })
}

/// Загружает страницу альбома Яндекса или VK.
#[uniffi::export]
pub fn fetch_album_page(album_id: String) -> Result<TrackListPageDto, BridgeError> {
    if album_id.starts_with("vk:") {
        let vk = require_vk_api()?;
        let (owner, id, ak) =
            parse_vk_album_parts(&album_id).ok_or_else(|| BridgeError::msg("Некорректный ID альбома VK"))?;
        let owner_clean = owner.strip_prefix("vk_").unwrap_or(owner);
        let (album, tracks) = vk
            .album_full(owner_clean, id, ak)
            .map_err(BridgeError::msg)?;
        let accent_rgb = tracks
            .first()
            .and_then(|t| player_bridge::color_to_rgb(t.color));
        let mut parts = Vec::new();
        if !album.artists.is_empty() {
            parts.push(album.artists.clone());
        }
        if let Some(year) = album.year {
            parts.push(year.to_string());
        }
        let subtitle = if parts.is_empty() {
            fmt::tracks_word(tracks.len() as u64)
        } else {
            parts.join(" · ")
        };
        let cover_url = resolve_cover_url(album.cover.as_deref())
            .or_else(|| tracks.first().and_then(|t| covers::track_url(t, COVER_PX)));
        let share_url = links::vk_album_link(&album.id);
        let track_dtos = tracks_to_dtos(&tracks);
        return Ok(TrackListPageDto {
            key: format!("vk:album:{owner_clean}:{id}:{}", ak.unwrap_or("")),
            kind: "album".into(),
            title: album.title,
            subtitle,
            cover_url,
            accent_rgb,
            share_url,
            tracks: track_dtos,
        });
    }
    let api = require_yandex_api()?;
    let (album, tracks) = api.album(&album_id).map_err(BridgeError::msg)?;
    let accent_rgb = tracks
        .first()
        .and_then(|t| player_bridge::color_to_rgb(t.color));
    let mut parts = Vec::new();
    if !album.artists.is_empty() {
        parts.push(album.artists.clone());
    }
    if let Some(year) = album.year {
        parts.push(year.to_string());
    }
    let subtitle = if parts.is_empty() {
        fmt::tracks_word(tracks.len() as u64)
    } else {
        parts.join(" · ")
    };
    let track_dtos = tracks_to_dtos(&tracks);
    Ok(TrackListPageDto {
        key: format!("album:{album_id}"),
        kind: "album".into(),
        title: album.title,
        subtitle,
        cover_url: resolve_cover_url(album.cover.as_deref()),
        accent_rgb,
        share_url: format!("https://music.yandex.ru/album/{album_id}"),
        tracks: track_dtos,
    })
}

/// Загружает страницу плейлиста Яндекса.
#[uniffi::export]
pub fn fetch_playlist_page(uid: String, kind: String) -> Result<TrackListPageDto, BridgeError> {
    let api = require_yandex_api()?;
    let (pl, tracks) = api.playlist(&uid, &kind).map_err(BridgeError::msg)?;
    let cover_url = first_cover(&pl.covers)
        .or_else(|| tracks.first().and_then(|t| covers::track_url(t, COVER_PX)));
    let accent_rgb = player_bridge::color_to_rgb(pl.color)
        .or_else(|| tracks.first().and_then(|t| player_bridge::color_to_rgb(t.color)));
    let count_word = fmt::tracks_word(tracks.len() as u64);
    let subtitle = if pl.owner.is_empty() {
        count_word
    } else {
        format!("{} · {count_word}", pl.owner)
    };
    let track_dtos = tracks_to_dtos(&tracks);
    Ok(TrackListPageDto {
        key: format!("playlist:{uid}:{kind}"),
        kind: "playlist".into(),
        title: pl.title,
        subtitle,
        cover_url,
        accent_rgb,
        share_url: format!("https://music.yandex.ru/users/{uid}/playlists/{kind}"),
        tracks: track_dtos,
    })
}

/// Загружает страницу плейлиста VK.
#[uniffi::export]
pub fn fetch_vk_playlist_page(
    owner_id: String,
    playlist_id: String,
    access_key: String,
) -> Result<TrackListPageDto, BridgeError> {
    let vk = require_vk_api()?;
    let owner_clean = owner_id.strip_prefix("vk_").unwrap_or(&owner_id);
    let ak = (!access_key.is_empty()).then_some(access_key.as_str());
    let tracks = vk
        .playlist_tracks(owner_clean, &playlist_id, ak)
        .map_err(BridgeError::msg)?;
    let pl_opt = vk.playlist_info(owner_clean, &playlist_id, ak).ok();
    let title = pl_opt
        .as_ref()
        .map(|p| p.title.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Плейлист VK".into());
    let cover_url = pl_opt
        .as_ref()
        .and_then(|p| first_cover(&p.covers))
        .or_else(|| tracks.first().and_then(|t| covers::track_url(t, COVER_PX)));
    let link_kind = if access_key.is_empty() {
        playlist_id.clone()
    } else {
        format!("{playlist_id}:{access_key}")
    };
    let track_dtos = tracks_to_dtos(&tracks);
    Ok(TrackListPageDto {
        key: format!("vk:playlist:{owner_clean}:{playlist_id}:{access_key}"),
        kind: "playlist".into(),
        title,
        subtitle: fmt::tracks_word(track_dtos.len() as u64),
        cover_url,
        accent_rgb: None,
        share_url: links::vk_playlist_link(owner_clean, &link_kind),
        tracks: track_dtos,
    })
}

/// Загружает страницу исполнителя Яндекса или VK.
#[uniffi::export]
pub fn fetch_artist_page(artist_id: String) -> Result<ArtistPageDto, BridgeError> {
    if artist_id.starts_with("vk:") {
        let vk = require_vk_api()?;
        let full = vk.artist_full(&artist_id).map_err(BridgeError::msg)?;
        let popular_tracks = tracks_to_dtos(&full.popular);

        let mut seen = HashSet::new();
        let mut albums = Vec::new();
        let mut singles = Vec::new();
        for card in full
            .studio
            .iter()
            .chain(full.albums.iter())
            .chain(full.compilations.iter())
            .chain(full.playlists.iter())
        {
            let dto = card_to_dto(card);
            if dto.target.is_empty() || !seen.insert(dto.target.clone()) {
                continue;
            }
            if card.kind == "single" {
                singles.push(dto);
            } else {
                albums.push(dto);
            }
        }

        let similar_artists = full.similar.iter().map(card_to_dto).collect();
        let share_url = links::vk_artist_link(&full.id);

        return Ok(ArtistPageDto {
            id: full.id,
            name: full.name,
            cover_url: resolve_cover_url(full.cover.as_deref()),
            accent_rgb: None,
            share_url,
            is_vk: true,
            followed: full.followed,
            popular_tracks,
            albums,
            singles,
            similar_artists,
        });
    }

    let api = require_yandex_api()?;
    let full = api.artist_full(&artist_id).map_err(BridgeError::msg)?;
    let popular_tracks = tracks_to_dtos(&full.popular);

    let mut seen = HashSet::new();
    let mut albums = Vec::new();
    let mut singles = Vec::new();
    for card in full
        .studio
        .iter()
        .chain(full.albums.iter())
        .chain(full.compilations.iter())
    {
        let dto = card_to_dto(card);
        if dto.target.is_empty() || !seen.insert(dto.target.clone()) {
            continue;
        }
        if card.kind == "single" {
            singles.push(dto);
        } else {
            albums.push(dto);
        }
    }

    let similar_artists = full.similar.iter().map(card_to_dto).collect();

    Ok(ArtistPageDto {
        id: full.id,
        name: full.name,
        cover_url: resolve_cover_url(full.cover.as_deref()),
        accent_rgb: player_bridge::color_to_rgb(full.color),
        share_url: format!("https://music.yandex.ru/artist/{artist_id}"),
        is_vk: false,
        followed: None,
        popular_tracks,
        albums,
        singles,
        similar_artists,
    })
}

/// Загружает историю прослушиваний Яндекса, сгруппированную по дням.
#[uniffi::export]
pub fn fetch_history_page() -> Result<Vec<HistoryDayDto>, BridgeError> {
    let api = require_yandex_api()?;
    let days = history::load(&api).map_err(BridgeError::msg)?;
    let mut out = Vec::with_capacity(days.len());
    for day in days {
        let tracks: Vec<Track> = day.groups.into_iter().flat_map(|g| g.tracks).collect();
        if tracks.is_empty() {
            continue;
        }
        let track_dtos = tracks_to_dtos(&tracks);
        out.push(HistoryDayDto {
            title: history_day_title(&day.date),
            subtitle: fmt::tracks_word(track_dtos.len() as u64),
            tracks: track_dtos,
        });
    }
    Ok(out)
}

/// Загружает дополнительные данные для нижней шторки полного плеера: артист, похожие треки и плейлисты пользователя.
#[uniffi::export]
pub fn fetch_player_track_extras(
    track_id: String,
    artist_id: Option<String>,
) -> Result<PlayerTrackExtrasDto, BridgeError> {
    let is_vk = yamusic_core::vk_api::is_vk_track(&track_id);
    if is_vk {
        let Some(vk) = player_bridge::vk_api() else {
            return Ok(PlayerTrackExtrasDto {
                artist_id: None,
                artist_name: String::new(),
                artist_cover_url: None,
                artist_listeners: None,
                similar_tracks: Vec::new(),
                user_playlists: Vec::new(),
            });
        };
        let track = player_bridge::find_track(&track_id);
        let resolved_artist_id = artist_id
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("vk:"))
            .or_else(|| {
                track
                    .as_ref()
                    .and_then(|t| t.artist_list.iter().find(|a| a.id.starts_with("vk:")))
                    .map(|a| a.id.clone())
            })
            .or_else(|| {
                let raw_name = track.as_ref().map(|t| t.artists.trim()).unwrap_or("");
                if raw_name.is_empty() {
                    return None;
                }
                for q in artist_name_candidates(raw_name) {
                    if let Ok(Some(raw_id)) = vk.search_artist_id(&q) {
                        return Some(format!("vk:{raw_id}"));
                    }
                }
                None
            });
        let (artist_res, playlists_res) = thread::scope(|scope| {
            let v_ref = &vk;
            let aid_ref = resolved_artist_id.as_deref();
            let ah = aid_ref.map(|aid| scope.spawn(move || v_ref.artist_full(aid).ok()));
            let ph = scope.spawn(move || v_ref.playlists_all().ok());
            (
                ah.and_then(|h| h.join().ok().flatten()),
                ph.join().ok().flatten(),
            )
        });
        let (artist_name, artist_cover_url) = match artist_res {
            Some(full) => (full.name, resolve_cover_url(full.cover.as_deref())),
            None => (
                track.map(|t| t.artists).unwrap_or_default(),
                None,
            ),
        };
        let user_playlists = playlists_res
            .map(|list| list.iter().take(20).map(vk_playlist_to_card).collect())
            .unwrap_or_default();
        return Ok(PlayerTrackExtrasDto {
            artist_id: resolved_artist_id,
            artist_name,
            artist_cover_url,
            artist_listeners: None,
            similar_tracks: Vec::new(),
            user_playlists,
        });
    }

    let api = require_yandex_api()?;
    let resolved_artist_id = artist_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.starts_with("vk:"))
        .or_else(|| {
            player_bridge::find_track(&track_id)
                .and_then(|t| t.artist_list.into_iter().next())
                .map(|a| a.id)
                .filter(|id| !id.is_empty() && !id.starts_with("vk:"))
        });
    let uid = resolve_yandex_uid(&api).unwrap_or_default();

    let (artist_res, similar_res, playlists_res) = thread::scope(|scope| {
        let a_ref = &api;
        let aid_ref = resolved_artist_id.as_deref();
        let tid_ref = track_id.as_str();
        let uid_ref = uid.as_str();

        let ah = aid_ref.map(|aid| scope.spawn(move || a_ref.artist_brief(aid).ok()));
        let sh = Some(scope.spawn(move || a_ref.similar_tracks(tid_ref).ok()));
        let ph = if !uid_ref.is_empty() {
            Some(scope.spawn(move || a_ref.playlists(uid_ref).ok()))
        } else {
            None
        };

        (
            ah.and_then(|h| h.join().ok().flatten()),
            sh.and_then(|h| h.join().ok().flatten()),
            ph.and_then(|h| h.join().ok().flatten()),
        )
    });

    let (artist_name, artist_cover_url, artist_listeners) = match artist_res {
        Some((a, listeners)) => (a.name, resolve_cover_url(a.cover.as_deref()), listeners),
        None => (String::new(), None, None),
    };

    let similar_tracks = similar_res
        .map(|list| {
            let sliced: Vec<Track> = list.into_iter().take(8).collect();
            tracks_to_dtos(&sliced)
        })
        .unwrap_or_default();

    let user_playlists = playlists_res
        .map(|list| list.iter().take(20).map(playlist_to_card).collect())
        .unwrap_or_default();

    Ok(PlayerTrackExtrasDto {
        artist_id: resolved_artist_id,
        artist_name,
        artist_cover_url,
        artist_listeners,
        similar_tracks,
        user_playlists,
    })
}

/// Подписывается или отписывается от исполнителя VK.
#[uniffi::export]
pub fn toggle_vk_artist_follow(artist_id: String, follow: bool) -> Result<(), BridgeError> {
    let vk = require_vk_api()?;
    if follow {
        vk.follow_artist(&artist_id).map_err(BridgeError::msg)
    } else {
        vk.unfollow_artist(&artist_id).map_err(BridgeError::msg)
    }
}

/// Ищет исполнителя по имени в другом сервисе (`target_vk = true` -> VK, иначе Яндекс).
/// Возвращает `vk:{raw_id}` для VK или raw ID для Яндекса.
#[uniffi::export]
pub fn find_artist_in_other_service(name: String, target_vk: bool) -> Result<Option<String>, BridgeError> {
    let raw = name.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let candidates = artist_name_candidates(raw);
    if target_vk {
        let vk = require_vk_api()?;
        for q in candidates {
            if let Ok(Some(raw_id)) = vk.search_artist_id(&q) {
                return Ok(Some(format!("vk:{raw_id}")));
            }
        }
        Ok(None)
    } else {
        let api = require_yandex_api()?;
        for q in candidates {
            if let Ok(res) = api.search(&q, "artist") {
                if !res.artists.is_empty() {
                    let q_low = q.to_lowercase();
                    let picked = res
                        .artists
                        .iter()
                        .find(|a| a.name.to_lowercase() == q_low)
                        .unwrap_or(&res.artists[0]);
                    return Ok(Some(picked.id.clone()));
                }
            }
        }
        Ok(None)
    }
}

/// Добавляет трек в пользовательский плейлист Яндекс Музыки.
#[uniffi::export]
pub fn add_track_to_yandex_playlist(
    uid: String,
    kind: String,
    track_id: String,
) -> Result<(), BridgeError> {
    let api = require_yandex_api()?;
    let track = player_bridge::find_track(&track_id)
        .ok_or_else(|| BridgeError::msg("Не найден трек для добавления"))?;
    api.add_to_playlist(&uid, &kind, &[track])
        .map_err(BridgeError::msg)
}
