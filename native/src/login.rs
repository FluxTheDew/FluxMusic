//! Hesaba giriş: sitenin kendi sayfası tarayıcıda açılır, biz yalnızca oluşan oturum çerezlerini
//! okuruz. Şifre uygulamaya hiç gelmez.
//!
//! Varsayılan tarayıcı Firefox ailesindense (Firefox, Zen, LibreWolf…) orada açılır ve çerez dosyası
//! okunur. Chromium çerezleri şifreli tuttuğu için uygulamaya ait ayrı bir profille pencere açılır.

use crate::os;
use crate::store::{Res, dir, log};
use crate::yt;
use indexmap::IndexMap;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, PartialEq)]
pub enum Service {
    Youtube,
    SoundCloud,
}

struct Cookie {
    name: String,
    value: String,
    host: String,
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Service::Youtube => "YouTube",
            Service::SoundCloud => "SoundCloud",
        }
    }

    fn url(self) -> &'static str {
        match self {
            Service::Youtube => "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&passive=true&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F",
            Service::SoundCloud => "https://soundcloud.com/signin",
        }
    }

    fn hosts(self) -> &'static [&'static str] {
        match self {
            Service::Youtube => &["youtube.com", "music.youtube.com"],
            Service::SoundCloud => &["soundcloud.com"],
        }
    }

    /// Bu çerezlerle oturum açılmışsa saklanacak değer (YouTube: çerez satırı, SoundCloud: anahtar).
    fn session(self, all: &[Cookie]) -> Option<String> {
        let mut mine = all.iter().filter(|c| self.hosts().contains(&c.host.trim_start_matches('.')));
        match self {
            Service::Youtube => yt::session_cookie(&mine.map(|c| (c.name.clone(), c.value.clone())).collect::<Vec<_>>()),
            Service::SoundCloud => mine.rfind(|c| c.name == "oauth_token" && !c.value.is_empty()).map(|c| c.value.clone()),
        }
    }

    fn profile(self) -> PathBuf {
        dir().join(format!("browser-{}", self.name().to_lowercase()))
    }
}

static CANCEL: AtomicBool = AtomicBool::new(false);

pub fn cancel() {
    CANCEL.store(true, Relaxed);
}

/// Tarayıcıda giriş sayfasını aç, oturum oluşana kadar bekle. Vazgeçilirse None. Engelleyici.
pub fn run(s: Service) -> Res<Option<String>> {
    CANCEL.store(false, Relaxed);
    match browser() {
        Browser::Firefox(name) => {
            if let Some(c) = from_files(s) {
                return Ok(Some(c)); // tarayıcıda zaten girişli
            }
            os::open_url(s.url()).map_err(|e| format!("tarayıcı açılamadı: {e}"))?;
            log("SYS", format!("{} girişi: {name} tarayıcısında açıldı", s.name()));
            let end = Instant::now() + WAIT;
            while Instant::now() < end && !CANCEL.load(Relaxed) {
                std::thread::sleep(Duration::from_secs(2));
                if let Some(c) = from_files(s) {
                    return Ok(Some(c));
                }
            }
            Ok(None)
        }
        Browser::Chromium(exe) => from_window(s, &exe, false),
        Browser::None => Err("Firefox/Zen'i varsayılan yap ya da Chromium tabanlı bir tarayıcı kur".into()),
    }
}

/// Pencere açmadan tarayıcıdaki güncel oturum (çerezler tarayıcıda döndükçe bizdeki kopya eskiyor).
pub fn peek(s: Service) -> Option<String> {
    match browser() {
        Browser::Firefox(_) => from_files(s),
        Browser::Chromium(exe) if s.profile().is_dir() => from_window(s, &exe, true).ok()?,
        _ => None,
    }
}

/// Çıkışta o servisin tarayıcı profili de silinsin (oturum çerezleri gitsin).
pub fn forget(s: Service) {
    let _ = std::fs::remove_dir_all(s.profile());
}

enum Browser {
    Firefox(String),
    Chromium(PathBuf),
    None,
}

fn browser() -> Browser {
    let def = os::default_browser().to_lowercase();
    let family = ["firefox", "zen", "librewolf", "floorp", "waterfox", "mullvad", "icecat", "iceweasel"];
    let fox = family.iter().find(|f| def.contains(*f)).filter(|_| !cookie_files().is_empty());
    match (fox, os::chromium()) {
        (Some(f), _) => Browser::Firefox((*f).into()),
        (None, Some(exe)) => Browser::Chromium(exe),
        (None, None) if !cookie_files().is_empty() => Browser::Firefox("firefox".into()),
        (None, None) => Browser::None,
    }
}

// --- Firefox ailesi: cookies.sqlite ------------------------------------------------------------------

fn cookie_files() -> Vec<PathBuf> {
    let roots = os::firefox_roots();
    let profiles = roots.iter().flat_map(|r| std::fs::read_dir(r).into_iter().flatten().flatten());
    profiles.map(|p| p.path().join("cookies.sqlite")).filter(|p| p.is_file()).collect()
}

fn from_files(s: Service) -> Option<String> {
    cookie_files().iter().find_map(|f| read(f, s))
}

