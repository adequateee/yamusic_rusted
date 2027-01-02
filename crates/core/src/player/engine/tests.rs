use super::*;
use super::loading::load_track;
use crate::player::queue::ListPlay;
use crate::player::wave_session::Resume;
use crate::player::{After, Player, ShutdownGuard};
use std::collections::VecDeque;
use std::io::Cursor;

#[test]
fn failed_download_does_not_finish_or_repeat_the_track() {
    for repeat in [Repeat::Off, Repeat::One] {
        let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
        engine.q.repeat = repeat;
        engine.q.current = crate::api::parse_track(&serde_json::json!({"id": 7, "title": "track"}));
        engine.current_buf = Some(Buf::failed_for_test());
        engine.loaded = true;
        engine.finish_track();
        assert_eq!(engine.errors_in_row, 1);
        assert!(engine.q.history.is_empty());
        assert!(engine.sh().error.as_ref().unwrap().0.contains("загрузка прервалась"));
    }
}

#[test]
fn excellent_quality_opens_flac_and_falls_back_to_playable_mp3() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    for (codec, valid_audio, expected) in [("flac-mp4", true, "FLAC"), ("mp3", true, "MP3"), ("flac-mp4", false, "MP3")] {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let api = Api::local_server(base.clone());
        let worker = thread::spawn(move || {
            let mut requests = Vec::new();
            loop {
                let (mut client, _) = server.accept().unwrap();
                let mut reader = BufReader::new(&client);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap().to_owned();
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                }
                let body = if path.starts_with("/get-file-info?") {
                    let (format, file) = if path.contains("quality=lossless") { (codec, "first") } else { ("mp3", "lossy") };
                    serde_json::json!({"result": {"downloadInfo": {"codec": format, "url": format!("{base}/{file}")}}})
                        .to_string()
                        .into_bytes()
                } else if path.starts_with("/tracks/7/download-info") {
                    br#"{"result":[]}"#.to_vec()
                } else if path == "/first" && valid_audio {
                    include_bytes!("../../../tests/fixtures/flac24.m4a").to_vec()
                } else {
                    assert!(matches!(path.as_str(), "/first" | "/lossy"));
                    include_bytes!("../../../tests/fixtures/silence.mp3").to_vec()
                };
                write!(client, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                client.write_all(&body).unwrap();
                let done = path == "/lossy" || (path == "/first" && expected == "FLAC");
                requests.push(path);
                if done {
                    return requests;
                }
            }
        });
        let track = crate::api::parse_track(&serde_json::json!({"id": 7, "title": "track"})).unwrap();
        let (_, mut decoder, _, label) = load_track(Some(&api), None, &track, 0).unwrap();
        assert_eq!(label, expected);
        assert!(decoder.next().is_some());
        let requests = worker.join().unwrap();
        assert!(requests[0].contains("quality=lossless"));
        assert_eq!(requests.iter().any(|p| p.contains("download-info")), expected == "MP3");
    }
}

#[test]
fn superseded_prefetch_starts_a_new_worker() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let (tx, rx) = mpsc::channel();
    let mut engine = Engine::new(tx, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    engine.api = Some(Api::local_server(format!("http://{}", server.local_addr().unwrap())));
    let track = crate::api::parse_track(&serde_json::json!({"id": 7, "title": "track"})).unwrap();
    let key = PrefetchKey::current(&track.id);
    engine.prefetching = Some(PrefetchKey { id: key.id.clone(), quality: key.quality.wrapping_add(1) });
    engine.q.queue.push_back(track);
    engine.sh().duration = 10.0;
    engine.prefetch_next();
    assert!(engine.prefetching.as_ref() == Some(&key));
    let worker = thread::spawn(move || {
        let (mut client, _) = server.accept().unwrap();
        let mut reader = BufReader::new(&client);
        let mut path = String::new();
        reader.read_line(&mut path).unwrap();
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap() == 0 || header == "\r\n" {
                break;
            }
        }
        write!(client, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").unwrap();
        path
    });
    let msg = rx.recv_timeout(Duration::from_secs(10)).expect("нет результата новой предзагрузки");
    assert!(matches!(msg, Msg::Prefetch { key: ref got, .. } if *got == key));
    let path = worker.join().unwrap();
    if key.quality == 0 {
        assert!(path.contains("quality=lossless"));
    } else {
        assert!(path.contains("/tracks/7/download-info"));
    }
}

