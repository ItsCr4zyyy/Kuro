//! Synchronizace telefon ↔ počítač v domácí síti. Žádný server: data jdou
//! přímo mezi zařízeními, šifrovaně klíčem z párování.
//!
//! - **Párování:** počítač vyrobí náhodný klíč a ukáže ho jako QR kód
//!   (nebo kód k opsání). Telefon ho naskenuje. Kdo klíč nezná, nic nepřečte
//!   ani nepodstrčí.
//! - **Hledání:** telefon (`Server`) poslouchá, dokud je Kuro otevřené.
//!   Počítač (`discover`) pošle do sítě UDP dotaz a telefon odpoví. Spojení
//!   vždycky začíná počítač, takže na něm firewall nic nehlásí.
//! - **Výměna:** telefon pošle svou knihovnu, počítač ji přidá ke své
//!   a pošle zpátky výsledek. Pravidla jako u zálohy: novější pozice
//!   vyhrává, oblíbené se sčítají a odebrání se přenese.
//! - **Přihlášení:** token k Webshare se pošle jen tehdy, když o něj druhé
//!   zařízení samo požádá (uživatel tam klepl na přihlášení přes spárované zařízení).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305};
use ring::digest;
use ring::hkdf;
use ring::rand::{SecureRandom, SystemRandom};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::storage::{Backup, Db, RestoreReport};

/// UDP port, na kterém telefon odpovídá na hledání.
pub const PORT: u16 = 47321;
/// Začátek textu v QR kódu.
pub const QR_PREFIX: &str = "kuro-pair:1:";

const ASK: &[u8] = b"KURO1?";
const HERE: &[u8] = b"KURO1!";
const HELLO: &[u8] = b"KURO1";
const KEY_LEN: usize = 15; // 120 bitů = 24 znaků kódu
const ID_LEN: usize = 8;
const NONCE_LEN: usize = 16;
const MAX_FRAME: usize = 64 << 20;
const IO_TIMEOUT: Duration = Duration::from_secs(30);
const PAIRINGS_KV: &str = "sync_pairings";
const DEVICE_KV: &str = "sync_device_id";
/// Crockford base32 (bez I, L, O, U — nedají se splést).
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn err(msg: impl Into<String>) -> Error {
    Error::Sync(msg.into())
}

fn io(e: std::io::Error) -> Error {
    Error::Sync(format!("spojení: {e}"))
}

/* ------------------------------ párování ------------------------------ */

/// Spárované zařízení. `code` je sdílený klíč (base32).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Pairing {
    pub id: String,
    code: String,
    pub name: String,
    pub paired_at: i64,
    #[serde(default)]
    pub last_sync: i64,
    #[serde(default)]
    pub last_addr: Option<String>,
    /// Trvalé id druhého zařízení (z první výměny) — podle něj se pozná dvojí spárování.
    #[serde(default)]
    pub device: Option<String>,
    /// Tohle zařízení čeká, až se druhé ozve (zadalo kód / naskenovalo QR).
    /// Jinak ho tohle zařízení hledá v síti (ukázalo kód).
    #[serde(default)]
    pub incoming: bool,
}

impl Pairing {
    fn new(code: &str, name: &str, now: i64) -> Result<Self> {
        let key = decode_code(code)?;
        Ok(Self {
            id: pair_id(&key),
            code: encode_code(&key),
            name: name.to_owned(),
            paired_at: now,
            last_sync: 0,
            last_addr: None,
            device: None,
            incoming: false,
        })
    }

    fn key(&self) -> Result<Vec<u8>> {
        decode_code(&self.code)
    }
}

/// Nabídka párování na počítači: QR kód a totéž jako kód k opsání.
#[derive(Debug, Clone)]
pub struct Offer {
    pub code: String,
    pub qr: String,
}

