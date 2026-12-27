//! Трек играет, пока докачивается: декодер читает то, что уже пришло, и ждёт остальное.
//! Байты идут во временный файл: lossless весит 30–40 МБ, а кэш файла держит ядро, не процесс.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use reqwest::blocking::Response;

/// Сколько ждать следующих байтов, прежде чем считать загрузку оборвавшейся. Дольше, чем
/// загрузчик тратит на все попытки переподключиться.
const STALL: Duration = Duration::from_secs(90);

/// Сколько раз подряд переподключаться, если байты после этого так и не пошли.
const RETRIES: u32 = 4;

struct Segment {
    total: Option<u64>,
    end: Option<u64>,
}

impl Segment {
    fn from_response(resp: &Response, from: u64, known_total: Option<u64>) -> Result<Self, String> {
        let length = resp.content_length();
        if from == 0 && resp.status() == reqwest::StatusCode::OK {
            return Ok(Self { total: length, end: length });
        }
        let invalid = "сервер вернул неверный диапазон байтов";
        if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(invalid.into());
        }
        let raw = resp.headers().get(reqwest::header::CONTENT_RANGE).and_then(|v| v.to_str().ok()).ok_or(invalid)?;
        let (unit, raw) = raw.split_once(' ').ok_or(invalid)?;
        if !unit.eq_ignore_ascii_case("bytes") {
            return Err(invalid.into());
        }
        let (range, total) = raw.split_once('/').ok_or(invalid)?;
        let (start, last) = range.split_once('-').ok_or(invalid)?;
        let number = |s: &str| s.parse::<u64>().map_err(|_| invalid);
        let end = number(last)?.checked_add(1).ok_or(invalid)?;
        let total = if total == "*" { known_total.ok_or(invalid)? } else { number(total)? };
        if number(start)? != from || end <= from || end > total || length.is_some_and(|n| n != end - from) {
            return Err(invalid.into());
        }
        Ok(Self { total: Some(total), end: Some(end) })
    }
}

#[derive(Default)]
struct State {
    /// Сколько байтов уже в файле.
    have: u64,
    len: Option<u64>,
    done: bool,
    err: Option<String>,
}

pub struct Buf {
    file: File,
    state: Mutex<State>,
    cv: Condvar,
}

impl Buf {
    fn new() -> io::Result<Buf> {
        Ok(Buf { file: temp_file()?, state: Mutex::default(), cv: Condvar::new() })
    }

