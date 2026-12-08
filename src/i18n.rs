//! Перевод интерфейса словарями официального приложения (ru, en, uz, kk) из app.asar.
//! Словарь — «русская строка → строка на выбранном языке»: русские строки интерфейса
//! совпадают с русским словарём оригинала, так что ключи не нужны.

use crate::assets::Asar;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

const CHUNKS: &str = "app/_next/static/chunks";

static DICT: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();

fn dict() -> &'static RwLock<HashMap<String, String>> {
    DICT.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Строка на текущем языке; если перевода нет — как есть.
pub fn tr(s: &str) -> String {
    dict().read().unwrap_or_else(|e| e.into_inner()).get(s).cloned().unwrap_or_else(|| s.to_string())
}

/// Загружает словарь для `lang`. Для ru словарь пустой.
pub fn set_lang(lang: &str) {
    let next = if lang == "ru" { HashMap::new() } else { load(lang).unwrap_or_default() };
    *dict().write().unwrap_or_else(|e| e.into_inner()) = next;
}

/// Есть ли откуда взять словари: без официального клиента остаётся только русский.
pub fn available() -> bool {
    Asar::open().is_some()
}

fn load(lang: &str) -> Option<HashMap<String, String>> {
    let mut asar = Asar::open()?;
    let mut ru = None;
    let mut target = None;
    for name in asar.list(CHUNKS) {
        if !name.ends_with(".js") {
            continue;
        }
        let path = format!("{CHUNKS}/{name}");
        let Some(head) = asar.read_prefix(&path, 200) else { continue };
        if !String::from_utf8_lossy(&head).contains("JSON.parse('{\"a11y") {
            continue;
        }
        let Some(dict) = asar.read(&path).and_then(|b| parse(&String::from_utf8_lossy(&b))) else { continue };
        match detect(&dict) {
            "ru" => ru = Some(dict),
            l if l == lang => target = Some(dict),
            _ => {}
        }
    }
    let (ru, target) = (ru?, target?);
    let mut out = HashMap::new();
    for (key, text) in ru {
        if let Some(t) = target.get(&key) {
            out.entry(text).or_insert_with(|| t.clone());
        }
    }
    Some(out)
}

/// Язык словаря по буквам: казахские — kk, латиница с oʻ/gʻ — uz, латиница — en, иначе ru.
fn detect(d: &HashMap<String, String>) -> &'static str {
    let sample: String = ["a11y-regions.player", "entity-names.track", "entity-names.top-artists", "entity-names.text"]
        .iter()
        .filter_map(|k| d.get(*k))
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    if d.values().any(|v| v.chars().any(|c| "қңүұәөғһіҚҢҮҰӘӨҒҺІ".contains(c))) {
        "kk"
    } else if sample.chars().any(|c| c.is_ascii_alphabetic()) {
        let is_uz = d.values().any(|v| {
            v.contains('ʻ')
                || v.contains("o‘")
                || v.contains("g‘")
                || v.contains("O‘")
                || v.contains("G‘")
        });
        if is_uz { "uz" } else { "en" }
    } else {
        "ru"
    }
}

/// `JSON.parse('…')` webpack-чанка → ключ → текст. Сообщения с выбором (числа, пол) пропускаем,
/// аргументы оставляем как `{name}`.
fn parse(js: &str) -> Option<HashMap<String, String>> {
    let a = js.find("JSON.parse('")? + "JSON.parse('".len();
    let tail = js.get(a..)?;
    let b = tail.rfind("')")?;
    let v: Value = serde_json::from_str(&unescape_js(&tail[..b])).ok()?;
    let mut out = HashMap::new();
    for (k, parts) in v.as_object()? {
        let Some(parts) = parts.as_array() else { continue };
        let mut s = String::new();
        let mut ok = true;
        for p in parts {
            let value = p.get("value").and_then(|x| x.as_str()).unwrap_or("");
            match p.get("type").and_then(|x| x.as_u64()) {
                Some(0) => s.push_str(value),
                Some(1) => {
                    s.push('{');
                    s.push_str(value);
                    s.push('}');
                }
                _ => ok = false,
            }
        }
        if ok {
            // Неразрывные пробелы — обычными: так они и рисуются у нас (см. group_digits).
            out.insert(k.clone(), s.replace('\u{a0}', " "));
        }
    }
    Some(out)
}

fn read_hex4(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<u16> {
    let mut h = String::with_capacity(4);
    for _ in 0..4 {
        h.push(it.next()?);
    }
    u16::from_str_radix(&h, 16).ok()
}

fn unescape_js(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('x') => {
                let h: String = it.by_ref().take(2).collect();
                out.extend(u32::from_str_radix(&h, 16).ok().and_then(char::from_u32));
            }
            Some('u') => {
                if let Some(first) = read_hex4(&mut it) {
                    if (0xD800..=0xDBFF).contains(&first) {
                        let mut clone = it.clone();
                        if clone.next() == Some('\\') && clone.next() == Some('u') {
                            if let Some(second) = read_hex4(&mut clone) {
                                if (0xDC00..=0xDFFF).contains(&second) {
                                    it = clone;
                                    let cp = 0x10000 + ((u32::from(first) - 0xD800) << 10) + (u32::from(second) - 0xDC00);
                                    out.extend(char::from_u32(cp));
                                    continue;
                                }
                            }
                        }
                    }
                    out.extend(char::from_u32(u32::from(first)));
                }
            }
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescape_handles_surrogate_pairs_and_detect_is_deterministic() {
        assert_eq!(unescape_js(r"\uD83C\uDFB5 ok"), "🎵 ok");
        assert_eq!(unescape_js(r"\x41\u0410"), "AА");

        let en = HashMap::from([
            ("a11y-regions.player".into(), "Player".into()),
            ("note".into(), "‘Quoted’ track".into()),
        ]);
        assert_eq!(detect(&en), "en");

        let uz = HashMap::from([
            ("a11y-regions.player".into(), "Pleyer".into()),
            ("word".into(), "Qo‘shiq".into()),
        ]);
        assert_eq!(detect(&uz), "uz");

        let kk = HashMap::from([
            ("a11y-regions.player".into(), "Плеер".into()),
            ("word".into(), "Қазақша".into()),
        ]);
        assert_eq!(detect(&kk), "kk");
    }
}
