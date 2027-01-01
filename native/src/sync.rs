//! İstatistikleri aynı ağdaki, aynı YouTube hesabına girişli cihazlarla eşitler. Telefondaki karşılığı
//! Sync.kt; iletişim biçimi değişirse ikisi birlikte değişmeli.
//!
//! Ağ işini penceresiz ayrı bir kopya (`flux-music --sync`) yapar: eşleşme varsa oturumla birlikte başlar,
//! uygulama kapalıyken de sürer. Arayüzle stats.db üzerinden anlaşır (peers, near, pair tabloları).
//!
//! - Bulma: UDP ile kimlik, ad ve hesabın özeti duyurulur; hesabı farklı olan görmezden gelinir.
//! - Eşleştirme: ECDH; iki ekranda aynı kodu kullanıcı onaylar. Anahtar cihazlarda kalır.
//! - Eşitleme: açık duran şifreli (AES-GCM) TCP bağlantısı; yeni dinleme o anda gider.

use crate::os;
use crate::stats::{self, Have, Row};
use crate::store::{self, Res, dir, lock, log, now_ms};
use crate::yt;
use ring::rand::{SecureRandom, SystemRandom};
use ring::{aead, agreement, digest, hmac};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const PROTO: &str = "flux-sync-1";
const PORT: u16 = 47830;
/// Karşıdan yanıt gelmezse bağlantı ölmüştür.
const REPLY: Duration = Duration::from_secs(20);
/// Boş duran bağlantıyı bu aralıkla yokla; telefonu sık uyandırmasın.
const PING: Duration = Duration::from_secs(240);
/// Kodu onaylamak için süre.
const CONFIRM: Duration = Duration::from_secs(120);

fn port() -> u16 {
    std::env::var("FLUX_SYNC_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(PORT)
}

// --- arayüzün gördüğü ------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub live: bool,
    /// Son eşitleme; hiç olmadıysa 0.
    pub at: i64,
    pub status: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pair {
    pub name: String,
    pub code: String,
    /// ask | wait | code | yes | no | done | hata yazısı
    pub state: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub signed: bool,
    pub peers: Vec<Peer>,
    /// Eşleştirilebilecek cihazlar: (kimlik, ad).
    pub near: Vec<(String, String)>,
    pub pair: Option<Pair>,
}

pub fn view() -> Res<View> {
    let signed = yt::account_id().is_some();
    stats::with(|c| {
        Ok(View {
            signed,
            peers: c
                .prepare("SELECT id, name, live, at, status FROM peers ORDER BY name")?
                .query_map([], |r| Ok(Peer { id: r.get(0)?, name: r.get(1)?, live: r.get(2)?, at: r.get(3)?, status: r.get(4)? }))?
                .collect::<Result<_, _>>()?,
            near: c
                .prepare("SELECT id, name FROM near WHERE id NOT IN (SELECT id FROM peers) AND at > ?1 ORDER BY name")?
                .query_map([now_ms() - 30_000], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?,
            pair: c.query_row("SELECT name, code, state FROM pair", [], |r| Ok(Pair { name: r.get(0)?, code: r.get(1)?, state: r.get(2)? })).optional()?,
        })
    })
}

/// Yakındaki cihazla eşleştirmeyi başlat.
pub fn ask(id: &str) -> Res<()> {
    stats::with(|c| c.execute("INSERT OR REPLACE INTO pair SELECT 1, id, name, '', 'ask' FROM near WHERE id = ?1", [id])).map(drop)
}

/// "Kodlar aynı mı?" yanıtı; bitmiş eşleştirmede yazıyı kaldırır.
pub fn answer(yes: bool) -> Res<()> {
    stats::with(|c| {
        c.execute("UPDATE pair SET state = ?1 WHERE state = 'code'", [if yes { "yes" } else { "no" }])?;
        c.execute("DELETE FROM pair WHERE state NOT IN ('ask', 'wait', 'code', 'yes', 'no')", [])
    })
    .map(drop)
}

pub fn forget(id: &str) -> Res<()> {
    let left: i64 = stats::with(|c| {
        c.execute("DELETE FROM peers WHERE id = ?1", [id])?;
        c.query_row("SELECT count(*) FROM peers", [], |r| r.get(0))
    })?;
    if left == 0 {
        at_login(false);
    }
    Ok(())
}

/// Uygulama açıkken elde durur: süreç açık olduğumuzu buradan anlar.
static OPEN: OnceLock<File> = OnceLock::new();

pub fn app_open() {
    if let Ok(f) = File::create(dir().join("ui.lock")) {
        let _ = f.lock();
        let _ = OPEN.set(f);
    }
    ensure();
}

/// Girişliyse ve çalışmıyorsa eşitleme sürecini başlat.
pub fn ensure() {
    let idle = File::create(dir().join("sync.lock")).is_ok_and(|f| f.try_lock().is_ok());
    if !idle || cfg!(test) || yt::account_id().is_none() {
        return;
    }
    if let Err(e) = spawn() {
        log("ERR", format!("eşitleme başlatılamadı: {e}"));
    }
}

fn exe() -> std::io::Result<PathBuf> {
    // Güncelleme sonrası /proc/self/exe eski (silinmiş) dosyayı gösterir.
    std::env::current_exe().map(|e| PathBuf::from(e.to_string_lossy().trim_end_matches(" (deleted)")))
}

fn spawn() -> std::io::Result<()> {
    use std::process::Stdio;
    let mut cmd = os::command(&exe()?.to_string_lossy());
    cmd.arg("--sync").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if !store::is_own() {
        cmd.arg("--data").arg(dir());
    }
    let mut child = os::spawn_free(&mut cmd)?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn at_login(on: bool) {
    if store::is_own()
        && let Err(e) = exe().and_then(|e| os::autostart(&e, on))
    {
        log("ERR", format!("eşitlemenin oturumla başlaması ayarlanamadı: {e}"));
    }
}

// --- şifreleme --------------------------------------------------------------------------------------

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (s.len() % 2 == 0 && s.is_ascii()).then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect())?
}

fn nonce() -> Res<String> {
    let mut b = [0; 16];
    SystemRandom::new().fill(&mut b).map_err(|_| "rastgele sayı alınamadı")?;
    Ok(hex(&b))
}

fn sha(parts: &[&str]) -> Vec<u8> {
    digest::digest(&digest::SHA256, parts.join("|").as_bytes()).as_ref().to_vec()
}

fn mac(key: &[u8], parts: &[&str]) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), parts.join("|").as_bytes()).as_ref().to_vec()
}