impl Offer {
    pub fn new(name: &str) -> Result<Self> {
        let mut key = [0u8; KEY_LEN];
        SystemRandom::new().fill(&mut key).map_err(|_| err("náhodný klíč"))?;
        let code = encode_code(&key);
        let name = percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC);
        Ok(Self { qr: format!("{QR_PREFIX}{}:{name}", code.replace('-', "")), code })
    }

    pub fn id(&self) -> String {
        decode_code(&self.code).map(|k| pair_id(&k)).unwrap_or_default()
    }

    /// Je `text` (QR nebo opsaný kód) tahle nabídka? (Spárovat se sám se sebou nejde.)
    pub fn matches(&self, text: &str) -> bool {
        parse_pair_text(text).is_ok_and(|(code, _)| code == self.code)
    }

    /// Párování z nabídky (uloží se, až se telefon opravdu ozve).
    pub fn pairing(&self, peer_name: &str, now: i64) -> Result<Pairing> {
        Pairing::new(&self.code, peer_name, now)
    }
}

/// Text z QR kódu (nebo ručně opsaný kód) → (kód, jméno počítače).
pub fn parse_pair_text(text: &str) -> Result<(String, Option<String>)> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix(QR_PREFIX) {
        let (code, name) = rest.split_once(':').unwrap_or((rest, ""));
        let name = percent_encoding::percent_decode_str(name).decode_utf8_lossy().trim().to_owned();
        let key = decode_code(code)?;
        return Ok((encode_code(&key), (!name.is_empty()).then_some(name)));
    }
    if text.starts_with("kuro-pair:") {
        return Err(err("QR kód je z novější verze Kura — aktualizuj aplikaci"));
    }
    let key = decode_code(text)?;
    Ok((encode_code(&key), None))
}

