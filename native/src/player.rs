//! Çalar: sıra mantığı burada, sesi ayrı bir mpv süreci çalar (JSON IPC). Her şey tek "player"
//! iş parçacığında döner; dışarıdan yalnız [`post`] ile dokunulur, durum [`snapshot`]'tan okunur.

use crate::os;
use crate::store::{self, Res, Song, dir, lock, log, now_ms, pref, pref_on, song};
use crate::suggest::Suggest;
use crate::{sc, yt};
use serde_json::{Value, json};
use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    Loading,
    Ready,
    Ended,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Repeat {
    #[default]
    Off,
    One,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Add {
    Now,
    Next,
    End,
}

/// Arayüzün okuduğu durum.
#[derive(Clone, Default)]
pub struct Snapshot {
    pub state: State,
    pub playing: bool,
    pub want: bool,
    pub ids: Arc<Vec<String>>,
    pub index: usize,
    pub pos: i64,
    /// `pos` ne zaman öğrenildi.
    pub at: Option<Instant>,
    pub dur: i64,
    /// Şarkı yerine çalınan videosu (YouTube kimliği).
    pub video: Option<String>,
    pub repeat: Repeat,
    pub volume: i64,
    pub suggest: Arc<crate::suggest::View>,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn current(&self) -> Option<&String> {
        self.ids.get(self.index)
    }

    /// Şu anki konum (ms): mpv'nin iki bildirimi arasını da sayar.
    pub fn clock(&self) -> i64 {
        // Bildirim kesildiyse ses de bekliyordur.
        let gone = self.at.filter(|_| self.playing).map_or(0, |t| t.elapsed().as_millis().min(500) as i64);
        self.pos + gone
    }
}

type Job = Box<dyn FnOnce(&mut Player) + Send>;
static TX: OnceLock<Sender<Job>> = OnceLock::new();
static SNAP: OnceLock<Mutex<Snapshot>> = OnceLock::new();

pub fn post(f: impl FnOnce(&mut Player) + Send + 'static) {
    if let Some(tx) = TX.get() {
        let _ = tx.send(Box::new(f));
    }
}

/// Oynatıcı olmadan çalan bir şey varmış gibi göster.
#[cfg(all(test, target_os = "linux"))]
pub fn pretend(s: Snapshot) {
    *lock(SNAP.get_or_init(Mutex::default)) = s;
}

pub fn snapshot() -> Snapshot {
    SNAP.get().map(|s| lock(s).clone()).unwrap_or_default()
}

pub struct Player {
    pub items: Vec<String>,
    pub index: usize,
    want: bool,
    state: State,
    repeat: Repeat,
    volume: i64,
    /// "Sonra çal" ile arka arkaya eklenenler kendi sırasında kalsın.
    next_adds: usize,
    /// Her yeni şarkıda artar; geç gelen eski çözümler yok sayılır.
    token: u64,
    seek_on_load: i64,
    errors: usize,
    retried: HashMap<String, u32>,
    /// mpv listesine önceden eklenmiş sıradaki şarkı; bitince mpv ona kesintisiz geçer.
    preloaded: Option<String>,
    preload_busy: bool,
    preload_after: i64,
    paused: bool,
    pos: i64,
    pos_at: Option<Instant>,
    dur: i64,
    /// Çalan şarkının yerine bu video çalıyor; şarkı değişince düşer.
    video: Option<String>,
    error: Option<String>,
    pub suggest: Suggest,
    meter: crate::stats::Meter,
    mpv: Option<os::Pipe>,
    child: Option<Child>,
    #[cfg(test)]
    sent: Vec<String>,
}

// --- başlat, döngü ----------------------------------------------------------------------------------

pub fn start() -> Res<()> {
    let (tx, rx) = channel::<Job>();
    let _ = TX.set(tx);
    let _ = SNAP.set(Mutex::default());
    let (ok_tx, ok_rx) = channel();
    let run = move || {
        let mut p = Player::new(pref("volume").parse().unwrap_or(100));
        let started = p.launch();
        let failed = started.is_err();
        let _ = ok_tx.send(started);
        if !failed {
            p.restore();
            p.run(rx);
        }
    };
    std::thread::Builder::new().name("player".into()).spawn(run).map_err(|e| e.to_string())?;
    ok_rx.recv().map_err(|e| e.to_string())?
}

/// Sırayı kaydet, mpv'yi kapat. Uygulama kapanırken çağrılır.
pub fn stop() {
    let (tx, rx) = channel();
    post(move |p| {
        p.save();
        p.meter.finish();
        store::PREFS.set("volume", &p.volume.to_string());
        p.send(json!(["quit"]));
        if let Some(mut c) = p.child.take() {
            let end = Instant::now() + Duration::from_secs(1);
            while matches!(c.try_wait(), Ok(None)) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(Duration::from_secs(3));
}

impl Player {
    pub fn new(volume: i64) -> Self {
        Player {
            items: vec![],
            index: 0,
            want: false,
            state: State::Idle,
            repeat: Repeat::Off,
            volume,
            next_adds: 0,
            token: 0,
            seek_on_load: 0,
            errors: 0,
            retried: HashMap::new(),
            preloaded: None,
            preload_busy: false,
            preload_after: 0,
            paused: true,
            pos: 0,
            pos_at: None,
            dur: 0,
            video: None,
            error: None,
            suggest: Suggest::default(),
            meter: Default::default(),
            mpv: None,
            child: None,
            #[cfg(test)]
            sent: vec![],
        }
    }

    fn launch(&mut self) -> Res<()> {
        let sock = os::mpv_pipe();
        let mut cmd = os::command("mpv");
        cmd.args(["--idle=yes", "--no-video", "--no-terminal", "--ytdl=no", "--no-config", "--prefetch-playlist=yes"])
            // Kendi ekran betikleri işimize yaramaz, bellek tutmasın.
            .args(["--osc=no", "--load-stats-overlay=no", "--load-auto-profiles=no", "--load-scripts=no"])
            .args(["--demuxer-max-bytes=8MiB", "--demuxer-max-back-bytes=2MiB", "--volume-max=130"])
            .arg(format!("--user-agent={}", yt::CLIENTS[0].ua))
            .arg(format!("--input-ipc-server={}", sock.display()))
            // Ek ayarlar: ör. ses kartı olmayan test makinesinde FLUX_MPV_ARGS=--ao=null
            .args(std::env::var("FLUX_MPV_ARGS").unwrap_or_default().split_whitespace())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if cfg!(windows) {
            cmd.arg("--media-controls=no"); // medya tuşları bizde
        }
        // Uygulama çökerse mpv sahipsiz kalıp çalmaya devam etmesin.
        let mut child = os::spawn_tied(&mut cmd).map_err(|e| format!("mpv açılamadı (kurulu mu?): {e}"))?;
        let end = Instant::now() + Duration::from_secs(10);
        let conn = loop {
            if let Ok(c) = os::connect(&sock, None) {
                break c;
            }
            if let Ok(Some(st)) = child.try_wait() {
                return Err(format!("mpv açılır açılmaz kapandı ({st})"));
            }
            if Instant::now() > end {
                let _ = child.kill();
                return Err("mpv yanıt vermiyor".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        #[cfg(unix)]
        let _ = std::fs::remove_file(&sock); // bağlandık; dosyası artık gerekmez
        let read = conn.try_clone().map_err(|e| e.to_string())?;
        std::thread::spawn(move || {
            for line in BufReader::new(read).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    post(move |p| p.on_mpv(&v));
                }
            }
            post(|p| p.on_mpv_gone());
        });
        self.mpv = Some(conn);
        self.child = Some(child);
        for (i, name) in ["pause", "time-pos", "duration"].iter().enumerate() {
            self.send(json!(["observe_property", i + 1, name]));
        }
        self.send(json!(["set_property", "volume", self.volume]));
        Ok(())
    }

    fn run(&mut self, rx: Receiver<Job>) {
        let mut media = Media::default();
        let (mut last_tick, mut last_save) = (Instant::now(), Instant::now());
        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(job) => job(self),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            while let Ok(job) = rx.try_recv() {
                job(self);
            }
            self.count();
            if last_tick.elapsed() > Duration::from_secs(1) {
                last_tick = Instant::now();
                self.learn_duration();
                if self.is_playing() && self.dur > 0 && self.dur - self.pos <= 30_000 {
                    self.near_end();
                    self.preload();
                }
            }
            if last_save.elapsed() > Duration::from_secs(10) && self.is_playing() {
                last_save = Instant::now();
                self.save();
            }
            let snap = self.snapshot();
            media.update(&snap);
            if let Some(s) = SNAP.get() {
                *lock(s) = snap;
            }
        }
    }

    /// Duyulan süreyi istatistiklere yaz. Konum ilerlemiyorsa (bağlantı bekleniyor) ses de yoktur.
    fn count(&mut self) {
        let heard = self.is_playing() && self.pos_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1));
        self.meter.tick(self.items.get(self.index).map(String::as_str), self.token, heard, self.pos, self.dur);
    }

    /// Raflardan gelen şarkıların süresi bilinmiyor; mpv söyleyince kitaplığa yazılır.
    fn learn_duration(&self) {
        if !self.is_playing() || self.dur < 1000 || self.pos < 1000 {
            return;
        }
        let Some(id) = self.current() else { return };
        if self.video.is_none() && song(id).is_some_and(|s| s.secs == 0) {
            store::edit(|l| l.songs.get_mut(id).map(|s| s.secs = self.dur / 1000));
        }
    }

    fn snapshot(&self) -> Snapshot {
        let old = snapshot();
        Snapshot {
            state: self.state,
            playing: self.is_playing(),
            want: self.want,
            // Sıra değişmediyse aynı Arc: arayüz karşılaştırması ucuz kalsın.
            ids: if *old.ids == self.items { old.ids } else { Arc::new(self.items.clone()) },
            index: self.index,
            pos: self.pos.max(0),
            at: self.pos_at,
            dur: self.dur,
            video: self.video.clone(),
            repeat: self.repeat,
            volume: self.volume,
            suggest: self.suggest.view.clone(),
            error: self.error.clone(),
        }
    }

    // --- mpv ---------------------------------------------------------------------------------------------

    fn send(&mut self, cmd: Value) {
        #[cfg(test)]
        self.sent.push(cmd[0].as_str().unwrap_or("").into());
        if let Some(m) = &mut self.mpv
            && let Err(e) = writeln!(m, "{}", json!({"command": cmd})) {
                log("ERR", format!("mpv'ye yazılamadı: {e}"));
            }
    }

    fn on_mpv(&mut self, v: &Value) {
        let ms = |v: &Value| v["data"].as_f64().map(|s| (s * 1000.0) as i64);
        match v["event"].as_str() {
            Some("property-change") => match v["name"].as_str() {
                Some("pause") => self.paused = v["data"] == true,
                Some("time-pos") => {
                    self.pos = ms(v).unwrap_or(self.pos);
                    self.pos_at = Some(Instant::now());
                }
                Some("duration") => self.dur = ms(v).unwrap_or(self.dur),
                _ => {}
            },
            Some("file-loaded") => self.on_loaded(),
            Some("end-file") => match v["reason"].as_str() {
                Some("eof") => self.on_ended(),
                Some("error") => self.on_error(v["file_error"].as_str().unwrap_or("çalınamadı").into()),
                _ => {} // "stop": yeni şarkı yüklenince öncekinin bitişi
            },
            _ => {}
        }
    }

    /// mpv çöktü ya da kapatıldı: yeniden aç, kaldığı yerden (duraklatılmış) devam edilebilsin.
    fn on_mpv_gone(&mut self) {
        let Some(mut c) = self.child.take() else { return }; // kapanıyoruz
        let _ = c.wait();
        self.mpv = None;
        self.state = State::Idle;
        self.want = false;
        self.preloaded = None;
        self.token += 1;
        self.error = Some("mpv kapandı, yeniden açıldı".into());
        if let Err(e) = self.launch() {
            self.error = Some(e.clone());
            log("ERR", e);
        }
    }

    // --- çalma ---------------------------------------------------------------------------------------------

    fn is_playing(&self) -> bool {
        self.state == State::Ready && self.want && !self.paused
    }

    pub fn current(&self) -> Option<&String> {
        self.items.get(self.index)
    }

    pub fn has_next(&self) -> bool {
        self.index + 1 < self.items.len()
    }

    fn load(&mut self, i: usize, start: i64) {
        self.load_as(i, start, None);
    }

    /// Çalan şarkıyı videosuyla (ya da yine şarkı olarak) `at` ms'den sürdür.
    pub fn set_video(&mut self, video: Option<String>, at: i64) {
        self.load_as(self.index, at, video);
    }

    fn load_as(&mut self, i: usize, start: i64, video: Option<String>) {
        let Some(id) = self.items.get(i).cloned() else { return };
        self.enter(i);
        self.video.clone_from(&video);
        self.pos = start;
        self.seek_on_load = start;
        self.dur = song(&id).map_or(0, |s| s.secs * 1000);
        let tok = self.token;
        std::thread::spawn(move || {
            let url = match video {
                Some(v) => yt::audio(&v).map(|a| a.url),
                None => resolve(&id),
            };
            post(move |p| {
                if tok != p.token {
                    return;
                }
                match url {
                    Ok(u) => {
                        p.send(json!(["set_property", "pause", !p.want]));
                        p.send(json!(["loadfile", u, "replace"]));
                    }
                    Err(e) => p.on_error(e),
                }
            });
        });
    }

    /// i. şarkı artık çalan şarkı.
    fn enter(&mut self, i: usize) {
        self.index = i;
        self.next_adds = 0;
        self.state = State::Loading;
        self.preloaded = None;
        self.video = None;
        self.token += 1;
        self.error = None;
        self.save();
        self.queue_changed();
    }

    fn next_index(&self) -> Option<usize> {
        match self.repeat {
            Repeat::One if !self.items.is_empty() => Some(self.index),
            _ if self.has_next() => Some(self.index + 1),
            Repeat::All if !self.items.is_empty() => Some(0),
            _ => None,
        }
    }

    fn next_id(&self) -> Option<&String> {
        self.items.get(self.next_index()?)
    }

    /// Son 30 saniyede sıradakini çöz ve mpv'ye ekle. Olmazsa 8 sn sonra yeniden denenir.
    fn preload(&mut self) {
        if self.preload_busy || self.preloaded.is_some() || now_ms() < self.preload_after {
            return;
        }
        let Some(id) = self.next_id().cloned() else { return };
        let tok = self.token;
        self.preload_busy = true;
        std::thread::spawn(move || {
            let url = resolve(&id);
            post(move |p| {
                p.preload_busy = false;
                if tok != p.token || p.next_id() != Some(&id) {
                    return;
                }
                match url {
                    Ok(u) => {
                        p.send(json!(["loadfile", u, "append-play"]));
                        p.preloaded = Some(id);
                    }
                    Err(_) => p.preload_after = now_ms() + 8_000,
                }
            });
        });
    }

    /// Sıra ya da tekrar değişti: önceden yüklenen artık sıradaki değilse mpv listesinden at.
    fn check_preload(&mut self) {
        if self.preloaded.is_some() && self.next_id() != self.preloaded.as_ref() {
            self.send(json!(["playlist-clear"]));
            self.preloaded = None;
        }
    }

    fn on_loaded(&mut self) {
        if self.seek_on_load > 0 {
            self.send(json!(["seek", self.seek_on_load as f64 / 1000.0, "absolute"]));
            self.seek_on_load = 0;
        }
        self.state = State::Ready;
        self.errors = 0;
        self.retried.clear();
        if let Some(id) = self.current().cloned() {
            store::mark_played(&id);
        }
    }

    fn on_ended(&mut self) {
        match self.next_index() {
            None => {
                self.state = State::Ended;
                self.queue_changed();
            }
            // mpv zaten geçti
            Some(i) if self.preloaded.as_ref() == Some(&self.items[i]) => {
                self.enter(i);
                self.pos = 0;
                self.seek_on_load = 0;
            }
            Some(i) => self.load(i, 0),
        }
    }

    fn on_error(&mut self, msg: String) {
        let Some(id) = self.current().cloned() else { return };
        let s = song(&id).unwrap_or_default();
        log("ERR", format!("{}: {msg}", s.title));
        self.error = Some(format!("{}: {msg}", s.title));
        if !self.want {
            self.state = State::Idle;
            return;
        }
        // Geçici ağ hatası ya da süresi dolmuş adres: atlamadan önce taze adresle iki kez dene.
        let tries = self.retried.entry(id.clone()).or_default();
        *tries += 1;
        if s.remote() && *tries <= 2 && (self.video.is_some() || !s.offline()) && store::online() {
            if let Some(v) = self.video.as_deref().or(s.video_id()) {
                yt::forget(v);
            }
            self.state = State::Loading;
            let wait = Duration::from_secs(if *tries == 1 { 0 } else { 3 });
            let tok = self.token;
            std::thread::spawn(move || {
                std::thread::sleep(wait);
                post(move |p| {
                    if tok == p.token {
                        p.load_as(p.index, p.pos, p.video.clone());
                    }
                });
            });
            return;
        }
        self.retried.remove(&id);
        // Video çalınamadıysa şarkının kendisi sürsün.
        if self.video.is_some() {
            return self.load(self.index, self.pos);
        }
        self.errors += 1;
        if self.errors < self.items.len() && self.has_next() && pref_on("skipOffline") {
            self.load(self.index + 1, 0);
        } else {
            self.errors = 0;
            self.state = State::Idle;
            self.want = false;
        }
    }

    // --- kontroller ---------------------------------------------------------------------------------------------

    pub fn play(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.want = true;
        match self.state {
            State::Idle => self.load_as(self.index, self.pos, self.video.clone()),
            State::Ended => self.load_as(self.index, 0, self.video.clone()),
            _ => self.send(json!(["set_property", "pause", false])),
        }
    }

    pub fn pause(&mut self) {
        self.want = false;
        self.send(json!(["set_property", "pause", true]));
    }

    pub fn toggle(&mut self) {
        if self.want && self.state != State::Ended { self.pause() } else { self.play() }
    }

    pub fn next(&mut self) {
        if self.has_next() {
            self.jump(self.index + 1);
        } else if self.repeat == Repeat::All {
            self.jump(0);
        } else if pref_on("radio") && !self.items.is_empty() {
            self.suggest_next(true);
        }
    }

    pub fn prev(&mut self) {
        if self.pos > 3000 || self.index == 0 { self.seek(0) } else { self.jump(self.index - 1) }
    }

    pub fn seek(&mut self, ms: i64) {
        self.pos = ms.clamp(0, self.dur.max(0));
        if self.state == State::Ready {
            self.send(json!(["seek", self.pos as f64 / 1000.0, "absolute"]));
        } else {
            self.seek_on_load = self.pos;
        }
    }

    pub fn jump(&mut self, i: usize) {
        if i < self.items.len() {
            self.want = true;
            self.load(i, 0);
        }
    }

    pub fn set_volume(&mut self, v: i64) {
        self.volume = v.clamp(0, 130);
        self.send(json!(["set_property", "volume", self.volume]));
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        self.check_preload();
        self.save();
        self.queue_changed();
    }

    /// Sırayı bunlarla değiştir ve `start`tan çal.
    pub fn replace(&mut self, ids: Vec<String>, start: usize) {
        if ids.is_empty() {
            return;
        }
        self.items = ids;
        self.changed();
        self.jump(start.min(self.items.len() - 1));
    }

    pub fn enqueue(&mut self, ids: Vec<String>, mode: Add) {
        if ids.is_empty() {
            return;
        }
        let n = ids.len();
        let empty = self.items.is_empty();
        let at = match mode {
            _ if empty => 0,
            Add::Now => self.index + 1,
            Add::Next => (self.index + 1 + self.next_adds).min(self.items.len()),
            Add::End => self.items.len(),
        };
        self.items.splice(at..at, ids);
        if empty {
            self.index = 0;
        }
        if mode == Add::Next {
            self.next_adds += if empty { n - 1 } else { n };
        }
        self.changed();
        if mode == Add::Now {
            self.jump(at);
        }
    }

    pub fn move_item(&mut self, from: usize, to: usize) {
        if from >= self.items.len() || to >= self.items.len() {
            return;
        }
        let id = self.items.remove(from);
        self.items.insert(to, id);
        self.index = match self.index {
            i if i == from => to,
            i if from < i && to >= i => i - 1,
            i if from > i && to <= i => i + 1,
            i => i,
        };
        self.changed();
    }

    pub fn remove(&mut self, i: usize) {
        if i >= self.items.len() {
            return;
        }
        self.items.remove(i);
        if self.items.is_empty() {
            return self.clear();
        }
        let current = i == self.index;
        if i < self.index || self.index == self.items.len() {
            self.index -= 1;
        }
        self.changed();
        if current {
            self.load(self.index, 0);
        }
    }

    pub fn clear_upcoming(&mut self) {
        if self.has_next() {
            self.items.truncate(self.index + 1);
            self.changed();
        }
    }

    pub fn clear(&mut self) {
        self.token += 1;
        self.send(json!(["stop"]));
        self.preloaded = None;
        self.video = None;
        self.items.clear();
        (self.index, self.pos, self.dur) = (0, 0, 0);
        self.state = State::Idle;
        self.want = false;
        self.changed();
    }

    pub fn shuffle_upcoming(&mut self) {
        if self.has_next() {
            shuffle(&mut self.items[self.index + 1..]);
            self.changed();
        }
    }

    // --- öneriler ------------------------------------------------------------------------------------------------

    pub fn ended(&self) -> bool {
        self.state == State::Ended
    }

    pub fn radio_on(&self) -> bool {
        pref_on("radio") && self.repeat == Repeat::Off
    }

    /// Sıranın son şarkısı bitmek üzere: önceden yüklenebilsin diye öneriden bir tane ekle.
    fn near_end(&mut self) {
        if self.radio_on() && !self.has_next() {
            self.suggest_next(false);
        }
    }

    // --- kayıt --------------------------------------------------------------------------------------------------------

    pub fn changed(&mut self) {
        self.check_preload();
        self.save();
        self.queue_changed();
    }

    fn save(&self) {
        if cfg!(test) {
            return;
        }
        let repeat = match self.repeat {
            Repeat::Off => 0,
            Repeat::One => 1,
            Repeat::All => 2,
        };
        let o = json!({"ids": self.items, "index": self.index, "pos": self.pos.max(0), "repeat": repeat, "volume": self.volume});
        if let Err(e) = store::write_atomic(&dir().join("queue.json"), o.to_string().as_bytes()) {
            log("ERR", format!("sıra kaydedilemedi: {e}"));
        }
    }

    fn restore(&mut self) {
        let Some(o) = std::fs::read(dir().join("queue.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
        let ids: Vec<String> = o["ids"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(Into::into)).collect();
        let index = o["index"].as_u64().unwrap_or(0) as usize;
        let l = store::lib();
        let known = |id: &String| l.songs.get(id).is_some_and(Song::playable);
        self.index = ids.iter().take(index).filter(|i| known(i)).count();
        let same = ids.get(index).is_some_and(known);
        self.items = ids.into_iter().filter(known).collect();
        self.index = self.index.min(self.items.len().saturating_sub(1));
        self.pos = if same { o["pos"].as_i64().unwrap_or(0) } else { 0 };
        self.dur = self.current().and_then(|i| l.songs.get(i)).map_or(0, |s| s.secs * 1000);
        self.repeat = match o["repeat"].as_i64() {
            Some(1) => Repeat::One,
            Some(2) => Repeat::All,
            _ => Repeat::Off,
        };
        drop(l);
        self.queue_changed();
    }
}

fn resolve(id: &str) -> Res<String> {
    let s = song(id).ok_or("şarkı kitaplıkta yok")?;
    if let Some(f) = s.file.as_ref().filter(|f| Path::new(f).exists()) {
        return Ok(f.clone());
    }
    if s.is_sc() {
        return match sc::stream(id)? {
            Some(st) => Ok(st.url),
            None => yt::audio(&sc::video_for(&s)?).map(|a| a.url),
        };
    }
    yt::audio(s.video_id().ok_or("dosya bulunamadı")?).map(|a| a.url)
}

/// Fisher–Yates; rastgelelik std'nin her çalıştırmada değişen karma tohumundan.
pub fn shuffle<T>(v: &mut [T]) {
    use std::hash::{BuildHasher, RandomState};
    let r = RandomState::new();
    for i in (1..v.len()).rev() {
        v.swap(i, (r.hash_one(i) % (i as u64 + 1)) as usize);
    }
}

// --- sistem medya denetimleri (MPRIS: medya tuşları, kilit ekranı) -----------------------------------------------------

#[derive(Default)]
struct Media {
    tried: bool,
    controls: Option<MediaControls>,
    shown: (Option<String>, i64),
    state: Option<(bool, bool, i64)>,
}

impl Media {
    fn open(&mut self, window: *mut std::ffi::c_void) {
        let open = || -> Result<MediaControls, souvlaki::Error> {
            let cfg = PlatformConfig { dbus_name: "flux_music", display_name: "Flux Music", hwnd: Some(window) };
            let mut c = MediaControls::new(cfg)?;
            c.attach(|e| {
                post(move |p| match e {
                    MediaControlEvent::Play => p.play(),
                    MediaControlEvent::Pause | MediaControlEvent::Stop => p.pause(),
                    MediaControlEvent::Toggle => p.toggle(),
                    MediaControlEvent::Next => p.next(),
                    MediaControlEvent::Previous => p.prev(),
                    MediaControlEvent::SetPosition(t) => p.seek(t.0.as_millis() as i64),
                    MediaControlEvent::SeekBy(d, by) => {
                        let by = by.as_millis() as i64;
                        p.seek(p.pos + if d == SeekDirection::Forward { by } else { -by });
                    }
                    MediaControlEvent::SetVolume(v) => p.set_volume((v * 100.0) as i64),
                    _ => {}
                })
            })?;
            Ok(c)
        };
        self.controls = open().map_err(|e| log("ERR", format!("medya tuşları bağlanamadı: {e:?}"))).ok();
    }

    fn update(&mut self, s: &Snapshot) {
        // Windows pencere ister; pencere bizden sonra açılıyor.
        if !self.tried && let Some(w) = os::window() {
            self.tried = true;
            self.open(w);
        }
        let Some(c) = &mut self.controls else { return };
        let now = (s.current().cloned(), s.dur / 1000);
        if self.shown != now {
            let song = now.0.as_deref().and_then(song).unwrap_or_default();
            let _ = c.set_metadata(MediaMetadata {
                title: Some(&song.title),
                artist: Some(&song.artist),
                cover_url: (!song.thumb.is_empty()).then_some(&song.thumb),
                duration: Some(Duration::from_millis(s.dur.max(0) as u64)),
                ..Default::default()
            });
            self.shown = now;
        }
        // Panellerin çoğu konumu yokluyor; saniyede bir yeter.
        let st = (s.playing, s.current().is_some(), s.pos / 1000);
        if self.state != Some(st) {
            let progress = Some(MediaPosition(Duration::from_millis(s.pos as u64)));
            let _ = c.set_playback(match st {
                (_, false, _) => MediaPlayback::Stopped,
                (true, ..) => MediaPlayback::Playing { progress },
                _ => MediaPlayback::Paused { progress },
            });
            self.state = Some(st);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(ids: &[&str]) -> Player {
        let mut p = Player::new(100);
        p.items = ids.iter().map(|s| s.to_string()).collect();
        p
    }

    fn ids(s: &str) -> Vec<String> {
        s.chars().map(|c| c.to_string()).collect()
    }

    #[test]
    fn queue_edits_keep_the_playing_song() {
        let mut p = player(&["a", "b", "c", "d"]);
        p.index = 1;
        p.move_item(3, 0);
        assert_eq!((p.items.concat().as_str(), p.index), ("dabc", 2));
        p.move_item(2, 3);
        assert_eq!((p.items.concat().as_str(), p.index), ("dacb", 3));
        p.remove(0);
        assert_eq!((p.items.concat().as_str(), p.index), ("acb", 2));
        // Çalan son sıradaysa silinince bir öncekine geç.
        p.remove(2);
        assert_eq!((p.items.concat().as_str(), p.index, p.state), ("ac", 1, State::Loading));
        p.remove(0);
        p.remove(0);
        assert_eq!((p.items.len(), p.index, p.state), (0, 0, State::Idle));
    }

    #[test]
    fn video_lasts_until_the_song_changes() {
        let mut p = player(&["a", "b"]);
        p.pos = 40;
        p.set_video(Some("v".into()), 40);
        assert_eq!((p.video.as_deref(), p.index, p.seek_on_load), (Some("v"), 0, 40));
        p.state = State::Ended;
        p.play();
        assert_eq!(p.video.as_deref(), Some("v"), "yeniden oynatınca video kalmalı");
        p.next();
        assert_eq!((p.video.as_deref(), p.index), (None, 1));
    }

    #[test]
    fn play_next_keeps_insertion_order() {
        let mut p = player(&["a", "z"]);
        p.enqueue(ids("bc"), Add::Next);
        p.enqueue(ids("d"), Add::Next);
        p.enqueue(ids("e"), Add::End);
        assert_eq!(p.items.concat(), "abcdze");
        p.enqueue(ids("x"), Add::Now);
        assert_eq!((p.items.concat().as_str(), p.index), ("axbcdze", 1));
        p.enqueue(ids("y"), Add::Next);
        assert_eq!(p.items.concat(), "axybcdze");
    }

    #[test]
    fn gapless_advance_repeat_and_stale_preload() {
        let mut p = player(&["a", "b", "c"]);
        p.preloaded = Some("b".into());
        let t = p.token;
        p.on_ended();
        assert_eq!((p.index, p.token, p.sent.len()), (1, t + 1, 0), "mpv kendisi geçti, yeniden yüklenmemeli");
        p.preloaded = Some("c".into());
        p.move_item(2, 0);
        assert_eq!((p.preloaded.clone(), p.sent.last().map(String::as_str)), (None, Some("playlist-clear")));
        // "cab", çalan b (son): tekrar kapalıyken biter, açıkken başa döner.
        p.on_ended();
        assert_eq!(p.state, State::Ended);
        p.cycle_repeat();
        assert_eq!(p.next_index(), Some(0));
        p.cycle_repeat();
        assert_eq!(p.next_index(), Some(2));
    }

    #[test]
    fn shuffle_is_a_permutation() {
        let mut v: Vec<u32> = (0..50).collect();
        shuffle(&mut v);
        assert_ne!(v, (0..50).collect::<Vec<_>>());
        v.sort();
        assert_eq!(v, (0..50).collect::<Vec<_>>());
    }
}