#[test]
fn changing_quality_discards_ready_and_inflight_prefetch() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let track = crate::api::parse_track(&serde_json::json!({"id": 7, "title": "track"})).unwrap();
    let buf = Buf::from_bytes(include_bytes!("../../../tests/fixtures/silence.mp3"));
    let audio = || {
        let (reader, ctrl) = buf.controlled_reader();
        (buf.clone(), Decoded::open(reader).unwrap(), ctrl, "MP3".into())
    };
    let mut key = PrefetchKey::current(&track.id);
    key.quality = key.quality.wrapping_add(1);
    engine.q.queue.push_back(track.clone());
    engine.q.current = Some(track);
    engine.prefetch = Some((key.clone(), audio()));
    engine.loaded = true;
    engine.paused = false;
    engine.crossfade = Duration::from_secs(1);
    engine.sh().duration = 10.0;
    engine.held_pos = Some(9.5);
    assert!(!engine.crossfade_due(), "кроссфейд принял трек в прежнем качестве");
    engine.start_current();
    assert!(engine.prefetch.is_none() && engine.current_buf.is_none() && engine.sh().error.is_none(), "устаревший трек передан в плеер");
    engine.prefetching = Some(key.clone());
    engine.handle(Msg::Prefetch { request: engine.prefetch_request.wrapping_sub(1), key: key.clone(), res: Ok(audio()) });
    assert!(engine.prefetching.is_some() && engine.prefetch.is_none());
    engine.handle(Msg::Prefetch { request: engine.prefetch_request, key, res: Ok(audio()) });
    assert!(engine.prefetching.is_none() && engine.prefetch.is_none() && engine.current_buf.is_none());
}

#[test]
fn login_retries_after_network_error() {
    let mut e = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    e.api = Some(Api::new(""));
    e.handle(Msg::Account { gen: 0, res: Err("сеть: operation timed out".into()) });
    assert!(matches!(e.sh().status, Status::Failed(_)));
    assert!(e.api.is_some());
    let (at, n) = e.account_retry.expect("повтор назначен");
    assert_eq!(n, 1);
    assert!(at > Instant::now() + Duration::from_millis(1500));
    e.handle(Msg::Account { gen: 0, res: Err("сеть: connection refused".into()) });
    assert_eq!(e.sh().status, Status::Connecting);
    assert_eq!(e.account_retry.map(|(_, n)| n), Some(2));
    e.handle(Msg::Account { gen: 0, res: Err("нет доступа (HTTP 401) — токен не подошёл или истёк.".into()) });
    assert!(e.account_retry.is_none() && e.api.is_none());
    assert_eq!(account_retry_delay(1), Duration::from_secs(2));
    assert_eq!(account_retry_delay(5), Duration::from_secs(30));
    assert_eq!(account_retry_delay(9), Duration::from_secs(60));
}

#[test]
fn wave_skip_keeps_tracks_returned_by_back() {
    let mut e = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let t = |id: u32| {
        let mut t = crate::api::parse_track(&serde_json::json!({"id": id, "title": "t"})).unwrap();
        t.batch_id = "b".into();
        t
    };
    e.wave.session = "s".into();
    e.q.queue = VecDeque::from([t(2), t(3), t(9)]);
    e.q.returned = 2;
    e.play_from_queue();
    e.refresh_wave();
    assert_eq!(e.q.queue.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["3"]);
}

#[test]
fn enqueued_list_keeps_its_order() {
    let mut e = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let t = |id: u32| crate::api::parse_track(&serde_json::json!({"id": id, "title": "t"})).unwrap();
    let ids = |e: &Engine| e.q.queue.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
    e.q.queue.push_back(t(1));
    e.cmd(Cmd::Enqueue { tracks: vec![t(2), t(3)], next: true });
    assert_eq!(ids(&e), ["2", "3", "1"]);
    e.cmd(Cmd::Enqueue { tracks: vec![t(4), t(5)], next: false });
    assert_eq!(ids(&e), ["2", "3", "1", "4", "5"]);
}

