//! Synchronizace s telefonem (počítač hledá, telefon odpovídá).
//!
//! Vlákno na pozadí každých 30 s pošle do sítě dotaz. Když se spárovaný
//! telefon ozve, vymění si s ním data — znovu nejdřív za 2 minuty, pokud
//! mezitím nezmizel (pak hned po návratu). Během párování se hledá každé 2 s.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use kuro_ffi::{KuroCore, SyncLocal, SyncRound};

const IDLE: Duration = Duration::from_secs(30);
const PAIRING: Duration = Duration::from_secs(2);
const RESYNC: Duration = Duration::from_secs(120);
const WAIT_MS: u32 = 1500;

#[derive(Default)]
struct Ctl {
    local: Option<SyncLocal>,
    address: Option<String>,
    /// Probudit vlákno hned.
    run_now: bool,
    /// Synchronizovat se všemi nalezenými, i s nedávno synchronizovanými (tlačítko, po přehrání).
    force: bool,
    /// Spustil uživatel → ukázat i „nenalezeno“.
    user: bool,
    pairing: bool,
}

/// Řízení vlákna synchronizace (sdílené s vláknem UI).
pub struct SyncCtl {
    ctl: Mutex<Ctl>,
    cv: Condvar,
}

/// Výsledek kola pro UI.
pub struct RoundOutcome {
    pub round: SyncRound,
    pub user: bool,
}

impl SyncCtl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self { ctl: Mutex::new(Ctl::default()), cv: Condvar::new() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Ctl> {
        self.ctl.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Aktuální stav počítače (nastavení, žádost o přihlášení).
    pub fn set_local(&self, local: SyncLocal) {
        self.lock().local = Some(local);
    }

    pub fn local(&self) -> Option<SyncLocal> {
        self.lock().local.clone()
    }

    pub fn set_address(&self, address: Option<String>) {
        self.lock().address = address.filter(|a| !a.trim().is_empty());
    }

    pub fn set_pairing(&self, on: bool) {
        let mut c = self.lock();
        c.pairing = on;
        c.run_now |= on;
        self.cv.notify_all();
    }

    /// Synchronizovat hned (`user` = ukázat výsledek, i když se nic nenašlo).
    pub fn run_now(&self, user: bool) {
        let mut c = self.lock();
        c.run_now = true;
        c.force = true;
        c.user |= user;
        self.cv.notify_all();
    }

    /// Vlákno na pozadí; `done` dostane každé kolo, ve kterém se něco stalo.
    pub fn start(self: &Arc<Self>, core: Arc<KuroCore>, done: impl Fn(RoundOutcome) + Send + 'static) {
        let me = self.clone();
        let _ = std::thread::Builder::new().name("kuro-sync".into()).spawn(move || {
            let mut synced: HashMap<String, Instant> = HashMap::new();
            let mut present: HashSet<String> = HashSet::new();
            loop {
                let (local, address, force, user, pairing) = {
                    let c = me.lock();
                    // Párování nebo čekání na přihlášení z telefonu → hledat často.
                    let want_login = c.local.as_ref().is_some_and(|l| l.want_login);
                    let wait = if c.pairing || want_login { PAIRING } else { IDLE };
                    let (mut c, _) = me.cv.wait_timeout_while(c, wait, |c| !c.run_now).unwrap_or_else(|e| e.into_inner());
                    let out = (c.local.clone(), c.address.clone(), c.force || want_login, c.user, c.pairing);
                    c.run_now = false;
                    c.force = false;
                    c.user = false;
                    out
                };
                let Some(local) = local else { continue };
                // Hledají se jen zařízení spárovaná kódem odsud (ostatní se ozvou sama).
                let outgoing = core.sync_peers().map(|p| p.iter().any(|p| !p.incoming)).unwrap_or(false);
                if !pairing && !force && !outgoing {
                    continue;
                }
                let skip: Vec<String> = if force {
                    Vec::new()
                } else {
                    present.iter().filter(|id| synced.get(*id).is_some_and(|t| t.elapsed() < RESYNC)).cloned().collect()
                };
                let round = match core.sync_now(local, address, WAIT_MS, skip) {
                    Ok(r) => r,
                    Err(e) if user => SyncRound { results: vec![], errors: vec![e.to_string()], paired: None, found: vec![] },
                    Err(_) => continue,
                };
                present = round.found.iter().cloned().collect();
                for r in &round.results {
                    synced.insert(r.peer_id.clone(), Instant::now());
                }
                if user || !round.results.is_empty() || !round.errors.is_empty() || round.paired.is_some() {
                    done(RoundOutcome { round, user });
                }
            }
        });
    }
}

/// Počítač, který zadal kód jiného počítače: čeká, až se ten ozve (jako telefon).
pub struct Host {
    pub ctl: Arc<SyncCtl>,
    pub done: Box<dyn Fn(Result<kuro_ffi::SyncResult, String>) + Send + Sync>,
}

impl kuro_ffi::SyncHost for Host {
    fn local_state(&self) -> SyncLocal {
        self.ctl.local().unwrap_or(SyncLocal {
            name: device_name(),
            settings: HashMap::new(),
            settings_at: 0,
            want_login: false,
        })
    }