fn read(db: &Path, s: Service) -> Option<String> {
    // Tarayıcı dosyayı kilitli tutuyor: kopyasını oku. Kopya özel klasörde durur ve hemen silinir.
    let tmp = dir().join(format!("ck-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&tmp).ok()?;
    os::private_dir(&tmp);
    let found = (|| {
        let copy = tmp.join("c.sqlite");
        std::fs::copy(db, &copy).ok()?;
        let _ = std::fs::copy(db.with_extension("sqlite-wal"), tmp.join("c.sqlite-wal"));
        session(&Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_WRITE).ok()?, s).ok()?
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    found
}

/// Her kapsayıcı (container) ayrı oturumdur; giriş yapılmış ilki. Gizli pencereler alınmaz.
fn session(c: &Connection, s: Service) -> rusqlite::Result<Option<String>> {
    let mut st = c.prepare(
        "SELECT name, value, host, originAttributes FROM moz_cookies WHERE ltrim(host, '.') IN (?1, ?2)
         AND originAttributes NOT LIKE '%privateBrowsingId%' ORDER BY lastAccessed",
    )?;
    let hosts = s.hosts();
    let mut groups: IndexMap<String, Vec<Cookie>> = IndexMap::new();
    let rows = st.query_map([hosts[0], hosts.last().unwrap_or(&"")], |r| {
        Ok((r.get::<_, String>(3)?, Cookie { name: r.get(0)?, value: r.get(1)?, host: r.get(2)? }))
    })?;
    for (group, cookie) in rows.flatten() {
        groups.entry(group).or_default().push(cookie);
    }
    Ok(groups.values().find_map(|g| s.session(g)))
}

// --- Chromium ailesi: ayrı pencere ------------------------------------------------------------------------

/// Chromium'u uygulamanın kendi profiliyle aç, çerezleri DevTools borusundan sor.
fn from_window(s: Service, exe: &Path, hidden: bool) -> Res<Option<String>> {
    let mut cmd = os::command(&exe.to_string_lossy());
    cmd.arg(format!("--user-data-dir={}", s.profile().display()))
        .args(["--no-first-run", "--no-default-browser-check", "--disable-features=Translate"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if hidden {
        cmd.args(["--headless=new", s.url()]);
    } else {
        cmd.args(["--window-size=520,760", &format!("--app={}", s.url())]);
    }
    let (mut child, mut tx, rx) = os::spawn_devtools(&mut cmd).map_err(|e| format!("tarayıcı açılamadı: {e}"))?;
    let mut rx = BufReader::new(rx);
    if !hidden {
        log("SYS", format!("{} girişi: {} penceresi açıldı", s.name(), exe.display()));
    }
    let mut ask = |id: i64, method: &str| -> Option<Value> {
        tx.write_all(format!("{}\0", json!({"id": id, "method": method})).as_bytes()).ok()?;
        loop {
            let mut b = vec![];
            if rx.read_until(0, &mut b).ok()? == 0 {
                return None; // pencere kapatıldı
            }
            b.pop();
            let v: Value = serde_json::from_slice(&b).ok()?;
            if v["id"] == id {
                return Some(v);
            }
        }
    };
    let end = Instant::now() + if hidden { Duration::from_secs(15) } else { WAIT };
    let mut found = None;
    let mut id = 0;
    if hidden {
        std::thread::sleep(Duration::from_secs(6)); // sayfa yüklensin, Google çerezleri döndürsün
    }
    while found.is_none() && Instant::now() < end && (hidden || !CANCEL.load(Relaxed)) {
        std::thread::sleep(Duration::from_millis(1200));
        id += 1;
        let Some(r) = ask(id, "Storage.getCookies") else { break };
        let f = |c: &Value, k: &str| c[k].as_str().unwrap_or("").to_owned();
        let all: Vec<Cookie> = r["result"]["cookies"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| Cookie { name: f(c, "name"), value: f(c, "value"), host: f(c, "domain") })
            .collect();
        found = s.session(&all);
    }
    ask(id + 1, "Browser.close");
    for _ in 0..30 {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_logged_in_container_and_ignores_private_and_other_sites() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE moz_cookies(name, value, host, originAttributes, lastAccessed);
             INSERT INTO moz_cookies VALUES ('PREF','p','.youtube.com','',1), ('SAPISID','baska','.google.com','',1), ('SID','baska','.google.com','',1),
               ('SAPISID','gizli','.youtube.com','^privateBrowsingId=1',1), ('SID','gizli','.youtube.com','^privateBrowsingId=1',1),
               ('oauth_token','sahte','.kotu-soundcloud.com','',1);",
        )
        .unwrap();
        assert_eq!(session(&c, Service::Youtube).unwrap(), None);
        assert_eq!(session(&c, Service::SoundCloud).unwrap(), None);
        c.execute_batch(
            "INSERT INTO moz_cookies VALUES ('SAPISID','a','.youtube.com','^userContextId=2',1), ('SID','b','.youtube.com','^userContextId=2',2),
               ('oauth_token','t','.soundcloud.com','',1);",
        )
        .unwrap();
        assert_eq!(session(&c, Service::Youtube).unwrap().unwrap(), "SAPISID=a; SID=b");
        assert_eq!(session(&c, Service::SoundCloud).unwrap().unwrap(), "t");
    }
}
