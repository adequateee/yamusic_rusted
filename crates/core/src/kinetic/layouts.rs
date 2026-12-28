//! 38 процедурных типографических композиций для нативного режима кинетических текстов.
//!
//! Особенности вёрстки:
//! - Эдлибы в скобках `(...)` / `[...]` автоматически выносятся в отдельный верхний слой,
//!   чтобы главная фраза оставалась крупной, чистой и читаемой (без 5-этажной каши).
//! - Точная посимвольная оценка ширины даёт плотные журнальные и постерные строки без пустых дыр.
//! - Контрастные пары «плотная заливка + полый контур», моушн-декор (плашки, рамки, линии)
//!   и призрачные контурные эхо-дубли на заднем плане.

use std::f32::consts::{PI, TAU};

use super::ViewportMode;

/// Общее количество композиций.
pub const LAYOUT_COUNT: usize = 38;

/// Названия всех 38 композиций для интерфейса настроек.
pub const LAYOUT_NAMES: [&str; LAYOUT_COUNT] = [
    "Герой",           // 0: Hero
    "Центр",           // 1: Center
    "Стопка",          // 2: Stack
    "Колонна",         // 3: Column
    "Диагональ",       // 4: Diag
    "Подъём",          // 5: Climb
    "Лестница",        // 6: Stair
    "Зигзаг",          // 7: Zigzag
    "Волна",           // 8: Wave
    "Дуга",            // 9: Arc
    "Чаша",            // 10: ArchDown
    "Кольцо",          // 11: Ring
    "Спираль",         // 12: Spiral
    "Ромб",            // 13: Diamond
    "Пирамида",        // 14: Pyramid
    "Крест",           // 15: Cross
    "Веер",            // 16: Fan
    "Раскол",          // 17: Split
    "Два экрана",      // 18: SplitScreen
    "Два края",        // 19: Sides
    "Угол",            // 20: Corner
    "Края",            // 21: Bookends
    "Сэндвич",         // 22: Sandwich
    "Билборд",         // 23: Billboard
    "Заголовок",       // 24: Headline
    "Обложка журнала", // 25: Magazine
    "Журнал",          // 26: Editorial
    "Глава",           // 27: Chapter
    "Цитата",          // 28: Quote
    "Буквица",         // 29: Initial
    "Башня",           // 30: Tower
    "Столбы",          // 31: Pillars
    "Сетка",           // 32: Grid
    "Знамя",           // 33: Banners
    "Бегущая строка",  // 34: Marquee
    "Эхо",             // 35: Echo
    "Зеркало",         // 36: Mirror
    "Хаос",            // 37: Chaos
];

/// Группы для фильтров композиций (`-2` = динамичные, `-3` = кино/спокойные, `-4` = постерные).
const DYNAMIC_LAYOUTS: &[usize] = &[0, 4, 5, 6, 7, 8, 11, 12, 16, 17, 18, 19, 34, 35, 37];
const CINEMA_LAYOUTS: &[usize] = &[1, 9, 10, 13, 14, 21, 22, 26, 27, 28, 36];
const POSTER_LAYOUTS: &[usize] = &[0, 2, 3, 15, 20, 23, 24, 25, 29, 30, 31, 32, 33];

/// Предрассчитанный слот одного слова на сцене.
#[derive(Clone, Debug)]
pub(super) struct WordSlot {
    pub(super) text: String,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) rot: f32,
    pub(super) base_scale: f32,
    /// Роль: `0` — обычный, `1` — акцентный, `2` — служебный/второстепенный.
    pub(super) role: i32,
    /// Индекс шрифта (`0`: YS Headline, `1`: Kinetic Outline, `3`: Kinetic Display,
    /// `4`: Georgia, `5`: Consolas).
    pub(super) font: i32,
    /// Декор: `0` — нет, `1` — плашка-маркер, `2` — контурная рамка, `3` — акцентная линия.
    pub(super) deco: i32,
    pub(super) t_start: f32,
    pub(super) t_end: f32,
    pub(super) phase: f32,
    pub(super) col_frac: f32,
}

/// Полный результат раскладки строки: слоты слов, вынесенные эдлибы и параметры эхо-слоя.
#[derive(Clone, Debug)]
pub(super) struct BuiltLine {
    pub(super) slots: Vec<WordSlot>,
    /// Эдлибы из скобок `( ... )`, отформатированные для правого верхнего угла.
    pub(super) adlib: String,
    /// Текст для призрачного контурного эхо-дубля позади главной строки (пусто — если без эхо).
    pub(super) ghost_text: String,
    /// Шрифт эхо-дубля (`1` = Kinetic Outline).
    pub(super) ghost_font: i32,
}

/// Отделяет эдлибы в скобках `(...)` / `[...]` от главной строки.
/// Если строка целиком состоит из скобок, просто снимает их и оставляет как основную.
pub(super) fn split_adlibs(raw: &str) -> (String, String) {
    let mut main_buf = String::with_capacity(raw.len());
    let mut adlibs: Vec<String> = Vec::new();
    let mut cur_adlib = String::new();
    let mut depth = 0usize;

    for ch in raw.chars() {
        match ch {
            '(' | '[' => {
                if depth == 0 {
                    cur_adlib.clear();
                } else {
                    cur_adlib.push(ch);
                }
                depth += 1;
            }
            ')' | ']' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let t = cur_adlib.trim();
                    if !t.is_empty() {
                        adlibs.push(t.to_string());
                    }
                    cur_adlib.clear();
                    main_buf.push(' ');
                } else {
                    cur_adlib.push(ch);
                }
            }
            _ => {
                if depth > 0 {
                    cur_adlib.push(ch);
                } else {
                    main_buf.push(ch);
                }
            }
        }
    }
    if depth > 0 && !cur_adlib.trim().is_empty() {
        adlibs.push(cur_adlib.trim().to_string());
    }

    let main_clean: String = main_buf.split_whitespace().collect::<Vec<_>>().join(" ");
    let main_letters = main_clean.chars().filter(|c| c.is_alphanumeric()).count();
    if main_letters < 2 {
        // Вся строка была внутри скобок: не теряем её, показываем как основную.
        let fallback = if adlibs.is_empty() {
            raw.trim().to_string()
        } else {
            adlibs.join(" ")
        };
        return (fallback, String::new());
    }

    let adlib_str = if adlibs.is_empty() {
        String::new()
    } else {
        let joined = adlibs.join("  ·  ").to_uppercase();
        format!("( {joined} )")
    };
    (main_clean, adlib_str)
}

