//! Jen jedno okno Kuro. Druhé spuštění ukáže to už otevřené a skončí.
//!
//! - Běžící Kuro drží zámek na souboru `instance.lock` v datové složce
//!   (systém ho uvolní sám, i když Kuro spadne).
//! - Zároveň poslouchá na 127.0.0.1 na náhodném portu, číslo je v `instance.port`.
//! - Druhé spuštění zámek nedostane, pošle na ten port „show“ a skončí.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

/// Zámek běžící instance (uvolní se při `release` nebo konci programu).
static LOCK: Mutex<Option<File>> = Mutex::new(None);

const LOCK_FILE: &str = "instance.lock";
const PORT_FILE: &str = "instance.port";
const SHOW: &[u8] = b"kuro:show";

pub enum Start {
    /// Tohle je jediné Kuro. `on_show` se zavolá, když se ho pokusí spustit znovu.
    First,
    /// Kuro už běží (a ukázalo se). Tenhle proces má skončit.
    AlreadyRunning,
}

/// Zkusí se stát jedinou instancí. `on_show` běží v jiném vlákně.
pub fn start(data_dir: &Path, on_show: impl Fn() + Send + 'static) -> Start {
    let Ok(file) = OpenOptions::new().create(true).truncate(false).write(true).open(data_dir.join(LOCK_FILE)) else {
        return Start::First; // bez zámku radši pustit (nic horšího než dvě okna)
    };
    if file.try_lock().is_err() {
        signal(data_dir);
        return Start::AlreadyRunning;
    }
    *LOCK.lock().unwrap() = Some(file);

    if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) {
        if let Ok(addr) = listener.local_addr() {
            let _ = std::fs::write(data_dir.join(PORT_FILE), addr.port().to_string());
            std::thread::Builder::new()
                .name("kuro-instance".into())
                .spawn(move || {
                    for mut conn in listener.incoming().flatten() {
                        let _ = conn.set_read_timeout(Some(Duration::from_secs(1)));
                        let mut buf = [0u8; 16];
                        let n = conn.read(&mut buf).unwrap_or(0);
                        if &buf[..n] == SHOW {
                            on_show();
                        }
                    }
                })
                .ok();
        }
    }
    Start::First
}

/// Uvolní zámek (před spuštěním nové verze po aktualizaci, ať se nepovažuje za druhé okno).
pub fn release() {
    if let Some(f) = LOCK.lock().unwrap().take() {
        let _ = f.unlock();
    }
}

/// Řekne běžícímu Kuro, ať se ukáže.
fn signal(data_dir: &Path) {
    let Some(port) = std::fs::read_to_string(data_dir.join(PORT_FILE)).ok().and_then(|p| p.trim().parse::<u16>().ok())
    else {
        return;
    };
    // Windows pustí okno do popředí jen procesu, který to povolí (tenhle je teď v popředí).
    #[cfg(windows)]
    allow_foreground();
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
        let _ = s.write_all(SHOW);
    }
}

#[cfg(windows)]
fn allow_foreground() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn AllowSetForegroundWindow(process_id: u32) -> i32;
    }
    const ASFW_ANY: u32 = u32::MAX;
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    #[test]
    fn second_start_signals_first() {
        let dir = std::env::temp_dir().join(format!("kuro-inst-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let shown = Arc::new(AtomicUsize::new(0));
        let s2 = shown.clone();
        assert!(matches!(start(&dir, move || { s2.fetch_add(1, Ordering::SeqCst); }), Start::First));
        // Zámek je na soubor (ne na proces) → druhé otevření ve stejném procesu ho taky nedostane.
        assert!(matches!(start(&dir, || {}), Start::AlreadyRunning));
        for _ in 0..50 {
            if shown.load(Ordering::SeqCst) > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(shown.load(Ordering::SeqCst), 1, "běžící Kuro se má ukázat");

        // Po uvolnění (aktualizace) se nové spuštění stane jedinou instancí.
        release();
        assert!(matches!(start(&dir, || {}), Start::First));
        release();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
