//! Общие форматтеры: склонения, разряды чисел, форматы времени и дат.

/// Названия месяцев в родительном падеже.
pub const MONTHS: [&str; 12] = [
    "января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря",
];

/// Склонение слова по числу без самого числа.
pub fn plural_word<'a>(n: u64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let (m10, m100) = (n % 10, n % 100);
    if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    }
}

/// Число с разрядами и склонённым словом.
pub fn plural(n: u64, one: &str, few: &str, many: &str) -> String {
    format!("{} {}", group_digits(n), plural_word(n, one, few, many))
}

/// «6 441 232»: разряды через пунктуационный пробел U+2008.
pub fn group_digits(n: u64) -> String {
    let d = n.to_string();
    let mut out = String::with_capacity(d.len() + d.len() / 3 * 3);
    for (i, ch) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push('\u{2008}');
        }
        out.push(ch);
    }
    out
}

/// Форматировать число треков со склонением.
pub fn tracks_word(n: u64) -> String {
    plural(n, "трек", "трека", "треков")
}

/// Форматировать число слушателей в месяц.
pub fn listeners_word(n: u64) -> String {
    format!("{} в месяц", plural(n, "слушатель", "слушателя", "слушателей"))
}

/// Форматировать секунды как `MM:SS`.
pub fn mmss(secs: f32) -> String {
    let s = secs.max(0.0) as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Форматировать миллисекунды как `MM:SS` с округлением.
pub fn mm_ss(ms: u64) -> String {
    let s = ms.saturating_add(500) / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Разбирает дату релиза и переводит в московское время (UTC+3).
/// Поддерживает RFC 3339, `±HHMM`, наивный `YYYY-MM-DDTHH:MM(:SS)` (как UTC → MSK) и чистую дату `YYYY-MM-DD`.
pub fn moscow_date(iso: &str) -> Option<(u32, u32, u32)> {
    use chrono::{DateTime, Datelike as _, FixedOffset, NaiveDate, NaiveDateTime};
    let s = iso.trim();
    if s.is_empty() {
        return None;
    }
    let msk = FixedOffset::east_opt(3 * 3600)?;
    if let Ok(dt) = DateTime::parse_from_rfc3339(s)
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%z"))
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%z"))
        .or_else(|_| DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M%z"))
    {
        let local = dt.with_timezone(&msk);
        return Some((u32::try_from(local.year()).ok()?, local.month(), local.day()));
    }
    if s.contains('T') {
        let naive = NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
            .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S"))
            .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M"))
            .ok()?;
        let utc = naive.and_utc();
        let local = utc.with_timezone(&msk);
        return Some((u32::try_from(local.year()).ok()?, local.month(), local.day()));
    }
    let d = NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()?;
    Some((u32::try_from(d.year()).ok()?, d.month(), d.day()))
}

/// Дата релиза по Москве: «13 октября 2026 г.».
pub fn release_date(iso: &str) -> String {
    let Some((y, m, d)) = moscow_date(iso) else { return String::new() };
    format!("{d} {} {y} г.", MONTHS[m as usize - 1])
}

/// Дата без года в текущем году: «13 октября» или «13 октября 2025».
pub fn date_ru(iso: &str) -> String {
    use chrono::{Datelike as _, NaiveDate};
    let mut it = iso.get(..10).unwrap_or("").split('-').map(|p| p.parse::<u32>().ok());
    let (Some(Some(y)), Some(Some(m)), Some(Some(d))) = (it.next(), it.next(), it.next()) else {
        return String::new();
    };
    let Ok(yi) = i32::try_from(y) else { return String::new() };
    if NaiveDate::from_ymd_opt(yi, m, d).is_none() {
        return String::new();
    }
    let this_year = chrono::Local::now().year() as u32;
    if y == this_year {
        format!("{d} {}", MONTHS[m as usize - 1])
    } else {
        format!("{d} {} {y}", MONTHS[m as usize - 1])
    }
}

/// «Продолжительность»: `time.hours` и `time.minutes-left` через пробел, часы и минуты — с
/// округлением вниз (функция `J` модуля), каждая часть только если больше нуля.
pub fn hours_minutes(sec: u64) -> String {
    let (h, m) = (sec / 3600, sec / 60 % 60);
    let mut parts = Vec::new();
    if h > 0 {
        parts.push(format!("{h} {}", plural_word(h, "час", "часа", "часов")));
    }
    if m > 0 {
        parts.push(format!("{m} {}", plural_word(m, "минута", "минуты", "минут")));
    }
    parts.join(" ")
}

/// «4,5 часа», «4 часа», «45 минут» — как в «Любимых исполнителях».
pub fn listen_time(secs: u64) -> String {
    if secs < 3570 {
        let m = secs.saturating_add(30) / 60;
        return format!("{m} {}", plural_word(m, "минута", "минуты", "минут"));
    }
    let halves = secs.saturating_add(900) / 1800;
    let (h, half) = (halves / 2, halves % 2 == 1);
    if half {
        format!("{h},5 часа")
    } else {
        format!("{h} {}", plural_word(h, "час", "часа", "часов"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_and_minutes() {
        assert_eq!(hours_minutes(2 * 3600 + 5 * 60 + 59), "2 часа 5 минут");
        assert_eq!(hours_minutes(3600), "1 час");
        assert_eq!(hours_minutes(11 * 3600 + 21 * 60), "11 часов 21 минута");
        assert_eq!(hours_minutes(30), "");
    }

    #[test]
    fn listen_times() {
        assert_eq!(listen_time(2700), "45 минут");
        assert_eq!(listen_time(3570), "1 час");
        assert_eq!(listen_time(3599), "1 час");
        assert_eq!(listen_time(4 * 3600), "4 часа");
        assert_eq!(listen_time(4 * 3600 + 1800), "4,5 часа");
        assert_eq!(listen_time(5 * 3600 + 100), "5 часов");
    }

    #[test]
    fn words() {
        assert_eq!(tracks_word(1), "1 трек");
        assert_eq!(tracks_word(3), "3 трека");
        assert_eq!(tracks_word(11), "11 треков");
        assert_eq!(listeners_word(1964082), "1\u{2008}964\u{2008}082 слушателя в месяц");
    }

    #[test]
    fn durations() {
        assert_eq!(mm_ss(0), "00:00");
        assert_eq!(mm_ss(65_400), "01:05");
        assert_eq!(mm_ss(65_600), "01:06");
        assert_eq!(mmss(125.9), "02:05");
        assert_eq!(mmss(-3.0), "00:00");
    }

    #[test]
    fn moscow_dates_and_date_ru_validation() {
        assert_eq!(release_date("2026-10-29T21:00:00+00:00"), "30 октября 2026 г.");
        assert_eq!(release_date("2026-10-29T21:00:00+03:00"), "29 октября 2026 г.");
        assert_eq!(release_date("2026-10-29T21:00"), "30 октября 2026 г.");
        assert_eq!(release_date("2026-10-29"), "29 октября 2026 г.");
        assert_eq!(date_ru("2025-02-30"), "");
        assert_eq!(date_ru("2025-05-00"), "");
        assert_eq!(date_ru("2024-02-29"), "29 февраля 2024");
    }
}
