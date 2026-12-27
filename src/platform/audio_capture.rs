//! Захват системного звука (WASAPI Loopback на Windows, `parec` на Linux) и микрофона
//! для распознавания играющего трека через `yamusic_core::audio::recognize`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};
use yamusic_core::audio::recognize::{recognize_signature, RecognizedTrack, Signature, SignatureGenerator};

/// Откуда захватывать звук.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    /// Системный звук компьютера (игры, браузер, видео, звонки).
    System,
    /// Микрофон по умолчанию.
    Microphone,
}

/// События процесса распознавания для интерфейса.
#[derive(Clone, Debug)]
pub enum CaptureEvent {
    /// Текущий сглаженный уровень звука (`0.0..=1.0`) для индикатора.
    Level(f32),
    /// Текстовый статус («Слушаю звук ПК…», «Определяю трек…», «Звук не слышен…»).
    Status(String),
    /// Трек распознан.
    Found(RecognizedTrack),
    /// За отведённое время совпадений не нашлось.
    NotFound,
    /// Ошибка захвата или сети.
    Failed(String),
}

/// Запустить фоновый захват и прогрессивное распознавание (попытки на 3.5, 7 и 10.5 с).
/// Отмена происходит сбросом/установкой `cancel` в `true`.
pub fn start(
    source: CaptureSource,
    cancel: Arc<AtomicBool>,
    on_event: impl Fn(CaptureEvent) + Send + Sync + 'static,
) {
    let _ = thread::Builder::new().name("audio-recognize".into()).spawn(move || {
        let res = run_capture(source, &cancel, &on_event);
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        if let Err(err) = res {
            on_event(CaptureEvent::Failed(err));
        }
    });
}

struct QueryRunner {
    in_flight: Arc<AtomicBool>,
    rx: mpsc::Receiver<Result<Option<RecognizedTrack>, String>>,
    tx: mpsc::Sender<Result<Option<RecognizedTrack>, String>>,
    attempts_sent: u8,
    last_error: Option<String>,
}