fn encode_code(key: &[u8]) -> String {
    let mut out = String::new();
    let (mut buf, mut bits) = (0u32, 0u32);
    for &b in key {
        buf = (buf << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-")
}

fn decode_code(code: &str) -> Result<Vec<u8>> {
    let bad = || err("neplatný kód párování");
    let mut out = Vec::new();
    let (mut buf, mut bits) = (0u32, 0u32);
    let mut chars = 0;
    for c in code.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let v = ALPHABET.iter().position(|&a| a as char == c).ok_or_else(bad)? as u32;
        buf = (buf << 5) | v;
        bits += 5;
        chars += 1;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
        buf &= (1 << bits) - 1;
    }
    if chars != (KEY_LEN * 8).div_ceil(5) || out.len() != KEY_LEN {
        return Err(bad());
    }
    Ok(out)
}

fn pair_id(key: &[u8]) -> String {
    let mut ctx = digest::Context::new(&digest::SHA256);
    ctx.update(b"kuro-pair-id");
    ctx.update(key);
    hex(&ctx.finish().as_ref()[..ID_LEN])
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}

/// Trvalé náhodné id tohohle zařízení pro synchronizaci (vznikne při prvním použití).
pub fn device_id(db: &Db) -> Result<String> {
    if let Some(id) = db.kv_get(DEVICE_KV)?.filter(|s| !s.is_empty()) {
        return Ok(id);
    }
    let id = hex(&random::<16>()?);
    db.kv_set(DEVICE_KV, &id)?;
    Ok(id)
}

/// Spárovaná zařízení (uložená v databázi aplikace).
pub fn pairings(db: &Db) -> Result<Vec<Pairing>> {
    Ok(db.kv_get(PAIRINGS_KV)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default())
}

fn save_pairings(db: &Db, list: &[Pairing]) -> Result<()> {
    db.kv_set(PAIRINGS_KV, &serde_json::to_string(list).map_err(|e| err(e.to_string()))?)
}

/// Uloží párování (stejný klíč = přepíše staré).
pub fn add_pairing(db: &Db, pairing: Pairing) -> Result<()> {
    let mut list = pairings(db)?;
    list.retain(|p| p.id != pairing.id);
    list.push(pairing);
    save_pairings(db, &list)
}

/// Párování z naskenovaného QR kódu nebo opsaného kódu (telefon).
pub fn accept(db: &Db, text: &str) -> Result<Pairing> {
    let (code, name) = parse_pair_text(text)?;
    let mut p = Pairing::new(&code, name.as_deref().unwrap_or("Počítač"), db.now())?;
    p.incoming = true;
    add_pairing(db, p.clone())?;
    Ok(p)
}

/// Počítač: telefon z nabídky se ozval → uložit párování (jméno se doplní při výměně).
pub fn adopt(db: &Db, offer: &Offer) -> Result<Pairing> {
    let p = offer.pairing("Telefon", db.now())?;
    add_pairing(db, p.clone())?;
    Ok(p)
}

pub fn remove_pairing(db: &Db, id: &str) -> Result<()> {
    let mut list = pairings(db)?;
    list.retain(|p| p.id != id);
    save_pairings(db, &list)
}

/// Po výměně: jméno, adresa, čas a id druhého zařízení. Starší párování se
/// stejným zařízením se zahodí (spárované dvakrát = jednou).
fn touch(db: &Db, id: &str, name: &str, addr: Option<IpAddr>, device: &str) -> Result<()> {
    let now = db.now();
    let mut list = pairings(db)?;
    if let Some(p) = list.iter_mut().find(|p| p.id == id) {
        if !name.trim().is_empty() {
            p.name = name.trim().to_owned();
        }
        p.last_sync = now;
        if let Some(a) = addr {
            p.last_addr = Some(a.to_string());
        }
        if !device.is_empty() {
            p.device = Some(device.to_owned());
        }
    }
    if !device.is_empty() {
        list.retain(|p| p.id == id || p.device.as_deref() != Some(device));
    }
    save_pairings(db, &list)
}

/* ------------------------------ výměna ------------------------------ */

/// Co o sobě zařízení posílá (vyplní aplikace).
#[derive(Debug, Clone, Default)]
pub struct Local {
    /// Jméno zařízení, jak ho uvidí druhá strana.
    pub name: String,
    /// Sdílená nastavení (stejné klíče na obou platformách).
    pub settings: HashMap<String, String>,
    /// Kdy se sdílená nastavení naposledy změnila (ms); novější vyhrává.
    pub settings_at: i64,
    /// Uživatel tu chce přihlášení z druhého zařízení.
    pub want_login: bool,
    /// Token k Webshare, pokud tu je (pošle se jen na žádost druhé strany).
    pub login: Option<String>,
}

/// Výsledek jedné synchronizace.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub peer_id: String,
    pub peer_name: String,
    pub report: RestoreReport,
    /// Novější nastavení z druhého zařízení (aplikace je použije), jinak `None`.
    pub settings: Option<(HashMap<String, String>, i64)>,
    /// Přihlášení z druhého zařízení (jen když o něj tohle žádalo).
    pub login: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Hello {
    name: String,
    want_login: bool,
    #[serde(default)]
    device: String,
}

#[derive(Serialize, Deserialize)]
struct Data {
    name: String,
    #[serde(default)]
    device: String,
    library: Backup,
    settings: HashMap<String, String>,
    settings_at: i64,
    want_login: bool,
    login: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Done {
    ok: bool,
}

fn data(db: &Db, local: &Local, peer_wants_login: bool) -> Result<Data> {
    Ok(Data {
        name: local.name.clone(),
        device: device_id(db)?,
        library: db.export_for_sync(HashMap::new())?,
        settings: local.settings.clone(),
        settings_at: local.settings_at,
        want_login: local.want_login,
        login: if peer_wants_login { local.login.clone() } else { None },
    })
}

fn apply(db: &Db, local: &Local, pairing: &Pairing, d: Data) -> Result<Outcome> {
    if !d.device.is_empty() && d.device == device_id(db)? {
        return Err(err("tohle je stejné zařízení — spáruj jiný telefon nebo počítač"));
    }
    let report = db.import(&d.library, Some(pairing.last_sync))?;
    let peer_id = &pairing.id;
    let settings = (d.settings_at > local.settings_at && !d.settings.is_empty()).then_some((d.settings, d.settings_at));
    Ok(Outcome {
        peer_id: peer_id.to_owned(),
        peer_name: d.name,
        report,
        settings,
        login: if local.want_login { d.login.filter(|t| !t.trim().is_empty()) } else { None },
    })
}

/// Šifrované spojení: rámce `délka (u32) + ChaCha20-Poly1305`, nonce = pořadí zprávy.
struct Channel {
    s: TcpStream,
    tx: LessSafeKey,
    rx: LessSafeKey,
    tx_n: u64,
    rx_n: u64,
}

fn nonce(n: u64) -> Nonce {
    let mut b = [0u8; 12];
    b[4..].copy_from_slice(&n.to_be_bytes());
    Nonce::assume_unique_for_key(b)
}

fn derive(key: &[u8], client: &[u8], server: &[u8], info: &'static [u8]) -> LessSafeKey {
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, &[client, server].concat());
    let prk = salt.extract(key);
    let info = [info];
    let okm = prk.expand(&info, &CHACHA20_POLY1305).expect("délka klíče");
    LessSafeKey::new(UnboundKey::from(okm))
}

impl Channel {
    fn new(s: TcpStream, key: &[u8], client: &[u8], server: &[u8], is_client: bool) -> Self {
        let c2s = derive(key, client, server, b"kuro c2s");
        let s2c = derive(key, client, server, b"kuro s2c");
        let (tx, rx) = if is_client { (c2s, s2c) } else { (s2c, c2s) };
        Self { s, tx, rx, tx_n: 0, rx_n: 0 }
    }

    fn send<T: Serialize>(&mut self, v: &T) -> Result<()> {
        let mut buf = serde_json::to_vec(v).map_err(|e| err(e.to_string()))?;
        self.tx.seal_in_place_append_tag(nonce(self.tx_n), Aad::empty(), &mut buf).map_err(|_| err("šifrování"))?;
        self.tx_n += 1;
        self.s.write_all(&(buf.len() as u32).to_be_bytes()).map_err(io)?;
        self.s.write_all(&buf).map_err(io)?;
        self.s.flush().map_err(io)
    }

    fn recv<T: DeserializeOwned>(&mut self) -> Result<T> {
        let mut len = [0u8; 4];
        self.s.read_exact(&mut len).map_err(io)?;
        let len = u32::from_be_bytes(len) as usize;
        if len > MAX_FRAME {
            return Err(err("příliš velká zpráva"));
        }
        let mut buf = vec![0u8; len];
        self.s.read_exact(&mut buf).map_err(io)?;
        let plain = self
            .rx
            .open_in_place(nonce(self.rx_n), Aad::empty(), &mut buf)
            .map_err(|_| err("zařízení nemá správný klíč (spáruj ho znovu)"))?;
        self.rx_n += 1;
        serde_json::from_slice(plain).map_err(|e| err(format!("zpráva: {e}")))
    }
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    SystemRandom::new().fill(&mut b).map_err(|_| err("náhoda"))?;
    Ok(b)
}

/// Počítač: synchronizace s telefonem na `addr`.
pub fn sync_with(db: &Db, addr: SocketAddr, pairing: &Pairing, local: &Local) -> Result<Outcome> {
    let key = pairing.key()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(io)?;
    s.set_read_timeout(Some(IO_TIMEOUT)).map_err(io)?;
    s.set_write_timeout(Some(IO_TIMEOUT)).map_err(io)?;
    let client: [u8; NONCE_LEN] = random()?;
    let id = unhex(&pairing.id).ok_or_else(|| err("párování"))?;
    s.write_all(&[HELLO, &id, &client].concat()).map_err(io)?;
    let mut server = [0u8; NONCE_LEN];
    s.read_exact(&mut server).map_err(io)?;

    let mut ch = Channel::new(s, &key, &client, &server, true);
    ch.send(&Hello { name: local.name.clone(), want_login: local.want_login, device: device_id(db)? })?;
    let theirs: Data = ch.recv()?;
    let peer_wants_login = theirs.want_login;
    let peer_device = theirs.device.clone();
    let outcome = apply(db, local, pairing, theirs)?;
    // Posílá se už spojená knihovna → obě strany skončí stejně.
    ch.send(&data(db, local, peer_wants_login)?)?;
    let _: Done = ch.recv()?;
    touch(db, &pairing.id, &outcome.peer_name, Some(addr.ip()), &peer_device)?;
    Ok(outcome)
}

/// Telefon: obslouží jedno příchozí spojení. `local` se zavolá až po ověření.
pub fn serve_one(db: &Db, mut s: TcpStream, local: impl FnOnce() -> Local) -> Result<Outcome> {
    s.set_read_timeout(Some(IO_TIMEOUT)).map_err(io)?;
    s.set_write_timeout(Some(IO_TIMEOUT)).map_err(io)?;
    let peer = s.peer_addr().ok().map(|a| a.ip());
    let mut head = [0u8; 5 + ID_LEN + NONCE_LEN];
    s.read_exact(&mut head).map_err(io)?;
    if &head[..5] != HELLO {
        return Err(err("neznámý protokol"));
    }
    let id = hex(&head[5..5 + ID_LEN]);
    let pairing = pairings(db)?.into_iter().find(|p| p.id == id).ok_or_else(|| err("nespárované zařízení"))?;
    let key = pairing.key()?;
    let client = &head[5 + ID_LEN..];
    let server: [u8; NONCE_LEN] = random()?;
    s.write_all(&server).map_err(io)?;

    let mut ch = Channel::new(s, &key, client, &server, false);
    let hello: Hello = ch.recv()?;
    let local = local();
    ch.send(&data(db, &local, hello.want_login)?)?;
    let theirs: Data = ch.recv()?;
    let peer_device = if theirs.device.is_empty() { hello.device.clone() } else { theirs.device.clone() };
    let mut outcome = apply(db, &local, &pairing, theirs)?;
    ch.send(&Done { ok: true })?;
    if outcome.peer_name.trim().is_empty() {
        outcome.peer_name = hello.name;
    }
    touch(db, &id, &outcome.peer_name, peer, &peer_device)?;
    Ok(outcome)
}

/* ------------------------------ hledání v síti ------------------------------ */

/// Adresy, kam poslat dotaz: broadcast každé IPv4 sítě + 255.255.255.255.
fn broadcast_targets() -> Vec<IpAddr> {
    let mut out = vec![IpAddr::V4(Ipv4Addr::BROADCAST)];
    for iface in if_addrs::get_if_addrs().unwrap_or_default() {
        if iface.is_loopback() {
            continue;
        }
        if let if_addrs::IfAddr::V4(v4) = iface.addr {
            let b = v4.broadcast.unwrap_or_else(|| {
                Ipv4Addr::from(u32::from(v4.ip) | !u32::from(v4.netmask))
            });
            if !out.contains(&IpAddr::V4(b)) {
                out.push(IpAddr::V4(b));
            }
        }
    }
    out
}

/// IPv4 adresy tohohle zařízení v místní síti (pro zobrazení, ruční zadání).
pub fn local_addresses() -> Vec<String> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) if v4.ip.is_private() => Some(v4.ip.to_string()),
            _ => None,
        })
        .collect()
}