/// Детерминированный выбор композиции (`0..LAYOUT_COUNT`) без повторения подряд.
pub(super) fn pick_layout(line_idx: usize, text: &str, prev_layout: usize, mode: i32) -> usize {
    if (0..LAYOUT_COUNT as i32).contains(&mode) {
        return mode as usize;
    }
    let pool: Option<&[usize]> = match mode {
        -2 => Some(DYNAMIC_LAYOUTS),
        -3 => Some(CINEMA_LAYOUTS),
        -4 => Some(POSTER_LAYOUTS),
        _ => None,
    };

    let mut h: u64 = 14695981039346656037 ^ (line_idx as u64).wrapping_mul(0x9e3779b97f4a7c15);
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(1099511628211);
    }

    if let Some(list) = pool {
        let mut pick = list[(h as usize) % list.len()];
        if pick == prev_layout && list.len() > 1 {
            let step = 1 + ((h >> 8) as usize % (list.len() - 1));
            let pos = list.iter().position(|&v| v == pick).unwrap_or(0);
            pick = list[(pos + step) % list.len()];
        }
        return pick;
    }

    let mut pick = (h as usize) % LAYOUT_COUNT;
    if pick == prev_layout {
        pick = (pick + 1 + ((h >> 8) as usize % (LAYOUT_COUNT - 1))) % LAYOUT_COUNT;
    }
    pick
}

/// Проверка на короткое служебное слово (RU/EN).
fn is_minor_word(word: &str) -> bool {
    let clean: String = word.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_lowercase).collect();
    if clean.chars().count() <= 2 {
        return true;
    }
    matches!(
        clean.as_str(),
        "the" | "and" | "for" | "but" | "not" | "you" | "are" | "was" | "with" | "that" | "this" | "from" | "have"
            | "что" | "как" | "это" | "или" | "для" | "над" | "под" | "при" | "про" | "без" | "так" | "вот" | "где" | "кто"
    )
}

/// Группирует длинную строку в 1..=8 визуальных токенов, склеивая короткие предлоги со следующим словом.
pub(super) fn tokenize_line(text: &str) -> Vec<String> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    if raw.is_empty() {
        return Vec::new();
    }
    // Всегда склеиваем короткие предлоги (1–2 буквы) со следующим словом, чтобы не было сирот «В» / «А» в конце ряда.
    let mut merged: Vec<String> = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let cur = raw[i];
        if i + 1 < raw.len() && raw.len() >= 4 && cur.chars().count() <= 2 && is_minor_word(cur) {
            merged.push(format!("{cur} {}", raw[i + 1]));
            i += 2;
        } else {
            merged.push(cur.to_string());
            i += 1;
        }
    }
    while merged.len() > 8 {
        let mut next = Vec::with_capacity(merged.len().div_ceil(2));
        let mut k = 0;
        while k < merged.len() {
            if k + 1 < merged.len() && (merged[k].chars().count() + merged[k + 1].chars().count()) <= 16 {
                next.push(format!("{} {}", merged[k], merged[k + 1]));
                k += 2;
            } else {
                next.push(merged[k].clone());
                k += 1;
            }
        }
        if next.len() == merged.len() {
            break;
        }
        merged = next;
    }
    merged
}

/// Оценка визуальной ширины строки в условных единицах `em` (с учётом широких жирных глифов).
fn visual_width_em(s: &str) -> f32 {
    s.chars()
        .map(|c| match c {
            ' ' => 0.36,
            'I' | 'i' | 'l' | '1' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | '`' => 0.42,
            '(' | ')' | '[' | ']' | '-' | '–' | '/' => 0.52,
            'W' | 'M' | 'Ж' | 'Ш' | 'Щ' | 'Ю' | 'Ф' | 'Ы' | 'М' | 'Д' | '—' => 1.08,
            'w' | 'm' | 'ж' | 'ш' | 'щ' | 'ю' | 'ф' | 'ы' => 0.96,
            c if c.is_uppercase() => 0.84,
            _ => 0.72,
        })
        .sum::<f32>()
        .max(0.7)
}

fn word_weight(word: &str) -> f32 {
    let letters = word.chars().filter(|c| c.is_alphanumeric()).count().max(2) as f32;
    let punct_bonus = match word.chars().last() {
        Some('.' | '!' | '?') => 3.5,
        Some(',' | ';' | ':' | '—' | '-') => 2.2,
        _ => 0.0,
    };
    letters + punct_bonus
}

/// Разбивает токены на визуальные ряды по реальной визуальной ширине (без лишних переносов!).
fn wrap_rows(tokens: &[String], max_em: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut width = 0.0f32;
    for (i, tok) in tokens.iter().enumerate() {
        let w = visual_width_em(tok);
        let need = if current.is_empty() { w } else { width + 0.55 + w };
        if !current.is_empty() && need > max_em {
            rows.push(std::mem::take(&mut current));
            width = w;
            current.push(i);
        } else {
            width = need;
            current.push(i);
        }
    }
    if !current.is_empty() {
        rows.push(current);
    }
    rows
}

/// Подбирает шрифт и контрастную пару «плотный гротеск + полый контур».
fn pick_word_font(
    font_style: u8,
    outline_accents: bool,
    idx: usize,
    total: usize,
    role: i32,
    layout: usize,
    line_idx: usize,
) -> i32 {
    // На однострочных эхо-композициях в чётных строках держим центр плотным,
    // чтобы контурный фон-эхо сверху/снизу не смешивался в кашу с контурными словами.
    let ghost_candidate = matches!(layout % LAYOUT_COUNT, 1 | 23 | 34 | 35) && line_idx.is_multiple_of(2);
    let split_tail = total >= 3 && idx >= (total * 2) / 3;
    let invert_half = line_idx % 3 == 2 && total >= 3 && idx < total / 2;
    let is_outline_slot = outline_accents && !ghost_candidate && (role == 1 || split_tail || invert_half);

    match font_style {
        // 0: YS Headline + полые контурные акценты
        0 => if is_outline_slot { 1 } else { 0 },
        // 1: Весь текст — Kinetic Outline
        1 => 1,
        // 2: Чистый YS Headline без контуров (киношный стиль)
        2 => 0,
        // 3: Постерный Kinetic Display + идеально совпадающий по метрикам Kinetic Outline
        3 => if is_outline_slot { 1 } else { 3 },
        // 4: Чистая антиква Georgia (по явному выбору пользователя)
        4 => 4,
        // 5: Моно Consolas
        5 => 5,
        // 6: Микс (Авто) — только современные гротески: YS Headline + Kinetic Display + Kinetic Outline
        _ => {
            if is_outline_slot {
                1
            } else if line_idx.is_multiple_of(2) {
                3
            } else {
                0
            }
        }
    }
}