#[test]
fn closing_while_restored_track_loads_keeps_ynison_position() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let track = crate::api::parse_track(&serde_json::json!({"id": 7, "title": "Track", "durationMs": 120000})).unwrap();
    engine.apply_resume(Resume {
        source: Source::Wave,
        tracks: vec![track],
        index: 0,
        position: 37.5,
        repeat: Repeat::Off,
        order: None,
    });
    assert!(!engine.loaded);
    let now = engine.ynison_now().unwrap();
    assert!(now.playback.paused);
    assert_eq!(now.playback.progress_ms, 37_500);
}

#[test]
fn seek_keeps_latest_position_until_audio_acknowledges_it() {
    let (tx, rx) = mpsc::channel();
    let mut e = Engine::new(tx.clone(), Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let player = Player {
        tx: tx.clone(),
        shared: e.shared.clone(),
        likes: e.likes.clone(),
        dislikes: e.dislikes.clone(),
        eq: e.eq.clone(),
        meter: e.meter.clone(),
        _guard: Arc::new(ShutdownGuard(tx)),
    };
    e.loaded = true;
    e.held_pos = Some(10.0);
    e.sh().track = crate::api::parse_track(&serde_json::json!({"id": 1, "title": "seek"}));
    e.sh().duration = 100.0;

    for seconds in [80.0, 20.0] {
        assert_eq!(player.seek(seconds), Some(seconds));
        e.sync();
        assert_eq!(player.state().position, seconds);
    }
    e.handle(rx.recv().unwrap());
    e.sync();
    assert_eq!(e.held_pos, Some(10.0));
    assert_eq!(player.state().position, 20.0);
    e.handle(rx.recv().unwrap());
    e.sync();
    assert_eq!(e.held_pos, Some(20.0));
    e.held_pos = Some(21.0);
    e.sync();
    assert_eq!(player.state().position, 21.0);

    player.seek(90.0);
    e.gen += 1;
    e.held_pos = Some(0.0);
    e.handle(rx.recv().unwrap());
    e.sync();
    assert_eq!(player.state().position, 0.0);
}

#[test]
fn dislike_survives_an_earlier_like_reply() {
    let mut e = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let (bg, _jobs) = mpsc::channel();
    e.bg = bg;
    e.api = Some(Api::new(""));
    e.uid = "account".into();
    let track = crate::api::parse_track(&serde_json::json!({"id": 7, "title": "Track"})).unwrap();
    e.q.current = Some(track.clone());
    e.toggle_like(track, None);
    e.cmd(Cmd::Dislike(None));
    e.handle(Msg::ReactionFinished {
        owner: ReactionOwner::Yandex("account".into()),
        id: "7".into(),
        seq: 1,
        kind: Reaction::Like,
        remove: false,
        result: Ok(()),
    });
    assert!(!e.likes.lock().unwrap().contains("7"));
    assert!(e.dislikes.lock().unwrap().contains("7"));
    e.handle(Msg::Likes(ReactionOwner::Yandex("account".into()), Ok(vec!["7".into()])));
    assert!(!e.likes.lock().unwrap().contains("7"));
    e.handle(Msg::ReactionFinished {
        owner: ReactionOwner::Yandex("account".into()),
        id: "7".into(),
        seq: 2,
        kind: Reaction::Dislike,
        remove: false,
        result: Err("offline".into()),
    });
    assert!(e.likes.lock().unwrap().contains("7"));
    assert!(!e.dislikes.lock().unwrap().contains("7"));
}

#[test]
fn queued_likes_keep_the_last_saved_state_on_error() {
    let mut e = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let (bg, _jobs) = mpsc::channel();
    e.bg = bg;
    e.api = Some(Api::new(""));
    e.uid = "account".into();
    let track = crate::api::parse_track(&serde_json::json!({"id": 7, "title": "Track"})).unwrap();
    let reply = |seq, remove, result| Msg::ReactionFinished {
        owner: ReactionOwner::Yandex("account".into()),
        id: "7".into(),
        seq,
        kind: Reaction::Like,
        remove,
        result,
    };
    e.toggle_like(track.clone(), None);
    e.toggle_like(track.clone(), None);
    e.handle(reply(1, false, Ok(())));
    assert!(!e.likes.lock().unwrap().contains("7"));
    e.handle(reply(2, true, Err("offline".into())));
    assert!(e.likes.lock().unwrap().contains("7"));
    e.toggle_like(track, None);
    e.handle(reply(3, true, Ok(())));
    e.handle(Msg::Likes(ReactionOwner::Yandex("account".into()), Ok(vec!["7".into(), "9".into()])));
    let likes = e.likes.lock().unwrap();
    assert!(!likes.contains("7"));
    assert!(likes.contains("9"));
}

#[test]
fn explicit_filter_survives_repeat_and_previous() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let blocked = crate::api::parse_track(&serde_json::json!({"id":1,"title":"E","explicit":true})).unwrap();
    let allowed = crate::api::parse_track(&serde_json::json!({"id":2,"title":"A"})).unwrap();
    let previous = crate::api::ALLOW_EXPLICIT.swap(false, std::sync::atomic::Ordering::Relaxed);
    engine.q.list = Some(ListPlay { deferred: VecDeque::new(), all: vec![blocked.clone(), allowed.clone()], after: After::Loop });
    engine.q.repeat = Repeat::All;
    engine.play_from_queue();
    let repeated = engine.q.current.take().map(|t| t.id);
    engine.q.history = vec![allowed, blocked];
    engine.prev();
    let previous_track = engine.q.current.take().unwrap().id;
    let explicit = engine.q.list.as_ref().unwrap().all[0].clone();
    engine.q.list.as_mut().unwrap().all = vec![explicit.clone()];
    engine.q.list.as_mut().unwrap().after = After::Wave(Source::Wave);
    engine.q.repeat = Repeat::Off;
    engine.q.queue = VecDeque::from([explicit]);
    engine.play_from_queue();
    engine.set_allow_explicit(true);
    engine.cmd(Cmd::PlayPause);
    let resumed = engine.q.current.take().map(|t| t.id);
    crate::api::ALLOW_EXPLICIT.store(false, std::sync::atomic::Ordering::Relaxed);
    let kept = engine.q.list.as_ref().unwrap().all[0].clone();
    let mut other = kept.clone();
    other.id = "3".into();
    engine.q.current = Some(kept.clone());
    engine.cmd(Cmd::PlayList { source: Source::Wave, tracks: vec![other, kept], start: 1, after: After::Loop });
    let still = engine.q.current.as_ref().map(|t| t.id.clone());
    let told = engine.sh().error.is_some();
    crate::api::ALLOW_EXPLICIT.store(previous, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(still.as_deref(), Some("1"));
    assert!(told);
    assert_eq!(resumed.as_deref(), Some("1"));
    assert_eq!(repeated.as_deref(), Some("2"));
    assert_eq!(previous_track, "2");
}

#[test]
fn wave_drops_list_repeat_and_keeps_track_repeat() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    engine.q.repeat = Repeat::All;
    engine.cmd(Cmd::Wave(Source::Wave));
    let after_list = engine.q.repeat;
    engine.cmd(Cmd::Repeat(Repeat::One));
    engine.cmd(Cmd::Wave(Source::Seed { station: "activity:road-trip".into(), header: String::new(), title: String::new() }));
    assert_eq!(after_list, Repeat::Off);
    assert_eq!(engine.q.repeat, Repeat::One);
}

