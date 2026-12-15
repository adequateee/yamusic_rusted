//! Slint-кэш обложек поверх `yamusic_core::data::images::Loader`.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use yamusic_core::data::images::{Ask, Loader, RgbaImage};

/// Бюджет кэша обложек на телефоне.
const BUDGET: usize = 16 << 20;

type Waiter = Box<dyn FnOnce(&Image)>;

struct Entry {
    image: Image,
    bytes: usize,
    tick: u64,
}

#[derive(Default)]
struct Inner {
    cache: HashMap<String, Entry>,
    bytes: usize,
    tick: u64,
    waiting: HashMap<String, Vec<Waiter>>,
}

/// Кэш обложек в UI-потоке с бюджетом по байтам.
#[derive(Clone)]
pub struct Images {
    inner: Rc<RefCell<Inner>>,
    loader: Loader,
}

thread_local! {
    static CURRENT: RefCell<Option<Images>> = const { RefCell::new(None) };
}

impl Images {
    pub fn new() -> Images {
        let loader = Loader::new(|key, mut img| {
            if key.ends_with("_fade") {
                if let Some(rgba) = img.as_mut() {
                    fade_bottom_rgba(rgba);
                }
            }
            let _ = slint::invoke_from_event_loop(move || {
                CURRENT.with(|c| {
                    if let Some(images) = c.borrow().as_ref() {
                        images.done(key, img);
                    }
                });
            });
        });
        let images = Images { inner: Default::default(), loader };
        CURRENT.with(|c| *c.borrow_mut() = Some(images.clone()));
        images
    }

    /// `px` — сторона в физических пикселях. Колбэк вызывается сразу, если картинка уже в кэше.
    pub fn get(&self, url: &str, px: u32, f: impl FnOnce(&Image) + 'static) {
        self.request(url, px, false, Ask::Never, f)
    }

    /// То же, что `get`, но с плавным затуханием альфа-канала книзу (выполняется в фоновом потоке).
    pub fn get_faded(&self, url: &str, px: u32, f: impl FnOnce(&Image) + 'static) {
        self.request(url, px, true, Ask::Never, f)
    }

    fn request(&self, url: &str, px: u32, fade: bool, ask: Ask, f: impl FnOnce(&Image) + 'static) {
        if url.trim_start_matches("https://").is_empty() {
            return;
        }
        let key = if fade { format!("{url}#{px}_fade") } else { format!("{url}#{px}") };
        let mut inner = self.inner.borrow_mut();
        inner.tick += 1;
        let tick = inner.tick;
        if let Some(e) = inner.cache.get_mut(&key) {
            e.tick = tick;
            let image = e.image.clone();
            drop(inner);
            f(&image);
            return;
        }
        let first = !inner.waiting.contains_key(&key);
        inner.waiting.entry(key.clone()).or_default().push(Box::new(f));
        drop(inner);
        if !first {
            self.loader.promote(&key, ask);
            return;
        }
        if let Some(old) = self.loader.enqueue(key, px, ask) {
            self.forget(&old);
        }
    }

    fn forget(&self, key: &str) {
        let waiters = self.inner.borrow_mut().waiting.remove(key);
        drop(waiters);
    }

    pub fn clear(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.cache.clear();
        inner.bytes = 0;
    }

    fn evict(inner: &mut Inner, limit: usize) {
        while inner.bytes > limit && inner.cache.len() > 1 {
            let oldest = inner.cache.iter().min_by_key(|(_, e)| e.tick).map(|(k, _)| k.clone()).unwrap();
            let e = inner.cache.remove(&oldest).unwrap();
            inner.bytes -= e.bytes;
        }
    }

    fn done(&self, key: String, img: Option<RgbaImage>) {
        let mut inner = self.inner.borrow_mut();
        let waiters = inner.waiting.remove(&key).unwrap_or_default();
        let Some(img) = img else { return };
        let bytes = img.pixels.len();
        let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&img.pixels, img.width, img.height);
        let image = Image::from_rgba8(buf);
        inner.tick += 1;
        let tick = inner.tick;
        if let Some(old) = inner.cache.insert(key, Entry { image: image.clone(), bytes, tick }) {
            inner.bytes = inner.bytes.saturating_sub(old.bytes);
        }
        inner.bytes += bytes;
        Self::evict(&mut inner, BUDGET);
        drop(inner);
        for w in waiters {
            w(&image);
        }
    }
}

/// Фото исполнителя тает книзу, к плашке трека, как у оригинала (выполняется в фоновом потоке).
fn fade_bottom_rgba(img: &mut RgbaImage) {
    let (w, h) = (img.width as usize, img.height as usize);
    if w == 0 || h == 0 {
        return;
    }
    for y in h * 6 / 10..h {
        let k = ((0.92 - y as f32 / h as f32) / 0.32).clamp(0.0, 1.0);
        let k = k * k * (3.0 - 2.0 * k);
        let row = &mut img.pixels[y * w * 4..(y + 1) * w * 4];
        for px in row.as_chunks_mut::<4>().0 {
            px[3] = (px[3] as f32 * k) as u8;
        }
    }
}