/// Подбирает моушн-декор (`0` — нет, `1` — плашка-маркер, `2` — рамка, `3` — подчёркивание).
fn pick_word_deco(layout: usize, idx: usize, hero_idx: usize, font: i32, line_idx: usize) -> i32 {
    // На полых контурных шрифтах плашку-маркер не ставим — контур красив сам по себе.
    let is_outline_font = font == 1 || font == 2;
    if idx != hero_idx {
        return 0;
    }
    match layout {
        // Билборд, Заголовок, Глава, Знамя, Бегущая строка -> маркер или линия
        23 | 24 | 33 | 34 if !is_outline_font => if line_idx.is_multiple_of(2) { 1 } else { 3 },
        // Обложка журнала, Журнал, Угол, Раскол -> рамка или линия
        20 | 25 | 26 | 27 => if line_idx.is_multiple_of(2) { 2 } else { 3 },
        // Стопка, Колонна, Герой, Хаос -> периодическая плашка-маркер для вау-эффекта
        0 | 2 | 3 | 17 | 37 if !is_outline_font && line_idx.is_multiple_of(3) => 1,
        // Центр, Волна, Эхо -> аккуратная линия-акцент иногда
        1 | 8 | 35 if line_idx % 3 == 1 => 3,
        _ => 0,
    }
}

