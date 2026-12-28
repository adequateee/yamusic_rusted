//! Живой теневой пульт управления Ynison для просмотра и управления воспроизведением на других устройствах.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::Message;

use crate::config::log;
use crate::player::Repeat;

use super::session::now_ms;
use super::{connect_with, num, parse, parse_devices, request, send_json, version, Device, Playing, Res, Socket};

const MIN_RECONNECT: Duration = Duration::from_secs(2);
const MAX_RECONNECT: Duration = Duration::from_secs(30);
const PING_EVERY: Duration = Duration::from_secs(25);

/// Снимок удалённого состояния Ynison для пульта.
#[derive(Clone, Debug, Default)]
pub struct RemoteSnapshot {
    pub connected: bool,
    pub active_device: Option<Device>,
    pub active_volume: f32,
    pub devices: Vec<Device>,
    pub playing: Option<Playing>,
    pub duration_ms: u64,
    pub server_timestamp_ms: u64,
    pub observed_at_ms: u64,
}

/// Команда управления активным удалённым устройством через Ynison.
#[derive(Clone, Debug)]
pub enum RemoteCmd {
    PlayPause,
    SetPaused(bool),
    Seek(u64),
    Next,
    Prev,
    JumpIndex(usize),
    SetRepeat(Repeat),
    SetShuffle(bool),
    SetVolume { device_id: String, volume: f32 },
    Stop,
}

/// Фоновый контроллер Ynison в режиме тени (`is_shadow = true`, `can_be_remote_controller = true`).
pub struct RemoteController {
    tx: Sender<RemoteCmd>,
    latest: Arc<Mutex<RemoteSnapshot>>,
}

impl RemoteController {
    /// Запускает фоновый поток теневого контроллера Ynison.
    pub fn start(
        token: String,
        my_id: String,
        on_change: Arc<dyn Fn(RemoteSnapshot) + Send + Sync>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let latest = Arc::new(Mutex::new(RemoteSnapshot::default()));
        let latest_bg = latest.clone();
        let ctl_id = format!("{my_id}-ctl");

        let _ = std::thread::Builder::new()
            .name("ynison-remote".into())
            .spawn(move || {
                let mut worker = RemoteWorker::new(my_id, ctl_id, rx, latest_bg, on_change);
                worker.run(&token);
            });

        Self { tx, latest }
    }

