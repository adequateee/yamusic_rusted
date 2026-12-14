//! Шрифты и иконки берутся из установленного официального приложения (app.asar).
//! В репозитории их нет. Если приложение не установлено, те же файлы один раз скачиваются
//! с веб-версии music.yandex.ru в кэш (`config::cache_dir`) и дальше читаются оттуда.

use crate::config::log;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

pub struct Asar {
    file: File,
    base: u64,
    index: serde_json::Value,
}

/// Официального клиента под Linux нет, там ассеты только с сайта.
fn asar_path() -> Option<PathBuf> {
    if cfg!(not(windows)) {
        return None;
    }
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    Some(PathBuf::from(local).join("Programs").join("YandexMusic").join("resources").join("app.asar"))
}

const MAX_ASAR_JSON: usize = 64 * 1024 * 1024;
const MAX_ASAR_ENTRY: usize = 128 * 1024 * 1024;

impl Asar {
    pub fn open() -> Option<Asar> {
        let mut file = File::open(asar_path()?).ok()?;
        let mut head = [0u8; 16];
        file.read_exact(&mut head).ok()?;
        let u = |i: usize| u32::from_le_bytes(head[i..i + 4].try_into().unwrap());
        let (header_size, json_len) = (u(4) as u64, u(12) as usize);
        if json_len > MAX_ASAR_JSON {
            return None;
        }
        let base = 8u64.checked_add(header_size)?;
        let mut json = vec![0u8; json_len];
        file.read_exact(&mut json).ok()?;
        let index = serde_json::from_slice(&json).ok()?;
        Some(Asar { file, base, index })
    }

    /// Имена файлов в папке архива.
    pub fn list(&self, dir: &str) -> Vec<String> {
        let mut node = &self.index;
        for part in dir.split('/') {
            match node.get("files").and_then(|f| f.get(part)) {
                Some(n) => node = n,
                None => return Vec::new(),
            }
        }
        node.get("files").and_then(|f| f.as_object()).map(|m| m.keys().cloned().collect()).unwrap_or_default()
    }

    /// Первые `n` байт файла — чтобы не читать целиком всё подряд.
    pub fn read_prefix(&mut self, path: &str, n: usize) -> Option<Vec<u8>> {
        let mut node = &self.index;
        for part in path.split('/') {
            node = node.get("files")?.get(part)?;
        }
        let offset: u64 = node.get("offset")?.as_str()?.parse().ok()?;
        let raw_size = node.get("size")?.as_u64()?;
        let size = usize::try_from(raw_size).ok()?.min(n).min(MAX_ASAR_ENTRY);
        let mut buf = vec![0u8; size];
        let pos = self.base.checked_add(offset)?;
        self.file.seek(SeekFrom::Start(pos)).ok()?;
        self.file.read_exact(&mut buf).ok()?;
        Some(buf)
    }

    pub fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let mut node = &self.index;
        for part in path.split('/') {
            node = node.get("files")?.get(part)?;
        }
        let offset: u64 = node.get("offset")?.as_str()?.parse().ok()?;
        let size = usize::try_from(node.get("size")?.as_u64()?).ok()?;
        if size > MAX_ASAR_ENTRY {
            return None;
        }
        let mut buf = vec![0u8; size];
        let pos = self.base.checked_add(offset)?;
        self.file.seek(SeekFrom::Start(pos)).ok()?;
        self.file.read_exact(&mut buf).ok()?;
        Some(buf)
    }
}

/// Откуда читать шрифты и спрайт: архив оригинала или кэш файлов веб-версии.
pub enum Source {
    Asar(Asar),
    Web(WebCache),
}

impl Source {
    pub fn open() -> Source {
        match Asar::open() {
            Some(a) => Source::Asar(a),
            None => Source::Web(WebCache::new()),
        }
    }

    /// Файлы веб-версии, даже если официальное приложение установлено.
    pub fn web() -> Source {
        Source::Web(WebCache::new())
    }

    /// `path` — как в архиве: `app/fonts/…`, `app/icons/…`.
    pub fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        match self {
            Source::Asar(a) => a.read(path),
            Source::Web(w) => w.read(path),
        }
    }
}

/// Файлы веб-версии: music.yandex.ru отдаёт те же `/fonts/*.woff` и `/icons/sprite.svg`.
pub struct WebCache {
    dir: PathBuf,
    http: Option<reqwest::blocking::Client>,
}

const WEB_ORIGIN: &str = "https://music.yandex.ru";

