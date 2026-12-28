//! Мост авторизации Яндекс Музыки и VK Музыки (Веха 2).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use yamusic_core::api::auth::{self as yandex_auth, Poll};
use yamusic_core::api::Api;
use yamusic_core::config::{self, Config};
use yamusic_core::player::Cmd;
use yamusic_core::vk_api::VkApi;
use yamusic_core::vk_auth::{self, QrPoll, QrSession};

use crate::player_bridge;

const YANDEX_APP_NAME: &str = "Яндекс Музыка Rusted";
const YANDEX_VERIFY_URL: &str = "https://ya.ru/device";

static VK_SESSION_SEQ: AtomicU64 = AtomicU64::new(1);
static VK_SESSIONS: OnceLock<Mutex<HashMap<String, QrSession>>> = OnceLock::new();

fn vk_sessions() -> &'static Mutex<HashMap<String, QrSession>> {
    VK_SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Ошибка, передаваемая через UniFFI в Kotlin.
#[derive(Debug, uniffi::Error)]
pub enum BridgeError {
    Message { reason: String },
}

impl BridgeError {
    pub(crate) fn msg(message: impl Into<String>) -> Self {
        Self::Message {
            reason: message.into(),
        }
    }
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for BridgeError {}

#[derive(Clone, Debug, uniffi::Record)]
pub struct YandexDeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub interval_secs: u64,
    pub expires_in_secs: u64,
    pub verification_url: String,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum YandexPollResult {
    Pending,
    Done { login: String, uid: String },
    Failed { message: String },
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct VkQrSessionInfo {
    pub session_id: String,
    pub auth_url: String,
    pub qr_size: u32,
    pub qr_modules: Vec<u8>,
    pub expires_in_secs: u64,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum VkPollResult {
    Pending,
    Scanned,
    NeedOtp,
    Done { user_name: String },
    Expired,
    Failed { message: String },
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct AuthState {
    pub yandex_logged_in: bool,
    pub yandex_login: String,
    pub yandex_uid: String,
    pub has_plus: bool,
    pub vk_logged_in: bool,
    pub vk_name: String,
}

/// Запрашивает код устройства для входа в аккаунт Яндекса на `ya.ru/device`.
#[uniffi::export]
pub fn yandex_start_login(device_name: String) -> Result<YandexDeviceCode, BridgeError> {
    let code = yandex_auth::device_code(YANDEX_APP_NAME, Some(&device_name))
        .map_err(BridgeError::msg)?;
    Ok(YandexDeviceCode {
        device_code: code.device_code,
        user_code: code.user_code,
        interval_secs: code.interval,
        expires_in_secs: code.expires_in,
        verification_url: YANDEX_VERIFY_URL.to_string(),
    })
}

/// Опрашивает статус подтверждения кода устройства Яндекса.
#[uniffi::export]
pub fn yandex_poll_login(device_code: String) -> YandexPollResult {
    match yandex_auth::poll(&device_code) {
        Poll::Pending => YandexPollResult::Pending,
        Poll::Failed(message) => YandexPollResult::Failed { message },
        Poll::Done(tok) => {
            let mut cfg = Config::load();
            cfg.token = Some(tok.access.clone());
            match tok.refresh {
                Some(refresh) => cfg.refresh_token = Some(refresh),
                None => cfg.forget_refresh(),
            }
            cfg.token_expires = tok
                .expires_in
                .map(|secs| config::now_secs().saturating_add(secs));
            cfg.save();

            let api = Api::new(&tok.access);
            player_bridge::set_yandex_api(Some(api.clone()));
            player_bridge::send_cmd(Cmd::Login(tok.access));

            let (login, uid) = match api.account() {
                Ok(acc) => (acc.login, acc.uid),
                Err(e) => {
                    config::log(format!("yandex account after login: {e}"));
                    (String::new(), String::new())
                }
            };
            if !uid.is_empty() {
                player_bridge::set_yandex_uid(uid.clone());
            }
            YandexPollResult::Done { login, uid }
        }
    }
}

/// Выполняет выход из аккаунта Яндекса: пытается отозвать токен и очищает хранилище.
#[uniffi::export]
pub fn yandex_logout() -> Result<(), BridgeError> {
    let mut cfg = Config::load();
    if let Some(tok) = cfg.token.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        if let Err(e) = yandex_auth::revoke(tok) {
            config::log(format!("yandex revoke: {e}"));
        }
    }
    cfg.forget_token();
    cfg.forget_refresh();
    cfg.token_expires = None;
    cfg.save();

    player_bridge::stop_ynison_remote();
    player_bridge::set_yandex_api(None);
    player_bridge::set_yandex_uid(String::new());
    player_bridge::send_cmd(Cmd::Logout);
    Ok(())
}

/// Начинает QR-авторизацию ВКонтакте и возвращает матрицу модулей для нативного рендера.
#[uniffi::export]
pub fn vk_start_qr_login() -> Result<VkQrSessionInfo, BridgeError> {
    let session = vk_auth::qr_start().map_err(BridgeError::msg)?;
    let (qr_size, qr_modules) =
        vk_auth::qr_matrix(&session.auth_url).map_err(BridgeError::msg)?;
    let auth_url = session.auth_url.clone();
    let expires_in_secs = session.expires_in;
    let session_id = format!("vkqr-{}", VK_SESSION_SEQ.fetch_add(1, Ordering::Relaxed));

    vk_sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(session_id.clone(), session);

    Ok(VkQrSessionInfo {
        session_id,
        auth_url,
        qr_size,
        qr_modules,
        expires_in_secs,
    })
}

/// Опрашивает статус QR-авторизации ВКонтакте.
#[uniffi::export]
pub fn vk_poll_qr_login(session_id: String) -> VkPollResult {
    let session = {
        let map = vk_sessions().lock().unwrap_or_else(|e| e.into_inner());
        map.get(&session_id).cloned()
    };
    let Some(session) = session else {
        return VkPollResult::Expired;
    };

    match vk_auth::qr_poll(&session) {
        QrPoll::Pending => VkPollResult::Pending,
        QrPoll::Scanned => VkPollResult::Scanned,
        QrPoll::NeedOtp => VkPollResult::NeedOtp,
        QrPoll::Expired => {
            vk_sessions()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&session_id);
            VkPollResult::Expired
        }
        QrPoll::Failed(message) => {
            vk_sessions()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&session_id);
            VkPollResult::Failed { message }
        }
        QrPoll::Done(tok) => {
            vk_sessions()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&session_id);

            let uid_fallback = tok.user_id.as_deref().unwrap_or("");
            let mut vk = VkApi::new(&tok.access, &tok.client, uid_fallback);
            let (user_id, user_name) = match vk.user_info() {
                Ok(info) => {
                    if uid_fallback.is_empty() {
                        vk = VkApi::new(&tok.access, &tok.client, &info.uid);
                    }
                    (info.uid, info.name)
                }
                Err(e) => {
                    config::log(format!("vk user_info after login: {e}"));
                    (uid_fallback.to_string(), String::new())
                }
            };

            let mut cfg = Config::load();
            cfg.vk_token = Some(tok.access);
            cfg.vk_client = tok.client;
            cfg.vk_user_id = (!user_id.is_empty()).then_some(user_id);
            cfg.vk_name = (!user_name.is_empty()).then(|| user_name.clone());
            cfg.save();

            player_bridge::set_vk_api(Some(vk.clone()));
            player_bridge::send_cmd(Cmd::Vk(Some(vk)));
            VkPollResult::Done { user_name }
        }
    }
}

