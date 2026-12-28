//! 22 процедурных стиля переходов (вход слов и уход предыдущей строки) для кинетической типографики.

use std::f32::consts::{PI, TAU};

/// Общее количество стилей переходов.
pub const TRANSITION_COUNT: usize = 22;

/// Названия всех 22 переходов для UI настроек кинетики.
pub const TRANSITION_NAMES: [&str; TRANSITION_COUNT] = [
    "Подъём",       // 0: Rise
    "Падение",      // 1: Drop
    "Влёт",         // 2: Fly
    "Удар",         // 3: Slam
    "Прыжок",       // 4: Pop
    "Наезд",        // 5: Zoom
    "Проявление",   // 6: Fade
    "Вращение",     // 7: Spin
    "Переворот",    // 8: Flip
    "Дверь",        // 9: Swing
    "Волна",        // 10: Wave
    "Водопад",      // 11: Cascade
    "Столкновение", // 12: Collide
    "Раскол",       // 13: Split
    "Орбита",       // 14: Orbit
    "Гравитация",   // 15: Gravity
    "Резина",       // 16: Rubber
    "Сжатие",       // 17: Squash
    "Разгон",       // 18: Stretch
    "Срез",         // 19: Skew
    "Шторка",       // 20: Wipe
    "Диафрагма",    // 21: Iris
];

/// Группы для режимов фильтрации (`-2` = плавные, `-3` = ударные).
const SMOOTH_TRANSITIONS: &[usize] = &[0, 6, 9, 10, 11, 14, 20, 21];
const ENERGETIC_TRANSITIONS: &[usize] = &[1, 2, 3, 4, 5, 7, 8, 12, 13, 15, 16, 17, 18, 19];

/// Детерминированный выбор перехода (`0..TRANSITION_COUNT`) по режиму настроек без повторов подряд.
pub(super) fn pick_transition(line_idx: usize, text: &str, prev: usize, mode: i32) -> usize {
    if (0..TRANSITION_COUNT as i32).contains(&mode) {
        return mode as usize;
    }
    let pool: Option<&[usize]> = match mode {
        -2 => Some(SMOOTH_TRANSITIONS),
        -3 => Some(ENERGETIC_TRANSITIONS),
        _ => None,
    };

    let mut h: u64 = 0xcbf29ce484222325 ^ (line_idx as u64).wrapping_mul(0x517cc1b727220a95);
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }

    if let Some(list) = pool {
        let mut pick = list[(h as usize) % list.len()];
        if pick == prev && list.len() > 1 {
            let step = 1 + ((h >> 12) as usize % (list.len() - 1));
            let pos = list.iter().position(|&v| v == pick).unwrap_or(0);
            pick = list[(pos + step) % list.len()];
        }
        return pick;
    }

    let mut pick = (h as usize) % TRANSITION_COUNT;
    if pick == prev {
        pick = (pick + 1 + ((h >> 10) as usize % (TRANSITION_COUNT - 1))) % TRANSITION_COUNT;
    }
    pick
}

