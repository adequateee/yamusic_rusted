//! Авторизация ВКонтакте по QR-коду (`auth.getAuthCode` -> `auth.checkAuthCode`,
//! при `status == 5` — ввод 6-значного кода через `auth.validateAuthCode`).
//! Никакого ручного ввода токенов и браузерного окна.

use std::time::Duration;

use reqwest::blocking::Client;
use serde::Deserialize;

const VK_ANDROID_CLIENT_ID: &str = "2274003";
const VK_ANDROID_SECRET: &str = "hHbZxrka2uZ6jB1inYsH";
pub const VK_ANDROID_UA: &str =
    "VKAndroidApp/8.170-50035 (Android 13; SDK 33; arm64-v8a; Pixel 7; ru; 2400x1080)";

const VK_API_V: &str = "5.223";

/// Готовый токен VK для API аудио.
#[derive(Clone, Debug)]
pub struct VkToken {
    pub access: String,
    pub user_id: Option<String>,
    /// `"android"` (из QR).
    pub client: String,
}

/// Активная сессия QR-авторизации VK.
#[derive(Clone)]
pub struct QrSession {
    pub auth_url: String,
    pub auth_hash: String,
    pub auth_id: String,
    pub anon_token: String,
    pub expires_in: u64,
}

/// Результат одного опроса статуса QR-кода.
pub enum QrPoll {
    /// Ждём сканирования (status = 0).
    Pending,
    /// Отсканирован на телефоне, ждём подтверждения (status = 1).
    Scanned,
    /// Требуется ввод 6-значного кода подтверждения, показанного на телефоне (status = 5 / `code_auth`).
    NeedOtp,
    /// Пользователь подтвердил вход.
    Done(VkToken),
    /// Срок QR-кода истёк (status = 4).
    Expired,
    /// Отмена или ошибка.
    Failed(String),
}

fn http(ua: &str) -> Client {
    Client::builder()
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(10))
        .user_agent(ua)
        .build()
        .expect("http client")
}

#[derive(Deserialize)]
struct VkEnvelope<T> {
    response: Option<T>,
    error: Option<VkErr>,
}

#[derive(Deserialize)]
struct VkErr {
    error_msg: Option<String>,
}

#[derive(Deserialize)]
struct AnonResp {
    token: String,
}

#[derive(Deserialize)]
struct GetAuthCodeResp {
    auth_hash: String,
    auth_id: String,
    auth_url: String,
    expires_in: Option<u64>,
}

#[derive(Deserialize)]
struct CheckAuthCodeResp {
    status: i32,
    access_token: Option<String>,
    silent_token: Option<String>,
    uuid: Option<String>,
    user_id: Option<serde_json::Value>,
    need_password: Option<bool>,
}

#[derive(Deserialize)]
struct ValidateAuthCodeResp {
    status: i32,
}

#[derive(Deserialize)]
struct OAuthTokenResp {
    access_token: Option<String>,
    user_id: Option<serde_json::Value>,
    error_description: Option<String>,
}

/// Начинает QR-авторизацию VK и возвращает ссылку для QR-кода и хэш для опроса.
pub fn qr_start() -> Result<QrSession, String> {
    let client = http(VK_ANDROID_UA);
    let r1: VkEnvelope<AnonResp> = client
        .post("https://api.vk.ru/method/auth.getAnonymToken")
        .form(&[
            ("client_id", VK_ANDROID_CLIENT_ID),
            ("client_secret", VK_ANDROID_SECRET),
            ("v", VK_API_V),
        ])
        .send()
        .map_err(|e| format!("сеть: {e}"))?
        .json()
        .map_err(|e| format!("ответ VK: {e}"))?;
    let anon = r1
        .response
        .map(|r| r.token)
        .ok_or_else(|| r1.error.and_then(|e| e.error_msg).unwrap_or_else(|| "не удалось получить anon token".into()))?;

    let r2: VkEnvelope<GetAuthCodeResp> = client
        .post("https://api.vk.ru/method/auth.getAuthCode")
        .form(&[
            ("access_token", anon.as_str()),
            ("client_id", VK_ANDROID_CLIENT_ID),
            ("device_name", "Яндекс Музыка Rusted"),
            ("scope", "audio,offline"),
            ("v", VK_API_V),
        ])
        .send()
        .map_err(|e| format!("сеть: {e}"))?
        .json()
        .map_err(|e| format!("ответ VK: {e}"))?;

    let code = r2
        .response
        .ok_or_else(|| r2.error.and_then(|e| e.error_msg).unwrap_or_else(|| "не удалось создать QR".into()))?;
    let now = crate::config::now_secs();
    let expires_in = match code.expires_in {
        Some(v) if v > now => (v - now).clamp(30, 600),
        Some(v) if v > 0 => v.clamp(30, 600),
        _ => 180,
    };
    Ok(QrSession {
        auth_url: code.auth_url,
        auth_hash: code.auth_hash,
        auth_id: code.auth_id,
        anon_token: anon,
        expires_in,
    })
}