impl WebCache {
    fn new() -> WebCache {
        WebCache { dir: crate::config::cache_dir().join("assets"), http: None }
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let rel = path.strip_prefix("app/")?;
        if !(rel.starts_with("fonts/") || rel.starts_with("icons/")) || rel.contains("..") {
            return None;
        }
        let file = self.dir.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Ok(b) = std::fs::read(&file) {
            if !b.is_empty() {
                return Some(b);
            }
        }
        let http = self.http.get_or_insert_with(|| {
            reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(15))
                .connect_timeout(std::time::Duration::from_secs(5))
                .build()
                .expect("http client")
        });
        let resp = match http.get(format!("{WEB_ORIGIN}/{rel}")).send() {
            Ok(r) => r,
            Err(e) => {
                log(format!("ассет {rel}: {e}"));
                return None;
            }
        };
        if !resp.status().is_success() {
            log(format!("ассет {rel}: HTTP {}", resp.status()));
            return None;
        }
        let bytes = resp.bytes().ok()?.to_vec();
        let ok = if rel.ends_with(".woff") { bytes.starts_with(b"wOFF") } else { bytes.windows(4).take(512).any(|w| w == b"<svg") };
        if !ok {
            log(format!("ассет {rel}: неожиданный ответ"));
            return None;
        }
        if let Some(parent) = file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = file.with_extension("part");
        if std::fs::write(&tmp, &bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
        Some(bytes)
    }
}

/// WOFF 1.0 → обычный sfnt (TTF/OTF), который понимает fontique.
pub fn woff_to_sfnt(w: &[u8]) -> Option<Vec<u8>> {
    const MAX_TABLE_BYTES: usize = 64 * 1024 * 1024;
    let be32 = |i: usize| -> Option<u32> { Some(u32::from_be_bytes(w.get(i..i + 4)?.try_into().ok()?)) };
    let be16 = |i: usize| -> Option<u16> { Some(u16::from_be_bytes(w.get(i..i + 2)?.try_into().ok()?)) };
    if w.get(0..4)? != b"wOFF" {
        return None;
    }
    let flavor = be32(4)?;
    let n = be16(12)? as usize;
    if n == 0 || 44usize.checked_add(n.checked_mul(20)?)? > w.len() {
        return None;
    }
    let mut tables = Vec::with_capacity(n);
    for i in 0..n {
        let e = 44 + i * 20;
        let tag = be32(e)?;
        let off = usize::try_from(be32(e + 4)?).ok()?;
        let comp = usize::try_from(be32(e + 8)?).ok()?;
        let orig = usize::try_from(be32(e + 12)?).ok()?;
        let sum = be32(e + 16)?;
        if comp > orig || orig > MAX_TABLE_BYTES {
            return None;
        }
        let end = off.checked_add(comp)?;
        let raw = w.get(off..end)?;
        let data = if comp < orig {
            let unpacked = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(raw, orig).ok()?;
            if unpacked.len() != orig {
                return None;
            }
            unpacked
        } else {
            raw.to_vec()
        };
        tables.push((tag, sum, data));
    }
    let mut pow = 1usize;
    let mut log2 = 0u16;
    while pow.checked_mul(2).is_some_and(|p| p <= n) {
        pow *= 2;
        log2 += 1;
    }
    let search_range = u16::try_from(pow.checked_mul(16)?).ok()?;
    let range_shift = u16::try_from(n.checked_mul(16)?.checked_sub(pow.checked_mul(16)?)?).ok()?;
    let mut out = Vec::new();
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&u16::try_from(n).ok()?.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&log2.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());
    let mut offset = 12usize.checked_add(n.checked_mul(16)?)?;
    for (tag, sum, data) in &tables {
        out.extend_from_slice(&tag.to_be_bytes());
        out.extend_from_slice(&sum.to_be_bytes());
        out.extend_from_slice(&u32::try_from(offset).ok()?.to_be_bytes());
        out.extend_from_slice(&u32::try_from(data.len()).ok()?.to_be_bytes());
        let padded = data.len().checked_add(3)? & !3;
        offset = offset.checked_add(padded)?;
    }
    for (_, _, data) in &tables {
        out.extend_from_slice(data);
        let pad = (4 - (out.len() % 4)) % 4;
        out.resize(out.len().checked_add(pad)?, 0);
    }
    Some(out)
}

pub const FONTS: &[&str] = &[
    "YSText-Regular",
    "YSText-Medium",
    "YSText-Bold",
    "YSText-Heavy",
    "YSText-Black",
    "YSText-Light",
    "YSMusic-HeadlineBold",
];

/// Символы спрайта как отдельные SVG. `currentColor` становится белым, цвет задаёт `colorize` в Slint.
pub struct Sprite {
    src: String,
}

impl Sprite {
    pub fn load(asar: &mut Source) -> Option<Sprite> {
        let bytes = asar.read("app/icons/sprite.svg")?;
        Some(Sprite { src: String::from_utf8(bytes).ok()? })
    }