#[test]
fn vk_likes_are_isolated_from_yandex_login_and_vk_logout() {
    let mut e = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let (bg, _jobs) = mpsc::channel();
    e.bg = bg;
    let vk_gen = e.vk_gen;
    e.handle(Msg::Likes(ReactionOwner::Vk(vk_gen), Ok(vec!["vk:1_2".into()])));
    assert!(e.likes.lock().unwrap().contains("vk:1_2"));
    // Выход/вход Яндекса не стирает VK-лайки.
    e.cmd(Cmd::Logout);
    assert!(e.likes.lock().unwrap().contains("vk:1_2"));
    // Выход из VK стирает VK-лайки и отбрасывает запоздалые ответы старого vk_gen.
    e.cmd(Cmd::Vk(None));
    assert!(!e.likes.lock().unwrap().contains("vk:1_2"));
    e.handle(Msg::Likes(ReactionOwner::Vk(vk_gen), Ok(vec!["vk:1_2".into()])));
    assert!(!e.likes.lock().unwrap().contains("vk:1_2"));
}

#[test]
fn prev_with_empty_history_seeks_podcast_to_zero_without_falling_back_to_server_progress() {
    let mut e = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let mut ep = crate::api::parse_track(&serde_json::json!({"id": 55, "title": "Ep", "durationMs": 300000})).unwrap();
    ep.remember_position = true;
    ep.stream_progress = Some(120.0);
    e.q.current = Some(ep.clone());
    e.loaded = true;
    e.held_pos = Some(2.0);
    e.prev();
    assert_eq!(e.held_pos, Some(0.0));
    assert_eq!(e.progress.get("55"), Some(&0.0));
    assert_eq!(e.progress_of(&ep), None, "после перемотки в 0:00 нельзя откатываться на серверный stream_progress");
}