/// Ağda hesabın adı yerine dolaşan özet; cihaza göre değişir.
fn tag(id: &str, account: &str) -> String {
    hex(&sha(&[PROTO, id, account])[..8])
}

/// (kalıcı anahtar, ekranda karşılaştırılacak kod)
fn agreed(secret: &[u8], ids: [&str; 2], pubs: [&str; 2], nonce: &str) -> (Vec<u8>, String) {
    let key = mac(secret, &[PROTO, "pair", ids[0], ids[1], pubs[0], pubs[1]]);
    let c = sha(&[PROTO, "code", ids[0], ids[1], pubs[0], pubs[1], nonce]);
    (key, format!("{:06}", u32::from_be_bytes([c[0], c[1], c[2], c[3]]) % 1_000_000))
}

/// Tek yönün şifresi: her ileti sıradaki sayıyla, tekrar ya da eksik ileti açılmaz.
struct Seal {
    key: aead::LessSafeKey,
    n: u64,
}

impl Seal {
    /// `side`: bağlananın gönderdikleri "d", dinleyenin gönderdikleri "l".
    fn new(key: &[u8], side: &str, nd: &str, nl: &str) -> Self {
        let k = mac(key, &[PROTO, side, nd, nl]);
        Seal { key: aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, &k).expect("32 bayt")), n: 0 }
    }

    fn next(&mut self) -> aead::Nonce {
        let mut b = [0; 12];
        b[4..].copy_from_slice(&self.n.to_be_bytes());
        self.n += 1;
        aead::Nonce::assume_unique_for_key(b)
    }

    fn seal(&mut self, v: &Value) -> Res<Vec<u8>> {
        let mut b = v.to_string().into_bytes();
        let n = self.next();
        self.key.seal_in_place_append_tag(n, aead::Aad::empty(), &mut b).map_err(|_| "şifrelenemedi")?;
        Ok(b)
    }

    fn open(&mut self, mut b: Vec<u8>) -> Res<Value> {
        let n = self.next();
        let plain = self.key.open_in_place(n, aead::Aad::empty(), &mut b).map_err(|_| "anahtar uymuyor")?;
        serde_json::from_slice(plain).map_err(|e| e.to_string())
    }
}

// --- ileti ------------------------------------------------------------------------------------------

fn put(s: &mut impl Write, b: &[u8]) -> Res<()> {
    let mut all = (b.len() as u32).to_be_bytes().to_vec();
    all.extend(b);
    s.write_all(&all).map_err(|e| e.to_string())
}

fn take(s: &mut impl Read, max: usize) -> Res<Vec<u8>> {
    let mut n = [0; 4];
    s.read_exact(&mut n).map_err(|e| e.to_string())?;
    let n = u32::from_be_bytes(n) as usize;
    if n > max {
        return Err("ileti çok büyük".into());
    }
    let mut b = vec![0; n];
    s.read_exact(&mut b).map_err(|e| e.to_string())?;
    Ok(b)
}

/// El sıkışma iletisi (şifresiz).
fn take_open(s: &mut impl Read) -> Res<Value> {
    let v: Value = serde_json::from_slice(&take(s, 4096)?).map_err(|e| e.to_string())?;
    match v["err"].as_str() {
        Some(e) => Err(short(e)),
        None => Ok(v),
    }
}

