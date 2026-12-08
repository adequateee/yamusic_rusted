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

/// Подпись плеера плейлиста: ссылка на него и на владельца. Без имени или логина владельца
/// оригинал оставляет подпись пустой.
pub fn owner_link(link: &str, name: &str, login: &str) -> String {
    if name.is_empty() || login.is_empty() {
        return String::new();
    }
    format!("{link} — <a href=\"https://music.yandex.ru/users/{login}\">{name}</a>")
}

/// Код для вставки плеера на сайт, как в окне «HTML-код» оригинала.
pub fn iframe_code(path: &str, w: u32, h: u32, link: &str) -> String {
    format!(
        "<iframe frameborder=\"0\" allow=\"clipboard-write\" style=\"border:none;width:{w}px;height:{h}px;\" width=\"{w}\" height=\"{h}\" src=\"https://music.yandex.ru/iframe/{path}\">Слушайте {link} на Яндекс Музыке</iframe>"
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
    }
}