impl QueryRunner {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            in_flight: Arc::new(AtomicBool::new(false)),
            rx,
            tx,
            attempts_sent: 0,
            last_error: None,
        }
    }

    fn maybe_trigger(&mut self, sig_gen: &SignatureGenerator, on_event: &dyn Fn(CaptureEvent)) {
        const THRESHOLDS: [f32; 3] = [3.5, 7.0, 10.5];
        let idx = usize::from(self.attempts_sent);
        if idx >= THRESHOLDS.len() || self.in_flight.load(Ordering::Acquire) {
            return;
        }
        if sig_gen.duration_secs() < THRESHOLDS[idx] {
            return;
        }
        let sig: Signature = sig_gen.snapshot();
        if sig.peak_count() < 8 {
            return;
        }
        self.attempts_sent += 1;
        self.in_flight.store(true, Ordering::Release);
        on_event(CaptureEvent::Status("Определяю трек…".into()));
        let in_flight = self.in_flight.clone();
        let tx = self.tx.clone();
        let _ = thread::Builder::new().name("shazam-query".into()).spawn(move || {
            let res = recognize_signature(&sig);
            let _ = tx.send(res);
            in_flight.store(false, Ordering::Release);
        });
    }

    /// Проверяет ответы от Shazam. `Some(track)` — нашли, можно завершать захват.
    fn poll_found(&mut self) -> Option<RecognizedTrack> {
        while let Ok(res) = self.rx.try_recv() {
            match res {
                Ok(Some(track)) => return Some(track),
                Ok(None) => {}
                Err(e) => self.last_error = Some(e),
            }
        }
        None
    }

    /// Дождаться активного запроса (если запущен) или выполнить финальную попытку.
    fn finish(
        mut self,
        sig_gen: &SignatureGenerator,
        cancel: &AtomicBool,
        on_event: &dyn Fn(CaptureEvent),
    ) -> Result<(), String> {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        if self.in_flight.load(Ordering::Acquire) {
            if let Ok(res) = self.rx.recv_timeout(Duration::from_secs(10)) {
                match res {
                    Ok(Some(track)) => {
                        on_event(CaptureEvent::Found(track));
                        return Ok(());
                    }
                    Ok(None) => {}
                    Err(e) => self.last_error = Some(e),
                }
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let sig = sig_gen.snapshot();
        if self.attempts_sent == 0 && sig.peak_count() >= 8 {
            on_event(CaptureEvent::Status("Определяю трек…".into()));
            match recognize_signature(&sig) {
                Ok(Some(track)) => {
                    on_event(CaptureEvent::Found(track));
                    return Ok(());
                }
                Ok(None) => {}
                Err(e) => self.last_error = Some(e),
            }
        }
        if let Some(err) = self.last_error {
            return Err(err);
        }
        on_event(CaptureEvent::NotFound);
        Ok(())
    }
}

#[cfg(windows)]
fn run_capture(
    source: CaptureSource,
    cancel: &AtomicBool,
    on_event: &dyn Fn(CaptureEvent),
) -> Result<(), String> {
    use std::ffi::c_void;
    use windows::core::GUID;
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };

    const WAVE_FORMAT_PCM: u16 = 1;
    const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
    const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
    const SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
    const SUBTYPE_IEEE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

    #[derive(Clone, Copy)]
    enum SampleFmt {
        F32,
        I16,
        I32,
    }

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    struct FormatGuard(*mut WAVEFORMATEX);
    impl Drop for FormatGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
            }
        }
    }

    let listen_msg = match source {
        CaptureSource::System => "Слушаю звук компьютера…",
        CaptureSource::Microphone => "Слушаю микрофон…",
    };
    on_event(CaptureEvent::Status(listen_msg.into()));

    unsafe {
        let _com = ComGuard(CoInitializeEx(None, COINIT_MULTITHREADED).is_ok());
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .map_err(|e| format!("WASAPI enumerator: {e}"))?;
        let flow = match source {
            CaptureSource::System => eRender,
            CaptureSource::Microphone => eCapture,
        };
        let device = enumerator
            .GetDefaultAudioEndpoint(flow, eConsole)
            .map_err(|_| match source {
                CaptureSource::System => "Не найдено устройство вывода звука".to_string(),
                CaptureSource::Microphone => "Микрофон не найден".to_string(),
            })?;
        let client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("WASAPI activate: {e}"))?;
        let mix_ptr = client
            .GetMixFormat()
            .map_err(|e| format!("WASAPI GetMixFormat: {e}"))?;
        let _fmt_guard = FormatGuard(mix_ptr);
        let wf = *mix_ptr;
        let channels = wf.nChannels.max(1);
        let sample_rate = wf.nSamplesPerSec.max(8000);
        let bits = wf.wBitsPerSample;

        let sample_fmt = match wf.wFormatTag {
            WAVE_FORMAT_IEEE_FLOAT => SampleFmt::F32,
            WAVE_FORMAT_PCM if bits == 16 => SampleFmt::I16,
            WAVE_FORMAT_PCM if bits == 32 => SampleFmt::I32,
            WAVE_FORMAT_EXTENSIBLE => {
                let ext = *(mix_ptr as *const WAVEFORMATEXTENSIBLE);
                let sub = ext.SubFormat;
                if sub == SUBTYPE_IEEE_FLOAT {
                    SampleFmt::F32
                } else if sub == SUBTYPE_PCM && bits == 16 {
                    SampleFmt::I16
                } else if sub == SUBTYPE_PCM && bits == 32 {
                    SampleFmt::I32
                } else {
                    return Err(format!("Неподдерживаемый формат аудио ({bits} бит)"));
                }
            }
            tag => return Err(format!("Неподдерживаемый формат аудио (tag={tag}, {bits} бит)")),
        };

        let flags = match source {
            CaptureSource::System => AUDCLNT_STREAMFLAGS_LOOPBACK,
            CaptureSource::Microphone => 0,
        };
        // Буфер 200 мс (в единицах 100 нс).
        client
            .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, mix_ptr, None)
            .map_err(|e| format!("WASAPI Initialize: {e}"))?;
        let capture: IAudioCaptureClient = client
            .GetService()
            .map_err(|e| format!("WASAPI CaptureClient: {e}"))?;
        client.Start().map_err(|e| format!("WASAPI Start: {e}"))?;

        let mut sig_gen = SignatureGenerator::new();
        let mut runner = QueryRunner::new();
        let mut f32_buf = Vec::<f32>::with_capacity(4096);
        let started = Instant::now();
        let mut last_level_at = Instant::now();
        let mut smooth_level = 0.0f32;
        let mut peak_rms = 0.0f32;
        let mut silence_warned = false;
        let max_duration = Duration::from_secs(12);

        while !cancel.load(Ordering::Relaxed) && started.elapsed() < max_duration {
            if let Some(track) = runner.poll_found() {
                let _ = client.Stop();
                on_event(CaptureEvent::Found(track));
                return Ok(());
            }

            let mut got_packet = false;
            loop {
                let packet_len = capture.GetNextPacketSize().unwrap_or(0);
                if packet_len == 0 {
                    break;
                }
                got_packet = true;
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut num_frames: u32 = 0;
                let mut buf_flags: u32 = 0;
                if capture
                    .GetBuffer(&mut data_ptr, &mut num_frames, &mut buf_flags, None, None)
                    .is_err()
                {
                    break;
                }
                let total_samples = num_frames as usize * usize::from(channels);
                f32_buf.clear();
                let silent = (buf_flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data_ptr.is_null();
                if !silent && total_samples > 0 {
                    f32_buf.reserve(total_samples);
                    match sample_fmt {
                        SampleFmt::F32 => {
                            let slice = std::slice::from_raw_parts(data_ptr as *const f32, total_samples);
                            f32_buf.extend_from_slice(slice);
                        }
                        SampleFmt::I16 => {
                            let slice = std::slice::from_raw_parts(data_ptr as *const i16, total_samples);
                            f32_buf.extend(slice.iter().map(|&s| f32::from(s) / 32768.0));
                        }
                        SampleFmt::I32 => {
                            let slice = std::slice::from_raw_parts(data_ptr as *const i32, total_samples);
                            f32_buf.extend(slice.iter().map(|&s| (s as f64 / 2_147_483_648.0) as f32));
                        }
                    }
                    let rms = sig_gen.push_f32(&f32_buf, sample_rate, channels);
                    peak_rms = peak_rms.max(rms);
                    let scaled = (rms * 3.5).clamp(0.0, 1.0);
                    smooth_level = if scaled > smooth_level {
                        smooth_level * 0.4 + scaled * 0.6
                    } else {
                        smooth_level * 0.8 + scaled * 0.2
                    };
                }
                let _ = capture.ReleaseBuffer(num_frames);
            }

            if !got_packet {
                smooth_level *= 0.82;
            }
            if last_level_at.elapsed() >= Duration::from_millis(60) {
                last_level_at = Instant::now();
                on_event(CaptureEvent::Level(smooth_level));
            }
            if !silence_warned && started.elapsed() >= Duration::from_secs(3) && peak_rms < 0.0015 {
                silence_warned = true;
                on_event(CaptureEvent::Status("Звук не слышен — включите трек".into()));
            } else if silence_warned && peak_rms >= 0.005 && runner.attempts_sent == 0 {
                silence_warned = false;
                on_event(CaptureEvent::Status(listen_msg.into()));
            }

            runner.maybe_trigger(&sig_gen, on_event);
            thread::sleep(Duration::from_millis(20));
        }

        let _ = client.Stop();
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        if peak_rms < 0.0015 {
            on_event(CaptureEvent::NotFound);
            return Ok(());
        }
        runner.finish(&sig_gen, cancel, on_event)
    }
}

