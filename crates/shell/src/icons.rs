//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_core::discord::PICTURES;
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image, web, wins};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

/// Whether the picture is on the web. Only Discord's are.
pub fn remote(key: &str) -> bool {
    key.starts_with(PICTURES)
}
const WEB_LIMIT: usize = 1 << 20;
/// At 96 pixels a side this is at most some 11 MB.
const WEB_KEPT: usize = 300;
const WEB_AGAIN: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Web {
    kept: BTreeMap<String, Pixels>,
    /// The oldest first.
    order: VecDeque<String>,
    failed: BTreeMap<String, Instant>,
}
static WEB: Mutex<Web> = Mutex::new(Web { kept: BTreeMap::new(), order: VecDeque::new(), failed: BTreeMap::new() });

/// Slow; runs on a worker thread. Loaded once and then remembered, as the shell forgets its pictures now and then.
pub fn download(url: &str) -> Option<Pixels> {
    let lock = || WEB.lock().unwrap_or_else(|e| e.into_inner());
    {
        let web = lock();
        if let Some(p) = web.kept.get(url) {
            return Some(p.clone());
        }
        if web.failed.get(url).is_some_and(|t| t.elapsed() < WEB_AGAIN) {
            return None;
        }
    }
    let got = Some(url).filter(|u| remote(u)).and_then(|u| web::fetch_direct(u, WEB_LIMIT).ok());
    let got = got.filter(|b| b.len() <= WEB_LIMIT).and_then(|b| image::decode(&b, 96).ok());
    let mut web = lock();
    match &got {
        Some(p) => {
            web.failed.remove(url);
            if web.kept.insert(url.to_string(), p.clone()).is_none() {
                web.order.push_back(url.to_string());
            }
            while web.order.len() > WEB_KEPT {
                if let Some(old) = web.order.pop_front() {
                    web.kept.remove(&old);
                }
            }
        }
        None => {
            if web.failed.len() >= WEB_KEPT {
                web.failed.clear();
            }
            web.failed.insert(url.to_string(), Instant::now());
        }
    }
    got
}
/// A picture that failed long enough ago to be asked for again. Says so once.
pub fn retry(url: &str) -> bool {
    let mut web = WEB.lock().unwrap_or_else(|e| e.into_inner());
    let due = web.failed.get(url).is_some_and(|t| t.elapsed() >= WEB_AGAIN);
    if due {
        web.failed.remove(url);
    }
    due
}

/// Slow; runs on a worker thread. `window` is one of the app's, if it has any.
pub fn load(key: &str, window: Option<isize>) -> Option<Pixels> {
    if let Some(p) = key.strip_prefix("preview:") {
        return apps::preview(p, 256);
    }
    if let Some(p) = key.strip_prefix(BIG) {
        return image::load(p, crate::jobs::BIG).ok().or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix("wall:") {
        return image::load(p, 280).ok();
    }
    if let Some(p) = key.strip_prefix(FACE) {
        return image::load(p, 128).ok();
    }
    // The loader fetches those itself, so that nothing else goes on the network by drawing.
    if key.starts_with("tray:") || key.is_empty() || remote(key) {
        return None;
    }
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, 96).ok();
    }
    // Without an icon in the program Windows would only give a blank one.
    let own = window.filter(|_| ext == "exe" && !apps::has_icon(key)).and_then(wins::icon);
    own.or_else(|| apps::icon(key, SIZE.load(Relaxed))).or_else(|| apps::sender_icon(key))
}