/// Строит композицию для любого из 38 стилей (`0..38`), с отделением эдлибов и эхо-дублями.
pub(super) fn build_line_slots(
    raw_text: &str,
    layout: usize,
    line_idx: usize,
    font_style: u8,
    outline_accents: bool,
    viewport: ViewportMode,
) -> BuiltLine {
    let (clean_main, adlib) = split_adlibs(raw_text);
    let use_caps = font_style != 4 && font_style != 5;
    let display_main = if use_caps { clean_main.to_uppercase() } else { clean_main.clone() };
    let tokens = tokenize_line(&display_main);
    let n = tokens.len();
    if n == 0 {
        return BuiltLine { slots: Vec::new(), adlib, ghost_text: String::new(), ghost_font: 1 };
    }

    // Распределяем пословные тайминги на первые 84% строки.
    let weights: Vec<f32> = tokens.iter().map(|t| word_weight(t)).collect();
    let total_w: f32 = weights.iter().sum::<f32>().max(1.0);
    let mut spans = Vec::with_capacity(n);
    let mut acc = 0.0f32;
    for w in &weights {
        let t0 = (acc / total_w) * 0.82;
        acc += *w;
        let t1 = (acc / total_w) * 0.94;
        spans.push((t0, t1.max(t0 + 0.09).min(1.0)));
    }

    let hero_idx = tokens
        .iter()
        .enumerate()
        .max_by_key(|(i, t)| {
            let minor = is_minor_word(t);
            let len = t.chars().filter(|c| c.is_alphanumeric()).count();
            !minor as usize * 100 + len * 4 + *i
        })
        .map_or(0, |(i, _)| i);

    let role_of = |i: usize| -> i32 {
        if i == hero_idx {
            1
        } else if is_minor_word(&tokens[i]) && n > 2 {
            2
        } else {
            0
        }
    };

    let font_of = |i: usize, role: i32| pick_word_font(font_style, outline_accents, i, n, role, layout, line_idx);
    let deco_of = |i: usize, font: i32| pick_word_deco(layout, i, hero_idx, font, line_idx);

    let is_split = viewport == ViewportMode::Split;
    let is_portrait = viewport == ViewportMode::Portrait;
    // В половинном режиме (обложка слева) и портретном режиме строки компактнее,
    // чтобы слова не залезали на обложку и края.
    let (em_scale, max_row_w) = match viewport {
        ViewportMode::Landscape => (1.0, 0.88),
        ViewportMode::Split => (0.72, 0.82),
        ViewportMode::Portrait => (0.45, 0.80),
    };
    let mut slots: Vec<WordSlot> = Vec::with_capacity(n);

    match layout % LAYOUT_COUNT {
        // 0: Hero — мощная широкая строка с гигантским ударным акцентом.
        0 => {
            let rows = wrap_rows(&tokens, 16.0 * em_scale);
            place_rows(&tokens, &rows, &spans, &role_of, &font_of, &deco_of, 0.50, 0.21, 1.12, max_row_w, |_, _| (0.0, 0.0), &mut slots);
            if let Some(hero) = slots.get_mut(hero_idx) {
                hero.base_scale = (hero.base_scale * 1.18).min(1.58);
            }
        }
        // 1: Center — киношная широкая монолитная строка (как на референсных обоях!).
        1 => {
            let rows = wrap_rows(&tokens, 26.0 * em_scale);
            place_rows(&tokens, &rows, &spans, &role_of, &font_of, &deco_of, 0.50, 0.19, 1.10, max_row_w, |_, _| (0.0, 0.0), &mut slots);
        }
        // 2: Stack — плотная постерная стопка со встречным сдвигом.
        2 => {
            let rows = wrap_rows(&tokens, 10.5 * em_scale);
            let rc = rows.len().max(1);
            let step = (0.56 / rc as f32).clamp(0.14, 0.20);
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                let cx = if r.is_multiple_of(2) { 0.44 } else { 0.56 };
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, cx, start_y + r as f32 * step, 1.08, 0.0, max_row_w * 0.90, &mut slots);
            }
        }
        // 3: Column — строгая вертикальная колонка по центру.
        3 => {
            let rows = wrap_rows(&tokens, 9.5 * em_scale);
            let rc = rows.len().max(1);
            let step = (0.58 / rc as f32).clamp(0.13, 0.20);
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, 0.50, start_y + r as f32 * step, 1.12, 0.0, max_row_w * 0.84, &mut slots);
            }
        }
        // 4: Diag — диагональ сверху-слева вниз-вправо (или зеркально).
        4 => {
            let mirror = line_idx % 2 == 1;
            let rows = wrap_rows(&tokens, 9.5 * em_scale);
            let rc = rows.len().max(1);
            let step = (0.52 / rc as f32).clamp(0.13, 0.20);
            let start_y = 0.47 - step * (rc as f32 - 1.0) * 0.5;
            let span_x = if is_portrait { 0.14 } else { 0.24 };
            for (r, row) in rows.iter().enumerate() {
                let frac = if rc == 1 { 0.0 } else { (r as f32 / (rc - 1) as f32) - 0.5 };
                let cx = 0.50 + frac * if mirror { -span_x } else { span_x };
                let rot = if mirror { 3.5 } else { -3.5 };
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, cx, start_y + r as f32 * step, 1.04, rot, max_row_w * 0.78, &mut slots);
            }
        }
        // 5: Climb — стремительный подъём с ростом масштаба.
        5 => {
            let rows = wrap_rows(&tokens, 11.0 * em_scale);
            let rc = rows.len().max(1);
            let step = (0.48 / rc as f32).clamp(0.13, 0.20);
            let start_y = 0.54 + step * (rc as f32 - 1.0) * 0.36;
            let span_x = if is_portrait { 0.12 } else { 0.20 };
            for (r, row) in rows.iter().enumerate() {
                let frac = if rc == 1 { 0.0 } else { (r as f32 / (rc - 1) as f32) - 0.5 };
                let cx = 0.50 + frac * span_x;
                let y = (start_y - r as f32 * step).clamp(0.20, 0.76);
                let boost = 0.92 + 0.24 * (r as f32 / rc as f32);
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, cx, y, boost, -2.5, max_row_w * 0.80, &mut slots);
            }
        }
        // 6: Stair — ступени слева направо сверху вниз.
        6 => {
            let rows = wrap_rows(&tokens, 8.5 * em_scale);
            let rc = rows.len().max(1);
            let step = (0.54 / rc as f32).clamp(0.12, 0.19);
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                let u = if rc == 1 { 0.5 } else { r as f32 / (rc - 1) as f32 };
                let cx = if is_portrait { 0.38 + u * 0.24 } else { 0.32 + u * 0.36 };
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, cx, start_y + r as f32 * step, 1.02, 0.0, max_row_w * 0.68, &mut slots);
            }
        }
        // 7: Zigzag — резкие перескоки по ярусам.
        7 => {
            let rows = wrap_rows(&tokens, 9.0 * em_scale);
            let rc = rows.len().max(1);
            let step = (0.56 / rc as f32).clamp(0.12, 0.19);
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            let (lx, rx) = if is_portrait { (0.40, 0.60) } else { (0.34, 0.66) };
            for (r, row) in rows.iter().enumerate() {
                let cx = if r.is_multiple_of(2) { lx } else { rx };
                let rot = if r.is_multiple_of(2) { -3.5 } else { 3.5 };
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, cx, start_y + r as f32 * step, 1.04, rot, max_row_w * 0.66, &mut slots);
            }
        }
        // 8: Wave — синусоида по горизонтали.
        8 => {
            let rows = wrap_rows(&tokens, 22.0 * em_scale);
            place_rows(
                &tokens,
                &rows,
                &spans,
                &role_of,
                &font_of,
                &deco_of,
                0.50,
                0.20,
                1.04,
                max_row_w,
                |col, cols| {
                    let u = if cols <= 1 { 0.0 } else { col as f32 / (cols - 1) as f32 };
                    ((u * TAU).sin() * 0.05, (u * TAU).cos() * 4.5)
                },
                &mut slots,
            );
        }
        // 9: Arc — выпуклая вверх киношная дуга.
        9 => {
            let rows = wrap_rows(&tokens, 21.0 * em_scale);
            place_rows(
                &tokens,
                &rows,
                &spans,
                &role_of,
                &font_of,
                &deco_of,
                0.50,
                0.20,
                1.04,
                max_row_w,
                |col, cols| {
                    let c = if cols <= 1 { 0.0 } else { (col as f32 / (cols - 1) as f32) * 2.0 - 1.0 };
                    (c * c * 0.068 - 0.025, c * 7.0)
                },
                &mut slots,
            );
        }
        // 10: ArchDown — чаша / перевёрнутая дуга.
        10 => {
            let rows = wrap_rows(&tokens, 21.0 * em_scale);
            place_rows(
                &tokens,
                &rows,
                &spans,
                &role_of,
                &font_of,
                &deco_of,
                0.50,
                0.20,
                1.04,
                max_row_w,
                |col, cols| {
                    let c = if cols <= 1 { 0.0 } else { (col as f32 / (cols - 1) as f32) * 2.0 - 1.0 };
                    (-c * c * 0.068 + 0.025, -c * 7.0)
                },
                &mut slots,
            );
        }
        // 11: Ring — овал вокруг центра.
        11 => {
            for i in 0..n {
                let ang = -PI * 0.5 + (i as f32 / n.max(1) as f32) * TAU;
                let rx = if is_portrait {
                    0.18
                } else if is_split {
                    0.22
                } else if n <= 3 {
                    0.24
                } else {
                    0.29
                };
                let ry = if is_portrait {
                    0.25
                } else if n <= 3 {
                    0.18
                } else {
                    0.23
                };
                push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, 0.50 + ang.cos() * rx, 0.48 + ang.sin() * ry, ang.cos() * 7.0, 0.90, n, &mut slots);
            }
        }
        // 12: Spiral — сходящаяся к центру спираль.
        12 => {
            let base_r = if is_portrait {
                0.20
            } else if is_split {
                0.24
            } else {
                0.30
            };
            let ry_k = if is_portrait { 1.15 } else { 0.78 };
            for i in 0..n {
                let u = if n <= 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
                let ang = -PI * 0.75 + u * TAU * 0.85;
                let r = base_r * (1.0 - u * 0.56);
                let scale = 0.80 + 0.42 * u;
                push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, 0.50 + ang.cos() * r, 0.48 + ang.sin() * r * ry_k, ang.sin() * 6.5, scale, n, &mut slots);
            }
        }
        // 13: Diamond — ромб.
        13 => {
            let rows = split_by_pattern(&tokens, &[1, 2, 1, 2, 1]);
            let rc = rows.len().max(1);
            let step = (0.56 / rc as f32).clamp(0.13, 0.20);
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                let mid_dist = ((r as f32) - (rc as f32 - 1.0) * 0.5).abs();
                let boost = (1.16 - mid_dist * 0.12).clamp(0.84, 1.20);
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, 0.50, start_y + r as f32 * step, boost, 0.0, max_row_w, &mut slots);
            }
        }
        // 14: Pyramid — узкая вершина, мощная база.
        14 => {
            let rows = split_by_pattern(&tokens, &[1, 2, 3, 4]);
            let rc = rows.len().max(1);
            let step = (0.54 / rc as f32).clamp(0.14, 0.21);
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                let boost = 0.88 + 0.18 * (r as f32 / rc as f32);
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, 0.50, start_y + r as f32 * step, boost, 0.0, max_row_w, &mut slots);
            }
        }
        // 15: Cross — центральная горизонталь (или 2 компактных ряда) + полюса сверху и снизу.
        15 => {
            if n <= 2 {
                let rows = wrap_rows(&tokens, 18.0 * em_scale);
                place_rows(&tokens, &rows, &spans, &role_of, &font_of, &deco_of, 0.50, 0.20, 1.12, max_row_w, |_, _| (0.0, 0.0), &mut slots);
            } else {
                push_free_slot(&tokens, 0, &spans, &role_of, &font_of, &deco_of, 0.50, 0.21, 0.0, 0.94, n, &mut slots);
                let mid: Vec<usize> = (1..n - 1).collect();
                let mid_toks: Vec<String> = mid.iter().map(|&i| tokens[i].clone()).collect();
                let mid_rows: Vec<Vec<usize>> = wrap_rows(&mid_toks, 18.0 * em_scale)
                    .into_iter()
                    .map(|r| r.into_iter().map(|k| mid[k]).collect())
                    .collect();
                place_rows(&tokens, &mid_rows, &spans, &role_of, &font_of, &deco_of, 0.50, 0.16, 1.06, max_row_w, |_, _| (0.0, 0.0), &mut slots);
                push_free_slot(&tokens, n - 1, &spans, &role_of, &font_of, &deco_of, 0.50, 0.77, 0.0, 0.96, n, &mut slots);
            }
        }
        // 16: Fan — веер.
        16 => {
            let spread = if is_portrait {
                0.19
            } else if is_split {
                0.26
            } else {
                0.33
            };
            for i in 0..n {
                let c = if n <= 1 { 0.0 } else { (i as f32 / (n - 1) as f32) * 2.0 - 1.0 };
                push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, 0.50 + c * spread, 0.42 + c * c * 0.18, c * 13.0, 0.94, n, &mut slots);
            }
        }
        // 17: Split — раскол по 4 зонам.
        17 => {
            let lx = if is_portrait {
                0.38
            } else if is_split {
                0.32
            } else {
                0.28
            };
            let rx = 1.0 - lx;
            let corners = [(lx, 0.30), (rx, 0.30), (lx, 0.66), (rx, 0.66)];
            for i in 0..n {
                let (cx, cy) = corners[i % 4];
                let dy = (i / 4) as f32 * 0.11;
                let rot = if i % 2 == 0 { -3.0 } else { 3.0 };
                push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, cx, (cy + dy).min(0.78), rot, 0.96, n, &mut slots);
            }
        }
        // 18: SplitScreen — две половины с контрастом (в портретном режиме — верх и низ).
        18 => {
            let half = (n / 2).max(1);
            if is_portrait {
                let step = (0.58 / n.max(1) as f32).clamp(0.085, 0.14);
                let start_y = 0.48 - step * (n as f32 - 1.0) * 0.5 - 0.025;
                for idx in 0..half {
                    push_free_slot(&tokens, idx, &spans, &role_of, &font_of, &deco_of, 0.44, start_y + idx as f32 * step, -1.6, 1.0, n, &mut slots);
                }
                for idx in half..n {
                    push_free_slot(&tokens, idx, &spans, &role_of, &font_of, &deco_of, 0.56, start_y + idx as f32 * step + 0.05, 1.6, 0.92, n, &mut slots);
                }
            } else {
                let lx = if is_split { 0.33 } else { 0.30 };
                let rx = 1.0 - lx;
                for (k, idx) in (0..half).enumerate() {
                    let y = 0.48 + (k as f32 - (half as f32 - 1.0) * 0.5) * 0.16;
                    push_free_slot(&tokens, idx, &spans, &role_of, &font_of, &deco_of, lx, y, -1.8, 1.04, n, &mut slots);
                }
                let rlen = n.saturating_sub(half);
                for (k, idx) in (half..n).enumerate() {
                    let y = 0.48 + (k as f32 - (rlen as f32 - 1.0) * 0.5) * 0.16;
                    push_free_slot(&tokens, idx, &spans, &role_of, &font_of, &deco_of, rx, y, 1.8, 0.94, n, &mut slots);
                }
            }
        }
        // 19: Sides — чередование лево/право.
        19 => {
            let lx = if is_portrait {
                0.38
            } else if is_split {
                0.32
            } else {
                0.27
            };
            let rx = 1.0 - lx;
            let step = (0.58 / n.max(1) as f32).clamp(0.10, 0.18);
            let start_y = 0.48 - step * (n as f32 - 1.0) * 0.5;
            for i in 0..n {
                let x = if i.is_multiple_of(2) { lx } else { rx };
                push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, x, start_y + i as f32 * step, 0.0, 0.96, n, &mut slots);
            }
        }
        // 20: Corner — акцентный блок в углу кадра.
        20 => {
            let rows = wrap_rows(&tokens, 12.0 * em_scale);
            let left_side = !is_split && line_idx.is_multiple_of(2);
            let top_side = (line_idx / 2).is_multiple_of(2);
            let cx = if is_portrait {
                if line_idx.is_multiple_of(2) { 0.44 } else { 0.56 }
            } else if left_side {
                0.38
            } else {
                0.58
            };
            let cy = if top_side { 0.36 } else { 0.60 };
            let rc = rows.len().max(1);
            let step = 0.15;
            let start_y = cy - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, cx, start_y + r as f32 * step, 1.0, 0.0, max_row_w * 0.78, &mut slots);
            }
        }
        // 21: Bookends — мощные крайние слова, тихая середина.
        21 => {
            let rows = wrap_rows(&tokens, 20.0 * em_scale);
            place_rows(&tokens, &rows, &spans, &role_of, &font_of, &deco_of, 0.50, 0.19, 0.98, max_row_w, |_, _| (0.0, 0.0), &mut slots);
            if let Some(first) = slots.first_mut() {
                first.base_scale = (first.base_scale * 1.24).min(1.52);
            }
            if n > 1 {
                if let Some(last) = slots.last_mut() {
                    last.base_scale = (last.base_scale * 1.24).min(1.52);
                }
            }
        }
        // 22: Sandwich — тонкий верх, мощная начинка, тонкий низ.
        22 => {
            let rows = split_by_pattern(&tokens, &[2, 1, 2, 2]);
            let rc = rows.len().max(1);
            let step = (0.54 / rc as f32).clamp(0.14, 0.21);
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                let boost = if r == 1 { 1.32 } else { 0.84 };
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, 0.50, start_y + r as f32 * step, boost, 0.0, max_row_w, &mut slots);
            }
        }
        // 23: Billboard — широкий плакат (в 1–2 ряда, в портрете плотной стопкой).
        23 => {
            let rows = wrap_rows(&tokens, 24.0 * em_scale);
            let rc = rows.len().max(1);
            let step = if is_portrait {
                (0.50 / rc as f32).clamp(0.13, 0.19)
            } else {
                0.21
            };
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                let boost = if r + 1 == rc { 1.20 } else { 1.02 };
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, 0.50, start_y + r as f32 * step, boost, 0.0, max_row_w, &mut slots);
            }
        }
        // 24: Headline — жирный заголовок + подзаголовок.
        24 => {
            let split = (n / 2).max(1);
            let top: Vec<usize> = (0..split).collect();
            let bot: Vec<usize> = (split..n).collect();
            place_single_row(&tokens, &top, &spans, &role_of, &font_of, &deco_of, 0.50, 0.40, 1.24, 0.0, max_row_w, &mut slots);
            if !bot.is_empty() {
                place_single_row(&tokens, &bot, &spans, &role_of, &font_of, &deco_of, 0.50, 0.59, 0.90, 0.0, max_row_w, &mut slots);
            }
        }
        // 25: Magazine — гигантский центр + тонкие подписи сверху/снизу.
        25 => {
            let before: Vec<usize> = (0..hero_idx).collect();
            let after: Vec<usize> = ((hero_idx + 1)..n).collect();
            if !before.is_empty() {
                place_single_row(&tokens, &before, &spans, &role_of, &font_of, &deco_of, 0.50, 0.29, 0.82, 0.0, max_row_w * 0.90, &mut slots);
            }
            place_single_row(&tokens, &[hero_idx], &spans, &role_of, &font_of, &deco_of, 0.50, 0.49, 1.42, 0.0, max_row_w, &mut slots);
            if !after.is_empty() {
                place_single_row(&tokens, &after, &spans, &role_of, &font_of, &deco_of, 0.50, 0.69, 0.84, 0.0, max_row_w * 0.90, &mut slots);
            }
        }
        // 26: Editorial — журнальная асимметрия.
        26 => {
            let rows = wrap_rows(&tokens, 13.0 * em_scale);
            let rc = rows.len().max(1);
            let step = (0.52 / rc as f32).clamp(0.14, 0.21);
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                let cx = if r == 0 { 0.42 } else if r + 1 == rc { 0.58 } else { 0.50 };
                let boost = if r == 0 { 1.16 } else { 0.94 };
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, cx, start_y + r as f32 * step, boost, 0.0, max_row_w * 0.84, &mut slots);
            }
        }
        // 27: Chapter — тихий зачин + широкое название.
        27 => {
            if n == 1 {
                place_single_row(&tokens, &[0], &spans, &role_of, &font_of, &deco_of, 0.50, 0.48, 1.35, 0.0, max_row_w, &mut slots);
            } else {
                place_single_row(&tokens, &[0], &spans, &role_of, &font_of, &deco_of, 0.50, 0.33, 0.78, 0.0, max_row_w * 0.70, &mut slots);
                let rest: Vec<usize> = (1..n).collect();
                let rest_toks: Vec<String> = rest.iter().map(|&i| tokens[i].clone()).collect();
                let mapped: Vec<Vec<usize>> = wrap_rows(&rest_toks, 18.0 * em_scale)
                    .into_iter()
                    .map(|r| r.into_iter().map(|k| rest[k]).collect())
                    .collect();
                for (r, row) in mapped.iter().enumerate() {
                    place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, 0.50, 0.52 + r as f32 * 0.17, 1.18, 0.0, max_row_w, &mut slots);
                }
            }
        }
        // 28: Quote — воздушная цитата.
        28 => {
            let rows = wrap_rows(&tokens, 18.0 * em_scale);
            place_rows(&tokens, &rows, &spans, &role_of, &font_of, &deco_of, 0.50, 0.18, 0.96, max_row_w, |_, _| (0.0, -1.8), &mut slots);
        }
        // 29: Initial — крупное первое слово слева + каскад справа (в портрете — сверху + столбик снизу).
        29 => {
            if n == 1 {
                place_single_row(&tokens, &[0], &spans, &role_of, &font_of, &deco_of, 0.50, 0.48, 1.40, 0.0, max_row_w, &mut slots);
            } else if is_portrait {
                push_free_slot(&tokens, 0, &spans, &role_of, &font_of, &deco_of, 0.50, 0.27, -1.5, 1.22, n, &mut slots);
                let rest = n - 1;
                let step = (0.42 / rest.max(1) as f32).clamp(0.085, 0.13);
                let start_y = 0.44;
                for (k, i) in (1..n).enumerate() {
                    push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, 0.50, (start_y + k as f32 * step).min(0.80), 0.0, 0.90, n, &mut slots);
                }
            } else {
                push_free_slot(&tokens, 0, &spans, &role_of, &font_of, &deco_of, 0.31, 0.46, -2.0, 1.28, n, &mut slots);
                let rest = n - 1;
                let step = (0.48 / rest.max(1) as f32).clamp(0.11, 0.17);
                let start_y = 0.48 - step * (rest as f32 - 1.0) * 0.5;
                for (k, i) in (1..n).enumerate() {
                    push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, 0.65, start_y + k as f32 * step, 0.0, 0.92, n, &mut slots);
                }
            }
        }
        // 30: Tower — башня.
        30 => {
            let step = (0.62 / n.max(1) as f32).clamp(0.095, 0.18);
            let start_y = 0.48 - step * (n as f32 - 1.0) * 0.5;
            for i in 0..n {
                push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, 0.50, start_y + i as f32 * step, 0.0, 0.96, n, &mut slots);
            }
        }
        // 31: Pillars — две колонны (в портрете при малом числе слов — одна колонка).
        31 => {
            if is_portrait && n <= 5 {
                let step = (0.58 / n.max(1) as f32).clamp(0.10, 0.16);
                let start_y = 0.48 - step * (n as f32 - 1.0) * 0.5;
                for i in 0..n {
                    push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, 0.50, start_y + i as f32 * step, 0.0, 0.94, n, &mut slots);
                }
            } else {
                let lx = if is_portrait {
                    0.35
                } else if is_split {
                    0.33
                } else {
                    0.30
                };
                let rx = 1.0 - lx;
                let rows_per_col = n.div_ceil(2).max(1);
                let step = (0.54 / rows_per_col as f32).clamp(0.12, 0.19);
                let start_y = 0.48 - step * (rows_per_col as f32 - 1.0) * 0.5;
                for i in 0..n {
                    let x = if i.is_multiple_of(2) { lx } else { rx };
                    push_free_slot(&tokens, i, &spans, &role_of, &font_of, &deco_of, x, start_y + (i / 2) as f32 * step, 0.0, 0.94, n, &mut slots);
                }
            }
        }
        // 32: Grid — ровная сетка.
        32 => {
            let cols = if is_portrait && n <= 3 {
                1
            } else if is_portrait || n <= 4 || is_split {
                2
            } else {
                3
            };
            let rows_n = n.div_ceil(cols).max(1);
            let step_y = (0.52 / rows_n as f32).clamp(0.14, 0.21);
            let start_y = 0.48 - step_y * (rows_n as f32 - 1.0) * 0.5;
            for r in 0..rows_n {
                let row: Vec<usize> = ((r * cols)..((r + 1) * cols).min(n)).collect();
                place_single_row(&tokens, &row, &spans, &role_of, &font_of, &deco_of, 0.50, start_y + r as f32 * step_y, 0.98, 0.0, max_row_w, &mut slots);
            }
        }
        // 33: Banners — широкие полосы-знамёна.
        33 => {
            let rows = wrap_rows(&tokens, 16.0 * em_scale);
            let rc = rows.len().max(1);
            let step = (0.52 / rc as f32).clamp(0.15, 0.21);
            let start_y = 0.48 - step * (rc as f32 - 1.0) * 0.5;
            for (r, row) in rows.iter().enumerate() {
                let cx = if r.is_multiple_of(2) { 0.47 } else { 0.53 };
                place_single_row(&tokens, row, &spans, &role_of, &font_of, &deco_of, cx, start_y + r as f32 * step, 1.12, -1.5, max_row_w, &mut slots);
            }
        }
        // 34: Marquee — широкая монолитная бегущая лента в одну-две строки (в портрете компактнее).
        34 => {
            let rows = wrap_rows(&tokens, 28.0 * em_scale);
            place_rows(&tokens, &rows, &spans, &role_of, &font_of, &deco_of, 0.50, 0.20, 1.12, max_row_w, |_, _| (0.0, 0.0), &mut slots);
        }
        // 35: Echo — нарастающий каскад с эхо-эффектом.
        35 => {
            let rows = wrap_rows(&tokens, 22.0 * em_scale);
            place_rows(&tokens, &rows, &spans, &role_of, &font_of, &deco_of, 0.50, 0.19, 1.06, max_row_w, |_, _| (0.0, 0.0), &mut slots);
            for (k, s) in slots.iter_mut().enumerate() {
                let frac = if n <= 1 { 1.0 } else { k as f32 / (n - 1) as f32 };
                s.base_scale = (s.base_scale * (0.82 + 0.42 * frac)).clamp(0.68, 1.54);
            }
        }
        // 36: Mirror — симметричная бабочка.
        36 => {
            let rows = wrap_rows(&tokens, 20.0 * em_scale);
            place_rows(
                &tokens,
                &rows,
                &spans,
                &role_of,
                &font_of,
                &deco_of,
                0.50,
                0.19,
                1.02,
                max_row_w,
                |col, cols| {
                    let c = if cols <= 1 { 0.0 } else { (col as f32 / (cols - 1) as f32) * 2.0 - 1.0 };
                    (c.abs() * 0.045 - 0.02, c * 5.0)
                },
                &mut slots,
            );
        }
        // 37: Chaos — постерный коллаж.
        _ => {
            let rows = wrap_rows(&tokens, 15.0 * em_scale);
            place_rows(
                &tokens,
                &rows,
                &spans,
                &role_of,
                &font_of,
                &deco_of,
                0.50,
                0.20,
                1.08,
                max_row_w,
                |col, _| {
                    let h = ((line_idx * 31 + col * 17) % 11) as f32 - 5.0;
                    (h * 0.007, h * 1.9)
                },
                &mut slots,
            );
            for (k, s) in slots.iter_mut().enumerate() {
                let mult = if k.is_multiple_of(2) { 1.12 } else { 0.88 };
                s.base_scale = (s.base_scale * mult).clamp(0.66, 1.54);
            }
        }
    }

    if n <= 2 {
        let max_s = if is_portrait { 1.32 } else { 1.52 };
        for s in &mut slots {
            s.base_scale = (s.base_scale * 1.14).min(max_s);
        }
    } else if is_portrait {
        for s in &mut slots {
            s.base_scale = s.base_scale.min(1.28);
        }
    }

    // Убираем любые пересечения между словами и выход за края сцены с учётом реальных размеров глифов.
    resolve_overlaps(&mut slots, viewport);

    // Призрачные контурные эхо-дубли показываем ТОЛЬКО на чистой однострочной центральной
    // композиции БЕЗ контурных слов (плотный текст в центре + тонкий контур сверху/снизу = без каши).
    let (y_min, y_max) = slots.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), s| (lo.min(s.y), hi.max(s.y)));
    let single_centered_row = !slots.is_empty()
        && (y_max - y_min) < 0.055
        && slots.iter().all(|s| (0.41..=0.55).contains(&s.y));
    let has_outline_words = slots.iter().any(|s| s.font == 1 || s.font == 2);
    let wants_ghost = matches!(layout % LAYOUT_COUNT, 1 | 23 | 34 | 35)
        && single_centered_row
        && !has_outline_words
        && font_style != 1
        && display_main.chars().count() <= 38;
    let ghost_text = if wants_ghost { display_main } else { String::new() };

    BuiltLine { slots, adlib, ghost_text, ghost_font: 1 }
}

