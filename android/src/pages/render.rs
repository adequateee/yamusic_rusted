//! Преобразование блоков в Slint-модели и ленивая загрузка картинок блоков.

use super::*;

pub(super) fn color(c: Option<[u8; 3]>, fallback: Color) -> Color {
    c.map_or(fallback, |[r, g, b]| Color::from_rgb_u8(r, g, b))
}

fn icon_for(name: &str, icons: &Icons) -> Image {
    match name {
        "chart" => icons.chart.clone(),
        "book" => icons.book.clone(),
        "kids" => icons.kids.clone(),
        "podcast" => icons.podcast.clone(),
        "clip" => icons.clip.clone(),
        "playlist" => icons.playlist.clone(),
        "album" => icons.album.clone(),
        _ => Image::default(),
    }
}

fn pcard(c: &LCard, icons: &Icons) -> PCard {
    let (month, day, weekday) = c.date.clone().unwrap_or_default();
    let icon = c.extra.strip_prefix("icon:").map(|n| icon_for(n, icons));
    PCard {
        title: c.title.clone().into(),
        subtitle: c.subtitle.clone().into(),
        sub2: if icon.is_some() { "icon".into() } else { c.sub2.clone().into() },
        cover: icon.unwrap_or_default(),
        cover2: Image::default(),
        round: c.round,
        explicit: c.explicit,
        bg: color(c.bg, Color::from_rgb_u8(0x33, 0x33, 0x33)),
        fg: color(c.fg, Color::from_rgb_u8(0xff, 0xff, 0xff)),
        month: month.into(),
        day: day.into(),
        weekday: weekday.into(),
    }
}

pub(super) fn prow(t: &Track, pos: Option<&String>) -> PRow {
    PRow {
        id: t.id.clone().into(),
        title: if t.version.is_empty() { t.title.clone() } else { format!("{} {}", t.title, t.version) }.into(),
        subtitle: if t.artists.is_empty() { t.album_title.clone() } else { t.artists.clone() }.into(),
        cover: Image::default(),
        explicit: t.explicit,
        pos: pos.cloned().unwrap_or_default().into(),
    }
}

/// «Сегодня», «Вчера», «24 ноября», у прошлых лет с годом.
pub(super) fn episode_day(day: NaiveDate, today: NaiveDate) -> String {
    if day == today {
        return "Сегодня".into();
    }
    if today.pred_opt() == Some(day) {
        return "Вчера".into();
    }
    let text = format!("{} {}", day.day(), landing::MONTHS[day.month0() as usize]);
    if day.year() == today.year() { text } else { format!("{text} {} г.", day.year()) }
}

/// Текст вкладки «О подкасте», «О книге», «О сказке».
pub(super) fn about_text(a: &api::Album, about: &api::AlbumAbout) -> String {
    let mut out = vec![about.description.clone()];
    let names = a.artist_list.iter().map(|x| x.name.as_str()).collect::<Vec<_>>();
    if !names.is_empty() {
        out.push(format!("{}: {}", if names.len() > 1 { "Чтецы" } else { "Чтец" }, names.join(", ")));
    }
    let labels = about.labels.iter().map(|l| l.1.as_str()).collect::<Vec<_>>();
    if !labels.is_empty() {
        let title = match (a.kind.as_str(), labels.len() > 1) {
            ("podcast", false) => "Издатель",
            ("podcast", true) => "Издатели",
            (_, false) => "Лейбл",
            (_, true) => "Лейблы",
        };
        out.push(format!("{title}: {}", labels.join(", ")));
    }
    if about.explicit {
        out.push("Возрастное ограничение: 18+".into());
    }
    out.retain(|s| !s.is_empty());
    out.join("\n\n")
}

