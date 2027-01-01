//! Cihazda duran her şey: ayarlar, şarkılar, listeler. Dosya biçimi Kotlin sürümüyle aynı.

use crate::os::{self, data_home};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{SystemTime, UNIX_EPOCH};

pub type Res<T> = Result<T, String>;

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Bir iş parçacığı panikleyince kilit zehirlenir; veri hâlâ geçerli, uygulama yaşamaya devam etsin.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// --- veri klasörü ---------------------------------------------------------------------------

static DIR: OnceLock<PathBuf> = OnceLock::new();
static OWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Kullanıcının asıl klasörü; `--data` ile açılan deneme değil.
pub fn is_own() -> bool {
    OWN.load(Relaxed)
}

pub fn dir() -> &'static Path {
    #[cfg(test)]
    return DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("flux-music-test-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    });
    #[cfg(not(test))]
    DIR.get().expect("store::init çağrılmadı")
}

/// Yarım yazılmış dosya kalmasın: önce geçici dosya, sonra yer değiştir. Çerez içerebilir: yalnız sahibi okur.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    let mut f = os::private(&mut o).open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    fs::rename(tmp, path)
}

/// Veriyi yükle. İlk açılışta eski (web arayüzlü) uygulamanın verisi KOPYALANIR: ikisi aynı
/// dosyaya yazıp birbirinin kitaplığını ezmesin, eskisi de çalışmaya devam etsin.
pub fn init(custom: Option<PathBuf>) -> Res<()> {
    place(custom)?;
    LazyLock::force(&LIB);
    Ok(())
}

/// Kitaplığı belleğe almadan yalnız klasörü belirle.
pub fn place(custom: Option<PathBuf>) -> Res<()> {
    let own = custom.is_none();
    let d = custom.unwrap_or_else(|| data_home().join("flux-music"));
    fs::create_dir_all(d.join("covers")).map_err(|e| format!("veri klasörü açılamadı: {e}"))?;
    fs::create_dir_all(d.join("music")).map_err(|e| format!("veri klasörü açılamadı: {e}"))?;
    let old = data_home().join("fluxtube-music");
    if own && !d.join("library.json").exists() && old.join("library.json").exists() {
        for n in ["account.json", "prefs.json", "queue.json", "library.json"] {
            if let Ok(b) = fs::read(old.join(n)) {
                write_atomic(&d.join(n), &b).map_err(|e| format!("{n} aktarılamadı: {e}"))?;
            }
        }
        for f in fs::read_dir(old.join("covers")).into_iter().flatten().flatten() {
            let _ = fs::copy(f.path(), d.join("covers").join(f.file_name()));
        }
    }
    let _ = DIR.set(d);
    OWN.store(own, Relaxed);
    Ok(())
}

pub const ALREADY_OPEN: &str = "Flux Music zaten açık";

/// Dönen dosya açık kaldıkça kilit bizde; süreç ölürse sistem kendiliğinden bırakır.
pub fn single_instance() -> Res<fs::File> {
    let f = fs::File::create(dir().join("lock")).map_err(|e| format!("kilit dosyası açılamadı: {e}"))?;
    f.try_lock().map_err(|_| ALREADY_OPEN)?;
    Ok(f)
}

// --- olay kaydı ------------------------------------------------------------------------------

#[derive(Clone)]
pub struct Line {
    pub time: String,
    pub tag: String,
    pub text: String,
}

static LOG: Mutex<VecDeque<Line>> = Mutex::new(VecDeque::new());

pub fn log(tag: &str, text: impl AsRef<str>) {
    let text = text.as_ref();
    eprintln!("{tag} {text}");
    let mut l = lock(&LOG);
    l.push_back(Line { time: clock(), tag: tag.into(), text: text.into() });
    if l.len() > 200 {
        l.pop_front();
    }
}

/// Windows'ta konsol yok: çökme hiçbir iz bırakmadan kapanmasın. Nedeni veri klasöründeki hata.txt'ye
/// yazılır; arayüzün iş parçacığıysa kullanıcıya da gösterilir.
pub fn catch_panics() {
    let ui = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let text = format!("{info} ({})", crate::update::VERSION);
        eprintln!("ERR {text}");
        if let Some(d) = DIR.get() {
            let _ = fs::write(d.join("hata.txt"), &text);
        }
        if std::thread::current().id() == ui && !SHOWN.swap(true, Relaxed) {
            os::alert(&text);
        }
    }));
}

/// Yerel saat, SS:DD:SN.
fn clock() -> String {
    let t = os::local_time(now_ms());
    format!("{:02}:{:02}:{:02}", t.hour, t.min, t.sec)
}

