//! Ссылки на music.yandex.ru и код плеера для вставки на сайт.

use super::Track;

/// Ссылка на трек: для VK — `https://vk.com/audio{owner}_{id}`, для Яндекса — внутри альбома, если он известен.
pub fn track_link(t: &Track) -> String {
    if crate::vk_api::is_vk_track(&t.id) {
        let mut parts = t.id.strip_prefix("vk:").unwrap_or(&t.id).splitn(3, '_');
        let owner = parts.next().unwrap_or("");
        let id = parts.next().unwrap_or("");
        if !owner.is_empty() && !id.is_empty() {
            return format!("https://vk.com/audio{owner}_{id}");
        }
    }
    match &t.album_id {
        Some(a) => format!("https://music.yandex.ru/album/{a}/track/{}", t.id),
        None => format!("https://music.yandex.ru/track/{}", t.id),
    }
}

/// Ссылка на плейлист VK (`uid` вида `vk_123`, `kind` вида `456` или `456:access_key`).
pub fn vk_playlist_link(uid: &str, kind: &str) -> String {
    let owner = uid.strip_prefix("vk_").unwrap_or(uid);
    match kind.split_once(':') {
        Some((id, ak)) if !ak.is_empty() => format!("https://vk.com/music/playlist/{owner}_{id}_{ak}"),
        _ => format!("https://vk.com/music/playlist/{owner}_{kind}"),
    }
}

/// Ссылка на страницу исполнителя VK.
pub fn vk_artist_link(artist_id: &str) -> String {
    let raw = artist_id
        .strip_prefix("vk:artist:")
        .or_else(|| artist_id.strip_prefix("vk:"))
        .unwrap_or(artist_id);
    format!("https://vk.com/artist/{raw}")
}

/// Ссылка на страницу альбома VK из `vk:{owner}_{id}[_{ak}]` или `vk:album:{owner}:{id}[:{ak}]`.
pub fn vk_album_link(album_id: &str) -> String {
    let (owner, id, ak) = if let Some(rest) = album_id.strip_prefix("vk:album:") {
        let mut parts = rest.splitn(3, ':');
        (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next())
    } else {
        let rest = album_id.strip_prefix("vk:").unwrap_or(album_id);
        let mut parts = rest.splitn(3, '_');
        (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next())
    };
    let owner = owner.strip_prefix("vk_").unwrap_or(owner);
    match ak.filter(|s| !s.is_empty()) {
        Some(k) => format!("https://vk.com/music/album/{owner}_{id}_{k}"),
        None => format!("https://vk.com/music/album/{owner}_{id}"),
    }
}

/// Экранирование спецсимволов HTML для безопасной подстановки в текст и атрибуты.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Подпись плеера плейлиста: ссылка на него и на владельца. Без имени или логина владельца
/// оригинал оставляет подпись пустой.
pub fn owner_link(link: &str, name: &str, login: &str) -> String {
    if name.is_empty() || login.is_empty() {
        return String::new();
    }
    format!(
        "{link} — <a href=\"https://music.yandex.ru/users/{}\">{}</a>",
        escape_html(login),
        escape_html(name)
    )
}

/// Код для вставки плеера на сайт, как в окне «HTML-код» оригинала.
pub fn iframe_code(path: &str, w: u32, h: u32, link: &str) -> String {
    format!(
        "<iframe frameborder=\"0\" allow=\"clipboard-write\" style=\"border:none;width:{w}px;height:{h}px;\" width=\"{w}\" height=\"{h}\" src=\"https://music.yandex.ru/iframe/{}\">Слушайте {link} на Яндекс Музыке</iframe>",
        escape_html(path)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlist_embed_caption_needs_owner() {
        let link = "<a href=\"https://music.yandex.ru/users/ya/playlists/7\">Лето</a>";
        assert_eq!(
            iframe_code("playlist/ya/7", 614, 556, &owner_link(link, "Яна", "ya")),
            "<iframe frameborder=\"0\" allow=\"clipboard-write\" style=\"border:none;width:614px;height:556px;\" width=\"614\" height=\"556\" src=\"https://music.yandex.ru/iframe/playlist/ya/7\">Слушайте <a href=\"https://music.yandex.ru/users/ya/playlists/7\">Лето</a> — <a href=\"https://music.yandex.ru/users/ya\">Яна</a> на Яндекс Музыке</iframe>"
        );
        // Как у оригинала: без владельца подпись пустая, остаётся только «Слушайте  на Яндекс Музыке».
        assert_eq!(owner_link(link, "", "ya"), "");
        assert_eq!(owner_link(link, "Яна", ""), "");
        assert_eq!(
            owner_link(link, "<script>x</script>", "a\"b"),
            "<a href=\"https://music.yandex.ru/users/ya/playlists/7\">Лето</a> — <a href=\"https://music.yandex.ru/users/a&quot;b\">&lt;script&gt;x&lt;/script&gt;</a>"
        );
        assert!(iframe_code("a\" onload=\"x", 10, 10, "").contains("iframe/a&quot; onload=&quot;x\""));
    }

    #[test]
    fn vk_track_and_playlist_links() {
        let vk_track = Track::external(
            "vk:227848412_456240267_11fe74920b8c10e0e6".into(),
            "Track".into(),
            "Artist".into(),
            vec![],
            180_000,
            None,
            false,
            false,
            String::new(),
        );
        assert_eq!(track_link(&vk_track), "https://vk.com/audio227848412_456240267");
        assert_eq!(
            vk_playlist_link("vk_227848412", "12:abc123"),
            "https://vk.com/music/playlist/227848412_12_abc123"
        );
        assert_eq!(
            vk_playlist_link("vk_-2000123", "77"),
            "https://vk.com/music/playlist/-2000123_77"
        );
        assert_eq!(vk_artist_link("vk:4832764552647843647"), "https://vk.com/artist/4832764552647843647");
        assert_eq!(vk_artist_link("vk:artist:12345"), "https://vk.com/artist/12345");
        assert_eq!(
            vk_album_link("vk:-2000111_222_secret"),
            "https://vk.com/music/album/-2000111_222_secret"
        );
        assert_eq!(
            vk_album_link("vk:album:-2000111:222:secret"),
            "https://vk.com/music/album/-2000111_222_secret"
        );
        assert_eq!(vk_album_link("vk:-2000111_222"), "https://vk.com/music/album/-2000111_222");
    }
}