#[cfg(feature = "stems")]
#[test]
fn stale_stems_messages_do_not_steal_active_cancel_handles() {
    let mut e = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    e.q.current = Some(crate::api::parse_track(&serde_json::json!({"id": "2", "title": "B", "durationMs": 60000})).unwrap());
    e.gen = 2;
    e.stem_extract_gen = 5;
    let active_extract = Arc::new(AtomicBool::new(false));
    let buf = Buf::produce(None, |_| Ok(())).unwrap();
    e.stem_extract_cancel = Some((active_extract.clone(), buf));
    e.stem_state = StemState::Running { stage: "B".into(), done_chunks: 1, total_chunks: 4, progress: 0.25 };

    // Устаревшее завершение от предыдущего трека не должно забирать cancel-флаг нового трека.
    e.on_stems_extract_finished(1, 4, "1".into(), Err("Отменено".into()));
    assert!(e.stem_extract_cancel.is_some());
    assert!(matches!(e.stem_state, StemState::Running { done_chunks: 1, .. }));

    // Устаревший прогресс тоже игнорируется.
    e.on_stems_extract_progress(4, "2", "old".into(), 9, 9, 1.0);
    assert!(matches!(e.stem_state, StemState::Running { done_chunks: 1, .. }));

    // Аналогично для скачивания модели.
    e.stem_download_gen = 3;
    let active_dl = Arc::new(AtomicBool::new(false));
    e.stem_download_cancel = Some(active_dl);
    e.stem_state = StemState::Downloading { stage: "dl".into(), done_bytes: 10, total_bytes: 100 };
    e.on_stems_download_finished(2, Err("Отменено".into()));
    assert!(e.stem_download_cancel.is_some());
    assert!(matches!(e.stem_state, StemState::Downloading { done_bytes: 10, .. }));
}

#[test]
fn pause_releases_the_playback_stream() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    let Some(before) = crate::audio::output::our_playback_streams() else { return };
    if !engine.ensure_audio() {
        return;
    }
    engine.loaded = true;
    engine.paused = false;
    std::thread::sleep(std::time::Duration::from_millis(400));
    let during = crate::audio::output::our_playback_streams().expect("pw-dump");
    engine.cmd(Cmd::PlayPause);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let after = crate::audio::output::our_playback_streams().expect("pw-dump");
    assert!(during > before, "выход не открылся: было {before}, стало {during}");
    assert!(engine.audio.is_none(), "пауза оставила звуковую карту открытой");
    assert!(engine.held_pos.is_some(), "пауза не запомнила позицию");
    assert_eq!(after, before, "после паузы поток PipeWire остался: {after}");
}

fn vk_track(id: &str) -> Track {
    let mut t = ym_track("1");
    t.id = format!("vk:{id}");
    t.title = format!("VK {id}");
    t
}

fn ym_track(id: &str) -> Track {
    crate::api::parse_track(&serde_json::json!({"id": id, "title": format!("YM {id}")})).unwrap()
}