/// Počítač: najde v síti telefony s danými párováními. `hints` = adresy, kde
/// telefon byl minule nebo které zadal uživatel (zkusí se přímo).
pub fn discover(ids: &[String], hints: &[IpAddr], wait: Duration) -> HashMap<String, SocketAddr> {
    let mut found = HashMap::new();
    if ids.is_empty() {
        return found;
    }
    let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return found };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(150)));
    let mut msg = ASK.to_vec();
    for id in ids {
        msg.extend(unhex(id).unwrap_or_default());
    }
    let mut targets = broadcast_targets();
    targets.extend(hints.iter().copied().filter(|h| h.is_ipv4()));
    let start = Instant::now();
    let mut last_send: Option<Instant> = None;
    let mut buf = [0u8; 512];
    while start.elapsed() < wait && found.len() < ids.len() {
        // UDP se může ztratit → dotaz opakovat.
        if last_send.is_none_or(|t| t.elapsed() >= Duration::from_millis(400)) {
            for t in &targets {
                let _ = sock.send_to(&msg, (*t, PORT));
            }
            last_send = Some(Instant::now());
        }
        let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
        let r = &buf[..n];
        if r.len() == HERE.len() + ID_LEN + 2 && r.starts_with(HERE) {
            let id = hex(&r[HERE.len()..HERE.len() + ID_LEN]);
            let port = u16::from_be_bytes([r[n - 2], r[n - 1]]);
            if ids.contains(&id) {
                found.insert(id, SocketAddr::new(from.ip(), port));
            }
        }
    }
    found
}