/// Консервативные полуширина и полувысота слота в координатах сцены `[0..1] × [0..1]`
/// (учитывают реальный `base-font`, ширину жирных глифов, `pad-x/y`, декор, поворот и пульс баса).
pub(super) fn slot_half_extents(s: &WordSlot, viewport: ViewportMode) -> (f32, f32) {
    let em = visual_width_em(&s.text);
    let (em_w, row_h) = match viewport {
        ViewportMode::Landscape => (0.072, 0.118),
        ViewportMode::Split => (0.084, 0.118),
        ViewportMode::Portrait => (0.110, 0.088),
    };
    let deco_w = if s.deco == 1 || s.deco == 2 { 0.036 } else { 0.022 };
    let deco_h = if s.deco == 1 || s.deco == 2 { 0.026 } else { 0.016 };
    let hw0 = (em * em_w * s.base_scale + deco_w) * 0.5;
    let hh0 = (row_h * s.base_scale + deco_h) * 0.5;
    let rad = s.rot.to_radians();
    let (sn, cs) = (rad.sin().abs(), rad.cos().abs());
    (hw0 * cs + hh0 * sn, hw0 * sn + hh0 * cs)
}

/// Гарантированно раздвигает пересекающиеся слова и вписывает всю композицию в сцену.
fn resolve_overlaps(slots: &mut [WordSlot], viewport: ViewportMode) {
    if slots.is_empty() {
        return;
    }
    let (min_x, max_x) = match viewport {
        ViewportMode::Portrait => (0.06, 0.94),
        ViewportMode::Landscape | ViewportMode::Split => (0.04, 0.96),
    };
    const MIN_Y: f32 = 0.14;
    const MAX_Y: f32 = 0.84;
    const GAP_X: f32 = 0.012;
    const GAP_Y: f32 = 0.016;

    let clamp_slot = |s: &mut WordSlot| {
        let (mut hw, mut hh) = slot_half_extents(s, viewport);
        let max_hw = (max_x - min_x) * 0.5;
        let max_hh = (MAX_Y - MIN_Y) * 0.5;
        if hw > max_hw && hw > 1e-4 {
            s.base_scale = (s.base_scale * (max_hw / hw) * 0.96).max(0.36);
            (hw, hh) = slot_half_extents(s, viewport);
        }
        if hh > max_hh && hh > 1e-4 {
            s.base_scale = (s.base_scale * (max_hh / hh) * 0.96).max(0.36);
            (hw, hh) = slot_half_extents(s, viewport);
        }
        let lo_x = (min_x + hw).min(0.5);
        let hi_x = (max_x - hw).max(0.5);
        let lo_y = (MIN_Y + hh).min(0.48);
        let hi_y = (MAX_Y - hh).max(0.48);
        s.x = s.x.clamp(lo_x, hi_x);
        s.y = s.y.clamp(lo_y, hi_y);
    };

    for s in slots.iter_mut() {
        clamp_slot(s);
    }

    let len = slots.len();
    if len <= 1 {
        return;
    }

    for iter in 0..64 {
        let mut had_overlap = false;
        for i in 0..len {
            for j in (i + 1)..len {
                let (hwi, hhi) = slot_half_extents(&slots[i], viewport);
                let (hwj, hhj) = slot_half_extents(&slots[j], viewport);
                let dx = slots[j].x - slots[i].x;
                let dy = slots[j].y - slots[i].y;
                let ox = (hwi + hwj + GAP_X) - dx.abs();
                let oy = (hhi + hhj + GAP_Y) - dy.abs();
                if ox > 0.0 && oy > 0.0 {
                    had_overlap = true;
                    // На ранних итерациях стараемся разводить слова одного ряда по X; если тесно — уходим и по Y.
                    let prefer_x = iter < 24 && dy.abs() < 0.032 && ox < oy * 2.2;
                    if prefer_x || ox <= oy {
                        let dir = if dx.abs() > 1e-4 { dx.signum() } else { 1.0 };
                        let shift = ox * 0.52 + 0.002;
                        slots[i].x -= dir * shift;
                        slots[j].x += dir * shift;
                    } else {
                        let dir = if dy.abs() > 1e-4 { dy.signum() } else { 1.0 };
                        let shift = oy * 0.52 + 0.002;
                        slots[i].y -= dir * shift;
                        slots[j].y += dir * shift;
                    }
                    clamp_slot(&mut slots[i]);
                    clamp_slot(&mut slots[j]);
                }
            }
        }
        if !had_overlap {
            break;
        }
        // Если слова упёрлись в края сцены и всё ещё не помещаются — мягко уменьшаем масштаб всей строки.
        if iter % 6 == 5 {
            for s in slots.iter_mut() {
                s.base_scale = (s.base_scale * 0.90).max(0.36);
                clamp_slot(s);
            }
        }
    }
}