fn put_open(s: &mut impl Write, v: Value) -> Res<()> {
    put(s, v.to_string().as_bytes())
}

fn text(v: &Value) -> Res<String> {
    v.as_str().map(short).filter(|s| !s.is_empty()).ok_or_else(|| "bozuk ileti".into())
}

/// Ekrana yazılacak ya da saklanacak yabancı metin.
fn short(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(200).collect()
}

// --- süreç ------------------------------------------------------------------------------------------

struct Me {
    id: String,
    name: String,
    udp: UdpSocket,
    /// Girişli hesap; yoksa ağda sessiz kalırız.
    account: Mutex<Option<String>>,
    conns: Mutex<Vec<Conn>>,
    dialed: Mutex<HashMap<String, Instant>>,
    pairing: AtomicBool,
}

struct Conn {
    serial: usize,
    peer: String,
    dialer: bool,
    tx: Sender<Msg>,
    sock: TcpStream,
}

enum Msg {
    Hi(Have, i64),
    Has(Have),
    Cleared(i64),
    /// Karşı taraf bizden yanıt bekliyor.
    Reply,
    Ack,
    Push,
}

pub fn run(data: Option<PathBuf>) {
    if let Err(e) = store::place(data).and_then(|()| serve()) {
        log("ERR", format!("eşitleme: {e}"));
    }
}

fn serve() -> Res<()> {
    let hold = File::create(dir().join("sync.lock")).map_err(|e| e.to_string())?;
    // Güncellenince eskisi kapanırken yenisi açılır.
    let end = Instant::now() + Duration::from_secs(5);
    while hold.try_lock().is_err() {
        if Instant::now() > end {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let bind = |e| format!("{} bağlantı noktası açılamadı: {e}", port());
    let udp = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port())).map_err(bind)?;
    udp.set_broadcast(true).map_err(|e| e.to_string())?;
    let tcp = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port())).map_err(bind)?;
    stats::with(|c| c.execute_batch("UPDATE peers SET live = 0; DELETE FROM near; DELETE FROM pair;"))?;
    let name = Some(short(&os::computer())).filter(|n| !n.is_empty()).unwrap_or_else(|| "Bilgisayar".into());
    let me = Arc::new(Me {
        id: stats::device()?,
        name,
        udp,
        account: Mutex::new(yt::account_id()),
        conns: Mutex::default(),
        dialed: Mutex::default(),
        pairing: AtomicBool::new(false),
    });
    let m = me.clone();
    std::thread::spawn(move || m.hear());
    let m = me.clone();
    std::thread::spawn(move || {
        static BUSY: AtomicUsize = AtomicUsize::new(0);
        for s in tcp.incoming().flatten() {
            let local = s.peer_addr().is_ok_and(|a| is_local(a.ip()));
            if !local || BUSY.load(Relaxed) >= 16 {
                continue;
            }
            BUSY.fetch_add(1, Relaxed);
            let m = m.clone();
            std::thread::spawn(move || {
                m.welcome(s);
                BUSY.fetch_sub(1, Relaxed);
            });
        }
    });
    if paired()? > 0 {
        at_login(true);
    }
    me.watch()
}

fn paired() -> Res<i64> {
    stats::with(|c| c.query_row("SELECT count(*) FROM peers", [], |r| r.get(0)))
}

fn is_local(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(a) if a.is_private() || a.is_link_local() || a.is_loopback())
}

impl Me {
    fn account(&self) -> Option<String> {
        lock(&self.account).clone()
    }