    /// Качает ответ в фоне. Если соединение оборвалось, `reopen` открывает файл заново с нужного
    /// байта. Если буфер больше никому не нужен (трек пропустили), загрузка останавливается.
    pub fn download<F>(mut resp: Response, mut reopen: F) -> Result<Arc<Buf>, String>
    where
        F: FnMut(u64) -> Result<Response, String> + Send + 'static,
    {
        let buf = Arc::new(Buf::new().map_err(|e| format!("временный файл: {e}"))?);
        let mut segment = Segment::from_response(&resp, 0, None)?;
        let mut etag = resp.headers().get(reqwest::header::ETAG).filter(|v| v.as_bytes().starts_with(b"\"")).cloned();
        buf.state.lock().unwrap().len = segment.total;
        let b = buf.clone();
        std::thread::spawn(move || {
            let mut chunk = vec![0u8; 64 * 1024];
            let mut failures = 0;
            loop {
                if Arc::strong_count(&b) == 1 {
                    return;
                }
                let have = b.state.lock().unwrap().have;
                let mut next_segment = false;
                let read = resp.read(&mut chunk).and_then(|n| {
                    if n == 0 && segment.total.is_some_and(|len| have < len) {
                        next_segment = segment.end == Some(have);
                        Err(io::Error::new(io::ErrorKind::UnexpectedEof, "трек получен не полностью"))
                    } else if segment.end.is_some_and(|end| n as u64 > end.saturating_sub(have)) {
                        Err(io::Error::new(io::ErrorKind::InvalidData, "ответ выходит за пределы диапазона"))
                    } else {
                        Ok(n)
                    }
                });
                let res = match read {
                    Ok(n) => write_at(&b.file, &chunk[..n], have).map(|()| n).map_err(|e| format!("временный файл: {e}")),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        crate::config::log(format!("загрузка оборвалась на {have} байте: {}", crate::config::chain(&e)));
                        let mut resume = |from| {
                            let next = reopen(from)?;
                            let mut part = Segment::from_response(&next, from, segment.total)?;
                            if segment.total.zip(part.total).is_some_and(|(a, b)| a != b)
                                || etag.as_ref().is_some_and(|tag| next.headers().get(reqwest::header::ETAG) != Some(tag))
                            {
                                return Err("версия файла изменилась".into());
                            }
                            if etag.is_none() {
                                etag = next.headers().get(reqwest::header::ETAG).filter(|v| v.as_bytes().starts_with(b"\"")).cloned();
                            }
                            part.total = part.total.or(segment.total);
                            Ok((next, part))
                        };
                        match reconnect(&b, &mut resume, have, &mut failures, next_segment) {
                            Ok((next, part)) => {
                                b.state.lock().unwrap().len = part.total;
                                segment = part;
                                resp = next;
                                continue;
                            }
                            Err(()) => Err(format!("сеть: {e}")),
                        }
                    }
                };
                let mut st = b.state.lock().unwrap();
                match res {
                    Ok(0) => {
                        st.err = None;
                        st.done = true;
                    }
                    Ok(n) => {
                        st.have += n as u64;
                        st.err = None;
                        failures = 0;
                    }
                    Err(e) => {
                        st.err = Some(e);
                        st.done = true;
                    }
                }
                let done = st.done;
                drop(st);
                b.cv.notify_all();
                if done {
                    return;
                }
            }
        });
        Ok(buf)
    }

    /// Записывает поток от произвольного фонового поставщика (например, сегменты HLS).
    pub fn produce<F>(len: Option<u64>, producer: F) -> Result<Arc<Buf>, String>
    where
        F: FnOnce(&mut ProduceSink) -> Result<(), String> + Send + 'static,
    {
        let buf = Arc::new(Buf::new().map_err(|e| format!("временный файл: {e}"))?);
        buf.state.lock().unwrap().len = len;
        let b = buf.clone();
        std::thread::spawn(move || {
            let mut sink = ProduceSink { buf: &b };
            let res = producer(&mut sink);
            let mut st = b.state.lock().unwrap();
            if let Err(e) = res {
                st.err = Some(e);
            }
            st.done = true;
            drop(st);
            b.cv.notify_all();
        });
        Ok(buf)
    }

    /// Открывает готовый локальный файл только на чтение.
    pub fn from_file(path: &std::path::Path) -> Result<Arc<Buf>, String> {
        let file = File::open(path).map_err(|e| format!("локальный файл: {e}"))?;
        let len = file.metadata().map_err(|e| format!("локальный файл: {e}"))?.len();
        if len == 0 {
            return Err("пустой локальный файл".into());
        }
        Ok(Arc::new(Buf {
            file,
            state: Mutex::new(State { have: len, len: Some(len), done: true, err: None }),
            cv: Condvar::new(),
        }))
    }

    #[cfg(test)]
    pub(crate) fn failed_for_test() -> Arc<Self> {
        let buf = Arc::new(Self::new().unwrap());
        {
            let mut state = buf.state.lock().unwrap();
            state.done = true;
            state.err = Some("загрузка прервалась".into());
        }
        buf
    }

    #[cfg(test)]
    pub(crate) fn from_bytes(bytes: &[u8]) -> Arc<Self> {
        let buf = Arc::new(Self::new().unwrap());
        write_at(&buf.file, bytes, 0).unwrap();
        let mut state = buf.state.lock().unwrap();
        state.have = bytes.len() as u64;
        state.len = Some(bytes.len() as u64);
        state.done = true;
        drop(state);
        buf
    }

    pub fn reader(self: &Arc<Self>) -> Reader {
        Reader { buf: self.clone(), pos: 0, control: None, cancel_only: None, record_stall: false }
    }

    /// Ридер воспроизведения с раздельным управлением отменой и прерыванием ожидания при перемотке.
    pub fn controlled_reader(self: &Arc<Self>) -> (Reader, Arc<ReaderControl>) {
        let control = Arc::new(ReaderControl {
            buf: self.clone(),
            cancel: AtomicBool::new(false),
            seek_interrupt: AtomicBool::new(false),
        });
        let reader = Reader {
            buf: self.clone(),
            pos: 0,
            control: Some(control.clone()),
            cancel_only: None,
            record_stall: true,
        };
        (reader, control)
    }

    /// Фоновый ридер (например, анализатор), который можно отменить без порчи `Buf::error`.
    pub fn reader_with_cancel(self: &Arc<Self>, cancel: Arc<AtomicBool>) -> Reader {
        Reader { buf: self.clone(), pos: 0, control: None, cancel_only: Some(cancel), record_stall: false }
    }

    /// Будит всех ждущих ридеров (после установки флага отмены или прерывания).
    pub fn wake_readers(&self) {
        let _st = self.state.lock().unwrap();
        drop(_st);
        self.cv.notify_all();
    }

    pub(crate) fn error(&self) -> Option<String> {
        self.state.lock().unwrap().err.clone()
    }

    /// Загрузка закончилась, успешно или нет.
    pub fn done(&self) -> bool {
        self.state.lock().unwrap().done
    }

    /// Текущий прогресс загрузки: `(скачано байт, всего байт если известно, завершено)`.
    pub fn progress(&self) -> (u64, Option<u64>, bool) {
        let st = self.state.lock().unwrap();
        (st.have, st.len, st.done)
    }

    /// Ждёт, пока придёт больше `pos` байтов или загрузка закончится.
    fn wait_past(
        &self,
        pos: u64,
        control: Option<&ReaderControl>,
        cancel_only: Option<&AtomicBool>,
    ) -> io::Result<MutexGuard<'_, State>> {
        let interrupted = || {
            control.is_some_and(|c| c.is_cancelled() || c.is_seek_interrupted())
                || cancel_only.is_some_and(|f| f.load(Ordering::SeqCst))
        };
        let mut st = self.state.lock().unwrap();
        while st.have <= pos && !st.done {
            if interrupted() {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "чтение прервано"));
            }
            let (next, t) = self.cv.wait_timeout(st, STALL).unwrap();
            st = next;
            if interrupted() {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "чтение прервано"));
            }
            if t.timed_out() && st.have <= pos && !st.done {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "трек перестал загружаться"));
            }
        }
        Ok(st)
    }
}