fn split_by_pattern(tokens: &[String], pattern: &[usize]) -> Vec<Vec<usize>> {
    let mut rows = Vec::new();
    let mut i = 0;
    let mut p = 0;
    while i < tokens.len() {
        let take = pattern[p % pattern.len()].max(1);
        let end = (i + take).min(tokens.len());
        rows.push((i..end).collect());
        i = end;
        p += 1;
    }
    rows
}

#[allow(clippy::too_many_arguments)]
fn push_free_slot(
    tokens: &[String],
    idx: usize,
    spans: &[(f32, f32)],
    role_of: &impl Fn(usize) -> i32,
    font_of: &impl Fn(usize, i32) -> i32,
    deco_of: &impl Fn(usize, i32) -> i32,
    x: f32,
    y: f32,
    rot: f32,
    scale_mult: f32,
    total: usize,
    out: &mut Vec<WordSlot>,
) {
    let role = role_of(idx);
    let role_scale = match role {
        1 => 1.18,
        2 => 0.86,
        _ => 1.0,
    };
    let em = visual_width_em(&tokens[idx]);
    let fit = if em > 7.5 { 7.5 / em } else { 1.0 };
    let s = (role_scale * scale_mult * fit).clamp(0.58, 1.50);
    let (t_start, t_end) = spans[idx];
    let font = font_of(idx, role);
    let col_frac = if total <= 1 { 0.5 } else { idx as f32 / (total - 1) as f32 };
    out.push(WordSlot {
        text: tokens[idx].clone(),
        x: x.clamp(0.15, 0.85),
        y: y.clamp(0.15, 0.83),
        rot: rot.clamp(-16.0, 16.0),
        base_scale: s,
        role,
        font,
        deco: deco_of(idx, font),
        t_start,
        t_end,
        phase: idx as f32 * 0.85,
        col_frac,
    });
}