    /// Saniyede bir: başka süreçte ne değişti?
    fn watch(self: &Arc<Self>) -> Res<()> {
        let stamp = || exe().and_then(std::fs::metadata).and_then(|m| Ok((m.len(), m.modified()?))).ok();
        let started = stamp();
        let (mut version, mut beacon, mut sweep) = (0i64, None::<Instant>, None::<Instant>);
        let due = |last: Option<Instant>, secs| last.is_none_or(|t| t.elapsed() >= Duration::from_secs(secs));
        for n in 0u64.. {
            if n > 0 {
                std::thread::sleep(Duration::from_secs(1));
            }
            let open = File::create(dir().join("ui.lock")).is_ok_and(|f| f.try_lock().is_err());
            if stamp().is_some_and(|s| Some(s) != started) {
                // Uygulama güncellendi. systemd kendisi yeniden açar.
                if std::env::var_os("FLUX_UNIT").is_none() {
                    let _ = spawn();
                }
                return Ok(());
            }
            let now = yt::account_id();
            if now != *lock(&self.account) {
                *lock(&self.account) = now.clone();
                self.hang_up(|_| true);
                stats::with(|c| c.execute("DELETE FROM near", []))?;
                beacon = None;
            }
            let seen: i64 = stats::with(|c| c.query_row("PRAGMA data_version", [], |r| r.get(0)))?;
            if seen != version {
                version = seen;
                self.push();
                let ids: Vec<String> = stats::with(|c| c.prepare("SELECT id FROM peers")?.query_map([], |r| r.get(0))?.collect())?;
                self.hang_up(|c| !ids.contains(&c.peer));
                let want: Option<(String, String)> =
                    stats::with(|c| c.query_row("SELECT n.id, n.addr FROM pair p JOIN near n ON n.id = p.id WHERE p.state = 'ask'", [], |r| Ok((r.get(0)?, r.get(1)?))).optional())?;
                if let Some((id, addr)) = want {
                    let m = self.clone();
                    std::thread::spawn(move || m.ask_pair(&id, &addr));
                }
            }
            if paired()? == 0 && !open && std::env::var_os("FLUX_UNIT").is_none() {
                return Ok(());
            }
            if now.is_none() {
                continue;
            }
            let apart = self.dial_all();
            if due(beacon, if open { 5 } else { 60 }) {
                beacon = Some(Instant::now());
                // shortcut: yalnız varsayılan ağ kartına gider; birden çok ağ kullanan çıkarsa kartları tek tek dolaş.
                self.say(&SocketAddr::from((Ipv4Addr::BROADCAST, port())), false);
            }
            // Güvenlik duvarı duyuruları kesse de bizim yazdığımız adresin yanıtı geçer: ağdaki adreslere tek tek yaz.
            if open && due(sweep, 10) || apart && due(sweep, 300) {
                sweep = Some(Instant::now());
                if let Some(ip) = self.my_ip() {
                    let [a, b, c, mine] = ip.octets();
                    for d in (1..255).filter(|d| *d != mine) {
                        self.say(&SocketAddr::from((Ipv4Addr::new(a, b, c, d), port())), false);
                    }
                }
            }
        }
        Ok(())
    }

    /// Varsayılan ağ kartının adresi (paket gönderilmez).
    fn my_ip(&self) -> Option<Ipv4Addr> {
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
        match s.local_addr().ok()?.ip() {
            IpAddr::V4(a) if a.is_private() => Some(a),
            _ => None,
        }
    }

    // --- bulma ---

    /// `call`: güvenlik duvarımız ya da onunki bizi geçirmedi, eşleştirme için sen bağlan.
    fn say(&self, to: &SocketAddr, call: bool) {
        self.send(to, call, false);
    }

    fn send(&self, to: &SocketAddr, call: bool, reply: bool) {
        if let Some(a) = self.account() {
            let m = json!({"p": PROTO, "id": self.id, "name": self.name, "tag": tag(&self.id, &a), "port": port(), "call": call, "re": reply});
            let _ = self.udp.send_to(m.to_string().as_bytes(), to);
        }
    }

    fn hear(self: Arc<Self>) {
        let mut b = [0; 1500];
        loop {
            let Ok((n, from)) = self.udp.recv_from(&mut b) else {
                // Windows, kapalı adrese giden paketin hatasını burada bildirir.
                std::thread::sleep(Duration::from_millis(20));
                continue;
            };
            let Ok(v) = serde_json::from_slice::<Value>(&b[..n]) else { continue };
            if !is_local(from.ip()) || v["p"] != PROTO || v["id"] == self.id.as_str() {
                continue;
            }
            if let Err(e) = self.heard(&v, from) {
                log("ERR", format!("eşitleme: {e}"));
            }
        }
    }

    fn heard(self: &Arc<Self>, v: &Value, from: SocketAddr) -> Res<()> {
        let (Ok(id), Ok(name), Some(account)) = (text(&v["id"]), text(&v["name"]), self.account()) else { return Ok(()) };
        if v["tag"] != tag(&id, &account).as_str() {
            return Ok(());
        }
        let port = v["port"].as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(PORT);
        let addr = SocketAddr::new(from.ip(), port).to_string();
        if v["re"] != true {
            self.send(&from, false, true);
        }
        let known = stats::with(|c| {
            c.execute(
                "INSERT INTO near VALUES (?1, ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET name = ?2, addr = ?3, at = ?4 WHERE at < ?4 - 4000 OR addr <> ?3",
                params![id, name, addr, now_ms()],
            )?;
            c.execute("UPDATE peers SET addr = ?2 WHERE id = ?1 AND addr <> ?2", params![id, addr])?;
            c.query_row("SELECT 1 FROM peers WHERE id = ?1", [&id], |_| Ok(())).optional()
        })?;
        if known.is_some() {
            self.dial(&id, &addr, 3);
        } else if v["call"] == true && self.app_is_open() && !self.pairing.load(Relaxed) {
            stats::with(|c| c.execute("INSERT OR REPLACE INTO pair VALUES (1, ?1, ?2, '', 'wait')", params![id, name]))?;
            let m = self.clone();
            std::thread::spawn(move || m.ask_pair(&id, &addr));
        }
        Ok(())
    }