    pub fn send(&self, cmd: RemoteCmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn snapshot(&self) -> RemoteSnapshot {
        self.latest.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn stop(&self) {
        let _ = self.tx.send(RemoteCmd::Stop);
    }
}

impl Drop for RemoteController {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Извлекает `RemoteSnapshot` из сырого ответа Ynison.
pub fn parse_remote_snapshot(state: &Value, my_id: &str, observed_at_ms: u64) -> RemoteSnapshot {
    let devices = parse_devices(state, my_id);
    let active_id = state["active_device_id_optional"].as_str().unwrap_or_default();
    let active_device = devices.iter().find(|d| d.active).cloned();
    let active_volume = if !active_id.is_empty() && active_id != my_id {
        state["devices"]
            .as_array()
            .and_then(|list| {
                list.iter()
                    .find(|d| d["info"]["device_id"].as_str() == Some(active_id))
            })
            .and_then(|d| d["volume_info"]["volume"].as_f64())
            .map(|v| v.clamp(0.0, 1.0) as f32)
            .unwrap_or(1.0)
    } else {
        1.0
    };

    let status = &state["player_state"]["status"];
    let duration_ms = status.get("duration_ms").and_then(num).unwrap_or(0);
    let status_ver_ts = status
        .pointer("/version/timestamp_ms")
        .and_then(num)
        .unwrap_or(0);
    let server_timestamp_ms = state
        .get("timestamp_ms")
        .and_then(num)
        .or((status_ver_ts > 0).then_some(status_ver_ts))
        .unwrap_or(0);

    let mut playing = parse(state);
    if let Some(p) = playing.as_mut() {
        if !p.paused && status_ver_ts > 0 && server_timestamp_ms > status_ver_ts {
            let elapsed = server_timestamp_ms.saturating_sub(status_ver_ts);
            let advanced = p.progress_ms.saturating_add(elapsed);
            p.progress_ms = if duration_ms > 0 {
                advanced.min(duration_ms)
            } else {
                advanced
            };
        }
    }

    RemoteSnapshot {
        connected: true,
        active_device,
        active_volume,
        devices,
        playing,
        duration_ms,
        server_timestamp_ms,
        observed_at_ms,
    }
}

fn estimated_progress_ms(snap: &RemoteSnapshot, now: u64) -> u64 {
    let Some(p) = &snap.playing else { return 0 };
    let base = p.progress_ms;
    let delta = if p.paused {
        0
    } else {
        now.saturating_sub(snap.observed_at_ms)
    };
    let raw = base.saturating_add(delta);
    if snap.duration_ms > 0 {
        raw.min(snap.duration_ms)
    } else {
        raw
    }
}

fn max_state_timestamp(state: &Value) -> u64 {
    let mut best = state.get("timestamp_ms").and_then(num).unwrap_or(0);
    for ptr in [
        "/player_state/status/version/timestamp_ms",
        "/player_state/player_queue/version/timestamp_ms",
    ] {
        if let Some(ts) = state.pointer(ptr).and_then(num) {
            best = best.max(ts);
        }
    }
    if let Some(devices) = state.get("devices").and_then(Value::as_array) {
        for d in devices {
            if let Some(ts) = d.pointer("/volume_info/version/timestamp_ms").and_then(num) {
                best = best.max(ts);
            }
        }
    }
    best
}

/// Переносит следующий трек из `wave_queue.recommended_playable_list` в конец `playable_list`,
/// возвращая его логический индекс среди `playable_type == "TRACK"`.
fn promote_wave_recommended(queue: &mut Value) -> Option<usize> {
    let (existing_last_id, logical_count) = {
        let entries = queue.get("playable_list")?.as_array()?;
        let last_id = entries
            .iter()
            .rev()
            .find(|e| e.get("playable_type").and_then(Value::as_str) == Some("TRACK"))
            .and_then(|e| e.get("playable_id").and_then(Value::as_str))
            .map(str::to_owned);
        let count = entries
            .iter()
            .filter(|e| e.get("playable_type").and_then(Value::as_str) == Some("TRACK"))
            .count();
        (last_id, count)
    };
    let rec_idx = queue
        .pointer("/queue/wave_queue/recommended_playable_list")?
        .as_array()?
        .iter()
        .position(|e| {
            e.get("playable_type").and_then(Value::as_str) == Some("TRACK")
                && e.get("playable_id").and_then(Value::as_str) != existing_last_id.as_deref()
        })?;
    let next_entry = queue
        .pointer_mut("/queue/wave_queue/recommended_playable_list")?
        .as_array_mut()?
        .remove(rec_idx);
    queue
        .get_mut("playable_list")?
        .as_array_mut()?
        .push(next_entry);
    Some(logical_count)
}

/// Строит сообщение `update_playing_status` без перехвата активного устройства.
pub(crate) fn build_status_msg(
    ctl_id: &str,
    ts: u64,
    progress_ms: u64,
    duration_ms: u64,
    paused: bool,
) -> Value {
    let mut msg = request(ctl_id, ts);
    let ver = version(ctl_id, ts);
    let clamped = progress_ms.min(duration_ms);
    msg["update_playing_status"]["playing_status"] = json!({
        "duration_ms": duration_ms,
        "paused": paused,
        "playback_speed": 1,
        "progress_ms": clamped,
        "version": ver,
    });
    msg
}

/// Строит сообщение `update_volume_info` для указанного удалённого устройства.
pub(crate) fn build_volume_msg(ctl_id: &str, ts: u64, device_id: &str, volume: f32) -> Value {
    let mut msg = request(ctl_id, ts);
    msg["update_volume_info"] = json!({
        "device_id": device_id,
        "volume_info": {
            "volume": volume.clamp(0.0, 1.0),
            "version": version(ctl_id, ts),
        },
    });
    msg
}

/// Переводит логический индекс трека (среди `playable_type == "TRACK"`) в сырой индекс `playable_list`.
fn raw_index_for_track(queue: &Value, logical_index: usize) -> Option<usize> {
    let entries = queue.get("playable_list")?.as_array()?;
    let mut track_pos = 0usize;
    for (raw_idx, entry) in entries.iter().enumerate() {
        if entry.get("playable_type").and_then(Value::as_str) == Some("TRACK") {
            if track_pos == logical_index {
                return Some(raw_idx);
            }
            track_pos += 1;
        }
    }
    None
}

/// Пересчитывает индекс при `Next`/`Prev` с учётом `shuffle_optional` (если задан).
fn step_logical_index(playing: &Playing, delta: isize) -> Option<usize> {
    let len = playing.track_ids.len();
    if len == 0 {
        return None;
    }
    if let Some(order) = &playing.shuffle_indices {
        if let Some(pos) = order.iter().position(|&i| i == playing.index) {
            let next_pos = (pos as isize + delta).clamp(0, (order.len() - 1) as isize) as usize;
            return order.get(next_pos).copied();
        }
    }
    let next = (playing.index as isize + delta).clamp(0, (len - 1) as isize) as usize;
    Some(next)
}

/// Строит сообщение `update_player_state`, мутируя кэшированный JSON очереди без потери `wave_queue`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_queue_mutation_msg(
    ctl_id: &str,
    ts: u64,
    cached_queue: &Value,
    cached_status: &Value,
    new_logical_index: Option<usize>,
    new_repeat: Option<Repeat>,
    new_shuffle: Option<bool>,
    reset_progress: bool,
) -> Option<Value> {
    let mut queue = cached_queue.clone();
    if !queue.is_object() {
        return None;
    }
    let ver = version(ctl_id, ts);
    queue["version"] = ver.clone();

    if let Some(logical_idx) = new_logical_index {
        let raw_idx = raw_index_for_track(&queue, logical_idx)?;
        queue["current_playable_index"] = json!(raw_idx);
        if let Some(wq) = queue
            .pointer_mut("/queue/wave_queue")
            .and_then(Value::as_object_mut)
        {
            wq.insert("live_playable_index".into(), json!(raw_idx));
        }
    }

    if let Some(rep) = new_repeat {
        let mode = match rep {
            Repeat::Off => "NONE",
            Repeat::One => "ONE",
            Repeat::All => "ALL",
        };
        if let Some(opts) = queue.get_mut("options").and_then(Value::as_object_mut) {
            opts.insert("repeat_mode".into(), json!(mode));
        } else {
            queue["options"] = json!({ "repeat_mode": mode });
        }
    }

    if let Some(shuffle) = new_shuffle {
        if shuffle {
            if let Some(entries) = queue.get("playable_list").and_then(Value::as_array) {
                let len = entries.len();
                if len > 1 {
                    let current = queue
                        .get("current_playable_index")
                        .and_then(num)
                        .unwrap_or(0) as usize;
                    let mut indices: Vec<usize> = (0..len).collect();
                    let seed = ts;
                    // Простая детерминированная перестановка, текущий трек оставляем первым.
                    for i in (1..len).rev() {
                        let j = ((seed.wrapping_mul(6364136223846793005).wrapping_add(i as u64))
                            as usize)
                            % (i + 1);
                        indices.swap(i, j);
                    }
                    if let Some(pos) = indices.iter().position(|&x| x == current) {
                        indices.swap(0, pos);
                    }
                    queue["shuffle_optional"] = json!({ "playable_indices": indices });
                }
            }
        } else if let Some(obj) = queue.as_object_mut() {
            obj.remove("shuffle_optional");
        }
    }

    let mut status = if cached_status.is_object() {
        cached_status.clone()
    } else {
        json!({ "duration_ms": 0, "paused": false, "playback_speed": 1, "progress_ms": 0 })
    };
    status["version"] = ver;
    if reset_progress {
        status["progress_ms"] = json!(0);
        status["duration_ms"] = json!(0);
        status["paused"] = json!(false);
    }

    let mut msg = request(ctl_id, ts);
    msg["update_player_state"]["player_state"] = json!({
        "player_queue": queue,
        "status": status,
    });
    Some(msg)
}

struct RemoteWorker {
    my_id: String,
    ctl_id: String,
    rx: Receiver<RemoteCmd>,
    latest: Arc<Mutex<RemoteSnapshot>>,
    on_change: Arc<dyn Fn(RemoteSnapshot) + Send + Sync>,
    cached_queue: Value,
    cached_status: Value,
    last_sent_ts: u64,
    stopped: bool,
}

impl RemoteWorker {
    fn new(
        my_id: String,
        ctl_id: String,
        rx: Receiver<RemoteCmd>,
        latest: Arc<Mutex<RemoteSnapshot>>,
        on_change: Arc<dyn Fn(RemoteSnapshot) + Send + Sync>,
    ) -> Self {
        Self {
            my_id,
            ctl_id,
            rx,
            latest,
            on_change,
            cached_queue: Value::Null,
            cached_status: Value::Null,
            last_sent_ts: 0,
            stopped: false,
        }
    }

    fn next_ts(&mut self) -> u64 {
        let ts = now_ms().max(self.last_sent_ts + 1);
        self.last_sent_ts = ts;
        ts
    }

    fn publish(&self, snap: RemoteSnapshot) {
        *self.latest.lock().unwrap_or_else(|e| e.into_inner()) = snap.clone();
        (self.on_change)(snap);
    }

    fn observe_state(&mut self, state: &Value) {
        if let Some(e) = state.get("error").filter(|e| !e.is_null()) {
            log(format!("ynison-remote error: {e}"));
            return;
        }
        if let Some(q) = state.pointer("/player_state/player_queue") {
            if q.is_object() {
                self.cached_queue = q.clone();
            }
        }
        if let Some(st) = state.pointer("/player_state/status") {
            if st.is_object() {
                self.cached_status = st.clone();
            }
        }
        self.last_sent_ts = self.last_sent_ts.max(max_state_timestamp(state));
        let snap = parse_remote_snapshot(state, &self.my_id, now_ms());
        self.publish(snap);
    }

    fn run(&mut self, token: &str) {
        let mut backoff = MIN_RECONNECT;
        while !self.stopped {
            let started = Instant::now();
            match self.session_loop(token) {
                Ok(()) => break,
                Err(e) => log(format!("ynison-remote: {e}")),
            }
            if self.stopped {
                break;
            }
            let mut disconnected = self.latest.lock().unwrap_or_else(|e| e.into_inner()).clone();
            disconnected.connected = false;
            self.publish(disconnected);

            if started.elapsed() >= Duration::from_secs(60) {
                backoff = MIN_RECONNECT;
            }
            let deadline = Instant::now() + backoff;
            while Instant::now() < deadline {
                let wait = deadline.saturating_duration_since(Instant::now());
                match self.rx.recv_timeout(wait) {
                    Ok(RemoteCmd::Stop) | Err(RecvTimeoutError::Disconnected) => {
                        self.stopped = true;
                        return;
                    }
                    Ok(_) => {}
                    Err(RecvTimeoutError::Timeout) => break,
                }
            }
            backoff = (backoff * 2).min(MAX_RECONNECT);
        }
    }

    fn session_loop(&mut self, token: &str) -> Res<()> {
        let (mut ws, initial) = connect_with(token, &self.ctl_id, None, true)?;
        let tcp = match ws.get_ref() {
            MaybeTlsStream::Rustls(stream) => stream.get_ref(),
            MaybeTlsStream::Plain(stream) => stream,
            _ => return Err("неизвестный транспорт".into()),
        };
        tcp.set_read_timeout(Some(Duration::from_millis(120)))
            .map_err(|e| e.to_string())?;
        self.observe_state(&initial);

        let mut last_ping = Instant::now();
        while !self.stopped {
            loop {
                match self.rx.try_recv() {
                    Ok(RemoteCmd::Stop) => {
                        self.stopped = true;
                        let _ = ws.close(None);
                        return Ok(());
                    }
                    Ok(cmd) => {
                        if let Err(e) = self.handle_cmd(&mut ws, cmd) {
                            let _ = ws.close(None);
                            return Err(e);
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.stopped = true;
                        let _ = ws.close(None);
                        return Ok(());
                    }
                }
            }

            if last_ping.elapsed() >= PING_EVERY {
                if let Err(e) = ws.send(Message::Ping(Vec::new().into())) {
                    let _ = ws.close(None);
                    return Err(format!("ping: {e}"));
                }
                last_ping = Instant::now();
            }

            match ws.read() {
                Ok(Message::Text(text)) => {
                    if let Ok(state) = serde_json::from_str::<Value>(&text) {
                        self.observe_state(&state);
                    }
                }
                Ok(Message::Ping(payload)) => {
                    let _ = ws.send(Message::Pong(payload));
                }
                Ok(Message::Close(f)) => {
                    return Err(format!("сервер закрыл соединение: {f:?}"));
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => {
                    let _ = ws.close(None);
                    return Err(format!("{e}"));
                }
            }
        }
        let _ = ws.close(None);
        Ok(())
    }

    fn handle_cmd(&mut self, ws: &mut Socket, cmd: RemoteCmd) -> Res<()> {
        let current = self.latest.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if current.active_device.is_none() {
            return Ok(());
        }
        let now = now_ms();
        let ts = self.next_ts();
        let msg = match cmd {
            RemoteCmd::Stop => return Ok(()),
            RemoteCmd::PlayPause => {
                let Some(p) = &current.playing else { return Ok(()) };
                let progress = estimated_progress_ms(&current, now);
                let target_paused = !p.paused;
                let mut next = current.clone();
                if let Some(np) = next.playing.as_mut() {
                    np.paused = target_paused;
                    np.progress_ms = progress;
                }
                next.observed_at_ms = now;
                self.publish(next);
                build_status_msg(&self.ctl_id, ts, progress, current.duration_ms, target_paused)
            }
            RemoteCmd::SetPaused(paused) => {
                let progress = estimated_progress_ms(&current, now);
                let mut next = current.clone();
                if let Some(np) = next.playing.as_mut() {
                    np.paused = paused;
                    np.progress_ms = progress;
                }
                next.observed_at_ms = now;
                self.publish(next);
                build_status_msg(&self.ctl_id, ts, progress, current.duration_ms, paused)
            }
            RemoteCmd::Seek(ms) => {
                let paused = current.playing.as_ref().is_none_or(|p| p.paused);
                let clamped = if current.duration_ms > 0 {
                    ms.min(current.duration_ms)
                } else {
                    ms
                };
                let mut next = current.clone();
                if let Some(np) = next.playing.as_mut() {
                    np.progress_ms = clamped;
                }
                next.observed_at_ms = now;
                self.publish(next);
                build_status_msg(&self.ctl_id, ts, clamped, current.duration_ms, paused)
            }
            RemoteCmd::Next => {
                let Some(p) = &current.playing else { return Ok(()) };
                let step = step_logical_index(p, 1);
                let (queue_to_use, target_idx) = if let Some(idx) = step.filter(|&i| i != p.index) {
                    (self.cached_queue.clone(), idx)
                } else {
                    let mut cloned = self.cached_queue.clone();
                    let Some(idx) = promote_wave_recommended(&mut cloned) else {
                        return Ok(());
                    };
                    (cloned, idx)
                };
                let Some(m) = build_queue_mutation_msg(
                    &self.ctl_id,
                    ts,
                    &queue_to_use,
                    &self.cached_status,
                    Some(target_idx),
                    None,
                    None,
                    true,
                ) else {
                    return Ok(());
                };
                m
            }
            RemoteCmd::Prev => {
                let Some(p) = &current.playing else { return Ok(()) };
                let progress = estimated_progress_ms(&current, now);
                let prev_idx = step_logical_index(p, -1);
                if progress > 4_000 || prev_idx == Some(p.index) {
                    let mut next = current.clone();
                    if let Some(np) = next.playing.as_mut() {
                        np.progress_ms = 0;
                    }
                    next.observed_at_ms = now;
                    self.publish(next);
                    build_status_msg(&self.ctl_id, ts, 0, current.duration_ms, p.paused)
                } else {
                    let Some(idx) = prev_idx else { return Ok(()) };
                    let Some(m) = build_queue_mutation_msg(
                        &self.ctl_id,
                        ts,
                        &self.cached_queue,
                        &self.cached_status,
                        Some(idx),
                        None,
                        None,
                        true,
                    ) else {
                        return Ok(());
                    };
                    m
                }
            }
            RemoteCmd::JumpIndex(idx) => {
                let Some(m) = build_queue_mutation_msg(
                    &self.ctl_id,
                    ts,
                    &self.cached_queue,
                    &self.cached_status,
                    Some(idx),
                    None,
                    None,
                    true,
                ) else {
                    return Ok(());
                };
                m
            }
            RemoteCmd::SetRepeat(repeat) => {
                let Some(m) = build_queue_mutation_msg(
                    &self.ctl_id,
                    ts,
                    &self.cached_queue,
                    &self.cached_status,
                    None,
                    Some(repeat),
                    None,
                    false,
                ) else {
                    return Ok(());
                };
                m
            }
            RemoteCmd::SetShuffle(enabled) => {
                let Some(m) = build_queue_mutation_msg(
                    &self.ctl_id,
                    ts,
                    &self.cached_queue,
                    &self.cached_status,
                    None,
                    None,
                    Some(enabled),
                    false,
                ) else {
                    return Ok(());
                };
                m
            }
            RemoteCmd::SetVolume { device_id, volume } => {
                let mut next = current.clone();
                if next
                    .active_device
                    .as_ref()
                    .is_some_and(|d| d.id == device_id)
                {
                    next.active_volume = volume.clamp(0.0, 1.0);
                    self.publish(next);
                }
                build_volume_msg(&self.ctl_id, ts, &device_id, volume)
            }
        };
        send_json(ws, msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_remote_snapshot_extracts_active_device_volume_and_duration() {
        let state = json!({
            "timestamp_ms": 1700000000000u64,
            "active_device_id_optional": "pc-1",
            "devices": [
                {
                    "info": { "device_id": "me", "type": "ANDROID", "title": "Phone" },
                    "capabilities": { "can_be_player": true },
                    "volume_info": { "volume": 0.5 }
                },
                {
                    "info": { "device_id": "pc-1", "type": "WEB_DESKTOP", "title": "My PC" },
                    "capabilities": { "can_be_player": true },
                    "volume_info": { "volume": 0.72 }
                }
            ],
            "player_state": {
                "player_queue": {
                    "current_playable_index": 0,
                    "entity_id": "user:onyourwave",
                    "entity_type": "RADIO",
                    "playable_list": [
                        { "playable_type": "TRACK", "playable_id": "101" },
                        { "playable_type": "TRACK", "playable_id": "102" }
                    ],
                    "options": { "repeat_mode": "NONE" }
                },
                "status": {
                    "duration_ms": 215000,
                    "progress_ms": 42000,
                    "paused": false
                }
            }
        });
        let snap = parse_remote_snapshot(&state, "me", 1700000000500);
        assert!(snap.connected);
        assert_eq!(snap.active_device.as_ref().map(|d| d.id.as_str()), Some("pc-1"));
        assert_eq!(snap.active_device.as_ref().map(|d| d.title.as_str()), Some("My PC"));
        assert!((snap.active_volume - 0.72).abs() < 1e-4);
        assert_eq!(snap.duration_ms, 215_000);
        assert_eq!(snap.devices.len(), 1);
        assert_eq!(snap.playing.as_ref().and_then(|p| p.track_id()), Some("101"));
    }

    #[test]
    fn build_status_msg_does_not_intercept() {
        let msg = build_status_msg("me-ctl", 100, 30_000, 120_000, true);
        assert_eq!(msg["activity_interception_type"], "DO_NOT_INTERCEPT_BY_DEFAULT");
        assert_eq!(msg["update_playing_status"]["playing_status"]["paused"], true);
        assert_eq!(msg["update_playing_status"]["playing_status"]["progress_ms"], 30_000);
        assert_eq!(msg["update_playing_status"]["playing_status"]["duration_ms"], 120_000);
    }

    #[test]
    fn build_queue_mutation_preserves_wave_queue_and_maps_logical_index() {
        let cached_queue = json!({
            "current_playable_index": 1,
            "entity_id": "user:onyourwave",
            "entity_type": "RADIO",
            "playable_list": [
                { "playable_type": "OTHER", "playable_id": "intro" },
                { "playable_type": "TRACK", "playable_id": "t1" },
                { "playable_type": "TRACK", "playable_id": "t2" }
            ],
            "options": { "repeat_mode": "NONE" },
            "queue": {
                "wave_queue": { "live_playable_index": 1, "entity_options": { "wave_entity_optional": { "session_id": "s1" } } }
            }
        });
        let cached_status = json!({ "duration_ms": 180000, "paused": true, "progress_ms": 50000 });
        let msg = build_queue_mutation_msg(
            "me-ctl",
            999,
            &cached_queue,
            &cached_status,
            Some(1),
            Some(Repeat::One),
            None,
            true,
        )
        .unwrap();
        assert_eq!(msg["activity_interception_type"], "DO_NOT_INTERCEPT_BY_DEFAULT");
        let q = &msg["update_player_state"]["player_state"]["player_queue"];
        assert_eq!(q["current_playable_index"], 2);
        assert_eq!(q["options"]["repeat_mode"], "ONE");
        assert_eq!(q["queue"]["wave_queue"]["entity_options"]["wave_entity_optional"]["session_id"], "s1");
        let st = &msg["update_player_state"]["player_state"]["status"];
        assert_eq!(st["progress_ms"], 0);
        assert_eq!(st["paused"], false);
    }

    #[test]
    fn build_volume_msg_targets_device_and_clamps() {
        let msg = build_volume_msg("me-ctl", 77, "pc-1", 1.5);
        assert_eq!(msg["update_volume_info"]["device_id"], "pc-1");
        assert_eq!(msg["update_volume_info"]["volume_info"]["volume"], 1.0);
        assert_eq!(msg["update_volume_info"]["volume_info"]["version"]["device_id"], "me-ctl");
    }

    #[test]
    fn build_status_msg_clamps_progress_to_zero_when_duration_is_zero() {
        let msg = build_status_msg("me-ctl", 100, 42_000, 0, false);
        assert_eq!(msg["update_playing_status"]["playing_status"]["progress_ms"], 0);
        assert_eq!(msg["update_playing_status"]["playing_status"]["duration_ms"], 0);
    }

    #[test]
    fn max_state_timestamp_tracks_future_peer_versions() {
        let future_ts = now_ms() + 60_000;
        let state = json!({
            "timestamp_ms": future_ts - 10_000,
            "player_state": {
                "status": { "version": { "device_id": "pc-1", "timestamp_ms": future_ts } },
                "player_queue": { "version": { "device_id": "pc-1", "timestamp_ms": future_ts - 5_000 } }
            },
            "devices": [
                { "info": { "device_id": "pc-1" }, "volume_info": { "version": { "timestamp_ms": future_ts + 500 } } }
            ]
        });
        assert_eq!(max_state_timestamp(&state), future_ts + 500);

        let (_tx, rx) = mpsc::channel();
        let latest = Arc::new(Mutex::new(RemoteSnapshot::default()));
        let mut worker = RemoteWorker::new("me".into(), "me-ctl".into(), rx, latest, Arc::new(|_| {}));
        worker.observe_state(&state);
        assert!(worker.next_ts() > future_ts + 500);
    }

    #[test]
    fn parse_remote_snapshot_advances_progress_by_server_elapsed() {
        let state = json!({
            "timestamp_ms": 1_700_000_010_000u64,
            "active_device_id_optional": "pc-1",
            "devices": [
                { "info": { "device_id": "pc-1", "type": "WEB_DESKTOP", "title": "PC" } }
            ],
            "player_state": {
                "player_queue": {
                    "current_playable_index": 0,
                    "playable_list": [{ "playable_type": "TRACK", "playable_id": "101" }]
                },
                "status": {
                    "duration_ms": 120_000,
                    "progress_ms": 30_000,
                    "paused": false,
                    "version": { "device_id": "pc-1", "timestamp_ms": 1_700_000_000_000u64 }
                }
            }
        });
        let snap = parse_remote_snapshot(&state, "me", 1_700_000_010_200);
        assert_eq!(snap.playing.as_ref().map(|p| p.progress_ms), Some(40_000));

        let paused_state = json!({
            "timestamp_ms": 1_700_000_010_000u64,
            "active_device_id_optional": "pc-1",
            "devices": [
                { "info": { "device_id": "pc-1", "type": "WEB_DESKTOP", "title": "PC" } }
            ],
            "player_state": {
                "player_queue": {
                    "current_playable_index": 0,
                    "playable_list": [{ "playable_type": "TRACK", "playable_id": "101" }]
                },
                "status": {
                    "duration_ms": 120_000,
                    "progress_ms": 30_000,
                    "paused": true,
                    "version": { "device_id": "pc-1", "timestamp_ms": 1_700_000_000_000u64 }
                }
            }
        });
        let paused_snap = parse_remote_snapshot(&paused_state, "me", 1_700_000_010_200);
        assert_eq!(paused_snap.playing.as_ref().map(|p| p.progress_ms), Some(30_000));
    }

    #[test]
    fn build_queue_mutation_updates_wave_live_index_and_resets_duration() {
        let cached_queue = json!({
            "current_playable_index": 1,
            "playable_list": [
                { "playable_type": "OTHER", "playable_id": "intro" },
                { "playable_type": "TRACK", "playable_id": "t1" },
                { "playable_type": "TRACK", "playable_id": "t2" }
            ],
            "queue": {
                "wave_queue": { "live_playable_index": 1 }
            }
        });
        let cached_status = json!({ "duration_ms": 210_000, "paused": true, "progress_ms": 50_000 });
        let msg = build_queue_mutation_msg("me-ctl", 10, &cached_queue, &cached_status, Some(1), None, None, true).unwrap();
        let q = &msg["update_player_state"]["player_state"]["player_queue"];
        assert_eq!(q["current_playable_index"], 2);
        assert_eq!(q["queue"]["wave_queue"]["live_playable_index"], 2);
        let st = &msg["update_player_state"]["player_state"]["status"];
        assert_eq!(st["progress_ms"], 0);
        assert_eq!(st["duration_ms"], 0);
        assert_eq!(st["paused"], false);
    }

    #[test]
    fn promote_wave_recommended_appends_next_track_when_at_end() {
        let mut queue = json!({
            "current_playable_index": 1,
            "playable_list": [
                { "playable_type": "TRACK", "playable_id": "t1" },
                { "playable_type": "TRACK", "playable_id": "t2" }
            ],
            "queue": {
                "wave_queue": {
                    "live_playable_index": 1,
                    "recommended_playable_list": [
                        { "playable_type": "TRACK", "playable_id": "t2" },
                        { "playable_type": "TRACK", "playable_id": "t3" }
                    ]
                }
            }
        });
        let next_idx = promote_wave_recommended(&mut queue);
        assert_eq!(next_idx, Some(2));
        let list = queue["playable_list"].as_array().unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[2]["playable_id"], "t3");
        let rec = queue["queue"]["wave_queue"]["recommended_playable_list"].as_array().unwrap();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0]["playable_id"], "t2");
    }
}