#[test]
fn vk_mix_empty_batch_resets_offset_and_schedules_retry() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    engine.set_source(Source::VkMix);
    engine.vk = Some(crate::vk_api::VkApi::local_server("http://127.0.0.1:1/".into()));
    engine.vk_mix_offset = 25;

    // При offset > 0 пустой ответ сбрасывает offset и сразу запускает повторный запрос.
    engine.on_vk_mix(Vec::new(), false);
    assert_eq!(engine.vk_mix_offset, 0);
    assert!(engine.wave.fetching);
    assert!(engine.wave.retry_at.is_none());

    // При offset == 0 пустой ответ планирует отложенный ретрай, чтобы микс не умирал навсегда.
    engine.wave.fetching = false;
    engine.on_vk_mix(Vec::new(), false);
    assert!(engine.wave.retry_at.is_some());
}

#[test]
fn vk_mix_prefetches_next_batch_before_queue_runs_dry() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    engine.set_source(Source::VkMix);
    engine.vk = Some(crate::vk_api::VkApi::local_server("http://127.0.0.1:1/".into()));
    for i in 1..=4 {
        engine.q.queue.push_back(vk_track(&format!("1_{i}")));
    }

    engine.play_from_queue();
    // После извлечения первого трека в очереди осталось 3 трека -> движок должен заранее подгрузить следующую пачку.
    assert_eq!(engine.q.queue.len(), 3);
    assert!(engine.wave.fetching);
}

#[test]
fn vk_mix_play_fetches_without_yandex_login() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    engine.set_source(Source::VkMix);
    engine.vk = Some(crate::vk_api::VkApi::local_server("http://127.0.0.1:1/".into()));
    assert_eq!(engine.sh().status, Status::LoggedOut);

    engine.play();
    assert!(engine.wave.fetching);
}

#[test]
fn queue_wave_keeps_current_track_and_replaces_tail() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    engine.api = Some(Api::local_server("http://127.0.0.1:1".into()));
    engine.vk = Some(crate::vk_api::VkApi::local_server("http://127.0.0.1:1/".into()));

    // Яндекс-волна играет: переходим на VK Микс после текущего трека.
    engine.set_source(Source::Wave);
    engine.q.current = Some(ym_track("10"));
    engine.q.queue.push_back(ym_track("11"));
    engine.q.queue.push_back(ym_track("12"));
    engine.vk_mix_offset = 50;

    engine.cmd(Cmd::QueueWave(Source::VkMix));
    assert_eq!(engine.q.current.as_ref().map(|t| t.id.as_str()), Some("10"));
    assert!(engine.q.queue.is_empty());
    assert_eq!(engine.q.source, Source::VkMix);
    assert_eq!(engine.vk_mix_offset, 0);
    assert!(engine.wave.fetching);

    // Обратно: играет VK-трек, переходим на Мою волну после текущего трека.
    engine.wave.fetching = false;
    engine.q.current = Some(vk_track("5_6"));
    engine.q.queue.push_back(vk_track("5_7"));
    engine.cmd(Cmd::QueueWave(Source::Wave));
    assert_eq!(engine.q.current.as_ref().map(|t| t.id.as_str()), Some("vk:5_6"));
    assert!(engine.q.queue.is_empty());
    assert_eq!(engine.q.source, Source::Wave);
    assert!(engine.wave.fetching);
    // VK-трек не попадает в rotor_queue для Яндекс-ротора.
    assert!(WaveTracker::rotor_queue(&engine.q.history, engine.q.current.as_ref()).is_empty());
}

#[test]
fn mixed_wave_replaces_current_track_isolates_ynison_and_keeps_rotor_history() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    engine.api = Some(Api::local_server("http://127.0.0.1:1".into()));
    engine.vk = Some(crate::vk_api::VkApi::local_server("http://127.0.0.1:1/".into()));

    // Имитируем уже играющий трек Яндекса до включения микса.
    engine.set_source(Source::Wave);
    let mut old = ym_track("10");
    old.batch_id = "b0".into();
    engine.q.current = Some(old);
    engine.loaded = true;

    engine.cmd(Cmd::MixedWave);
    // Старый трек ушёл в историю, `current` сброшен (не залипает со старым треком и loading=true).
    assert_eq!(engine.q.source, Source::MixedWave);
    assert!(engine.q.current.is_none());
    assert!(!engine.loaded);
    assert!(engine.sh().loading);
    assert!(engine.is_vk_playback());
    assert!(engine.mixed_wave.ym_fetching);
    assert!(engine.mixed_wave.vk_fetching);

    // Приходит батч Яндекса — первый трек сразу берётся в `current`, а не висит в очереди.
    let mut ym1 = ym_track("20");
    ym1.batch_id = "b1".into();
    let mut ym2 = ym_track("21");
    ym2.batch_id = "b1".into();
    engine.mixed_wave.ym_fetching = false;
    engine.on_mixed_ym_batch(
        crate::api::Batch {
            session: "sess".into(),
            batch_id: "b1".into(),
            seeds: vec![],
            tracks: vec![ym1, ym2],
            liked: vec![],
        },
        0,
    );
    assert_eq!(engine.q.current.as_ref().map(|t| t.id.as_str()), Some("20"));
    assert!(engine.ynison_now().is_none());

    // После VK-трека в истории `rotor_queue` всё равно находит последний трек Яндекса.
    engine.q.history.push(vk_track("9_9"));
    let rq = WaveTracker::rotor_queue(&engine.q.history, None);
    assert_eq!(rq, vec!["10".to_string()]);
}