    fn app_is_open(&self) -> bool {
        File::create(dir().join("ui.lock")).is_ok_and(|f| f.try_lock().is_err())
    }

    // --- bağlantılar ---

    fn live(&self, id: &str) -> bool {
        lock(&self.conns).iter().any(|c| c.peer == id)
    }

    fn hang_up(&self, which: impl Fn(&Conn) -> bool) {
        for c in lock(&self.conns).iter().filter(|c| which(c)) {
            let _ = c.sock.shutdown(Shutdown::Both);
        }
    }

    /// Yeni kayıtları bağlı cihazlara gönder.
    fn push(&self) {
        for c in lock(&self.conns).iter() {
            let _ = c.tx.send(Msg::Push);
        }
    }

    /// Bağlı olmayan eşleri ara; bağlı olmayan varsa true.
    fn dial_all(self: &Arc<Self>) -> bool {
        let all: Vec<(String, String)> = stats::with(|c| c.prepare("SELECT id, addr FROM peers")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).unwrap_or_default();
        let mut apart = false;
        for (id, addr) in all.iter().filter(|p| !self.live(&p.0)) {
            apart = true;
            self.dial(id, addr, 30);
        }
        apart
    }

    fn dial(self: &Arc<Self>, id: &str, addr: &str, every: u64) {
        let mut last = lock(&self.dialed);
        if self.live(id) || last.get(id).is_some_and(|t| t.elapsed() < Duration::from_secs(every)) {
            return;
        }
        last.insert(id.into(), Instant::now());
        let (m, id, addr) = (self.clone(), id.to_owned(), addr.to_owned());
        std::thread::spawn(move || {
            let Ok(mut s) = reach(&addr) else { return };
            let r = (|| {
                let key = key_of(&id)?.ok_or("eşleşme yok")?;
                let nd = nonce()?;
                put_open(&mut s, json!({"t": "sync", "id": m.id, "n": nd}))?;
                let nl = text(&take_open(&mut s)?["n"])?;
                m.talk(s, &id, &key, true, &nd, &nl)
            })();
            if let Err(e) = r {
                m.note(&id, &e);
            }
        });
    }

    fn welcome(self: &Arc<Self>, mut s: TcpStream) {
        let _ = ready(&s);
        let Ok(v) = take_open(&mut s) else { return };
        match v["t"].as_str() {
            Some("sync") => {
                let Ok(id) = text(&v["id"]) else { return };
                let r = (|| {
                    let nd = text(&v["n"])?;
                    let Some(key) = key_of(&id)?.filter(|_| self.account().is_some()) else {
                        return put_open(&mut s, json!({"err": "eşleşme kaldırılmış"}));
                    };
                    let nl = nonce()?;
                    put_open(&mut s, json!({"n": nl}))?;
                    self.talk(s, &id, &key, false, &nd, &nl)
                })();
                if let Err(e) = r {
                    self.note(&id, &e);
                }
            }
            Some("pair") => {
                if let Err(e) = self.answer_pair(&mut s, &v) {
                    let _ = put_open(&mut s, json!({"err": e}));
                }
            }
            _ => {}
        }
    }

    /// Kopma olağandır; yalnız kullanıcının çözebileceği neden gösterilir.
    fn note(&self, id: &str, e: &str) {
        if ["farklı YouTube hesabı", "eşleşme kaldırılmış", "anahtar uymuyor"].contains(&e) {
            let _ = stats::with(|c| c.execute("UPDATE peers SET status = ?2 WHERE id = ?1 AND status <> ?2", [id, e]));
        }
    }

    /// Bağlantı kopana kadar döner.
    fn talk(self: &Arc<Self>, s: TcpStream, id: &str, key: &[u8], dialer: bool, nd: &str, nl: &str) -> Res<()> {
        static SERIAL: AtomicUsize = AtomicUsize::new(0);
        let io = |e: std::io::Error| e.to_string();
        let account = self.account().ok_or("giriş yok")?;
        let (mine, theirs) = if dialer { ("d", "l") } else { ("l", "d") };
        let (seal, mut open) = (Seal::new(key, mine, nd, nl), Seal::new(key, theirs, nd, nl));
        let mut read = s.try_clone().map_err(io)?;
        let write = s.try_clone().map_err(io)?;
        let hash = hex(&sha(&[PROTO, "account", &account]));
        let (tx, rx) = channel();
        let hi = json!({"t": "hi", "account": hash, "name": self.name, "have": stats::have()?, "cleared": stats::cleared()?});
        std::thread::spawn(move || {
            if let Err(e) = send_loop(&write, seal, &hi, rx) {
                log("SYS", format!("eşitleme bağlantısı kapandı: {e}"));
            }
            let _ = write.shutdown(Shutdown::Both);
        });
        let serial = SERIAL.fetch_add(1, Relaxed);
        let r = self.read_loop(&mut read, &mut open, &tx, &hash, Conn { serial, peer: id.into(), dialer, tx: tx.clone(), sock: s });
        let _ = read.shutdown(Shutdown::Both);
        let gone = {
            let mut all = lock(&self.conns);
            all.retain(|c| c.serial != serial);
            !all.iter().any(|c| c.peer == id)
        };
        if gone {
            let _ = stats::with(|c| c.execute("UPDATE peers SET live = 0 WHERE id = ?1 AND live = 1", [id]));
        }
        r
    }

