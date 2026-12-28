//! Discord'da "dinliyor" durumu: Discord istemcisinin yerel IPC soketine çalan şarkıyı yazar.
//! Ne gösterileceği ayarlardan seçilir (discord* anahtarları).

use crate::os;
use crate::player::{self, Snapshot};
use crate::sc;
use crate::store::{Res, Song, lock, log, now_ms, pref, pref_on, song};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Mutex;
use std::time::Duration;

/// Discord geliştirici portalındaki "Flux Music" uygulaması.
const APP_ID: &str = "1580670742280798345";
const ICON: &str = "https://raw.githubusercontent.com/FluxTheDew/FluxMusic/main/native/icons/256.png";

static STATUS: Mutex<&str> = Mutex::new("—");

/// Ayarlardaki rozet: KAPALI | DISCORD YOK | BAĞLI
pub fn status() -> &'static str {
    *lock(&STATUS)
}

#[derive(Default)]
struct Rpc {
    conn: Option<os::Pipe>,
    key: String,
    sent: i64,
    playing: i64,
    next_try: i64,
    links: HashMap<String, String>,
}

pub fn start() {
    std::thread::spawn(|| {
        let mut r = Rpc::default();
        loop {
            if r.tick().is_err() {
                r.close();
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

impl Rpc {
    fn close(&mut self) {
        self.conn = None;
        self.key.clear();
    }

    fn tick(&mut self) -> Res<()> {
        let on = pref_on("discord");
        *lock(&STATUS) = match (on, &self.conn) {
            (false, _) => "KAPALI",
            (_, Some(_)) => "BAĞLI",
            _ => "DISCORD YOK",
        };
        if !on {
            if self.conn.is_some() {
                self.set(Value::Null)?;
                self.close();
            }
            return Ok(());
        }
        // Şarkı arası: kullanıcı durdurmadıysa sıradaki yüklenene kadar eski durum kalsın (en çok 20 sn).
        let s = player::snapshot();
        if s.playing {
            self.playing = now_ms();
        } else if s.want && now_ms() - self.playing < 20_000 {
            return Ok(());
        }
        let cur = s.current().and_then(|i| song(i));
        let url = cur.as_ref().map(|c| self.link(c)).unwrap_or_default();
        let act = cur.map_or(Value::Null, |c| activity(&s, &c, &url, now_ms(), &|k| pref(k)));
        // İleri sarınca da yenile (3 sn'den fazla kayma); Discord sınırı 20 sn'de 5 güncelleme.
        let mut key = act.clone();
        let start = act["timestamps"]["start"].as_i64().unwrap_or(0) / 3000;
        if let Some(o) = key.as_object_mut() {
            o.remove("timestamps");
        }
        let key = format!("{key}|{start}");
        if key == self.key && now_ms() - self.sent < 15 * 60_000 {
            return Ok(());
        }
        if self.conn.is_none() {
            if now_ms() < self.next_try {
                return Ok(());
            }
            if !self.connect() {
                self.next_try = now_ms() + 15_000;
                return Ok(());
            }
        }
        self.set(act)?;
        (self.key, self.sent) = (key, now_ms());
        Ok(())
    }

    /// Yalnız düğme gösterilecekse; SoundCloud adresi bir kez sorulur.
    fn link(&mut self, s: &Song) -> String {
        match s.video_id() {
            _ if !pref_on("discordButton") => String::new(),
            Some(v) => format!("https://music.youtube.com/watch?v={v}"),
            None if s.is_sc() => {
                let get = || sc::track(&s.id).map(|t| t.url).unwrap_or_default();
                self.links.entry(s.id.clone()).or_insert_with(get).clone()
            }
            None => String::new(),
        }
    }

    fn set(&mut self, activity: Value) -> Res<()> {
        let args = json!({"pid": std::process::id(), "activity": activity});
        self.send(1, &json!({"cmd": "SET_ACTIVITY", "nonce": now_ms().to_string(), "args": args}))?;
        self.read().map(drop)
    }

    fn connect(&mut self) -> bool {
        let id = Some(pref("discordAppId").trim().to_owned()).filter(|i| !i.is_empty()).unwrap_or_else(|| APP_ID.into());
        for path in os::discord_pipes() {
            let Ok(c) = os::connect(&path, Some(Duration::from_secs(10))) else { continue };
            self.conn = Some(c);
            match self.send(0, &json!({"v": 1, "client_id": id})).and_then(|()| self.read()) {
                Ok(m) if m["evt"] == "READY" => {
                    log("SYS", "Discord'a bağlanıldı");
                    *lock(&STATUS) = "BAĞLI";
                    return true;
                }
                Ok(m) => log("ERR", format!("Discord: {}", m["data"]["message"].as_str().or(m["message"].as_str()).unwrap_or("reddetti"))),
                Err(_) => {}
            }
            self.close();
        }
        false
    }

    /// Çerçeve: [işlem:i32 LE][boy:i32 LE][JSON]
    fn send(&mut self, op: i32, body: &Value) -> Res<()> {
        let body = body.to_string();
        let mut f = op.to_le_bytes().to_vec();
        f.extend((body.len() as i32).to_le_bytes());
        f.extend(body.as_bytes());
        self.conn.as_mut().ok_or("bağlı değil")?.write_all(&f).map_err(|e| e.to_string())
    }

    fn read(&mut self) -> Res<Value> {
        let c = self.conn.as_mut().ok_or("bağlı değil")?;
        let mut h = [0u8; 8];
        c.read_exact(&mut h).map_err(|e| e.to_string())?;
        let len = i32::from_le_bytes([h[4], h[5], h[6], h[7]]);
        if !(0..=1 << 20).contains(&len) {
            return Err("Discord: bozuk yanıt".into());
        }
        let mut b = vec![0; len as usize];
        c.read_exact(&mut b).map_err(|e| e.to_string())?;
        serde_json::from_slice(&b).map_err(|e| e.to_string())
    }
}

/// Gösterilecek etkinlik; göstermeyecekse Null (durum temizlenir).
fn activity(s: &Snapshot, cur: &Song, url: &str, now: i64, pref: &dyn Fn(&str) -> String) -> Value {
    let on = |k: &str| pref(k) == "true";
    if !s.playing && !on("discordPaused") {
        return Value::Null;
    }
    let title = Some(cur.title.trim()).filter(|t| !t.is_empty() && on("discordTitle"));
    let artist = Some(cur.artist.trim()).filter(|t| !t.is_empty() && on("discordArtist"));
    // Discord en az 2, en çok 128 karakter kabul ediyor.
    let fit = |t: &str| -> String { format!("{t:<2}").chars().take(128).collect() };
    let details = title.or(artist).unwrap_or("Müzik dinliyor");
    let state = match (title, artist) {
        (Some(_), Some(a)) => Some(a),
        _ if !s.playing => Some("Duraklatıldı"),
        _ => None,
    };
    // Üye listesinde görünen satır. 0: uygulama adı, 1: state, 2: details.
    let line = match pref("discordStatus").as_str() {
        "title" if title.is_some() => 2,
        "artist" if artist.is_some() => if title.is_some() { 1 } else { 2 },
        _ => 0,
    };
    let mut a = json!({"type": 2, "details": fit(details), "status_display_type": line});
    if let Some(st) = state {
        a["state"] = fit(st).into();
    }
    if s.playing {
        let start = now - s.pos;
        a["timestamps"] = json!({"start": start});
        if s.dur > s.pos {
            a["timestamps"]["end"] = (start + s.dur).into();
        }
    }
    a["assets"] = if on("discordCover") && cur.thumb.starts_with("https://") {
        let small = if s.playing { "Flux Music" } else { "Duraklatıldı" };
        let mut v = json!({"large_image": cur.thumb, "small_image": ICON, "small_text": small});
        if let Some(t) = title {
            v["large_text"] = fit(t).into();
        }
        v
    } else {
        json!({"large_image": ICON, "large_text": "Flux Music"})
    };
    if title.is_some() && url.starts_with("https://") {
        let label = if cur.is_sc() { "SoundCloud'da dinle" } else { "YouTube Music'te dinle" };
        a["buttons"] = json!([{"label": label, "url": url}]);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_follows_settings() {
        let s = Snapshot { playing: true, pos: 1000, dur: 5000, ..Default::default() };
        let c = Song { id: "sc:1".into(), title: "A".into(), artist: "Biri".into(), thumb: "https://x/y.jpg".into(), ..Default::default() };
        let all = |k: &str| if k == "discordStatus" { "artist".into() } else { "true".to_owned() };
        let a = activity(&s, &c, "https://soundcloud.com/x", 10_000, &all);
        assert_eq!((a["details"].as_str(), a["state"].as_str(), a["status_display_type"].as_i64()), (Some("A "), Some("Biri"), Some(1)));
        assert_eq!((a["timestamps"]["start"].as_i64(), a["timestamps"]["end"].as_i64()), (Some(9000), Some(14_000)));
        assert_eq!(a["buttons"][0]["label"], "SoundCloud'da dinle");
        // Ad kapalıyken adı ele veren bağlantı da görünmemeli.
        let hidden = |k: &str| if matches!(k, "discordTitle" | "discordCover" | "discordPaused") { "false".into() } else { all(k) };
        let a = activity(&s, &c, "https://soundcloud.com/x", 10_000, &hidden);
        assert_eq!((a["details"].as_str(), a["status_display_type"].as_i64(), a.get("buttons")), (Some("Biri"), Some(2), None));
        assert_eq!(a["assets"]["large_image"], ICON);
        assert!(!a.to_string().contains("\"A"));
        assert!(activity(&Snapshot::default(), &c, "", 0, &hidden).is_null());
    }
}