/// Трансформация входа слова: возвращает `(dx, dy, scale_mult, d_rot, alpha_mult)`.
/// При `appear == 1.0` гарантированно сходится к `(0.0, 0.0, 1.0, 0.0, 1.0)`.
pub(super) fn enter_transform(transition: usize, appear: f32, idx: usize, total: usize, col_frac: f32) -> (f32, f32, f32, f32, f32) {
    let t = appear.clamp(0.0, 1.0);
    if t >= 0.9999 {
        return (0.0, 0.0, 1.0, 0.0, 1.0);
    }
    let ease = ease_out_cubic(t);
    let back = ease_out_back(t);
    let inv = 1.0 - ease;
    let inv_back = 1.0 - back;
    let side = if idx.is_multiple_of(2) { -1.0 } else { 1.0 };
    let center_dir = (col_frac - 0.5) * 2.0; // -1..+1
    let alpha = (t * 1.45).clamp(0.0, 1.0);

    match transition % TRANSITION_COUNT {
        // 0: Rise — мягкий подъём снизу с лёгкой пружиной.
        0 => (0.0, inv_back * 0.075, 0.84 + 0.16 * back, 0.0, alpha),
        // 1: Drop — падение сверху с мягким отскоком.
        1 => (0.0, -inv_back * 0.11, 0.90 + 0.10 * back, side * inv * 4.0, alpha),
        // 2: Fly — стремительный влёт с чередующихся боков.
        2 => (side * inv * 0.18, -inv * 0.02, 0.88 + 0.12 * ease, side * inv * 8.0, alpha),
        // 3: Slam — мощный удар из глубины.
        3 => (0.0, -inv * 0.015, 1.0 + inv * 0.72, side * inv * 5.0, (t * 2.2).clamp(0.0, 1.0)),
        // 4: Pop — упругий поп из точки с перелётом.
        4 => (0.0, 0.0, (0.18 + 0.82 * back).max(0.1), 0.0, (t * 1.8).clamp(0.0, 1.0)),
        // 5: Zoom — кинематографический наезд от центра.
        5 => (-center_dir * inv * 0.08, 0.0, 0.45 + 0.55 * ease, 0.0, alpha),
        // 6: Fade — чистое киношное проявление почти без смещения.
        6 => (0.0, inv * 0.012, 0.96 + 0.04 * ease, 0.0, ease_out_quad(t)),
        // 7: Spin — влёт с раскруткой.
        7 => (0.0, inv * 0.04, 0.55 + 0.45 * back, side * inv * 42.0, alpha),
        // 8: Flip — резкое раскрытие (вертикальный переворот-захлоп).
        8 => (0.0, inv * 0.055 * side, 0.60 + 0.40 * back, side * inv * 24.0, (t * 1.7).clamp(0.0, 1.0)),
        // 9: Swing — маятниковый разворот как распахивающаяся дверь.
        9 => (-0.08 * inv, inv * 0.02, 0.85 + 0.15 * back, -inv * 22.0, alpha),
        // 10: Wave — волновой прилив по синусу.
        10 => (0.0, (t * PI).sin() * 0.035 * inv + inv * 0.06, 0.88 + 0.12 * ease, (inv * TAU).sin() * 6.0, alpha),
        // 11: Cascade — ступенчатый водопад сверху-слева.
        11 => {
            let step = (idx as f32 / total.max(1) as f32) * 0.04;
            (-inv * (0.06 + step), -inv * (0.07 + step), 0.86 + 0.14 * back, -inv * 6.0, alpha)
        }
        // 12: Collide — слова слетаются с двух сторон навстречу друг другу.
        12 => {
            let dir = if col_frac < 0.5 { -1.0 } else { 1.0 };
            (dir * inv_back * 0.16, 0.0, 0.92 + 0.08 * back, dir * inv * 7.0, alpha)
        }
        // 13: Split — раскрытие из центра сцены в стороны.
        13 => (-center_dir * inv_back * 0.12, -inv * 0.02, 0.72 + 0.28 * back, -center_dir * inv * 8.0, alpha),
        // 14: Orbit — вход по дуге орбиты.
        14 => {
            let ang = inv * 1.45 * side;
            let r = 0.13 * inv;
            (ang.sin() * r, (1.0 - ang.cos()) * r * 0.8, 0.76 + 0.24 * ease, ang * 18.0, alpha)
        }
        // 15: Gravity — ускоренное падение сверху с отскоком приземления.
        15 => {
            let b = ease_out_bounce(t);
            (0.0, -(1.0 - b) * 0.14, 0.94 + 0.06 * b, side * (1.0 - b) * 4.0, (t * 2.0).clamp(0.0, 1.0))
        }
        // 16: Rubber — резиновая пружина с затухающими колебаниями.
        16 => {
            let el = ease_out_elastic(t);
            (0.0, (1.0 - el) * 0.05, (0.65 + 0.35 * el).clamp(0.4, 1.45), (1.0 - el) * 8.0 * side, (t * 2.0).clamp(0.0, 1.0))
        }
        // 17: Squash — сплющенный импульс при приземлении.
        17 => {
            let pulse = (t * PI).sin() * (1.0 - t) * 0.28;
            (0.0, inv * 0.08, 0.75 + 0.25 * ease + pulse, 0.0, alpha)
        }
        // 18: Stretch — разгон слева с растяжением и торможением.
        18 => (-inv * 0.20, 0.0, 1.0 + inv * 0.28, -inv * 9.0, (t * 1.6).clamp(0.0, 1.0)),
        // 19: Skew — резкий диагональный срез.
        19 => (inv * 0.14 * side, inv * 0.07, 0.90 + 0.10 * back, side * inv * 16.0, alpha),
        // 20: Wipe — чистое появление шторкой слева направо.
        20 => (-inv * 0.055, 0.0, 0.96 + 0.04 * ease, 0.0, ease_out_quad(t)),
        // 21: Iris — раскрытие из центрального фокуса.
        _ => (-center_dir * inv * 0.05, inv * 0.03, 0.35 + 0.65 * back, 0.0, (t * 1.7).clamp(0.0, 1.0)),
    }
}