    fn read_loop(self: &Arc<Self>, read: &mut TcpStream, open: &mut Seal, tx: &Sender<Msg>, hash: &str, conn: Conn) -> Res<()> {
        let id = conn.peer.clone();
        let mut conn = Some(conn);
        loop {
            let v = open.open(take(read, 1 << 20)?)?;
            match v["t"].as_str() {
                Some("hi") => {
                    if v["account"] != hash {
                        return Err("farklı YouTube hesabı".into());
                    }
                    let _ = read.set_read_timeout(None);
                    if stats::clear_until(v["cleared"].as_i64().unwrap_or(0))? {
                        self.push();
                    }
                    if let Some(c) = conn.take() {
                        let mut all = lock(&self.conns);
                        // Aynı yönden ikinci bağlantı: eskisi kopmuş da haberimiz olmamıştır.
                        for old in all.iter().filter(|o| o.peer == c.peer && o.dialer == c.dialer) {
                            let _ = old.sock.shutdown(Shutdown::Both);
                        }
                        all.push(c);
                    }
                    // Listeye girdikten sonra: arada yazılan dinleme atlanmasın.
                    let _ = tx.send(Msg::Hi(serde_json::from_value(v["have"].clone()).unwrap_or_default(), v["cleared"].as_i64().unwrap_or(0)));
                    let name = text(&v["name"])?;
                    stats::with(|c| c.execute("UPDATE peers SET live = 1, status = '', at = ?2, name = ?3 WHERE id = ?1", params![id, now_ms(), name]))?;
                }
                _ if conn.is_some() => return Err("bozuk ileti".into()),
                Some("rows") => {
                    let rows: Vec<Row> = serde_json::from_value(v["rows"].clone()).map_err(|e| e.to_string())?;
                    let new = stats::merge(&rows)?;
                    let _ = tx.send(Msg::Has(newest(&rows)));
                    let _ = tx.send(Msg::Reply);
                    stats::with(|c| c.execute("UPDATE peers SET at = ?2 WHERE id = ?1", params![id, now_ms()]))?;
                    if new {
                        self.push(); // üçüncü cihaza da ulaşsın
                    }
                }
                Some("clear") => {
                    let at = v["at"].as_i64().unwrap_or(0);
                    let _ = tx.send(Msg::Cleared(at));
                    let _ = tx.send(Msg::Reply);
                    if stats::clear_until(at)? {
                        self.push();
                    }
                }
                Some("ping") => drop(tx.send(Msg::Reply)),
                Some("ok") => {
                    let _ = tx.send(Msg::Ack);
                    stats::with(|c| c.execute("UPDATE peers SET at = ?2 WHERE id = ?1", params![id, now_ms()]))?;
                }
                _ => {}
            }
        }
    }

    // --- eşleştirme ---

    /// Eşleştirmeyi biz başlattık (ya da karşı taraf bize ulaşamadığı için bizden istedi).
    fn ask_pair(self: &Arc<Self>, id: &str, addr: &str) {
        if self.pairing.swap(true, Relaxed) {
            return;
        }
        let _ = pair_state("wait", "");
        let Ok(mut s) = reach(addr) else {
            self.pairing.store(false, Relaxed);
            // Onun güvenlik duvarı kesiyor olabilir: o bağlansın.
            if let Ok(a) = addr.parse() {
                self.say(&a, true);
            }
            std::thread::sleep(Duration::from_secs(10));
            let _ = stats::with(|c| c.execute("UPDATE pair SET state = 'cihaza ulaşılamadı; öteki cihazdan başlatmayı dene' WHERE id = ?1 AND state = 'wait'", [id]));
            return;
        };
        let r = (|| {
            let (private, public) = keypair()?;
            let n = nonce()?;
            let account = self.account().ok_or("önce giriş yap")?;
            put_open(&mut s, json!({"t": "pair", "id": self.id, "name": self.name, "tag": tag(&self.id, &account), "port": port(), "commit": hex(&sha(&[&public, &n]))}))?;
            let v = take_open(&mut s)?;
            let (them, name, theirs) = (text(&v["id"])?, text(&v["name"])?, text(&v["pub"])?);
            if them != id || v["tag"] != tag(&them, &account).as_str() {
                return Err("farklı YouTube hesabı".into());
            }
            put_open(&mut s, json!({"pub": public, "n": n}))?;
            let (key, code) = agreed(&shared(private, &theirs)?, [&self.id, &them], [&public, &theirs], &n);
            self.confirm(s, &them, &name, addr, &key, &code, ["yes d", "yes l"])
        })();
        self.pairing.store(false, Relaxed);
        if let Err(e) = r {
            let _ = pair_state(&e, "");
        }
    }