    fn on_synced(&self, result: kuro_ffi::SyncResult) {
        (self.done)(Ok(result));
    }

    fn on_error(&self, message: String) {
        (self.done)(Err(message));
    }
}

/// Jméno počítače, jak ho uvidí telefon.
pub fn device_name() -> String {
    let name = std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .or_else(|| {
            std::process::Command::new("hostname").output().ok().and_then(|o| String::from_utf8(o.stdout).ok())
        })
        .map(|s| s.trim().trim_end_matches(".local").to_owned())
        .filter(|s| !s.is_empty());
    name.unwrap_or_else(|| "Počítač".to_owned())
}

/// QR kód jako obrázek (černé moduly na bílém, okraj 4 moduly).
pub fn qr_image(text: &str) -> Option<slint::Image> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let modules = code.width();
    let scale = 8usize;
    let quiet = 4usize;
    let size = (modules + 2 * quiet) * scale;
    let mut buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(size as u32, size as u32);
    let px = buf.make_mut_slice();
    for y in 0..size {
        for x in 0..size {
            let (mx, my) = ((x / scale).wrapping_sub(quiet), (y / scale).wrapping_sub(quiet));
            let dark = mx < modules && my < modules && code[(mx, my)] == qrcode::Color::Dark;
            let v = if dark { 0 } else { 255 };
            px[y * size + x] = slint::Rgb8Pixel { r: v, g: v, b: v };
        }
    }
    Some(slint::Image::from_rgb8(buf))
}

/// "1 pozice", "3 pozice", "5 pozic".
pub fn count(n: u32, one: &str, few: &str, many: &str) -> String {
    let word = match n {
        1 => one,
        2..=4 => few,
        _ => many,
    };
    format!("{n} {word}")
}

/// "před chvílí", "před 5 min", "před 2 h", "před 3 dny".
pub fn ago(ms: i64) -> String {
    if ms <= 0 {
        return "ještě nesynchronizováno".to_owned();
    }
    let secs = ((kuro_core::time::now_ms() - ms) / 1000).max(0);
    match secs {
        0..60 => "synchronizováno před chvílí".to_owned(),
        60..3600 => format!("synchronizováno před {} min", secs / 60),
        3600..86400 => format!("synchronizováno před {} h", secs / 3600),
        _ => {
            let d = secs / 86400;
            format!("synchronizováno před {d} {}", if d == 1 { "dnem" } else { "dny" })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_renders() {
        let img = qr_image("kuro-pair:1:ABCDEFGHJKMNPQRSTVWXYZ01:PC").unwrap();
        assert!(img.size().width > 100);
    }

    #[test]
    fn ago_texts() {
        assert_eq!(ago(0), "ještě nesynchronizováno");
        assert_eq!(count(1, "pozice", "pozice", "pozic"), "1 pozice");
        assert_eq!(count(7, "pozice", "pozice", "pozic"), "7 pozic");
        assert_eq!(ago(kuro_core::time::now_ms() - 5 * 60_000), "synchronizováno před 5 min");
    }
}