/// Один опрос статуса QR-авторизации.
pub fn qr_poll(s: &QrSession) -> QrPoll {
    let client = http(VK_ANDROID_UA);
    let resp = client
        .post("https://api.vk.ru/method/auth.checkAuthCode")
        .form(&[
            ("access_token", s.anon_token.as_str()),
            ("auth_hash", s.auth_hash.as_str()),
            ("auth_id", s.auth_id.as_str()),
            ("web_auth", "0"),
            ("client_id", VK_ANDROID_CLIENT_ID),
            ("v", VK_API_V),
        ])
        .send();
    let Ok(resp) = resp else {
        return QrPoll::Pending;
    };
    let Ok(raw) = resp.json::<serde_json::Value>() else {
        return QrPoll::Pending;
    };
    let Ok(env) = serde_json::from_value::<VkEnvelope<CheckAuthCodeResp>>(raw.clone()) else {
        return QrPoll::Pending;
    };
    let Some(r) = env.response else {
        let msg = env.error.and_then(|e| e.error_msg).unwrap_or_else(|| "ошибка проверки QR".into());
        return QrPoll::Failed(msg);
    };
    match r.status {
        0 => QrPoll::Pending,
        1 => QrPoll::Scanned,
        5 => QrPoll::NeedOtp,
        3 => QrPoll::Failed("Вход отменён на телефоне".into()),
        4 => QrPoll::Expired,
        2 => {
            if r.need_password == Some(true)
                && r.access_token.as_deref().unwrap_or("").is_empty()
                && r.silent_token.as_deref().unwrap_or("").is_empty()
            {
                return QrPoll::Failed("Аккаунт требует облачный пароль".into());
            }
            if let Some(access) = r.access_token.filter(|t| !t.is_empty()) {
                return QrPoll::Done(VkToken {
                    access,
                    user_id: json_id(r.user_id),
                    client: "android".into(),
                });
            }
            if let (Some(st), Some(uuid)) = (r.silent_token.filter(|t| !t.is_empty()), r.uuid.filter(|u| !u.is_empty())) {
                match exchange_silent_token(&client, &st, &uuid) {
                    Ok(tok) => return QrPoll::Done(tok),
                    Err(e) => return QrPoll::Failed(e),
                }
            }
            if let Some(obj) = raw.get("response").and_then(|v| v.as_object()) {
                let keys: Vec<&str> = obj.keys().map(|k| k.as_str()).collect();
                crate::config::log(format!("vk qr status=2 без токена, поля: {}", keys.join(",")));
            }
            QrPoll::Failed("VK не выдал токен по QR — обновите QR-код".into())
        }
        _ => QrPoll::Pending,
    }
}

