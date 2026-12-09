//! Synchronizace telefon ↔ počítač (logika v `kuro_core::sync`).
//!
//! - Telefon: `sync_pair_accept` (QR kód) a `sync_serve_start`, dokud je aplikace otevřená.
//! - Počítač: `sync_offer_new` (QR kód) a `sync_now` (najde telefony a vymění data).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use kuro_core::providers::Provider as _;
use kuro_core::sync::{self as core_sync, Local, Offer, Outcome, Pairing, Server};

use crate::{KuroCore, Result};

/// Spárované zařízení.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncPeer {
    pub id: String,
    pub name: String,
    pub paired_at: i64,
    /// 0 = ještě se nesynchronizovalo.
    pub last_sync: i64,
    /// Tohle zařízení čeká, až se druhé ozve (zadalo jeho kód). Na počítači pak musí poslouchat v síti.
    pub incoming: bool,
}

impl From<&Pairing> for SyncPeer {
    fn from(p: &Pairing) -> Self {
        Self { id: p.id.clone(), name: p.name.clone(), paired_at: p.paired_at, last_sync: p.last_sync, incoming: p.incoming }
    }
}

/// Nabídka párování na počítači: `qr` do QR kódu, `code` k opsání.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncOffer {
    pub code: String,
    pub qr: String,
}

/// Co o sobě aplikace posílá.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncLocal {
    pub name: String,
    /// Sdílená nastavení (stejné klíče na Androidu i na počítači).
    pub settings: HashMap<String, String>,
    /// Kdy se sdílená nastavení změnila (ms).
    pub settings_at: i64,
    /// Uživatel tu chce přihlášení z druhého zařízení.
    pub want_login: bool,
}

/// Výsledek synchronizace s jedním zařízením.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncResult {
    pub peer_id: String,
    pub peer_name: String,
    pub titles: u32,
    pub watchlist: u32,
    pub watchlist_removed: u32,
    pub progress: u32,
    /// Novější sdílená nastavení z druhého zařízení (použít a uložit s `settings_at`).
    pub settings: Option<HashMap<String, String>>,
    pub settings_at: i64,
    /// Token k Webshare z druhého zařízení (jen když `want_login`).
    pub login: Option<String>,
}

impl From<Outcome> for SyncResult {
    fn from(o: Outcome) -> Self {
        let (settings, settings_at) = match o.settings {
            Some((s, at)) => (Some(s), at),
            None => (None, 0),
        };
        Self {
            peer_id: o.peer_id,
            peer_name: o.peer_name,
            titles: o.report.titles,
            watchlist: o.report.watchlist,
            watchlist_removed: o.report.watchlist_removed,
            progress: o.report.progress,
            settings,
            settings_at,
            login: o.login,
        }
    }
}

/// Jedno kolo synchronizace na počítači.
#[derive(Debug, Clone, uniffi::Record)]
pub struct SyncRound {
    pub results: Vec<SyncResult>,
    /// Zařízení, která se našla, ale výměna selhala (jméno: chyba).
    pub errors: Vec<String>,
    /// Telefon z rozpracovaného párování se ozval a je spárovaný.
    pub paired: Option<SyncPeer>,
    /// Id všech nalezených zařízení (i přeskočených).
    pub found: Vec<String>,
}

/// Telefon: aplikace dodá svůj stav a dozví se o výsledku.
#[uniffi::export(with_foreign)]
pub trait SyncHost: Send + Sync {
    fn local_state(&self) -> SyncLocal;
    fn on_synced(&self, result: SyncResult);
    fn on_error(&self, message: String);
}

#[derive(Default)]
pub(crate) struct SyncState {
    server: Mutex<Option<Server>>,
    offer: Mutex<Option<Offer>>,
}

impl KuroCore {
    fn local(&self, l: SyncLocal) -> Local {
        Local {
            name: l.name,
            settings: l.settings,
            settings_at: l.settings_at,
            want_login: l.want_login,
            login: self.webshare.token(),
        }
    }
}

#[uniffi::export]
impl KuroCore {
    pub fn sync_peers(&self) -> Result<Vec<SyncPeer>> {
        Ok(core_sync::pairings(&self.db)?.iter().map(SyncPeer::from).collect())
    }

    pub fn sync_unpair(&self, id: String) -> Result<()> {
        Ok(core_sync::remove_pairing(&self.db, &id)?)
    }

    /// IPv4 adresy zařízení v domácí síti (k zobrazení).
    pub fn sync_local_addresses(&self) -> Vec<String> {
        core_sync::local_addresses()
    }

    /* ------------------------------ telefon ------------------------------ */