    fn element_by_id(&self, id: &str) -> Option<&str> {
        let needle = format!("id=\"{id}\"");
        let at = self.src.find(&needle)?;
        let start = self.src[..at].rfind('<')?;
        let tag: String = self.src[start + 1..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == ':')
            .collect();
        if tag.is_empty() {
            return None;
        }
        let head_end = start + self.src[start..].find('>')?;
        if head_end <= at {
            return None;
        }
        if self.src[start..=head_end].ends_with("/>") {
            return Some(&self.src[start..=head_end]);
        }
        let mut depth = 1usize;
        let mut pos = head_end + 1;
        let bytes = self.src.as_bytes();
        while pos < self.src.len() {
            let rel = self.src[pos..].find('<')?;
            let lt = pos + rel;
            let gt = lt + self.src[lt..].find('>')?;
            let after_lt = &self.src[lt + 1..gt];
            if let Some(rest) = after_lt.strip_prefix('/') {
                if rest.trim() == tag {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&self.src[start..=gt]);
                    }
                }
            } else if let Some(rest) = after_lt.strip_prefix(&tag) {
                let boundary = rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '/');
                let self_closing = bytes[gt.saturating_sub(1)] == b'/';
                if boundary && !self_closing {
                    depth += 1;
                }
            }
            pos = gt + 1;
        }
        None
    }

    pub fn svg(&self, id: &str, vars: &HashMap<&str, &str>) -> Option<String> {
        let sym = self.element_by_id(id)?;
        let head_end = sym.find('>')?;
        let head = &sym[..head_end];
        let view_box = head.split("viewBox=\"").nth(1)?.split('"').next()?;
        let body_end = sym.strip_suffix("</symbol>")?.len();
        if head_end + 1 > body_end {
            return None;
        }
        let body = &sym[head_end + 1..body_end];
        let mut defs = String::new();
        for part in body.split("url(#").skip(1) {
            let rid = part.split(')').next().unwrap_or("");
            if !body.contains(&format!("id=\"{rid}\"")) {
                if let Some(el) = self.element_by_id(rid) {
                    defs.push_str(el);
                }
            }
        }
        let mut body = body.replace("currentColor", vars.get("currentColor").copied().unwrap_or("#fff"));
        let mut cursor = 0usize;
        for _ in 0..64 {
            let Some(rel) = body[cursor..].find("var(--") else { break };
            let at = cursor + rel;
            let mut depth = 0usize;
            let mut end = None;
            for (off, ch) in body[at + 3..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            end = Some(at + 3 + off);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let end = end?;
            let inner = &body[at + 4..end];
            let (name, fallback) = inner.split_once(',').unwrap_or((inner, "#000"));
            let value = vars.get(name.trim()).copied().unwrap_or(fallback.trim()).to_string();
            body.replace_range(at..=end, &value);
            if !value.contains("var(--") {
                cursor = at + value.len();
            }
        }
        // Заливка корня — как у символа: без атрибута путь заливается чёрным, как в браузере.
        let fill = if head.contains("fill=\"none\"") { " fill=\"none\"" } else { "" };
        Some(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{view_box}\"{fill}><defs>{defs}</defs>{body}</svg>"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asar_fonts_and_sprite() {
        let Some(a) = Asar::open() else { return };
        let mut a = Source::Asar(a);
        let sfnt = woff_to_sfnt(&a.read("app/fonts/YSText-Regular.woff").unwrap()).unwrap();
        assert_eq!(&sfnt[0..4], &[0, 1, 0, 0]);
        let s = Sprite::load(&mut a).unwrap();
        let svg = s.svg("addToPlaylist_xxs", &HashMap::new()).unwrap();
        assert!(svg.contains("<clipPath"));
    }

    #[test]
    fn sprite_and_woff_reject_malformed_inputs_without_panicking() {
        let s = Sprite {
            src: r#"<svg><symbol id="self" viewBox="0 0 10 10"/><symbol id="nest" viewBox="0 0 10 10"><g id="g1"><g/><gradient/><g><path fill="var(--a, var(--b))"/></g></g></symbol></svg>"#.into(),
        };
        assert!(s.svg("self", &HashMap::new()).is_none());
        let svg = s.svg("nest", &HashMap::new()).unwrap();
        assert!(svg.contains("fill=\"#000\""));
        let mut vars = HashMap::new();
        vars.insert("--b", "#123456");
        let svg = s.svg("nest", &vars).unwrap();
        assert!(svg.contains("fill=\"#123456\""));
        assert!(s.element_by_id("g1").unwrap().ends_with("</g></g>"));

        let mut bad_woff = vec![0u8; 44];
        bad_woff[..4].copy_from_slice(b"wOFF");
        assert!(woff_to_sfnt(&bad_woff).is_none()); // n == 0
        bad_woff[12..14].copy_from_slice(&100u16.to_be_bytes());
        assert!(woff_to_sfnt(&bad_woff).is_none()); // table dir past EOF
    }
}