#[allow(clippy::too_many_arguments)]
fn place_rows(
    tokens: &[String],
    rows: &[Vec<usize>],
    spans: &[(f32, f32)],
    role_of: &impl Fn(usize) -> i32,
    font_of: &impl Fn(usize, i32) -> i32,
    deco_of: &impl Fn(usize, i32) -> i32,
    center_x: f32,
    base_step_y: f32,
    scale_mult: f32,
    max_row_w: f32,
    per_col: impl Fn(usize, usize) -> (f32, f32),
    out: &mut Vec<WordSlot>,
) {
    let row_count = rows.len().max(1);
    let step_y = (base_step_y * (if row_count >= 3 { 0.84 } else { 1.0 })).min(0.54 / row_count as f32);
    let start_y = 0.48 - step_y * (row_count as f32 - 1.0) * 0.5;
    for (r, row) in rows.iter().enumerate() {
        let y = start_y + r as f32 * step_y;
        let base_len = out.len();
        place_single_row(tokens, row, spans, role_of, font_of, deco_of, center_x, y, scale_mult, 0.0, max_row_w, out);
        let cols = row.len();
        for (c, slot) in out[base_len..].iter_mut().enumerate() {
            let (dy, rot) = per_col(c, cols);
            slot.y = (slot.y + dy).clamp(0.15, 0.83);
            slot.rot = (slot.rot + rot).clamp(-16.0, 16.0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn place_single_row(
    tokens: &[String],
    row: &[usize],
    spans: &[(f32, f32)],
    role_of: &impl Fn(usize) -> i32,
    font_of: &impl Fn(usize, i32) -> i32,
    deco_of: &impl Fn(usize, i32) -> i32,
    center_x: f32,
    y: f32,
    scale_mult: f32,
    rot: f32,
    max_row_w: f32,
    out: &mut Vec<WordSlot>,
) {
    // Точная посимвольная ширина в долях сцены: слова стоят плотно, без нелепых пустых провалов.
    let mut widths: Vec<f32> = Vec::with_capacity(row.len());
    let mut scales: Vec<f32> = Vec::with_capacity(row.len());
    for &idx in row {
        let role = role_of(idx);
        let role_scale = match role {
            1 => 1.12,
            2 => 0.90,
            _ => 1.0,
        };
        let s = (role_scale * scale_mult).clamp(0.70, 1.44);
        let em = visual_width_em(&tokens[idx]);
        // Реальная ширина 1 em с учётом жирного шрифта, pad-x и запаса под пульс баса.
        let w = em * 0.076 * s + 0.020;
        scales.push(s);
        widths.push(w);
    }

    let gap = 0.024f32;
    let total_w: f32 = widths.iter().sum::<f32>() + gap * row.len().saturating_sub(1) as f32;
    let fit = if total_w > max_row_w { max_row_w / total_w } else { 1.0 };

    let fitted_total = total_w * fit;
    let margin = (1.0 - max_row_w) * 0.5;
    let min_left = margin.max(0.05);
    let max_left = (1.0 - min_left - fitted_total).max(min_left);
    let mut cursor = (center_x - fitted_total * 0.5).clamp(min_left, max_left);
    let cols = row.len();

    for (pos_in_row, &idx) in row.iter().enumerate() {
        let w = widths[pos_in_row] * fit;
        let s = (scales[pos_in_row] * fit).clamp(0.46, 1.46);
        let (t_start, t_end) = spans[idx];
        let role = role_of(idx);
        let font = font_of(idx, role);
        let col_frac = if cols <= 1 { 0.5 } else { pos_in_row as f32 / (cols - 1) as f32 };
        out.push(WordSlot {
            text: tokens[idx].clone(),
            x: (cursor + w * 0.5).clamp(0.06, 0.94),
            y: y.clamp(0.15, 0.83),
            rot: rot.clamp(-16.0, 16.0),
            base_scale: s,
            role,
            font,
            deco: deco_of(idx, font),
            t_start,
            t_end,
            phase: idx as f32 * 0.85,
            col_frac,
        });
        cursor += w + gap * fit;
    }
}