/// Telefon: odpovídá na hledání a přijímá spojení, dokud se nezastaví.
pub struct Server {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    pub port: u16,
}

impl Server {
    /// `ids` vrací aktuální spárovaná id (volá se u každého dotazu),
    /// `on_conn` obslouží příchozí spojení (třeba přes `serve_one`).
    pub fn start(
        ids: impl Fn() -> Vec<String> + Send + 'static,
        on_conn: impl Fn(TcpStream) + Send + 'static,
    ) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(io)?;
        let port = listener.local_addr().map_err(io)?.port();
        listener.set_nonblocking(true).map_err(io)?;
        let udp = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT))
            .map_err(|e| err(format!("port {PORT} je obsazený ({e}) — neběží Kuro dvakrát?")))?;
        udp.set_read_timeout(Some(Duration::from_millis(300))).map_err(io)?;

        let s1 = stop.clone();
        let udp_thread = std::thread::Builder::new()
            .name("kuro-sync-udp".into())
            .spawn(move || {
                let mut buf = [0u8; 2048];
                while !s1.load(Ordering::Relaxed) {
                    let Ok((n, from)) = udp.recv_from(&mut buf) else { continue };
                    let r = &buf[..n];
                    if !r.starts_with(ASK) {
                        continue;
                    }
                    let mine = ids();
                    for chunk in r[ASK.len()..].chunks_exact(ID_LEN) {
                        let id = hex(chunk);
                        if mine.contains(&id) {
                            let reply = [HERE, chunk, &port.to_be_bytes()].concat();
                            let _ = udp.send_to(&reply, from);
                        }
                    }
                }
            })
            .map_err(io)?;

        let s2 = stop.clone();
        let tcp_thread = std::thread::Builder::new()
            .name("kuro-sync-tcp".into())
            .spawn(move || {
                while !s2.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = stream.set_nonblocking(false);
                            on_conn(stream);
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(200)),
                    }
                }
            })
            .map_err(io)?;

        Ok(Self { stop, threads: vec![udp_thread, tcp_thread], port })
    }

    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.halt();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::MediaKind;
    use crate::meta::TitleMeta;
    use crate::storage::Target;

    fn meta(id: &str) -> TitleMeta {
        TitleMeta {
            imdb_id: id.into(),
            kind: MediaKind::Movie,
            title_orig: format!("Film {id}"),
            title_cs: None,
            aliases: vec![],
            year: Some(2020),
            overview: None,
            poster: None,
            background: None,
            logo: None,
            runtime_min: None,
            rating: None,
            genres: vec![],
            countries: vec![],
            anime: false,
            release_date: None,
            popularity: 0.0,
            episodes: vec![],
        }
    }

    #[test]
    fn code_roundtrip_and_tolerance() {
        let key: Vec<u8> = (0..KEY_LEN as u8).map(|i| i.wrapping_mul(37)).collect();
        let code = encode_code(&key);
        assert_eq!(code.len(), 24 + 5);
        assert_eq!(decode_code(&code).unwrap(), key);
        assert_eq!(decode_code(&code.to_lowercase().replace('-', " ")).unwrap(), key);
        assert!(decode_code("ABCD").is_err());
        assert!(decode_code(&format!("{code}U")).is_err());
    }

    #[test]
    fn qr_text_parses() {
        let offer = Offer::new("Můj počítač").unwrap();
        let (code, name) = parse_pair_text(&offer.qr).unwrap();
        assert_eq!(code, offer.code);
        assert_eq!(name.as_deref(), Some("Můj počítač"));
        assert_eq!(parse_pair_text(&offer.code).unwrap(), (offer.code.clone(), None));
        assert!(parse_pair_text("kuro-pair:9:xx").is_err());
    }

    /// Celá cesta přes skutečnou síť (localhost): hledání, šifrované spojení, výměna, přihlášení.
    #[test]
    fn phone_and_pc_sync_over_localhost() {
        let phone = Arc::new(Db::in_memory_with_clock(|| 5_000).unwrap());
        let pc = Db::in_memory_with_clock(|| 6_000).unwrap();

        let fp = phone.upsert_cards(&[meta("tt10")]).unwrap()[0];
        phone.set_watchlist(fp, true).unwrap();
        let fc = pc.upsert_cards(&[meta("tt20")]).unwrap()[0];
        pc.save_progress(Target::movie(fc), 300_000, 6_000_000, None).unwrap();

        // Párování: počítač ukáže kód, telefon ho přijme.
        let offer = Offer::new("PC").unwrap();
        accept(&phone, &offer.qr).unwrap();
        let pairing = offer.pairing("Telefon", 6_000).unwrap();
        add_pairing(&pc, pairing.clone()).unwrap();

        let (tx, rx) = std::sync::mpsc::channel();
        let p2 = phone.clone();
        let p3 = phone.clone();
        let server = Server::start(
            move || pairings(&p2).unwrap().into_iter().map(|p| p.id).collect(),
            move |s| {
                let local = || Local {
                    name: "Telefon".into(),
                    settings: [("hidden_content".to_string(), "ANIME".to_string())].into(),
                    settings_at: 10,
                    want_login: true,
                    login: None,
                };
                tx.send(serve_one(&p3, s, local).map_err(|e| e.to_string())).unwrap();
            },
        )
        .unwrap();

        let found = discover(&[pairing.id.clone()], &[IpAddr::V4(Ipv4Addr::LOCALHOST)], Duration::from_secs(3));
        let addr = *found.get(&pairing.id).expect("telefon nenalezen");
        assert_eq!(addr.port(), server.port);

        let local = Local {
            name: "PC".into(),
            settings: [("hidden_content".to_string(), String::new())].into(),
            settings_at: 20,
            want_login: false,
            login: Some("token-123".into()),
        };
        let out = sync_with(&pc, addr, &pairing, &local).unwrap();
        assert_eq!(out.peer_name, "Telefon");
        assert_eq!(out.report.watchlist, 1);
        assert!(out.settings.is_none(), "nastavení počítače je novější");
        assert!(out.login.is_none());

        let phone_out = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(phone_out.peer_name, "PC");
        assert_eq!(phone_out.report.progress, 1);
        assert_eq!(phone_out.login.as_deref(), Some("token-123"));
        assert_eq!(phone_out.settings.as_ref().map(|s| s.1), Some(20));
        server.stop();

        // Obě strany mají obojí.
        let t = phone.title_by_imdb(MediaKind::Movie, "tt20").unwrap().unwrap();
        assert_eq!(phone.progress(Target::movie(t.id)).unwrap().unwrap().position_ms, 300_000);
        let t = pc.title_by_imdb(MediaKind::Movie, "tt10").unwrap().unwrap();
        assert!(pc.in_watchlist(t.id).unwrap());
        assert!(pairings(&pc).unwrap()[0].last_sync > 0);
    }

    /// Telefon spárovaný s počítačem podruhé: po výměně zůstane jen nové párování (na obou stranách).
    #[test]
    fn pairing_twice_keeps_one() {
        let phone = Arc::new(Db::in_memory_with_clock(|| 1).unwrap());
        let pc = Db::in_memory_with_clock(|| 1).unwrap();
        for _ in 0..2 {
            let offer = Offer::new("PC").unwrap();
            accept(&phone, &offer.qr).unwrap();
            let pairing = adopt(&pc, &offer).unwrap();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let p2 = phone.clone();
            let h = std::thread::spawn(move || {
                let (s, _) = listener.accept().unwrap();
                serve_one(&p2, s, Local::default).map(|_| ())
            });
            sync_with(&pc, addr, &pairing, &Local::default()).unwrap();
            h.join().unwrap().unwrap();
        }
        assert_eq!(pairings(&pc).unwrap().len(), 1);
        assert_eq!(pairings(&phone).unwrap().len(), 1);
        assert!(pairings(&phone).unwrap()[0].incoming);
        assert!(!pairings(&pc).unwrap()[0].incoming);
    }

    #[test]
    fn own_code_is_detected() {
        let offer = Offer::new("PC").unwrap();
        assert!(offer.matches(&offer.qr));
        assert!(offer.matches(&offer.code.to_lowercase()));
        assert!(!offer.matches(&Offer::new("PC").unwrap().code));
    }

    #[test]
    fn wrong_key_is_rejected() {
        let phone = Arc::new(Db::in_memory_with_clock(|| 0).unwrap());
        let pc = Db::in_memory_with_clock(|| 0).unwrap();
        let offer = Offer::new("PC").unwrap();
        accept(&phone, &offer.qr).unwrap();
        // Stejné id, jiný klíč (útočník, který zná jen id).
        let mut fake = offer.pairing("x", 0).unwrap();
        fake.code = Offer::new("x").unwrap().code;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let p2 = phone.clone();
        let h = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            serve_one(&p2, s, Local::default).map(|_| ())
        });
        assert!(sync_with(&pc, addr, &fake, &Local::default()).is_err());
        assert!(h.join().unwrap().is_err());
    }
}