/// Per-`Reader` управление: отмена или временное прерывание ожидания для `try_seek` без порчи общего `Buf`.
pub struct ReaderControl {
    buf: Arc<Buf>,
    cancel: AtomicBool,
    seek_interrupt: AtomicBool,
}

impl ReaderControl {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.buf.wake_readers();
    }

    pub fn interrupt_for_seek(&self) {
        self.seek_interrupt.store(true, Ordering::SeqCst);
        self.buf.wake_readers();
    }

    pub fn clear_seek_interrupt(&self) {
        self.seek_interrupt.store(false, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn is_seek_interrupted(&self) -> bool {
        self.seek_interrupt.load(Ordering::SeqCst)
    }
}

/// Ждёт и переоткрывает загрузку с байта `from`. `Err`, если попытки кончились или трек уже не нужен.
fn reconnect<F>(buf: &Arc<Buf>, reopen: &mut F, from: u64, failures: &mut u32, next_segment: bool) -> Result<(Response, Segment), ()>
where
    F: FnMut(u64) -> Result<(Response, Segment), String>,
{
    while *failures < RETRIES {
        *failures += 1;
        if !next_segment || *failures > 1 {
            std::thread::sleep(Duration::from_secs(1 << (*failures - 1)));
        }
        if Arc::strong_count(buf) == 1 {
            return Err(());
        }
        match reopen(from) {
            Ok(resp) => return Ok(resp),
            Err(e) => crate::config::log(format!("докачка с {from} байта: {e}")),
        }
    }
    Err(())
}

/// Файл исчезает сам, когда его закроют, даже если приложение упадёт.
fn temp_file() -> io::Result<File> {
    let dir = crate::config::cache_dir().join("stream");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{:x}-{:x}", std::process::id(), rand_suffix()));
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        const FILE_SHARE_ALL: u32 = 0x7;
        opts.custom_flags(FILE_FLAG_DELETE_ON_CLOSE).share_mode(FILE_SHARE_ALL);
    }
    let file = opts.open(&path)?;
    #[cfg(unix)]
    std::fs::remove_file(&path)?;
    Ok(file)
}