    /// Karşı taraf eşleştirmek istiyor.
    fn answer_pair(self: &Arc<Self>, s: &mut TcpStream, v: &Value) -> Res<()> {
        let account = self.account().ok_or("öteki cihazda YouTube girişi yok")?;
        let (them, name, commit) = (text(&v["id"])?, text(&v["name"])?, text(&v["commit"])?);
        if v["tag"] != tag(&them, &account).as_str() {
            return Err("farklı YouTube hesabı".into());
        }
        if !self.app_is_open() {
            return Err("öteki cihazda da Flux Music'i aç".into());
        }
        if self.pairing.swap(true, Relaxed) {
            return Err("öteki cihaz başka bir eşleştirmeyle meşgul".into());
        }
        let r = (|| {
            let (private, public) = keypair()?;
            put_open(s, json!({"id": self.id, "name": self.name, "tag": tag(&self.id, &account), "pub": public}))?;
            let v = take_open(s)?;
            let (theirs, n) = (text(&v["pub"])?, text(&v["n"])?);
            // Anahtarını bizimkini görmeden seçmişti; sonradan değiştiremez.
            if hex(&sha(&[&theirs, &n])) != commit {
                return Err("güvenlik denetimi geçmedi".into());
            }
            let port = v["port"].as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(PORT);
            let addr = SocketAddr::new(s.peer_addr().map_err(|e| e.to_string())?.ip(), port).to_string();
            let (key, code) = agreed(&shared(private, &theirs)?, [&them, &self.id], [&theirs, &public], &n);
            stats::with(|c| c.execute("INSERT OR REPLACE INTO pair VALUES (1, ?1, ?2, '', 'wait')", [&them, &name]))?;
            self.confirm(s.try_clone().map_err(|e| e.to_string())?, &them, &name, &addr, &key, &code, ["yes l", "yes d"]).inspect_err(|e| drop(pair_state(e, "")))
        })();
        self.pairing.store(false, Relaxed);
        r
    }