#[cfg(target_os = "linux")]
fn run_capture(
    source: CaptureSource,
    cancel: &AtomicBool,
    on_event: &dyn Fn(CaptureEvent),
) -> Result<(), String> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let listen_msg = match source {
        CaptureSource::System => "Слушаю звук компьютера…",
        CaptureSource::Microphone => "Слушаю микрофон…",
    };
    on_event(CaptureEvent::Status(listen_msg.into()));

    let mut cmd = Command::new("parec");
    cmd.args(["--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=40"]);
    if source == CaptureSource::System {
        cmd.args(["-d", "@DEFAULT_MONITOR@"]);
    }
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Для захвата звука на Linux нужен parec (PulseAudio / PipeWire)".to_string())?;
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return Err("Не удалось открыть поток parec".into());
    };

    let mut sig_gen = SignatureGenerator::new();
    let mut runner = QueryRunner::new();
    let mut raw = [0u8; 2048];
    let mut pcm = Vec::<i16>::with_capacity(1024);
    let started = Instant::now();
    let mut last_level_at = Instant::now();
    let mut smooth_level = 0.0f32;
    let mut peak_rms = 0.0f32;
    let max_duration = Duration::from_secs(12);

    while !cancel.load(Ordering::Relaxed) && started.elapsed() < max_duration {
        if let Some(track) = runner.poll_found() {
            let _ = child.kill();
            let _ = child.wait();
            on_event(CaptureEvent::Found(track));
            return Ok(());
        }
        let n = stdout.read(&mut raw).unwrap_or(0);
        if n < 2 {
            break;
        }
        pcm.clear();
        for pair in raw[..(n & !1)].chunks_exact(2) {
            pcm.push(i16::from_le_bytes([pair[0], pair[1]]));
        }
        let rms = sig_gen.push_s16_16k(&pcm);
        peak_rms = peak_rms.max(rms);
        let scaled = (rms * 3.5).clamp(0.0, 1.0);
        smooth_level = smooth_level * 0.5 + scaled * 0.5;
        if last_level_at.elapsed() >= Duration::from_millis(60) {
            last_level_at = Instant::now();
            on_event(CaptureEvent::Level(smooth_level));
        }
        runner.maybe_trigger(&sig_gen, on_event);
    }

    let _ = child.kill();
    let _ = child.wait();
    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    if peak_rms < 0.0015 {
        on_event(CaptureEvent::NotFound);
        return Ok(());
    }
    runner.finish(&sig_gen, cancel, on_event)
}