pub fn logs() -> Vec<Line> {
    lock(&LOG).iter().cloned().collect()
}

pub fn clear_logs() {
    lock(&LOG).clear();
}

// --- anahtar-değer (ayarlar, hesap) -------------------------------------------------------------

/// Dosyadaki güncel değer: hesap başka süreçte değişmiş olabilir.
pub fn account_now(key: &str) -> Option<String> {
    Kv::open("account.json").get(key)
}

pub struct Kv {
    file: &'static str,
    data: Mutex<BTreeMap<String, Value>>,
}

impl Kv {
    fn open(file: &'static str) -> Self {
        let data = fs::read(dir().join(file)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Kv { file, data: Mutex::new(data) }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        lock(&self.data).get(key).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
    }

    pub fn set(&self, key: &str, value: &str) {
        let mut d = lock(&self.data);
        d.insert(key.into(), value.into());
        self.save(&d);
    }

    pub fn clear(&self) {
        let mut d = lock(&self.data);
        d.clear();
        self.save(&d);
    }

    fn save(&self, d: &BTreeMap<String, Value>) {
        let json = serde_json::to_vec(d).unwrap_or_default();
        if let Err(e) = write_atomic(&dir().join(self.file), &json) {
            log("ERR", format!("{} yazılamadı: {e}", self.file));
        }
    }
}

pub static PREFS: LazyLock<Kv> = LazyLock::new(|| Kv::open("prefs.json"));
pub static ACCOUNT: LazyLock<Kv> = LazyLock::new(|| Kv::open("account.json"));
pub static SOUND: LazyLock<Kv> = LazyLock::new(|| Kv::open("soundcloud.json"));
/// SoundCloud'da çalınamayan parçaların YouTube karşılıkları.
pub static SCYT: LazyLock<Kv> = LazyLock::new(|| Kv::open("scyt.json"));

pub fn pref(key: &str) -> String {
    PREFS.get(key).unwrap_or_else(|| {
        match key {
            "quality" => "high",
            "volume" => "100",
            "tap" => "now",
            "mode" => "yt",
            "startMode" => "last",
            "autoDl" => "off",
            "discordStatus" => "app",
            "skipOffline" | "autoUpdate" | "discord" | "discordTitle" | "discordArtist" | "discordCover" | "discordButton" => "true",
            _ => "",
        }
        .into()
    })
}

pub fn pref_on(key: &str) -> bool {
    pref(key) == "true"
}

// --- kitaplık ----------------------------------------------------------------------------------

/// Kimlik "yt:<videoId>", "sc:<parçaId>" ya da "local:<dosya yolu>".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(rename = "dur")]
    pub secs: i64,
    pub thumb: String,
    pub file: Option<String>,
    #[serde(rename = "addedAt")]
    pub added_at: i64,
    pub liked: bool,
    #[serde(rename = "playedAt")]
    pub played_at: i64,
    pub plays: i64,
    /// Bu sürümün tanımadığı alanlar kaybolmasın.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Song {
    pub fn video_id(&self) -> Option<&str> {
        self.id.strip_prefix("yt:")
    }
    pub fn offline(&self) -> bool {
        self.file.as_ref().is_some_and(|f| Path::new(f).exists())
    }
    pub fn is_sc(&self) -> bool {
        self.id.starts_with("sc:")
    }
    /// İnternetten çalınabilir (indirilebilir, öneri tohumu olabilir).
    pub fn remote(&self) -> bool {
        self.video_id().is_some() || self.is_sc()
    }
    pub fn playable(&self) -> bool {
        self.remote() || self.offline()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub songs: Vec<String>,
    #[serde(rename = "createdAt")]
    pub created_at: i64,
    /// Hesaptan eşitlenen listelerde "yt:<listeId>".
    pub src: Option<String>,
    pub thumb: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Playlist {
    pub fn is_sc(&self) -> bool {
        self.src.as_deref().is_some_and(|s| s.starts_with("sc:"))
    }
}

#[derive(Default)]
pub struct Library {
    pub songs: IndexMap<String, Song>,
    pub lists: IndexMap<String, Playlist>,
    extra: Map<String, Value>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct LibraryFile {
    songs: Vec<Song>,
    playlists: Vec<Playlist>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

static LIB: LazyLock<Mutex<Library>> = LazyLock::new(|| Mutex::new(load()));
static REV: AtomicU64 = AtomicU64::new(1);
static SAVED: Mutex<u64> = Mutex::new(1);

/// Her değişiklikte artar; arayüz yeniden çizip çizmeyeceğini buradan anlar.
pub fn rev() -> u64 {
    REV.load(Relaxed)
}

pub fn lib() -> MutexGuard<'static, Library> {
    lock(&LIB)
}

fn load() -> Library {
    let path = dir().join("library.json");
    let Ok(bytes) = fs::read(&path) else { return Library::default() };
    match serde_json::from_slice::<LibraryFile>(&bytes) {
        Ok(f) => Library {
            songs: f.songs.into_iter().map(|s| (s.id.clone(), s)).collect(),
            lists: f.playlists.into_iter().map(|p| (p.id.clone(), p)).collect(),
            extra: f.extra,
        },
        Err(e) => {
            log("ERR", format!("kitaplık okunamadı ({e}); yedeği library.broken.json"));
            let _ = fs::copy(&path, dir().join("library.broken.json"));
            Library::default()
        }
    }
}

/// Değişiklikten sonra çağır: sürümü artırır, dosyayı arka planda yazar.
fn changed() {
    REV.fetch_add(1, Relaxed);
    std::thread::spawn(flush);
}

/// Yazılmamış değişiklik varsa diske yaz (kapanışta da çağrılır).
pub fn flush() {
    let mut saved = lock(&SAVED); // yazmalar sıraya girsin; geç kalan eskiyi yazmasın
    let (rev, json) = {
        let l = lib();
        let rev = rev();
        if rev == *saved {
            return;
        }
        let f = LibraryFile {
            songs: l.songs.values().cloned().collect(),
            playlists: l.lists.values().cloned().collect(),
            extra: l.extra.clone(),
        };
        drop(l);
        (rev, serde_json::to_vec(&f).unwrap_or_default())
    };
    match write_atomic(&dir().join("library.json"), &json) {
        Ok(()) => *saved = rev,
        Err(e) => log("ERR", format!("kitaplık yazılamadı: {e}")),
    }
}

pub fn edit<T>(f: impl FnOnce(&mut Library) -> T) -> T {
    let r = f(&mut lib());
    changed();
    r
}

pub fn song(id: &str) -> Option<Song> {
    lib().songs.get(id).cloned()
}

fn is_square(u: &str) -> bool {
    u.contains("googleusercontent.com") || u.contains("ggpht.com")
}

impl Library {
    /// Var olanın indirme, beğeni ve eklenme bilgisi korunur; başlık/kapak tazelenir. Değiştiyse true.
    fn merge(&mut self, s: &Song) -> bool {
        let Some(old) = self.songs.get_mut(&s.id) else {
            let added_at = if s.added_at > 0 { s.added_at } else { now_ms() };
            self.songs.insert(s.id.clone(), Song { added_at, ..s.clone() });
            return true;
        };
        let before = old.clone();
        if !s.title.is_empty() {
            old.title.clone_from(&s.title);
        }
        if !s.artist.is_empty() {
            old.artist.clone_from(&s.artist);
        }
        if s.secs > 0 {
            old.secs = s.secs;
        }
        // Kare albüm kapağı video küçük resminden üstün.
        if !s.thumb.is_empty() && !(is_square(&old.thumb) && !is_square(&s.thumb)) {
            old.thumb.clone_from(&s.thumb);
        }
        *old != before
    }
}

pub fn upsert(songs: &[Song]) {
    let any = {
        let mut l = lib();
        songs.iter().fold(false, |any, s| l.merge(s) | any)
    };
    if any {
        changed();
    }
}

fn new_id() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!("{:x}{:x}", now_ms(), N.fetch_add(1, Relaxed))
}

pub fn create_playlist(name: &str, songs: Vec<String>) -> String {
    let id = new_id();
    let p = Playlist { id: id.clone(), name: name.into(), songs, created_at: now_ms(), ..Default::default() };
    edit(|l| l.lists.insert(id.clone(), p));
    id
}

/// Hesaptan gelen listeyi oluştur ya da aynı kaynaktan geleni güncelle.
/// `src`: "yt:<listeId>" ya da "sc:<listeId>".
pub fn sync_playlist(src: &str, name: &str, songs: &[Song], thumb: &str) {
    upsert(songs);
    let mut seen = HashSet::new();
    let ids: Vec<String> = songs.iter().map(|s| s.id.clone()).filter(|i| seen.insert(i.clone())).collect();
    let thumb = (!thumb.is_empty()).then(|| thumb.to_owned());
    edit(|l| {
        if matches!(src, "yt:LM" | "sc:likes") {
            for s in l.songs.values_mut().filter(|s| seen.contains(&s.id)) {
                s.liked = true;
            }
        }
        if let Some(p) = l.lists.values_mut().find(|p| p.src.as_deref() == Some(src)) {
            p.name = name.into();
            p.songs = ids;
            p.thumb = thumb.or(p.thumb.take());
        } else {
            let id = new_id();
            l.lists.insert(
                id.clone(),
                Playlist { id, name: name.into(), songs: ids, created_at: now_ms(), src: Some(src.into()), thumb, ..Default::default() },
            );
        }
    });
}

pub fn mark_played(id: &str) {
    edit(|l| {
        if let Some(s) = l.songs.get_mut(id) {
            s.played_at = now_ms();
            s.plays += 1;
        }
    });
}

/// İndirilen dosyayı sil; şarkı kitaplıkta kalır.
pub fn delete_download(id: &str) {
    let Some(file) = song(id).and_then(|s| s.file) else { return };
    // Kopyalanan kitaplık eski uygulamanın dosyalarını da gösterir; onlar onun, silinmez.
    let theirs = Path::new(&file).starts_with(data_home().join("fluxtube-music"));
    if !theirs && let Err(e) = fs::remove_file(&file)
        && Path::new(&file).exists() {
            log("ERR", format!("silinemedi: {e}"));
            return;
        }
    edit(|l| if let Some(s) = l.songs.get_mut(id) { s.file = None });
}

/// Taramada bulunanları ekle, artık bulunmayan yerel şarkıları kaldır.
pub fn replace_local(found: &[Song]) {
    let ids: HashSet<&String> = found.iter().map(|s| &s.id).collect();
    edit(|l| l.songs.retain(|id, _| !id.starts_with("local:") || ids.contains(id)));
    upsert(found);
}

/// Seçilen resim listenin kapağı olur; boş yol kaldırır.
pub fn set_cover(pid: &str, from: Option<&Path>) -> Res<()> {
    let to = cover_file(pid);
    match from {
        Some(f) => {
            let img = image::ImageReader::open(f).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?;
            let img = img.decode().map_err(|e| format!("resim açılamadı: {e}"))?.thumbnail(1000, 1000).to_rgb8();
            img.save_with_format(&to, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
        }
        None => std::fs::remove_file(&to).map_err(|e| e.to_string())?,
    }
    REV.fetch_add(1, Relaxed);
    Ok(())
}

pub fn cover_file(pid: &str) -> PathBuf {
    dir().join("covers").join(format!("{}.jpg", pid.replace('/', "_")))
}

/// Ağ kartlarından biri açık mı? (Uçak modu, çekilmiş kablo.) Saniyede bir okunur.
// shortcut: ağa bağlı ama internetsiz olmayı görmez; o durumda isteklerin kendi hatası görünür.
pub fn online() -> bool {
    if cfg!(test) {
        return false;
    }
    static LAST: Mutex<Option<(std::time::Instant, bool)>> = Mutex::new(None);
    let mut last = lock(&LAST);
    if let Some((at, on)) = *last && at.elapsed().as_secs() < 1 {
        return on;
    }
    let on = os::online();
    *last = Some((std::time::Instant::now(), on));
    on
}

pub fn music_dir() -> PathBuf {
    match pref("dlDir") {
        d if d.is_empty() => dir().join("music"),
        d => PathBuf::from(d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_roundtrip_keeps_unknown_fields_and_merge_keeps_user_data() {
        let json = r#"{"songs":[{"id":"yt:a","title":"A","artist":"X","dur":5,"thumb":"https://lh3.googleusercontent.com/q",
            "file":null,"addedAt":7,"liked":true,"playedAt":1,"plays":3,"yeni":1}],"playlists":[],"surum":2}"#;
        let f: LibraryFile = serde_json::from_str(json).unwrap();
        let out = serde_json::to_value(&f).unwrap();
        assert_eq!(out["songs"][0]["yeni"], 1);
        assert_eq!(out["surum"], 2);

        let mut l = Library::default();
        l.songs.insert("yt:a".into(), f.songs[0].clone());
        let fresh = Song { id: "yt:a".into(), title: "A2".into(), thumb: "https://i.ytimg.com/x".into(), ..Default::default() };
        assert!(l.merge(&fresh));
        let s = &l.songs["yt:a"];
        assert_eq!((s.title.as_str(), s.artist.as_str(), s.secs, s.liked, s.plays), ("A2", "X", 5, true, 3));
        assert!(s.thumb.contains("googleusercontent"));
        assert!(!l.merge(&fresh), "aynı veri tekrar gelince diske yazılmamalı");
    }
}