#[test]
fn queue_mixed_wave_keeps_current_track_and_alternates_next() {
    let mut engine = Engine::new(mpsc::channel().0, Default::default(), Default::default(), Arc::new(|| {}), Default::default());
    engine.api = Some(Api::local_server("http://127.0.0.1:1".into()));
    engine.vk = Some(crate::vk_api::VkApi::local_server("http://127.0.0.1:1/".into()));

    engine.set_source(Source::Wave);
    let mut cur = ym_track("10");
    cur.artists = "Artist 10".into();
    cur.title = "Track 10".into();
    engine.q.current = Some(cur);
    engine.loaded = true;

    engine.cmd(Cmd::QueueWave(Source::MixedWave));
    assert_eq!(engine.q.source, Source::MixedWave);
    assert_eq!(engine.q.current.as_ref().map(|t| t.id.as_str()), Some("10"));
    assert!(engine.loaded);
    assert!(engine.ynison_now().is_none());
    assert!(engine.mixed_wave.ym_fetching);
    assert!(engine.mixed_wave.vk_fetching);

    let mut dup = ym_track("10");
    dup.artists = "Artist 10".into();
    dup.title = "Track 10".into();
    let mut ym2 = ym_track("20");
    ym2.artists = "Artist 20".into();
    ym2.title = "Track 20".into();
    let mut vk1 = vk_track("1_2");
    vk1.artists = "VK Artist".into();
    vk1.title = "VK Track".into();

    engine.mixed_wave.ym_fetching = false;
    engine.on_mixed_ym_batch(
        crate::api::Batch {
            session: "sess".into(),
            batch_id: "b1".into(),
            seeds: vec![],
            tracks: vec![dup, ym2],
            liked: vec![],
        },
        0,
    );
    assert!(engine.q.queue.is_empty(), "ожидаем VK-трек после текущего трека Яндекса");

    engine.mixed_wave.vk_fetching = false;
    engine.on_mixed_vk_batch(vec![vk1]);
    let ids: Vec<&str> = engine.q.queue.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["vk:1_2", "20"]);
}

#[test]
fn suspend_keeps_engine_alive_for_future_commands() {
    let p = Player::spawn(Arc::new(|| {}));
    p.suspend()
        .recv_timeout(Duration::from_secs(2))
        .expect("suspend completed");
    p.send(Cmd::Repeat(Repeat::All));
    p.send(Cmd::Shuffle(true));
    p.send(Cmd::Volume(0.42));
    p.suspend()
        .recv_timeout(Duration::from_secs(2))
        .expect("second suspend completed");
    let st = p.state();
    assert_eq!(st.repeat, Repeat::All);
    assert!(st.shuffle);
    assert!((st.volume - 0.42).abs() < 1e-4, "volume = {}", st.volume);
}

/// Сетевой тест: ссылка на поток → скачивание → декодирование (без токена — 30-сек превью).
#[test]
#[ignore]
fn stream_and_decode() {
    let api = Api::new("");
    let link = api.stream_url("57703", 0).expect("stream url");
    let bytes = api.fetch_bytes(&link.url).expect("download");
    assert!(bytes.len() > 50_000);
    let dec = Decoded::open(Cursor::new(bytes)).expect("decode");
    let samples = dec.take(44100).count();
    assert!(samples > 1000);
}