fn rand_suffix() -> u128 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    h.finish() as u128
}

#[cfg(unix)]
fn write_at(f: &File, data: &[u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, data, at)
}

#[cfg(windows)]
fn write_at(f: &File, mut data: &[u8], mut at: u64) -> io::Result<()> {
    while !data.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(f, data, at)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "не удалось записать во временный файл"));
        }
        data = &data[n..];
        at += n as u64;
    }
    Ok(())
}

#[cfg(unix)]
fn read_at(f: &File, out: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, out, at)
}

#[cfg(windows)]
fn read_at(f: &File, out: &mut [u8], at: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, out, at)
}

pub struct ProduceSink<'a> {
    buf: &'a Arc<Buf>,
}

impl ProduceSink<'_> {
    pub fn stopped(&self) -> bool {
        Arc::strong_count(self.buf) == 1
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        let have = self.buf.state.lock().unwrap().have;
        write_at(&self.buf.file, bytes, have).map_err(|e| format!("временный файл: {e}"))?;
        let mut st = self.buf.state.lock().unwrap();
        st.have += bytes.len() as u64;
        st.err = None;
        drop(st);
        self.buf.cv.notify_all();
        Ok(())
    }
}

pub struct Reader {
    buf: Arc<Buf>,
    pos: u64,
    control: Option<Arc<ReaderControl>>,
    cancel_only: Option<Arc<AtomicBool>>,
    record_stall: bool,
}

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let st = self.buf.wait_past(self.pos, self.control.as_deref(), self.cancel_only.as_deref()).inspect_err(|e| {
            if self.record_stall && e.kind() == io::ErrorKind::TimedOut {
                self.buf.state.lock().unwrap().err.get_or_insert_with(|| e.to_string());
            }
        })?;
        let have = st.have;
        if self.pos >= have {
            return match &st.err {
                Some(e) => Err(io::Error::other(e.clone())),
                None => Ok(0),
            };
        }
        drop(st);
        let n = out.len().min((have - self.pos) as usize);
        let n = read_at(&self.buf.file, &mut out[..n], self.pos)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
            SeekFrom::End(d) => {
                let len = {
                    let st = self.buf.state.lock().unwrap();
                    st.len
                };
                let len = match len {
                    Some(n) => n,
                    None => {
                        let st = self.buf.wait_past(u64::MAX, self.control.as_deref(), self.cancel_only.as_deref())?;
                        if let Some(e) = &st.err {
                            return Err(io::Error::other(e.clone()));
                        }
                        st.have
                    }
                };
                len.checked_add_signed(d)
            }
        };
        self.pos = pos.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "позиция до начала файла"))?;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push(b: &Buf, data: &[u8], done: bool) {
        let mut st = b.state.lock().unwrap();
        write_at(&b.file, data, st.have).unwrap();
        st.have += data.len() as u64;
        st.done = done;
        drop(st);
        b.cv.notify_all();
    }

    #[test]
    fn resume_appends_only_the_matching_range_and_representation() {
        use std::io::Write;
        use std::net::TcpListener;
        fn segment(range: &str, etag: &str, bytes: &'static str) -> Response {
            let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let addr = server.local_addr().unwrap();
            let tag_header = if etag.is_empty() { String::new() } else { format!("ETag: \"{etag}\"\r\n") };
            let reply = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Range: Bytes {range}\r\n{tag_header}Content-Length: {}\r\nConnection: close\r\n\r\n{bytes}",
                bytes.len()
            );
            std::thread::spawn(move || {
                let (mut client, _) = server.accept().unwrap();
                let mut headers = std::io::BufReader::new(&client);
                let mut line = String::new();
                while std::io::BufRead::read_line(&mut headers, &mut line).unwrap() > 0 {
                    if line == "\r\n" {
                        break;
                    }
                    line.clear();
                }
                client.write_all(reply.as_bytes()).unwrap();
            });
            reqwest::blocking::Client::builder().no_proxy().build().unwrap().get(format!("http://{addr}")).send().unwrap()
        }
        let mut late_tag = [("2-3/6", "v1", "cd"), ("4-5/6", "v2", "NO"), ("4-5/*", "v1", "ef")].into_iter();
        let buf = Buf::download(segment("0-1/6", "", "ab"), move |_| {
            let (range, etag, bytes) = late_tag.next().unwrap();
            Ok(segment(range, etag, bytes))
        })
        .unwrap();
        let mut all = Vec::new();
        buf.reader().read_to_end(&mut all).unwrap();
        assert_eq!(all, b"abcdef");

        let mut replies = [("2-4/6", "v1", "BAD"), ("3-5/7", "v1", "BAD"), ("3-5/6", "v2", "BAD"), ("3-5/6", "v1", "def")].into_iter();
        let buf = Buf::download(segment("0-2/6", "v1", "abc"), move |from| {
            assert_eq!(from, 3);
            let (range, etag, bytes) = replies.next().unwrap();
            Ok(segment(range, etag, bytes))
        })
        .unwrap();
        let mut all = Vec::new();
        buf.reader().read_to_end(&mut all).unwrap();
        assert_eq!(all, b"abcdef");
    }

    #[test]
    fn reader_waits_for_data() {
        let buf = Arc::new(Buf::new().unwrap());
        let mut r = buf.reader();
        let b = buf.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            push(&b, b"abc", false);
            std::thread::sleep(Duration::from_millis(50));
            push(&b, b"de", true);
        });
        let mut all = Vec::new();
        r.read_to_end(&mut all).unwrap();
        t.join().unwrap();
        assert_eq!(all, b"abcde");
        assert_eq!(r.seek(SeekFrom::End(-2)).unwrap(), 3);
        let mut tail = String::new();
        r.read_to_string(&mut tail).unwrap();
        assert_eq!(tail, "de");
    }

    #[test]
    fn cancelling_one_reader_wakes_immediately_without_poisoning_buf() {
        let buf = Arc::new(Buf::new().unwrap());
        let (mut r1, ctrl1) = buf.controlled_reader();
        let (tx, rx) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || {
            let mut out = [0u8; 8];
            let res = r1.read(&mut out);
            tx.send(res.map_err(|e| e.kind())).unwrap();
        });
        std::thread::sleep(Duration::from_millis(30));
        ctrl1.cancel();
        let res = rx.recv_timeout(Duration::from_secs(2)).expect("отмена не разбудила ридер");
        assert_eq!(res, Err(io::ErrorKind::ConnectionAborted));
        t.join().unwrap();
        assert!(buf.error().is_none(), "отмена одного ридера не должна портить Buf");

        // Повторный ридер (restore_at / replay) работает на том же Buf.
        push(&buf, b"hello", true);
        let (mut r2, _ctrl2) = buf.controlled_reader();
        let mut s = String::new();
        r2.read_to_string(&mut s).unwrap();
        assert_eq!(s, "hello");
    }

    #[test]
    fn from_file_reads_and_seeks_complete_local_file() {
        let dir = std::env::temp_dir().join(format!("yamusic-stream-file-{}-{}", std::process::id(), rand_suffix()));
        std::fs::create_dir_all(&dir).unwrap();

        let empty = dir.join("empty.bin");
        std::fs::write(&empty, b"").unwrap();
        assert_eq!(Buf::from_file(&empty).err().as_deref(), Some("пустой локальный файл"));

        let path = dir.join("sample.bin");
        std::fs::write(&path, b"0123456789abcdef").unwrap();
        let buf = Buf::from_file(&path).unwrap();
        assert!(buf.done());
        assert!(buf.error().is_none());
        assert_eq!(buf.progress(), (16, Some(16), true));

        let (mut r, _ctrl) = buf.controlled_reader();
        let mut all = Vec::new();
        r.read_to_end(&mut all).unwrap();
        assert_eq!(all, b"0123456789abcdef");

        assert_eq!(r.seek(SeekFrom::Start(4)).unwrap(), 4);
        let mut mid = [0u8; 4];
        r.read_exact(&mut mid).unwrap();
        assert_eq!(&mid, b"4567");

        assert_eq!(r.seek(SeekFrom::End(-3)).unwrap(), 13);
        let mut tail = String::new();
        r.read_to_string(&mut tail).unwrap();
        assert_eq!(tail, "def");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
