//! Шрифты и шейдер волны берутся из установленной Яндекс Музыки, как на десктопе из
//! app.asar: в репозитории их нет. APK — обычный zip, читаем из него только нужные файлы.

use crate::config::log;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const PACKAGE: &str = "ru.yandex.music";

struct Entry {
    header: u64,
    method: u16,
    packed: u64,
    size: u64,
}

pub struct Apk {
    file: File,
    entries: HashMap<String, Entry>,
}

impl Apk {
    /// APK официального приложения, если оно установлено.
    pub fn open_installed() -> Option<Apk> {
        let path = crate::sys::package_path(PACKAGE)?;
        let apk = Apk::open(&path);
        if apk.is_none() {
            log(format!("не прочитался {}", path.display()));
        }
        apk
    }

    /// Сплит с растровыми картинками под плотность экрана, с фоллбеком на универсальный base.apk.
    pub fn open_density_split() -> Option<Apk> {
        let base = crate::sys::package_path(PACKAGE)?;
        let dir = base.parent()?;
        ["xxhdpi", "xxxhdpi", "xhdpi", "hdpi", "mdpi"]
            .iter()
            .find_map(|d| Apk::open(&dir.join(format!("split_config.{d}.apk"))))
            .or_else(|| Apk::open(&base))
    }

    fn open(path: &Path) -> Option<Apk> {
        let mut file = File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        // Конец центрального каталога — в последних 64 КБ (плюс 22 байта самой записи).
        let tail_len = len.min(65_557);
        file.seek(SeekFrom::Start(len - tail_len)).ok()?;
        let mut tail = vec![0u8; tail_len as usize];
        file.read_exact(&mut tail).ok()?;
        let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let u32_at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let eocd = (0..=tail.len().checked_sub(22)?).rev().find(|&i| {
            tail[i..i + 4] == [0x50, 0x4b, 0x05, 0x06]
                && i + 22 + u16_at(&tail, i + 20) as usize == tail.len()
        })?;
        let count = u16_at(&tail, eocd + 10) as usize;
        let dir_size = u32_at(&tail, eocd + 12) as usize;
        let dir_offset = u32_at(&tail, eocd + 16) as u64;
        if dir_offset.checked_add(dir_size as u64)? > len {
            return None;
        }

        let mut dir = vec![0u8; dir_size];
        file.seek(SeekFrom::Start(dir_offset)).ok()?;
        file.read_exact(&mut dir).ok()?;
        let mut entries = HashMap::with_capacity(count.min(dir_size / 46));
        let mut at = 0;
        while at + 46 <= dir.len() && u32_at(&dir, at) == 0x0201_4b50 {
            let name_len = u16_at(&dir, at + 28) as usize;
            let extra_len = u16_at(&dir, at + 30) as usize;
            let comment_len = u16_at(&dir, at + 32) as usize;
            let next = at.checked_add(46)?.checked_add(name_len)?.checked_add(extra_len)?.checked_add(comment_len)?;
            if next > dir.len() {
                return None;
            }
            let name = String::from_utf8_lossy(dir.get(at + 46..at + 46 + name_len)?).into_owned();
            entries.insert(
                name,
                Entry {
                    header: u32_at(&dir, at + 42) as u64,
                    method: u16_at(&dir, at + 10),
                    packed: u32_at(&dir, at + 20) as u64,
                    size: u32_at(&dir, at + 24) as u64,
                },
            );
            at = next;
        }
        Some(Apk { file, entries })
    }

    pub fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        let e = self.entries.get(name)?;
        let mut head = [0u8; 30];
        self.file.seek(SeekFrom::Start(e.header)).ok()?;
        self.file.read_exact(&mut head).ok()?;
        let skip = u16::from_le_bytes([head[26], head[27]]) as u64 + u16::from_le_bytes([head[28], head[29]]) as u64;
        self.file.seek(SeekFrom::Start(e.header + 30 + skip)).ok()?;
        let mut packed = vec![0u8; e.packed as usize];
        self.file.read_exact(&mut packed).ok()?;
        match e.method {
            0 => Some(packed),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, e.size as usize).ok(),
            m => {
                log(format!("{name}: неизвестное сжатие {m}"));
                None
            }
        }
    }

    /// Векторная иконка `res/drawable*/<name>.xml` в виде SVG.
    pub fn icon(&mut self, name: &str) -> Option<String> {
        let suffix = format!("/{name}.xml");
        let path = self.entries.keys().find(|k| k.starts_with("res/drawable") && k.ends_with(&suffix))?.clone();
        let svg = crate::vector::to_svg(&self.read(&path)?);
        if svg.is_none() {
            log(format!("иконка {name} не разобралась"));
        }
        svg
    }

    /// Растровая картинка `res/drawable*/<name>.webp` или `.png`.
    pub fn raster(&mut self, name: &str) -> Option<Vec<u8>> {
        let (webp, png) = (format!("/{name}.webp"), format!("/{name}.png"));
        let path = self
            .entries
            .keys()
            .find(|k| k.starts_with("res/drawable") && (k.ends_with(&webp) || k.ends_with(&png)))?
            .clone();
        self.read(&path)
    }

    fn dex_names(&self) -> Vec<String> {
        let mut names: Vec<String> =
            self.entries.keys().filter(|n| n.starts_with("classes") && n.ends_with(".dex")).cloned().collect();
        // В старших dex код приложения, а не библиотек: шейдер найдётся быстрее.
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        names
    }
}