    /// Kodu göster; iki taraf da onaylarsa anahtarı sakla.
    fn confirm(self: &Arc<Self>, mut s: TcpStream, id: &str, name: &str, addr: &str, key: &[u8], code: &str, [mine, theirs]: [&str; 2]) -> Res<()> {
        pair_state("code", code)?;
        let _ = s.set_read_timeout(Some(CONFIRM));
        let (tx, rx) = channel();
        let mut read = s.try_clone().map_err(|e| e.to_string())?;
        std::thread::spawn(move || tx.send(take_open(&mut read)));
        let expect = hex(&mac(key, &[PROTO, theirs]));
        let end = Instant::now() + CONFIRM;
        let (mut me, mut them) = (false, false);
        while !(me && them) {
            if Instant::now() > end {
                return Err("süre doldu".into());
            }
            match rx.recv_timeout(Duration::from_millis(300)) {
                Ok(v) if v.as_ref().is_ok_and(|v| v["yes"] == expect.as_str()) => them = true,
                Ok(_) => return Err("öteki cihaz onaylamadı".into()),
                Err(RecvTimeoutError::Disconnected) if !them => return Err("bağlantı koptu".into()),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
            let state: Option<String> = stats::with(|c| c.query_row("SELECT state FROM pair WHERE id = ?1", [id], |r| r.get(0)).optional())?;
            match state.as_deref() {
                Some("yes") if !me => {
                    me = true;
                    put_open(&mut s, json!({"yes": hex(&mac(key, &[PROTO, mine]))}))?;
                }
                Some("yes" | "code") => {}
                _ => {
                    let _ = put_open(&mut s, json!({"err": "öteki cihaz onaylamadı"}));
                    return Err("vazgeçildi".into());
                }
            }
        }
        stats::with(|c| c.execute("INSERT OR REPLACE INTO peers(id, name, key, addr) VALUES (?1, ?2, ?3, ?4)", params![id, name, key, addr]))?;
        pair_state("done", "")?;
        at_login(true);
        lock(&self.dialed).remove(id);
        Ok(())
    }
}

fn newest(rows: &[Row]) -> Have {
    let mut h = Have::new();
    for r in rows {
        let m = h.entry(r.dev.clone()).or_default();
        *m = r.rev.max(*m);
    }
    h
}

/// Yazan iş parçacığı; okuyan hiç yazmaz ki iki taraf birbirini beklerken kilitlenmesin.
fn send_loop(mut w: &TcpStream, mut seal: Seal, hi: &Value, rx: Receiver<Msg>) -> Res<()> {
    let mut send = |v: &Value| seal.seal(v).and_then(|b| put(&mut w, &b));
    send(hi)?;
    let (mut have, mut cleared, mut due) = (None::<Have>, 0, None::<Instant>);
    loop {
        match rx.recv_timeout(due.map_or(PING, |d| d.saturating_duration_since(Instant::now()))) {
            Ok(Msg::Hi(h, c)) => (have, cleared) = (Some(h), c),
            Ok(Msg::Has(h)) => {
                for (d, r) in h {
                    let m = have.get_or_insert_default().entry(d).or_default();
                    *m = r.max(*m);
                }
            }
            Ok(Msg::Cleared(at)) => cleared = at.max(cleared),
            Ok(Msg::Ack) => {
                due = None;
                continue;
            }
            Ok(Msg::Reply) => send(&json!({"t": "ok"}))?,
            Ok(Msg::Push) => {}
            Err(RecvTimeoutError::Timeout) if due.is_some() => return Err("yanıt gelmedi".into()),
            Err(RecvTimeoutError::Timeout) => {
                send(&json!({"t": "ping"}))?;
                due = Some(Instant::now() + REPLY);
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        let Some(have) = &mut have else { continue };
        let mine = stats::cleared()?;
        if mine > cleared {
            cleared = mine;
            send(&json!({"t": "clear", "at": mine}))?;
            due = Some(Instant::now() + REPLY);
        }
        loop {
            let rows = stats::rows_after(have, 300)?;
            if rows.is_empty() {
                break;
            }
            send(&json!({"t": "rows", "rows": rows}))?;
            due = Some(Instant::now() + REPLY);
            for (d, r) in newest(&rows) {
                have.insert(d, r);
            }
        }
    }
}

fn reach(addr: &str) -> Res<TcpStream> {
    let a: SocketAddr = addr.parse().map_err(|_| "adres bozuk")?;
    let s = TcpStream::connect_timeout(&a, Duration::from_secs(3)).map_err(|e| e.to_string())?;
    ready(&s).map_err(|e| e.to_string())?;
    Ok(s)
}

fn ready(s: &TcpStream) -> std::io::Result<()> {
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    s.set_write_timeout(Some(REPLY))
}

fn key_of(id: &str) -> Res<Option<Vec<u8>>> {
    stats::with(|c| c.query_row("SELECT key FROM peers WHERE id = ?1", [id], |r| r.get(0)).optional())
}

fn pair_state(state: &str, code: &str) -> Res<()> {
    stats::with(|c| c.execute("UPDATE pair SET state = ?1, code = ?2", [state, code])).map(drop)
}

fn keypair() -> Res<(agreement::EphemeralPrivateKey, String)> {
    let fail = |_| "anahtar üretilemedi".to_owned();
    let k = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &SystemRandom::new()).map_err(fail)?;
    let p = hex(k.compute_public_key().map_err(fail)?.as_ref());
    Ok((k, p))
}

fn shared(mine: agreement::EphemeralPrivateKey, theirs: &str) -> Res<Vec<u8>> {
    let p = agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, unhex(theirs).ok_or("bozuk anahtar")?);
    agreement::agree_ephemeral(mine, &p, <[u8]>::to_vec).map_err(|_| "bozuk anahtar".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_derive_the_same() {
        let ((a, pa), (b, pb)) = (keypair().unwrap(), keypair().unwrap());
        let (x, y) = (shared(a, &pb).unwrap(), shared(b, &pa).unwrap());
        let (k, code) = agreed(&x, ["a", "b"], [&pa, &pb], "n");
        assert_eq!((k.clone(), code.clone()), agreed(&y, ["a", "b"], [&pa, &pb], "n"));
        assert!(code.len() == 6 && code != agreed(&y, ["a", "b"], [&pa, &pb], "m").1);
        let (mut out, mut inn) = (Seal::new(&k, "d", "1", "2"), Seal::new(&k, "d", "1", "2"));
        let (m1, m2) = (out.seal(&json!({"t": "ok"})).unwrap(), out.seal(&json!(2)).unwrap());
        assert_eq!(inn.open(m1.clone()).unwrap()["t"], "ok");
        assert!(inn.open(m1).is_err()); // tekrar
        assert!(Seal::new(&k, "l", "1", "2").open(m2).is_err()); // yanlış yön
        assert!(unhex("0g").is_none() && unhex("é").is_none());
    }

    #[test]
    fn strangers_are_kept_out() {
        assert!(is_local("192.168.1.9".parse().unwrap()) && !is_local("8.8.8.8".parse().unwrap()));
        assert_ne!(tag("a", "@ben"), tag("a", "@sen"));
        assert!(take(&mut [255, 255, 255, 255, 1].as_slice(), 4096).is_err());
        assert_eq!(short("a\nb"), "ab");
    }
}