/// Трансформация ухода предыдущей строки: возвращает `(dx, dy, scale_mult, d_rot, alpha_mult)`.
pub(super) fn exit_transform(transition: usize, t: f32, idx: usize, total: usize, seed_x: f32) -> (f32, f32, f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let ease = ease_in_cubic(t);
    let fade = (1.0 - t).powf(1.45);
    let side = if idx.is_multiple_of(2) { -1.0 } else { 1.0 };
    let center_dir = if seed_x < 0.5 { -1.0 } else { 1.0 };
    let spread = (idx as f32 / total.max(1) as f32) * 0.03;

    match transition % TRANSITION_COUNT {
        0 => (0.0, -0.095 * ease, 1.0 - 0.12 * ease, 0.0, fade),
        1 => (0.0, 0.12 * ease, 1.0 - 0.10 * ease, side * 6.0 * ease, fade),
        2 => (-side * 0.22 * ease, -0.03 * ease, 1.0 - 0.12 * ease, -side * 10.0 * ease, fade),
        3 => (0.0, 0.02 * ease, 1.0 - 0.38 * ease, side * 5.0 * ease, (1.0 - t).powf(1.8)),
        4 => (0.0, -0.03 * ease, 1.0 - 0.45 * ease, 0.0, fade),
        5 => (center_dir * 0.14 * ease, -0.04 * ease, 1.0 + 0.48 * ease, 0.0, fade),
        6 => (0.0, -0.025 * ease, 1.0 - 0.04 * ease, 0.0, 1.0 - ease_out_quad(t)),
        7 => (0.0, -0.05 * ease, 1.0 - 0.35 * ease, -side * 44.0 * ease, fade),
        8 => (0.0, -0.07 * ease * side, 1.0 - 0.30 * ease, -side * 24.0 * ease, fade),
        9 => (0.11 * ease, -0.02 * ease, 1.0 - 0.16 * ease, 20.0 * ease, fade),
        10 => (0.0, (-0.08 - (idx as f32).sin() * 0.03) * ease, 1.0 - 0.10 * ease, 8.0 * ease * side, fade),
        11 => ((0.06 + spread) * ease, (0.08 + spread) * ease, 1.0 - 0.14 * ease, 6.0 * ease, fade),
        12 => (center_dir * 0.20 * ease, 0.0, 1.0 - 0.15 * ease, center_dir * 9.0 * ease, fade),
        13 => (center_dir * 0.18 * ease, -0.04 * ease, 1.0 + 0.12 * ease, center_dir * 12.0 * ease, fade),
        14 => {
            let ang = ease * 1.4 * side;
            (ang.sin() * 0.14, -ang.cos().abs() * 0.08 * ease, 1.0 - 0.22 * ease, ang * 22.0, fade)
        }
        15 => (side * 0.03 * ease, 0.18 * ease, 1.0 - 0.08 * ease, side * 14.0 * ease, fade),
        16 => (0.0, -0.08 * ease, 1.0 - 0.28 * ease, -side * 9.0 * ease, fade),
        17 => (0.0, 0.07 * ease, 1.0 - 0.32 * ease, 0.0, fade),
        18 => (0.24 * ease, 0.0, 1.0 + 0.20 * ease, 10.0 * ease, fade),
        19 => (-side * 0.16 * ease, -0.08 * ease, 1.0 - 0.12 * ease, -side * 18.0 * ease, fade),
        20 => (0.08 * ease, 0.0, 1.0 - 0.06 * ease, 0.0, fade),
        _ => (-center_dir * 0.08 * ease, 0.0, 1.0 - 0.50 * ease, 0.0, fade),
    }
}

fn ease_out_quad(t: f32) -> f32 {
    1.0 - (1.0 - t) * (1.0 - t)
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t;
    1.0 - inv * inv * inv
}

fn ease_in_cubic(t: f32) -> f32 {
    t * t * t
}

fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    let x = t - 1.0;
    1.0 + c3 * x * x * x + c1 * x * x
}

fn ease_out_bounce(t: f32) -> f32 {
    let n1 = 7.5625;
    let d1 = 2.75;
    if t < 1.0 / d1 {
        n1 * t * t
    } else if t < 2.0 / d1 {
        let x = t - 1.5 / d1;
        n1 * x * x + 0.75
    } else if t < 2.5 / d1 {
        let x = t - 2.25 / d1;
        n1 * x * x + 0.9375
    } else {
        let x = t - 2.625 / d1;
        n1 * x * x + 0.984375
    }
}

fn ease_out_elastic(t: f32) -> f32 {
    if t <= 0.0 {
        0.0
    } else if t >= 1.0 {
        1.0
    } else {
        let c4 = TAU / 3.0;
        2.0_f32.powf(-10.0 * t) * ((t * 10.0 - 0.75) * c4).sin() + 1.0
    }
}