const FONTS: &[&str] = &[
    "res/font/ys_text_regular.ttf",
    "res/font/ys_text_medium.ttf",
    "res/font/ys_text_bold.ttf",
    "res/font/ys_display_medium.ttf",
    "res/font/ys_display_bold.ttf",
    "res/font/ym_headline_bold_font.ttf",
    "res/font/ym_headline_black_font.otf",
];

/// Семейства «YS Text», «YS Display» и «YS Music Headline» становятся доступны в Slint по имени.
pub fn register_fonts(apk: &mut Apk) -> bool {
    use slint::fontique_012::fontique;
    let mut collection = slint::fontique_012::shared_collection();
    let mut ok = false;
    for name in FONTS {
        match apk.read(name) {
            Some(data) => {
                collection.register_fonts(fontique::Blob::new(std::sync::Arc::new(data)), None);
                ok = true;
            }
            None => log(format!("шрифт {name} не найден")),
        }
    }
    ok
}

/// Дополняет системные fallback-цепочки `fontique` на Android.
///
/// `fontique` разбирает `/system/etc/fonts.xml` неполностью: пропускает безымянные `<family>` без
/// `lang` (где лежат `NotoSansSymbols-Regular-Subsetted.ttf` с музыкальными знаками ♭/♯ и др.),
/// а для CJK и части других скриптов требует атрибут `postScriptName`, которого нет во многих
/// прошивках (например, HarmonyOS/EMUI). Сами файлы из `/system/fonts/` при этом уже просканированы
/// и доступны в коллекции по имени семейства — достаточно привязать их к generic- и script-фоллбекам.
pub fn register_system_fallbacks() {
    use slint::fontique_012::fontique::{self, FallbackKey, FamilyId, GenericFamily, Script};

    let mut collection = slint::fontique_012::shared_collection();

    let find = |col: &mut fontique::Collection, names: &[&str]| -> Vec<FamilyId> {
        let mut out = Vec::new();
        for name in names {
            if let Some(id) = col.family_id(name) {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        out
    };

    // Общие символы (♭, ♯, ♪, стрелки, математика) имеют Script::Common и при шейпинге склеиваются
    // с латиницей/кириллицей («E♭m»), поэтому их нужно поставить в SansSerif сразу после базовых
    // системных шрифтов (Roboto), не меняя приоритет для латиницы и кириллицы.
    let mut sans: Vec<FamilyId> = collection.generic_families(GenericFamily::SansSerif).collect();
    for id in find(
        &mut collection,
        &[
            "Noto Sans Symbols",
            "Noto Sans Symbols 2",
            "Noto Sans Symbols2",
            "Noto Sans Math",
            "Noto Color Emoji",
            "Noto Color Emoji Flags",
        ],
    ) {
        if !sans.contains(&id) {
            sans.push(id);
        }
    }
    if !sans.is_empty() {
        collection.set_generic_families(GenericFamily::SansSerif, sans.into_iter());
    }

    // Флаги эмодзи на части прошивок вынесены в отдельное семейство.
    let mut emoji: Vec<FamilyId> = collection.generic_families(GenericFamily::Emoji).collect();
    for id in find(&mut collection, &["Noto Color Emoji", "Noto Color Emoji Flags"]) {
        if !emoji.contains(&id) {
            emoji.push(id);
        }
    }
    if !emoji.is_empty() {
        collection.set_generic_families(GenericFamily::Emoji, emoji.into_iter());
    }

    // Скрипты, которые `fontique` теряет на Android из-за отсутствия `postScriptName` или `lang`
    // в fonts.xml. `Hani` дополнительно используется в `fontique` как глобальный fallback для
    // пунктуации общего скрипта.
    let script_families: &[(&[u8; 4], &[&str])] = &[
        (
            b"Hani",
            &[
                "Noto Sans CJK SC",
                "HarmonyOS Sans SC",
                "Noto Sans CJK JP",
                "Noto Sans CJK TC",
                "HarmonyOS Sans TC",
                "Noto Sans CJK KR",
                "Noto Sans CJK HK",
                "Droid Sans Fallback",
            ],
        ),
        (
            b"Hans",
            &["Noto Sans CJK SC", "HarmonyOS Sans SC", "Noto Sans CJK JP", "Droid Sans Fallback"],
        ),
        (
            b"Hant",
            &["Noto Sans CJK TC", "HarmonyOS Sans TC", "Noto Sans CJK HK", "Noto Sans CJK SC"],
        ),
        (b"Bopo", &["Noto Sans CJK TC", "HarmonyOS Sans TC", "Noto Sans CJK SC"]),
        (b"Hira", &["Noto Sans CJK JP", "Noto Sans CJK SC", "HarmonyOS Sans SC"]),
        (b"Kana", &["Noto Sans CJK JP", "Noto Sans CJK SC", "HarmonyOS Sans SC"]),
        (b"Hang", &["Noto Sans CJK KR", "Noto Sans CJK JP", "Noto Sans CJK SC"]),
        (b"Zsym", &["Noto Sans Symbols", "Noto Sans Symbols 2", "Noto Sans Symbols2"]),
        (b"Zyyy", &["Noto Sans Symbols", "Noto Sans Symbols 2", "Noto Sans Symbols2"]),
        (b"Zsye", &["Noto Color Emoji", "Noto Color Emoji Flags"]),
        (
            b"Arab",
            &["Noto Naskh Arabic", "Noto Naskh Arabic UI", "HarmonyOS Sans Naskh Arabic", "Noto Sans Arabic"],
        ),
        (b"Hebr", &["Noto Sans Hebrew"]),
        (b"Thai", &["Noto Sans Thai", "Noto Sans Thai UI"]),
        (b"Armn", &["Noto Sans Armenian"]),
        (b"Geor", &["Noto Sans Georgian"]),
        (b"Geok", &["Noto Sans Georgian"]),
        (b"Deva", &["Noto Sans Devanagari", "Noto Sans Devanagari UI"]),
        (b"Beng", &["Noto Sans Bengali", "Noto Sans Bengali UI"]),
        (b"Taml", &["Noto Sans Tamil", "Noto Sans Tamil UI"]),
        (b"Telu", &["Noto Sans Telugu", "Noto Sans Telugu UI"]),
        (b"Khmr", &["Noto Sans Khmer", "Noto Sans Khmer UI"]),
        (b"Laoo", &["Noto Sans Lao", "Noto Sans Lao UI"]),
        (b"Mymr", &["Noto Sans Myanmar", "Noto Sans Myanmar UI"]),
        (b"Ethi", &["Noto Sans Ethiopic"]),
        (b"Tibt", &["Noto Sans Tibetan"]),
    ];

    for (tag, names) in script_families {
        let ids = find(&mut collection, names);
        if !ids.is_empty() {
            collection.set_fallbacks(FallbackKey::new(Script::from_bytes(**tag), None), ids.into_iter());
        }
    }
}

/// Фрагментный шейдер «Моей волны» из байткода приложения. Строки dex хранятся как есть,
/// поэтому шейдер ищется по своему тексту. Найденный кладётся в кэш, чтобы не разжимать
/// мегабайты dex при каждом запуске.
pub fn wave_shader(apk: &mut Apk) -> Option<String> {
    let stamp = apk.entries.values().map(|e| e.size).sum::<u64>();
    let cached = crate::config::cache_dir().join(format!("wave-{stamp:x}.frag"));
    if let Ok(s) = std::fs::read_to_string(&cached) {
        return Some(s);
    }
    for name in apk.dex_names() {
        let Some(dex) = apk.read(&name) else { continue };
        if let Some(src) = find_shader(&dex) {
            let _ = std::fs::create_dir_all(crate::config::cache_dir());
            let _ = std::fs::write(&cached, &src);
            return Some(src);
        }
    }
    log("шейдер волны в приложении не найден");
    None
}

/// Новый вариант шейдера (с vBlobsAlpha и градиентом фона) — его оригинал и включает.
fn find_shader(dex: &[u8]) -> Option<String> {
    const MARK: &[u8] = b"uniform float vBlobsAlpha;";
    const START: &[u8] = b"precision highp float;";
    let mut offset = 0;
    while let Some(rel) = find(&dex[offset..], MARK) {
        let mark = offset + rel;
        offset = mark + MARK.len();
        let from = mark.saturating_sub(256);
        let Some(start_rel) = rfind(&dex[from..mark], START) else { continue };
        let start = from + start_rel;
        let Some(end_rel) = dex[mark..].iter().position(|&b| b == 0) else { continue };
        let end = mark + end_rel;
        if let Ok(src) = std::str::from_utf8(&dex[start..end]) {
            if src.contains("void main()") && src.contains("vColor[6]") {
                return Some(src.to_string());
            }
        }
    }
    None
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}