    /// Párování z naskenovaného QR kódu nebo opsaného kódu (telefon, nebo počítač s kódem jiného počítače).
    pub fn sync_pair_accept(&self, text: String) -> Result<SyncPeer> {
        let own = self.sync.offer.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|o| o.matches(&text));
        if own {
            return Err(kuro_core::Error::Sync("tohle je kód z tohohle zařízení — zadej ho na druhém".into()).into());
        }
        Ok(SyncPeer::from(&core_sync::accept(&self.db, &text)?))
    }

    /// Začne odpovídat počítačům v síti (volat, když je aplikace vidět). Opakované volání nic nedělá.
    pub fn sync_serve_start(self: Arc<Self>, host: Arc<dyn SyncHost>) -> Result<()> {
        let mut slot = self.sync.server.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Ok(());
        }
        let ids_core: Weak<Self> = Arc::downgrade(&self);
        let conn_core: Weak<Self> = Arc::downgrade(&self);
        let server = Server::start(
            move || {
                ids_core
                    .upgrade()
                    .and_then(|c| core_sync::pairings(&c.db).ok())
                    .map(|l| l.into_iter().map(|p| p.id).collect())
                    .unwrap_or_default()
            },
            move |stream| {
                let Some(core) = conn_core.upgrade() else { return };
                let result = core_sync::serve_one(&core.db, stream, || core.local(host.local_state()));
                match result {
                    Ok(o) => host.on_synced(o.into()),
                    Err(e) => host.on_error(e.to_string()),
                }
            },
        )?;
        *slot = Some(server);
        Ok(())
    }

    pub fn sync_serve_stop(&self) {
        let server = self.sync.server.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(s) = server {
            s.stop();
        }
    }

    /* ------------------------------ počítač ------------------------------ */

    /// Nové párování: QR kód pro telefon. Platí, dokud se telefon neozve nebo se nezruší.
    pub fn sync_offer_new(&self, name: String) -> Result<SyncOffer> {
        let offer = Offer::new(&name)?;
        let out = SyncOffer { code: offer.code.clone(), qr: offer.qr.clone() };
        *self.sync.offer.lock().unwrap_or_else(|e| e.into_inner()) = Some(offer);
        Ok(out)
    }

    pub fn sync_offer_cancel(&self) {
        self.sync.offer.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// Najde spárované telefony (i ten z rozpracovaného párování) a synchronizuje se s nimi.
    /// Blokuje (hledání ~1,5 s + výměna); volat mimo hlavní vlákno.
    /// `address` = adresa telefonu zadaná ručně (když ho hledání nenajde),
    /// `skip` = id zařízení, se kterými se teď synchronizovat nemusí (jen je najít).
    pub fn sync_now(&self, local: SyncLocal, address: Option<String>, wait_ms: u32, skip: Vec<String>) -> Result<SyncRound> {
        // Hledají se jen zařízení, která čekají na tohle (spárovaná přes kód odsud).
        let stored: Vec<Pairing> = core_sync::pairings(&self.db)?.into_iter().filter(|p| !p.incoming).collect();
        let offer = self.sync.offer.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut ids: Vec<String> = stored.iter().map(|p| p.id.clone()).collect();
        if let Some(o) = &offer {
            ids.push(o.id());
        }
        let mut hints: Vec<IpAddr> = stored.iter().filter_map(|p| p.last_addr.as_deref()?.parse().ok()).collect();
        if let Some(a) = address.as_deref().and_then(|a| a.trim().parse().ok()) {
            hints.push(a);
        }
        let found = core_sync::discover(&ids, &hints, Duration::from_millis(u64::from(wait_ms.max(300))));
        let local = self.local(local);
        let mut round = SyncRound { results: Vec::new(), errors: Vec::new(), paired: None, found: found.keys().cloned().collect() };
        for (id, addr) in found {
            if skip.contains(&id) {
                continue;
            }
            let pairing = match stored.iter().find(|p| p.id == id) {
                Some(p) => p.clone(),
                None => {
                    let Some(o) = offer.as_ref().filter(|o| o.id() == id) else { continue };
                    let p = core_sync::adopt(&self.db, o)?;
                    self.sync_offer_cancel();
                    p
                }
            };
            let new = offer.as_ref().is_some_and(|o| o.id() == id);
            match core_sync::sync_with(&self.db, addr, &pairing, &local) {
                Ok(o) => {
                    if new {
                        round.paired = Some(SyncPeer { name: o.peer_name.clone(), ..SyncPeer::from(&pairing) });
                    }
                    round.results.push(o.into());
                }
                Err(e) => {
                    if new {
                        round.paired = Some(SyncPeer::from(&pairing));
                    }
                    round.errors.push(format!("{}: {e}", pairing.name));
                }
            }
        }
        Ok(round)
    }
}