/// Подтверждает 6-значный код с телефона при `VkPollResult::NeedOtp`.
#[uniffi::export]
pub fn vk_submit_otp(session_id: String, code: String) -> Result<(), BridgeError> {
    let session = {
        let map = vk_sessions().lock().unwrap_or_else(|e| e.into_inner());
        map.get(&session_id).cloned()
    }
    .ok_or_else(|| BridgeError::msg("QR-сессия не найдена или истекла"))?;

    vk_auth::qr_validate_otp(&session, &code).map_err(BridgeError::msg)
}

/// Выполняет выход из аккаунта ВКонтакте и очищает сохранённые данные VK.
#[uniffi::export]
pub fn vk_logout() -> Result<(), BridgeError> {
    let mut cfg = Config::load();
    cfg.forget_vk_token();
    cfg.vk_user_id = None;
    cfg.vk_name = None;
    cfg.vk_client.clear();
    cfg.save();

    player_bridge::set_vk_api(None);
    player_bridge::send_cmd(Cmd::Vk(None));
    Ok(())
}

/// Возвращает сводное состояние авторизации Яндекса и ВКонтакте.
#[uniffi::export]
pub fn auth_state() -> AuthState {
    let cfg = Config::load();
    let snap = player_bridge::player_snapshot();
    AuthState {
        yandex_logged_in: cfg.token.as_deref().is_some_and(|t| !t.trim().is_empty()),
        yandex_login: snap.login,
        yandex_uid: snap.uid,
        has_plus: snap.has_plus,
        vk_logged_in: cfg
            .vk_token
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty()),
        vk_name: cfg.vk_name.unwrap_or_default(),
    }
}