/// Подтверждает 6-значный код с телефона (`id.vk.ru/code_auth`) при `status == 5` (`NEED_OTP`).
pub fn qr_validate_otp(s: &QrSession, code: &str) -> Result<(), String> {
    let clean: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if clean.is_empty() {
        return Err("Введите код с телефона".into());
    }
    let client = http(VK_ANDROID_UA);
    let env: VkEnvelope<ValidateAuthCodeResp> = client
        .post("https://api.vk.ru/method/auth.validateAuthCode")
        .form(&[
            ("access_token", s.anon_token.as_str()),
            ("auth_hash", s.auth_hash.as_str()),
            ("validation_code", clean.as_str()),
            ("client_id", VK_ANDROID_CLIENT_ID),
            ("v", VK_API_V),
        ])
        .send()
        .map_err(|e| format!("сеть: {e}"))?
        .json()
        .map_err(|e| format!("ответ VK: {e}"))?;

    let Some(r) = env.response else {
        let msg = env.error.and_then(|e| e.error_msg).unwrap_or_else(|| "ошибка проверки кода".into());
        return Err(msg);
    };
    match r.status {
        0 => Ok(()),
        1 => Err("Неверный код".into()),
        2 => Err("Время ввода кода прошло — обновите QR-код".into()),
        other => Err(format!("VK вернул статус {other}")),
    }
}

fn exchange_silent_token(client: &Client, silent: &str, uuid: &str) -> Result<VkToken, String> {
    let r: OAuthTokenResp = client
        .post("https://oauth.vk.ru/token")
        .form(&[
            ("grant_type", "silent_token"),
            ("client_id", VK_ANDROID_CLIENT_ID),
            ("client_secret", VK_ANDROID_SECRET),
            ("token", silent),
            ("uuid", uuid),
            ("v", VK_API_V),
        ])
        .send()
        .map_err(|e| format!("обмен токена: {e}"))?
        .json()
        .map_err(|e| format!("ответ oauth: {e}"))?;
    let Some(access) = r.access_token.filter(|t| !t.is_empty()) else {
        return Err(r.error_description.unwrap_or_else(|| "не удалось обменять токен".into()));
    };
    Ok(VkToken { access, user_id: json_id(r.user_id), client: "android".into() })
}

fn json_id(v: Option<serde_json::Value>) -> Option<String> {
    match v? {
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::String(s) if !s.is_empty() => Some(s),
        _ => None,
    }
}

/// Строит матрицу модулей QR-кода (`size`, `modules` длиной `size * size`, `1` = тёмный, `0` = светлый) для нативного рендера.
pub fn qr_matrix(url: &str) -> Result<(u32, Vec<u8>), String> {
    let qr = qrcodegen::QrCode::encode_text(url, qrcodegen::QrCodeEcc::Medium)
        .map_err(|e| format!("QR: {e:?}"))?;
    let size = qr.size();
    let mut modules = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            modules.push(u8::from(qr.get_module(x, y)));
        }
    }
    Ok((size as u32, modules))
}

/// Строит контрастный SVG для QR-кода, чтобы Slint отрендерил его без размытия.
pub fn qr_svg(url: &str) -> Result<Vec<u8>, String> {
    let qr = qrcodegen::QrCode::encode_text(url, qrcodegen::QrCodeEcc::Medium)
        .map_err(|e| format!("QR: {e:?}"))?;
    let border = 3i32;
    let size = qr.size();
    let total = size + border * 2;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {total} {total}" shape-rendering="crispEdges"><rect width="{total}" height="{total}" rx="2" fill="#ffffff"/><path fill="#111111" d=""##
    );
    for y in 0..size {
        for x in 0..size {
            if qr.get_module(x, y) {
                use std::fmt::Write;
                let _ = write!(svg, "M{},{}h1v1h-1z", x + border, y + border);
            }
        }
    }
    svg.push_str(r#"" /></svg>"#);
    Ok(svg.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_svg_builds_valid_xml() {
        let bytes = qr_svg("https://qr.vk.ru/ca?q=abc").unwrap();
        let s = String::from_utf8(bytes).unwrap();
        assert!(s.starts_with("<svg "));
        assert!(s.contains("<path "));
        assert!(s.ends_with("</svg>"));
    }

    #[test]
    fn qr_matrix_builds_square_modules() {
        let (size, modules) = qr_matrix("https://qr.vk.ru/ca?q=abc").unwrap();
        assert!(size >= 21);
        assert_eq!(modules.len(), (size * size) as usize);
        assert!(modules.iter().all(|&m| m == 0 || m == 1));
        assert!(modules.contains(&1));
        assert!(modules.contains(&0));
    }
}