/// Блок на экране с треками `rows`; у продолжения длинного списка нет заголовка.
pub(super) fn pblock(b: &Block, rows: Range<usize>, icons: &Icons) -> PBlock {
    let first = rows.start;
    let cards: Vec<PCard> = b.shown_cards().iter().map(|c| pcard(c, icons)).collect();
    let mut rows: Vec<PRow> = rows.map(|i| prow(&b.tracks[i], b.pos.get(i))).collect();
    if b.dates {
        let today = chrono::Local::now().date_naive();
        for (row, t) in rows.iter_mut().zip(&b.tracks[first..]) {
            row.subtitle = t.pub_date.map(|day| episode_day(day, today)).unwrap_or_default().into();
        }
    }
    // В альбоме оригинал подписывает только треки с другим составом исполнителей.
    if b.kind == NUMBERED {
        rows.iter_mut().filter(|r| r.subtitle.as_str() == b.subtitle).for_each(|r| r.subtitle = "".into());
    }
    let chips: Vec<SharedString> = b.tabs.iter().map(|t| SharedString::from(t.0.as_str())).collect();
    PBlock {
        kind: b.kind,
        title: if first == 0 { b.title.clone().into() } else { SharedString::default() },
        subtitle: b.subtitle.clone().into(),
        more: first == 0 && b.more.is_some(),
        cards: ModelRc::from(Rc::new(VecModel::from(cards))),
        rows: ModelRc::from(Rc::new(VecModel::from(rows))),
        chips: ModelRc::from(Rc::new(VecModel::from(chips))),
        chip: b.chip as i32,
        image: Image::default(),
        text: b.text.clone().into(),
        bg: color(b.bg, Color::from_rgb_u8(0x55, 0x55, 0x55)),
        liked: b.liked,
        disliked: b.disliked,
    }
}

/// Размер картинки в точках экрана для блока.
fn card_dp(kind: i32) -> f32 {
    match kind {
        MIXES => 96.0,
        PROMO | BANNERS | ABOUT | RELEASES => 400.0,
        WAVE => 56.0,
        CONCERTS | GRID => 200.0,
        PAIR | ROWS | TILES => 72.0,
        VIBES => 400.0,
        _ => 140.0,
    }
}

pub(super) fn load_block_images(blocks: &Rc<VecModel<PBlock>>, bi: usize, b: &Block, shown_rows: Range<usize>, scale: f32) {
    let Some(pb) = blocks.row_data(bi) else { return };
    let px = |dp: f32| ((dp * scale).round() as u32).clamp(1, 1000);
    IMAGES.with(|images| {
        if let Some(uri) = &b.image {
            let size = px(if b.kind == LIKES_HEAD { 84.0 } else { 420.0 });
            let (m, url) = (blocks.clone(), api::pic(uri, size));
            images.get(&url, size, move |img| {
                if let Some(mut row) = m.row_data(bi) {
                    row.image = img.clone();
                    m.set_row_data(bi, row);
                }
            });
        }
        let cards = pb.cards.clone();
        let size = px(card_dp(b.kind));
        for (i, c) in b.shown_cards().iter().enumerate() {
            if c.extra.starts_with("icon:") {
                continue;
            }
            for (slot, uri) in c.covers.iter().filter(|u| !u.is_empty()).take(2).enumerate() {
                let m = cards.clone();
                let url = if b.kind == BANNERS { api::pic_wide(uri) } else { api::pic(uri, size) };
                images.get(&url, size, move |img| {
                    if let Some(mut row) = m.row_data(i) {
                        if slot == 0 {
                            row.cover = img.clone();
                        } else {
                            row.cover2 = img.clone();
                        }
                        m.set_row_data(i, row);
                    }
                });
            }
        }
        let rows = pb.rows.clone();
        let size = px(52.0);
        for (i, t) in b.tracks[shown_rows].iter().enumerate() {
            let Some(url) = crate::covers::track_url(t, size) else { continue };
            let m = rows.clone();
            images.get(&url, size, move |img| {
                if let Some(mut row) = m.row_data(i) {
                    row.cover = img.clone();
                    m.set_row_data(i, row);
                }
            });
        }
    });
}

