//! Obrázky z internetu (plakáty, pozadí, náhledy dílů).
//!
//! Slint volá `Images.poster(url, epoch)` při vykreslení; když obrázek ještě
//! není, vrátí se prázdný a stáhne se na pozadí. Po stažení se zvýší
//! `Images.epoch` a vazby se přepočítají. Stažené soubory se drží i na disku,
//! ať se po startu nestahují znovu.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};
use tokio::sync::Semaphore;

use crate::{AppWindow, Images};

/// Největší šířka po zmenšení (šetří paměť).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Size {
    Poster,
    Backdrop,
    Thumb,
}

impl Size {
    fn max_width(self) -> u32 {
        match self {
            Size::Poster => 360,
            Size::Backdrop => 1920,
            Size::Thumb => 400,
        }
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<(String, Size), Image>> = RefCell::new(HashMap::new());
    static PENDING: RefCell<HashSet<(String, Size)>> = RefCell::new(HashSet::new());
    static BUMP_SCHEDULED: RefCell<bool> = const { RefCell::new(false) };
}

struct Loader {
    rt: tokio::runtime::Handle,
    http: reqwest::Client,
    dir: PathBuf,
    limit: Arc<Semaphore>,
    ui: slint::Weak<AppWindow>,
}

static LOADER: OnceLock<Loader> = OnceLock::new();

pub fn init(rt: tokio::runtime::Handle, cache_dir: PathBuf, ui: &AppWindow) {
    let dir = cache_dir.join("images");
    let _ = std::fs::create_dir_all(&dir);
    let http = reqwest::Client::builder()
        .user_agent(concat!("Kuro/", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .expect("http klient");
    let _ = LOADER.set(Loader { rt, http, dir, limit: Arc::new(Semaphore::new(8)), ui: ui.as_weak() });

    let images = ui.global::<Images>();
    images.on_poster(|url, _| get(url.as_str(), Size::Poster));
    images.on_backdrop(|url, _| get(url.as_str(), Size::Backdrop));
    images.on_thumb(|url, _| get(url.as_str(), Size::Thumb));
}

/// Obrázek z cache, nebo prázdný (a stáhne se).
pub fn get(url: &str, size: Size) -> Image {
    if url.is_empty() {
        return Image::default();
    }
    let key = (url.to_owned(), size);
    if let Some(img) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return img;
    }
    let first = PENDING.with(|p| p.borrow_mut().insert(key.clone()));
    if first {
        fetch(key);
    }
    Image::default()
}

fn cache_file(dir: &std::path::Path, url: &str) -> PathBuf {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    dir.join(format!("{:016x}", h.finish()))
}

fn fetch(key: (String, Size)) {
    let Some(loader) = LOADER.get() else { return };
    let (url, size) = key.clone();
    loader.rt.spawn(async move {
        let _permit = loader.limit.acquire().await;
        let file = cache_file(&loader.dir, &url);
        let bytes = match tokio::fs::read(&file).await {
            Ok(b) => Some(b),
            Err(_) => match loader.http.get(&url).send().await.and_then(|r| r.error_for_status()) {
                Ok(resp) => match resp.bytes().await {
                    Ok(b) => {
                        let _ = tokio::fs::write(&file, &b).await;
                        Some(b.to_vec())
                    }
                    Err(_) => None,
                },
                Err(_) => None,
            },
        };
        let decoded = match bytes {
            Some(b) => tokio::task::spawn_blocking(move || decode(&b, size.max_width())).await.ok().flatten(),
            None => None,
        };
        let ui = loader.ui.clone();
        let _ = slint::invoke_from_event_loop(move || {
            PENDING.with(|p| p.borrow_mut().remove(&key));
            // Nepovedené stažení: prázdný obrázek, ať se nezkouší pořád dokola.
            let img = decoded.map(Image::from_rgba8).unwrap_or_default();
            CACHE.with(|c| c.borrow_mut().insert(key, img));
            schedule_bump(ui);
        });
    });
}

/// Víc obrázků najednou → jedno přepočítání (za 60 ms).
fn schedule_bump(ui: slint::Weak<AppWindow>) {
    let already = BUMP_SCHEDULED.with(|b| std::mem::replace(&mut *b.borrow_mut(), true));
    if already {
        return;
    }
    slint::Timer::single_shot(std::time::Duration::from_millis(60), move || {
        BUMP_SCHEDULED.with(|b| *b.borrow_mut() = false);
        if let Some(ui) = ui.upgrade() {
            let g = ui.global::<Images>();
            g.set_epoch(g.get_epoch().wrapping_add(1));
        }
    });
}

fn decode(bytes: &[u8], max_w: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width() > max_w {
        img.resize(max_w, u32::MAX, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some(SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()))
}

/// Složka s obrázky na disku (pro pročištění paměti).
pub fn cache_dir() -> Option<PathBuf> {
    LOADER.get().map(|l| l.dir.clone())
}

/// Zahodí obrázky v paměti (po pročištění se stáhnou znovu).
pub fn clear_memory() {
    CACHE.with(|c| c.borrow_mut().clear());
    if let Some(dir) = cache_dir() {
        let _ = std::fs::create_dir_all(dir);
    }
}
