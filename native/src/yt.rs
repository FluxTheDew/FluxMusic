//! YouTube Music'in kendi API'si (InnerTube): ana sayfa, arama, listeler, hesap ve ses akışı.
//! Bütün çağrılar engelleyicidir; arayüzden arka planda çağır.

use crate::login;
use crate::store::{self, ACCOUNT, Res, Song, lock, log, now_ms};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

const ORIGIN: &str = "https://music.youtube.com";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0";
const FALLBACK_VERSION: &str = "1.20251110.01.00";

pub static HTTP: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .into()
});

macro_rules! rx {
    ($name:ident, $re:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}
rx!(SIZE, r"=w\d+-h\d+[^&]*$");
rx!(YTIMG, r"i\.ytimg\.com/vi(?:_webp)?/([\w-]{11})/(?:hq|sd|)default\.(?:jpg|webp)");
rx!(VERSION, r#""INNERTUBE_CLIENT_VERSION":"([^"]+)""#);
rx!(VISITOR, r#""(?:VISITOR_DATA|visitorData)":"([^"]+)""#);
rx!(LINK_LIST, r"[?&]list=([\w-]+)");
rx!(LINK_VIDEO, r"(?:[?&]v=|youtu\.be/|shorts/|embed/)([\w-]{11})");

// --- sayfa modeli ------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub thumb: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Item {
    Song(Song),
    List(Card),
    Artist(Card),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub title: String,
    pub strap: String,
    /// Başlığın yanındaki resim (sanatçı, hesap).
    pub avatar: String,
    /// Kart yerine dörtlü satır sütunları (hızlı seçim).
    pub rows: bool,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chip {
    pub title: String,
    pub params: String,
    pub on: bool,
    /// Yalnız radyo düğmelerinde.
    pub list: String,
    pub video: String,
}

/// Aramadaki büyük üst sonuç ve altındaki şarkıları.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Top {
    pub item: Item,
    pub sub: String,
    pub shuffle: String,
    pub radio: String,
    pub songs: Vec<Song>,
}

/// Ana sayfa, arama, sanatçı ve liste aynı biçimde gelir.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub title: String,
    pub sub: String,
    pub thumb: String,
    pub chips: Vec<Chip>,
    pub songs: Vec<Song>,
    /// `songs` ile aynı sırada (dinlenme, albüm); yalnız sanatçı sayfasında.
    pub meta: Vec<(String, String)>,
    pub shelves: Vec<Shelf>,
    pub top: Option<Top>,
    pub subs: String,
    pub banner: String,
    /// Karışık çal / radyo liste kimlikleri (sanatçı).
    pub shuffle: String,
    pub radio: String,
    /// "Tüm şarkılar" listesi (sanatçı).
    pub all: String,
}

// --- oturum --------------------------------------------------------------------------------------

/// ST-… çerezleri birikince başlık sınırı aşılıyor (HTTP 413): at, aynı adı bir kez tut.
fn slim_cookie(c: &str) -> String {
    let mut seen = HashSet::new();
    c.split(';')
        .map(str::trim)
        .filter(|p| p.contains('=') && !p.starts_with("ST-") && seen.insert(p.split('=').next().unwrap_or("").to_owned()))
        .collect::<Vec<_>>()
        .join("; ")
}

fn cookie_val<'a>(cookie: &'a str, name: &str) -> Option<&'a str> {
    cookie.split("; ").find_map(|p| p.strip_prefix(name)?.strip_prefix('=')).filter(|v| !v.is_empty())
}

fn sapisid(cookie: &str) -> Option<&str> {
    cookie_val(cookie, "SAPISID").or_else(|| cookie_val(cookie, "__Secure-3PAPISID"))
}

fn cookie() -> String {
    slim_cookie(&ACCOUNT.get("cookie").unwrap_or_default())
}

pub fn logged_in() -> bool {
    sapisid(&cookie()).is_some()
}

/// Girişli hesabın adı, @kullanıcı; dosyadan, her süreç güncelini görsün.
pub fn account_id() -> Option<String> {
    let get = |k| store::account_now(k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    sapisid(&slim_cookie(&get("cookie")?))?;
    get("handle").or_else(|| get("name"))
}

/// Bu çerezlerle oturum açılmış mı? Açılmışsa saklanacak çerez satırı.
pub fn session_cookie(cookies: &[(String, String)]) -> Option<String> {
    let c = slim_cookie(&cookies.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join("; "));
    (sapisid(&c).is_some() && (cookie_val(&c, "SID").is_some() || cookie_val(&c, "__Secure-3PSID").is_some())).then_some(c)
}

fn hash(prefix: &str, id: &str, ts: i64) -> String {
    let h = Sha1::digest(format!("{ts} {id} {ORIGIN}"));
    let hex: String = h.iter().map(|b| format!("{b:02x}")).collect();
    format!("{prefix} {ts}_{hex}")
}

/// SAPISIDHASH + 1P / 3P karşılıkları (eksikse YouTube girişsiz sayıyor).
fn auth(cookie: &str) -> Option<String> {
    let ts = now_ms() / 1000;
    let mut parts = vec![hash("SAPISIDHASH", sapisid(cookie)?, ts)];
    for (name, prefix) in [("__Secure-1PAPISID", "SAPISID1PHASH"), ("__Secure-3PAPISID", "SAPISID3PHASH")] {
        if let Some(v) = cookie_val(cookie, name) {
            parts.push(hash(prefix, v, ts));
        }
    }
    Some(parts.join(" "))
}

/// Google çerezleri tarayıcıda dönüp eskir: tazesini al (en fazla dakikada bir). Değiştiyse true.
fn refresh_cookie() -> bool {
    static LAST: AtomicI64 = AtomicI64::new(0);
    if now_ms() - LAST.swap(now_ms(), Relaxed) < 60_000 {
        return false;
    }
    match login::peek(login::Service::Youtube) {
        Some(c) if c != cookie() => {
            ACCOUNT.set("cookie", &c);
            log("SYS", "YouTube oturumu tarayıcıdan tazelendi");
            true
        }
        _ => false,
    }
}

fn logged_out(r: &Value) -> bool {
    r["responseContext"]["serviceTrackingParams"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["params"].as_array().into_iter().flatten())
        .find(|p| p["key"] == "logged_in")
        .is_some_and(|p| p["value"] == "0")
}

// --- istek ----------------------------------------------------------------------------------------

fn net(e: impl std::fmt::Display) -> String {
    format!("bağlantı hatası: {e}")
}

static SITE: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Sitenin şu anki istemci sürümü (eskisi reddedilebiliyor) ve ziyaretçi kimliği (olmadan akış
/// istekleri "oturum aç" yanıtı alıyor). Çevrimdışı açılışta yedek değer saklanmaz, sonra yeniden sorulur.
fn site() -> (String, String) {
    let mut site = lock(&SITE);
    if let Some(s) = &*site {
        return s.clone();
    }
    let page = HTTP.get(ORIGIN).header("User-Agent", UA).call().ok().and_then(|mut r| r.body_mut().read_to_string().ok()).unwrap_or_default();
    let find = |r: &Regex| r.captures(&page).map(|m| m[1].replace("\\u003d", "=").replace("\\x3d", "="));
    // Akış verdiği görülmüş kimlik açılışlar arasında saklanır.
    match (find(&VERSION), store::PREFS.get("visitor").filter(|v| !v.is_empty()).or_else(|| find(&VISITOR))) {
        (Some(v), Some(d)) => site.insert((v, d)).clone(),
        (v, d) => (v.unwrap_or_else(|| FALLBACK_VERSION.into()), d.unwrap_or_default()),
    }
}

/// Bu kimlik kötü çıktı, sıradaki istek yenisini alsın (başka iş parçacığı çoktan yenilediyse dokunma).
fn drop_visitor(bad: &str) {
    let mut site = lock(&SITE);
    if site.as_ref().is_some_and(|s| s.1 == bad) {
        *site = None;
        store::PREFS.set("visitor", "");
    }
}

fn post(endpoint: &str, body: Value, query: &str) -> Res<Value> {
    let r = post_once(endpoint, body.clone(), query)?;
    if logged_in() && logged_out(&r) && refresh_cookie() {
        return post_once(endpoint, body, query);
    }
    Ok(r)
}

fn post_once(endpoint: &str, mut body: Value, query: &str) -> Res<Value> {
    let (ver, _) = site();
    body["context"] = json!({"client": {"clientName": "WEB_REMIX", "clientVersion": ver, "hl": "tr", "gl": "TR"}, "user": {}});
    let mut req = HTTP
        .post(format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false{query}"))
        .header("Content-Type", "application/json")
        .header("User-Agent", UA)
        .header("Origin", ORIGIN)
        .header("X-Origin", ORIGIN)
        .header("Referer", format!("{ORIGIN}/"))
        .header("X-YouTube-Client-Name", "67")
        .header("X-YouTube-Client-Version", ver);
    let ck = cookie();
    if let Some(a) = auth(&ck) {
        req = req.header("Cookie", ck).header("Authorization", a).header("X-Goog-AuthUser", "0");
    }
    let mut r = req.send(body.to_string()).map_err(net)?;
    match r.status().as_u16() {
        200 => {}
        401 | 403 => return Err("oturum geçersiz, yeniden giriş yap".into()),
        c => return Err(format!("YouTube HTTP {c}")),
    }
    let text = r.body_mut().with_config().limit(32 << 20).read_to_string().map_err(net)?;
    serde_json::from_str(&text).map_err(|e| format!("YouTube yanıtı anlaşılamadı: {e}"))
}

fn browse(id: &str) -> Res<Value> {
    post("browse", json!({"browseId": id}), "")
}

fn next_page(r: &Value) -> Option<Res<Value>> {
    let t = first(r, "nextContinuationData")
        .and_then(|c| str_of(&c["continuation"]))
        .or_else(|| first(r, "continuationCommand").and_then(|c| str_of(&c["token"])))?;
    Some(post("browse", json!({"continuation": t}), &format!("&ctoken={t}&continuation={t}&type=next")))
}

// --- JSON gezinme -----------------------------------------------------------------------------------

fn walk<'a>(node: &'a Value, key: &str, out: &mut Vec<&'a Value>, one: bool) {
    let kids: Box<dyn Iterator<Item = (&str, &Value)>> = match node {
        Value::Object(m) => Box::new(m.iter().map(|(k, v)| (k.as_str(), v))),
        Value::Array(a) => Box::new(a.iter().map(|v| ("", v))),
        _ => return,
    };
    for (k, v) in kids {
        if k == key {
            out.push(v);
        } else {
            walk(v, key, out, one);
        }
        if one && !out.is_empty() {
            return;
        }
    }
}

fn all<'a>(node: &'a Value, key: &str) -> Vec<&'a Value> {
    let mut out = vec![];
    walk(node, key, &mut out, false);
    out
}

fn first<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    let mut out = vec![];
    walk(node, key, &mut out, true);
    out.first().copied()
}

fn str_of(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

/// İlk `key` nesnesinin `field` alanı.
fn at<'a>(node: &'a Value, key: &str, field: &str) -> Option<&'a str> {
    str_of(&first(node, key)?[field])
}

fn text(v: &Value) -> String {
    match v["runs"].as_array() {
        Some(runs) => runs.iter().filter_map(|r| r["text"].as_str()).collect(),
        None => v["simpleText"].as_str().unwrap_or("").into(),
    }
}

fn thumb(v: &Value) -> String {
    all(v, "thumbnails")
        .into_iter()
        .find_map(|a| a.as_array()?.last()?["url"].as_str())
        .map(|u| if u.starts_with("//") { sized(&format!("https:{u}"), 544) } else { sized(u, 544) })
        .unwrap_or_default()
}

/// Kapağı istenen boyutta iste. Video resimlerinin siyah şeritli 4:3 hâli yerine şeritsiz 16:9 gelir.
pub fn sized(u: &str, px: u32) -> String {
    if let Some(m) = YTIMG.captures(u) {
        return video_thumb(&m[1]);
    }
    if u.contains("googleusercontent.com") || u.contains("ggpht.com") {
        return SIZE.replace(u, format!("=w{px}-h{px}-l90-rj")).into_owned();
    }
    u.into()
}

pub fn video_thumb(id: &str) -> String {
    format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")
}

fn or_video_thumb(t: String, vid: &str) -> String {
    if t.is_empty() { video_thumb(vid) } else { t }
}

/// "3:58" / "1:02:03" → saniye. Sayı olmayan metin 0.
fn duration(s: &str) -> i64 {
    s.split(':').try_fold(0, |a, n| Some(a * 60 + n.trim().parse::<i64>().ok()?)).unwrap_or(0)
}

/// "Şarkı • Radiohead • 3:58" → Radiohead: baştaki tür sözcüğü ve süre sanatçı değil.
fn artist_of(sub: &str) -> String {
    // Podcast bölümü: "Bölüm • 28 Haz • Yayın"
    if let Some((_, by)) = sub.strip_prefix("Bölüm • ").and_then(|s| s.split_once(" • ")) {
        return by.into();
    }
    let mut p = sub.split(" • ").map(str::trim).filter(|x| !matches!(*x, "Şarkı" | "Video" | "Tekli") && duration(x) == 0);
    p.next().unwrap_or("").trim_end_matches(" - Topic").into()
}

fn cols(r: &Value) -> Vec<String> {
    let c = r["flexColumns"].as_array().into_iter().flatten();
    c.map(|c| text(&c["musicResponsiveListItemFlexColumnRenderer"]["text"])).collect()
}

/// Klip ya da kullanıcı videosu: raflarda, aramada ve önerilerde gösterilmez. Kullanıcının kendi listesindekiler kalır.
fn is_video(r: &Value) -> bool {
    first(r, "musicVideoType").and_then(str_of).is_some_and(|t| ["OMV", "UGC", "OFFICIAL_SOURCE_MUSIC"].iter().any(|k| t.ends_with(k)))
}

/// Liste satırı → şarkı (çalınamayanlar atlanır).
fn row_song(r: &Value) -> Option<Song> {
    if r["musicItemRendererDisplayPolicy"].as_str().is_some_and(|p| p.contains("GREY_OUT")) {
        return None;
    }
    let vid = str_of(&r["playlistItemData"]["videoId"]).or_else(|| at(r, "watchEndpoint", "videoId"))?;
    let c = cols(r);
    let sub = c.get(1).map_or("", String::as_str);
    let fixed = text(&r["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"]);
    // Aramada süre ayrı sütunda değil, alt satırın bir parçası.
    let secs = std::iter::once(fixed.as_str()).chain(sub.split(" • ")).filter(|s| s.contains(':')).map(duration).find(|d| *d > 0);
    Some(Song {
        id: format!("yt:{vid}"),
        title: c.first().filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| "?".into()),
        artist: artist_of(sub),
        secs: secs.unwrap_or(0),
        thumb: or_video_thumb(thumb(&r["thumbnail"]), vid),
        ..Default::default()
    })
}

fn row(r: &Value) -> Option<Item> {
    let c = cols(r);
    if let Some(s) = row_song(r).filter(|_| r["navigationEndpoint"]["browseEndpoint"].is_null()) {
        return Some(Item::Song(s));
    }
    let bid = str_of(&r["navigationEndpoint"]["browseEndpoint"]["browseId"])?;
    let card = |id: &str| Card {
        id: id.into(),
        title: c.first().cloned().unwrap_or_default(),
        sub: c.iter().skip(1).filter(|t| !t.trim().is_empty()).cloned().collect::<Vec<_>>().join(" • "),
        thumb: thumb(&r["thumbnail"]),
    };
    endpoint(bid, r, card)
}

fn endpoint(bid: &str, node: &Value, card: impl Fn(&str) -> Card) -> Option<Item> {
    if bid.starts_with("UC") {
        return Some(Item::Artist(card(bid)));
    }
    let list = bid.strip_prefix("VL").or_else(|| at(node, "watchPlaylistEndpoint", "playlistId"));
    Some(Item::List(card(list?)))
}

/// Raf kartı → şarkı / liste / sanatçı.
fn card(r: &Value) -> Option<Item> {
    let title = Some(text(&r["title"])).filter(|t| !t.is_empty())?;
    let sub = text(&r["subtitle"]);
    let thumb = thumb(&r["thumbnailRenderer"]);
    let nav = &r["navigationEndpoint"];
    if let Some(vid) = str_of(&nav["watchEndpoint"]["videoId"]) {
        let id = format!("yt:{vid}");
        return Some(Item::Song(Song { id, title, artist: artist_of(&sub), thumb: or_video_thumb(thumb, vid), ..Default::default() }));
    }
    let bid = nav["browseEndpoint"]["browseId"].as_str().unwrap_or("");
    endpoint(bid, r, |id| Card { id: id.into(), title: title.clone(), sub: sub.clone(), thumb: thumb.clone() })
}

fn shelves(r: &Value) -> Vec<Shelf> {
    let mut out = vec![];
    for sh in all(r, "musicCarouselShelfRenderer") {
        let head = first(sh, "musicCarouselShelfBasicHeaderRenderer").unwrap_or(&Value::Null);
        let items: Vec<Item> = sh["contents"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| !is_video(c))
            .filter_map(|c| {
                row_song(&c["musicResponsiveListItemRenderer"]).map(Item::Song).or_else(|| card(&c["musicTwoRowItemRenderer"]))
            })
            .collect();
        let title = text(&head["title"]);
        if !title.is_empty() && !items.is_empty() {
            let rows = sh["contents"].as_array().into_iter().flatten().filter(|c| !c["musicResponsiveListItemRenderer"].is_null()).count();
            let rows = rows * 2 > items.len();
            out.push(Shelf { title, strap: text(&head["strapline"]), avatar: thumb(&head["thumbnail"]), rows, items });
        }
    }
    out
}

fn chips(r: &Value, endpoint: &str) -> Vec<Chip> {
    let mut out: Vec<Chip> = vec![];
    for c in all(r, "chipCloudChipRenderer") {
        let nav = first(&c["navigationEndpoint"], endpoint).unwrap_or(&Value::Null);
        let f = |k: &str| nav[k].as_str().unwrap_or("").to_owned();
        let on = c["isSelected"] == true;
        let chip = Chip { title: text(&c["text"]), params: f("params"), on, list: f("playlistId"), video: f("videoId") };
        if !chip.title.is_empty() && (!nav.is_null() || on) && !out.iter().any(|o| o.title == chip.title) {
            out.push(chip);
        }
    }
    out
}

fn dedupe(songs: &mut Vec<Song>) {
    let mut seen = HashSet::new();
    songs.retain(|s| seen.insert(s.id.clone()));
}

// --- sayfalar ------------------------------------------------------------------------------------------

pub fn home(params: &str) -> Res<Page> {
    let mut body = json!({"browseId": "FEmusic_home"});
    if !params.is_empty() {
        body["params"] = params.into();
    }
    let mut r = post("browse", body, "")?;
    let mut page = Page { chips: chips(&r, "browseEndpoint"), shelves: shelves(&r), ..Default::default() };
    for _ in 0..3 {
        match next_page(&r) {
            Some(Ok(n)) => r = n,
            Some(Err(e)) if page.shelves.is_empty() => return Err(e),
            _ => break,
        }
        page.shelves.extend(shelves(&r));
    }
    Ok(page)
}

/// Süzgeç düğmeleri (Şarkılar, Albümler…) YouTube'un kendi yanıtından gelir.
pub fn search(q: &str, params: &str) -> Res<Page> {
    let mut body = json!({"query": q});
    if !params.is_empty() {
        body["params"] = params.into();
    }
    Ok(parse_search(&post("search", body, "")?))
}

/// Yalnız şarkılar (SoundCloud'da çalınamayan parçanın karşılığını bulmak için).
pub fn search_songs(q: &str) -> Res<Vec<Song>> {
    let songs = |i| if let Item::Song(s) = i { Some(s) } else { None };
    Ok(search(q, "EgWKAQIIAWoKEAkQBRAKEAMQBA==")?.shelves.into_iter().flat_map(|s| s.items).filter_map(songs).collect())
}

/// Süzgeçli arama. `kind`: songs, albums, artists, playlists; boşsa her şey.
/// Süzgeç parametreleri YouTube'un kendi düğmelerinden gelir ve aramadan aramaya değişmez.
pub fn search_kind(q: &str, kind: &str) -> Res<Page> {
    static CHIPS: Mutex<Vec<Chip>> = Mutex::new(vec![]);
    let find = || {
        let words: &[&str] = match kind {
            "songs" => &["şarkılar"],
            "albums" => &["albümler"],
            "artists" => &["sanatçılar"],
            _ => &["öne çıkan", "topluluğ", "oynatma listeleri", "çalma listeleri"],
        };
        let chips = lock(&CHIPS);
        words.iter().find_map(|w| chips.iter().find(|c| c.title.to_lowercase().contains(w))).map(|c| c.params.clone())
    };
    let params = if kind.is_empty() { None } else { find() };
    if let Some(p) = params {
        return search(q, &p);
    }
    let all = search(q, "")?;
    if !all.chips.is_empty() {
        *lock(&CHIPS) = all.chips.clone();
    }
    if kind.is_empty() { Ok(all) } else { search(q, &find().ok_or("bu süzgeç şu an yok")?) }
}

fn parse_search(r: &Value) -> Page {
    let id = |i: &Item| match i {
        Item::Song(s) => s.id.clone(),
        Item::List(c) | Item::Artist(c) => c.id.clone(),
    };
    let top = first(r, "musicCardShelfRenderer").filter(|c| !is_video(&c["title"])).and_then(|c| {
        let sub = text(&c["subtitle"]);
        let (title, thumb) = (text(&c["title"]), thumb(&c["thumbnail"]));
        let nav = if c["onTap"].is_null() { &c["title"] } else { &c["onTap"] };
        let item = if let Some(vid) = at(nav, "watchEndpoint", "videoId") {
            let id = format!("yt:{vid}");
            Item::Song(Song { id, title: title.clone(), artist: artist_of(&sub), thumb: or_video_thumb(thumb, vid), ..Default::default() })
        } else {
            let bid = at(nav, "browseEndpoint", "browseId").unwrap_or("");
            endpoint(bid, c, |id| Card { id: id.into(), title: title.clone(), sub: sub.clone(), thumb: thumb.clone() })?
        };
        let button = |kinds: &[&str]| {
            let b = c["buttons"].as_array()?.iter().map(|b| &b["buttonRenderer"]);
            let b = b.into_iter().find(|b| b["icon"]["iconType"].as_str().is_some_and(|t| kinds.iter().any(|k| t.contains(k))))?;
            at(b, "watchPlaylistEndpoint", "playlistId").or_else(|| at(b, "watchEndpoint", "playlistId")).map(str::to_owned)
        };
        let mut songs: Vec<Song> = all(&c["contents"], "musicResponsiveListItemRenderer").into_iter().filter(|r| !is_video(r)).filter_map(row_song).collect();
        // Sanatçı kartının altındaki şarkılarda sanatçı yazmıyor: kartın kendisi.
        for s in songs.iter_mut().filter(|s| s.artist.is_empty()) {
            s.artist.clone_from(&title);
        }
        Some(Top { item, sub, shuffle: button(&["SHUFFLE"]).unwrap_or_default(), radio: button(&["MIX", "RADIO"]).unwrap_or_default(), songs })
    });
    let mut seen: HashSet<String> = top.iter().flat_map(|t| std::iter::once(id(&t.item)).chain(t.songs.iter().map(|s| s.id.clone()))).collect();
    let list = first(r, "sectionListRenderer").unwrap_or(&Value::Null);
    let mut items: Vec<Item> = all(&list["contents"], "musicResponsiveListItemRenderer").into_iter().filter(|r| !is_video(r)).filter_map(row).collect();
    items.retain(|i| seen.insert(id(i)));
    Page { chips: chips(r, "searchEndpoint"), shelves: vec![Shelf { items, ..Default::default() }], top, ..Default::default() }
}

/// Liste, albüm ya da radyo (RD…).
pub fn list(id: &str) -> Res<Page> {
    if id.starts_with("RD") {
        let (title, songs, _) = panel(json!({"playlistId": id}))?;
        return if songs.is_empty() { Err("liste boş ya da açılamadı".into()) } else { Ok(Page { title, songs, ..Default::default() }) };
    }
    let r = browse(&format!("VL{id}"))?;
    let head = ["musicResponsiveHeaderRenderer", "musicDetailHeaderRenderer"].iter().find_map(|k| first(&r, k)).unwrap_or(&Value::Null);
    let mut page = Page {
        title: text(&head["title"]),
        sub: [text(&head["straplineTextOne"]), text(&head["subtitle"]), text(&head["secondSubtitle"])]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" • "),
        thumb: thumb(&head["thumbnail"]),
        ..Default::default()
    };
    // Öneriler rafı karışmasın: önce listenin kendi rafı.
    let mut cur = first(&r, "musicPlaylistShelfRenderer").or_else(|| first(&r, "musicShelfRenderer")).unwrap_or(&r).clone();
    for n in 0.. {
        page.songs.extend(all(&cur, "musicResponsiveListItemRenderer").into_iter().filter_map(row_song));
        match next_page(&cur) {
            // Eksik listeyi tam sanıp eşitlemeyelim: ara sayfa hatası bütün isteği düşürür.
            Some(p) if n < 100 => cur = p?,
            _ => break,
        }
    }
    dedupe(&mut page.songs);
    // Albüm satırlarında sanatçı ve kapak yok: başlıktan al.
    let by = text(&head["straplineTextOne"]);
    let no_thumb = |s: &Song| s.thumb.contains("i.ytimg.com");
    for s in &mut page.songs {
        if s.artist.is_empty() {
            s.artist.clone_from(&by);
        }
        if id.starts_with("OLAK5uy_") && no_thumb(s) && !page.thumb.is_empty() {
            s.thumb.clone_from(&page.thumb);
        }
    }
    Ok(page)
}

/// "1,2 Mr oynatma" gibi dinlenme sayısı (varsa).
fn plays(r: &Value) -> String {
    let words = ["oynatma", "görüntüleme", "izlenme", "dinlenme", "play", "view"];
    let c = cols(r);
    let mut parts = c.iter().skip(1).flat_map(|c| c.split(" • ")).map(str::trim);
    parts.find(|p| words.iter().any(|w| p.to_lowercase().contains(w))).unwrap_or("").into()
}

/// Sanatçı sayfasındaki satırların son sütunu.
fn album(r: &Value) -> String {
    let c = cols(r);
    if c.len() >= 4 { c[c.len() - 1].trim().into() } else { String::new() }
}

/// Sanatçının geniş kapağı.
fn banner(head: &Value) -> String {
    let t = if head["thumbnail"].is_null() { String::new() } else { thumb(&head["thumbnail"]) };
    if t.contains("googleusercontent.com") { SIZE.replace(&t, "=w1920-h800-p-l90-rj").into_owned() } else { String::new() }
}

pub fn artist(id: &str) -> Res<Page> {
    let r = browse(id)?;
    let head = ["musicImmersiveHeaderRenderer", "musicVisualHeaderRenderer", "musicResponsiveHeaderRenderer"]
        .iter()
        .find_map(|k| first(&r, k))
        .unwrap_or(&Value::Null);
    let play = |k: &str| at(&head[k], "watchEndpoint", "playlistId").unwrap_or("").to_owned();
    let mut page = Page {
        title: text(&head["title"]),
        sub: text(&head["monthlyListenerCount"]),
        thumb: thumb(head),
        shelves: shelves(&r),
        subs: first(&head["subscriptionButton"], "subscriberCountText").map(text).unwrap_or_default(),
        banner: banner(head),
        shuffle: play("playButton"),
        radio: play("startRadioButton"),
        ..Default::default()
    };
    if let Some(sh) = first(&r, "musicShelfRenderer") {
        let rows = all(sh, "musicResponsiveListItemRenderer").into_iter().filter_map(|r| Some((row_song(r)?, (plays(r), album(r)))));
        (page.songs, page.meta) = rows.unzip();
        let more = at(&sh["bottomEndpoint"], "browseEndpoint", "browseId").or_else(|| at(&sh["title"], "browseEndpoint", "browseId"));
        page.all = more.and_then(|b| b.strip_prefix("VL")).unwrap_or("").into();
    }
    Ok(page)
}

/// "Sıradaki" paneli: (başlık, şarkılar, düğmeler).
fn panel(mut body: Value) -> Res<(String, Vec<Song>, Vec<Chip>)> {
    body["isAudioOnly"] = true.into();
    body["enablePersistentPlaylistPanel"] = true.into();
    let seed = body["videoId"].clone();
    let r = post("next", body, "")?;
    let mut songs: Vec<Song> = all(&r, "playlistPanelVideoRenderer")
        .into_iter()
        .filter(|v| v["videoId"] == seed || !is_video(v))
        .filter_map(|v| {
            let vid = str_of(&v["videoId"])?;
            let by = Some(text(&v["shortBylineText"])).filter(|t| !t.is_empty()).unwrap_or_else(|| text(&v["longBylineText"]));
            Some(Song {
                id: format!("yt:{vid}"),
                title: text(&v["title"]),
                artist: by.split(" • ").next().unwrap_or("").trim().into(),
                secs: duration(&text(&v["lengthText"])),
                thumb: or_video_thumb(thumb(&v["thumbnail"]), vid),
                ..Default::default()
            })
        })
        .collect();
    dedupe(&mut songs);
    let title = first(&r, "playlistPanelRenderer").map_or(String::new(), |p| text(&p["title"]));
    Ok((title, songs, chips(&r, "watchEndpoint")))
}

/// Şarkının radyosu; chip verilirse o düğmenin (Keşfet, Sakin…) listesi.
pub fn radio(video: &str, chip: Option<&Chip>) -> Res<(Vec<Song>, Vec<Chip>)> {
    let or = |v: &str, d: String| if v.is_empty() { d } else { v.to_owned() };
    let c = chip.cloned().unwrap_or_default();
    let mut body = json!({"videoId": or(&c.video, video.into()), "playlistId": or(&c.list, format!("RDAMVM{video}"))});
    if !c.params.is_empty() {
        body["params"] = c.params.into();
    }
    panel(body).map(|(_, s, c)| (s, c))
}

// --- şarkının videosu -----------------------------------------------------------------------------------------

/// Şarkının resmî videosu: (kimlik, saniye). Şarkı zaten videoysa kendisi.
pub fn video_of(s: &Song) -> Option<(String, i64)> {
    if s.thumb.contains("i.ytimg.com") {
        return Some((s.video_id()?.into(), s.secs));
    }
    let body = json!({"query": format!("{} {}", s.artist, s.title), "params": "EgWKAQIQAWoKEAkQBRAKEAMQBA=="});
    let r = guest("search", body, "WEB_REMIX", &site().0, UA)?;
    let official = |r: &&Value| is_video(r) && first(r, "musicVideoType").is_some_and(|t| t != "MUSIC_VIDEO_TYPE_UGC");
    let rows = all(&r, "musicResponsiveListItemRenderer").into_iter().filter(official).filter_map(row_song);
    rows.take(10).find(|v| same_song(s, v)).and_then(|v| Some((v.video_id()?.into(), v.secs)))
}

/// Aynı şarkı mı: başlık ("official video" gibi ekler dışında) aynı, sanatçı ortak. Canlı, remix… ayrı sayılır.
fn same_song(s: &Song, v: &Song) -> bool {
    static EXTRA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)[\[(](official|feat|ft|video|clip|klip|prod|hd|4k|visuali[sz]er)\b[^\])]*[\])]").unwrap());
    let words = crate::sc::words;
    let by = &words(&s.artist) | &words(&v.artist);
    let bare = |t: &str| {
        let all = words(&EXTRA.replace_all(t, ""));
        let own = &all - &by;
        if own.is_empty() { all } else { own }
    };
    let (a, b) = (bare(&s.title), bare(&v.title));
    let title = if a.is_empty() { s.title.trim().eq_ignore_ascii_case(v.title.trim()) } else { a == b };
    title && !words(&s.artist).is_disjoint(&words(&v.artist))
}

// --- şarkı sözleri --------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    /// (başlangıç ms, satır); zamanı bilinmiyorsa None.
    pub lines: Vec<(Option<i64>, String)>,
    /// "Kaynak: …"
    pub source: String,
}

/// Şarkının sözleri; yoksa None. Zamanlı hâlini yalnız telefon istemcisi alıyor, o da yoksa düz metin.
pub fn lyrics(video: &str) -> Res<Option<Lyrics>> {
    let r = post("next", json!({"videoId": video}), "")?;
    let Some(id) = all(&r, "browseId").into_iter().filter_map(str_of).find(|b| b.starts_with("MPLY")) else { return Ok(None) };
    if let Some(l) = timed_lyrics(id).as_ref().and_then(parse_lyrics).filter(|l| l.lines.iter().any(|x| x.0.is_some())) {
        return Ok(Some(l));
    }
    Ok(parse_lyrics(&browse(id)?))
}

fn timed_lyrics(id: &str) -> Option<Value> {
    let ua = "com.google.android.apps.youtube.music/7.21.50 (Linux; U; Android 14) gzip";
    guest("browse", json!({"browseId": id}), "ANDROID_MUSIC", "7.21.50", ua)
}

/// Hesapsız istek: kullanıcının arama geçmişine karışmaz.
fn guest(endpoint: &str, mut body: Value, client: &str, version: &str, ua: &str) -> Option<Value> {
    body["context"] = json!({"client": {"clientName": client, "clientVersion": version, "hl": "tr", "gl": "TR"}});
    let mut r = HTTP
        .post(format!("{ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false"))
        .header("Content-Type", "application/json")
        .header("User-Agent", ua)
        .header("Origin", ORIGIN)
        .send(body.to_string())
        .ok()
        .filter(|r| r.status() == 200)?;
    serde_json::from_str(&r.body_mut().read_to_string().ok()?).ok()
}

fn parse_lyrics(r: &Value) -> Option<Lyrics> {
    if let Some(timed) = first(r, "timedLyricsData").and_then(Value::as_array) {
        let line = |l: &Value| {
            let at = &l["cueRange"]["startTimeMilliseconds"];
            Some((at.as_str().and_then(|s| s.parse().ok()).or(at.as_i64()), l["lyricLine"].as_str()?.trim().to_owned()))
        };
        let source = first(r, "sourceMessage").and_then(str_of).unwrap_or_default().into();
        return Some(Lyrics { lines: timed.iter().filter_map(line).collect(), source });
    }
    let shelf = first(r, "musicDescriptionShelfRenderer")?;
    let body = text(&shelf["description"]);
    (!body.trim().is_empty()).then(|| Lyrics { lines: body.lines().map(|l| (None, l.trim().to_owned())).collect(), source: text(&shelf["footer"]) })
}

/// Yapıştırılan YouTube linki: (liste kimliği | video kimliği).
pub fn parse_link(u: &str) -> Option<Result<String, String>> {
    if !u.contains("youtube.com/") && !u.contains("youtu.be/") {
        return None;
    }
    let id = |r: &Regex| r.captures(u).map(|m| m[1].to_owned());
    id(&LINK_LIST).map(Ok).or_else(|| id(&LINK_VIDEO).map(Err))
}

// --- hesap -------------------------------------------------------------------------------------------------

pub fn fetch_account() -> Res<()> {
    let r = post("account/account_menu", json!({}), "")?;
    let h = first(&r, "activeAccountHeaderRenderer").ok_or("hesap bilgisi alınamadı")?;
    ACCOUNT.set("name", &text(&h["accountName"]));
    ACCOUNT.set("handle", &text(&h["channelHandle"]));
    ACCOUNT.set("photo", &thumb(&h["accountPhoto"]));
    Ok(())
}

pub fn playlists() -> Res<Vec<Card>> {
    let mut out: Vec<Card> = vec![];
    let mut r = browse("FEmusic_liked_playlists")?;
    for n in 0.. {
        for i in all(&r, "musicTwoRowItemRenderer") {
            let Some(id) = at(&i["navigationEndpoint"], "browseEndpoint", "browseId").and_then(|b| b.strip_prefix("VL")) else { continue };
            if !out.iter().any(|o| o.id == id) {
                out.push(Card { id: id.into(), title: text(&i["title"]), thumb: thumb(&i["thumbnailRenderer"]), ..Default::default() });
            }
        }
        match next_page(&r) {
            Some(p) if n < 20 => r = p?,
            _ => break,
        }
    }
    if !out.iter().any(|o| o.id == "LM") {
        out.insert(0, Card { id: "LM".into(), title: "Beğenilen müzikler".into(), ..Default::default() });
    }
    Ok(out)
}

/// Hesaptaki listeleri yerel listelere çek (tekrar çalıştırınca günceller, kopyalamaz).
pub fn sync(progress: impl Fn(String)) -> Res<String> {
    if !logged_in() {
        return Err("önce giriş yap".into());
    }
    let lists = playlists()?;
    let (mut songs, mut failed) = (0, 0);
    for (i, l) in lists.iter().enumerate() {
        progress(format!("{}/{} · {}", i + 1, lists.len(), l.title));
        match list(&l.id) {
            Ok(p) => {
                songs += p.songs.len();
                store::sync_playlist(&format!("yt:{}", l.id), &l.title, &p.songs, &l.thumb);
            }
            // Bir liste açılamazsa yereldeki hâli kalsın, diğerleri eşitlensin.
            Err(e) => {
                failed += 1;
                log("ERR", format!("{} eşitlenemedi: {e}", l.title));
            }
        }
    }
    ACCOUNT.set("syncedAt", &now_ms().to_string());
    let tail = if failed > 0 { format!(", {failed} liste alınamadı") } else { String::new() };
    Ok(format!("{} liste · {songs} şarkı eşitlendi{tail}", lists.len() - failed))
}

pub fn rate(video: &str, like: bool) -> Res<()> {
    let ep = if like { "like/like" } else { "like/removelike" };
    post(ep, json!({"target": {"videoId": video}}), "").map(drop)
}

pub fn create_playlist(title: &str, videos: &[&str]) -> Res<String> {
    let r = post("playlist/create", json!({"title": title, "description": "", "privacyStatus": "PRIVATE", "videoIds": videos}), "")?;
    str_of(&r["playlistId"]).map(Into::into).ok_or_else(|| "YouTube listesi oluşturulamadı".into())
}

pub fn delete_playlist(id: &str) -> Res<()> {
    post("playlist/delete", json!({"playlistId": id}), "").map(drop)
}

fn edit_list(id: &str, action: Value) -> Res<()> {
    let r = post("browse/edit_playlist", json!({"playlistId": id, "actions": [action]}), "")?;
    match str_of(&r["status"]) {
        None | Some("STATUS_SUCCEEDED") => Ok(()),
        Some(s) => Err(format!("YouTube listesi değiştirilemedi ({s})")),
    }
}

pub fn add_to_playlist(id: &str, video: &str) -> Res<()> {
    edit_list(id, json!({"action": "ACTION_ADD_VIDEO", "addedVideoId": video, "dedupeOption": "DEDUPE_OPTION_SKIP"}))
}

pub fn rename_playlist(id: &str, name: &str) -> Res<()> {
    edit_list(id, json!({"action": "ACTION_SET_PLAYLIST_NAME", "playlistName": name}))
}

/// Listeden çıkarmak için öğenin setVideoId'si gerekiyor: listeyi tarayıp bul.
pub fn remove_from_playlist(id: &str, video: &str) -> Res<()> {
    let mut r = browse(&format!("VL{id}"))?;
    for _ in 0..50 {
        if let Some(d) = all(&r, "playlistItemData").into_iter().find(|d| d["videoId"] == video) {
            let set = &d["playlistSetVideoId"];
            return edit_list(id, json!({"action": "ACTION_REMOVE_VIDEO", "removedVideoId": video, "setVideoId": set}));
        }
        match next_page(&r) {
            Some(p) => r = p?,
            None => break,
        }
    }
    Err("şarkı YouTube listesinde bulunamadı".into())
}

// --- ses akışı ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Stream {
    pub url: String,
    pub ext: &'static str,
    pub len: u64,
    /// Görüntünün eni ve boyu.
    pub size: (u32, u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Want {
    Best,
    Low,
    Video,
}

pub struct Client {
    name: &'static str,
    version: &'static str,
    pub ua: &'static str,
    extra: &'static str,
}

/// Adresi şifresiz veren istemciler, deneme sırasıyla. İkincisi bazı şarkılarda ilk 1 MB'tan sonra 403 veriyor.
pub const CLIENTS: [Client; 2] = [
    Client {
        name: "VISIONOS",
        version: "1.04",
        ua: "com.google.visionos.youtube/1.04 (RealityDevice17,1; U; CPU visionOS 26_6_0 like Mac OS X; tr_TR)",
        extra: r#"{"clientScreen":"WATCH","platform":"MOBILE","deviceMake":"Apple","deviceModel":"RealityDevice17,1","osName":"visionOS","osVersion":"26.6.0.23O770"}"#,
    },
    Client {
        name: "IOS",
        version: "20.10.4",
        ua: "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
        extra: r#"{"deviceMake":"Apple","deviceModel":"iPhone16,2","osName":"iPhone","osVersion":"18.3.2.22D82"}"#,
    },
];

static STREAMS: LazyLock<Mutex<HashMap<String, (Stream, i64)>>> = LazyLock::new(Mutex::default);

pub fn forget(video: &str) {
    lock(&STREAMS).retain(|k, _| !k.starts_with(video));
}

/// En iyi (ya da "low" ayarında en küçük) ses akışı.
pub fn audio(video: &str) -> Res<Stream> {
    stream(video, if store::pref("quality") == "low" { Want::Low } else { Want::Best })
}

/// 720p'ye kadar en iyi sessiz görüntü akışı.
pub fn video(video: &str) -> Res<Stream> {
    stream(video, Want::Video)
}

fn stream(video: &str, want: Want) -> Res<Stream> {
    // CI: YouTube oradaki makinelere akış vermiyor; 960x720 yerel bir dosya çalınır.
    if let Ok(url) = std::env::var("FLUX_TEST_STREAM") {
        return Ok(Stream { url, ext: "mkv", len: 1, size: (960, 720) });
    }
    let key = format!("{video}:{want:?}");
    if let Some((s, at)) = lock(&STREAMS).get(&key) {
        // Adresler ~6 saat geçerli; 4 saat sonra yeniden çöz.
        if now_ms() - at < 4 * 3_600_000 {
            return Ok(s.clone());
        }
    }
    let mut err = String::from("ses akışı bulunamadı");
    // Ziyaretçi kimliklerinin bir kısmına akış 1 MB'tan sonra kapalı: yenisiyle tekrar dene. Peş peşe
    // yeni kimlik isteyene "bot musun" deniyor (yanıt dili hep tr), o yüzden aralıklı.
    for (c, tries) in CLIENTS.iter().zip([5, 1]) {
        for n in 0..tries {
            std::thread::sleep(Duration::from_millis(700 * n));
            let (_, visitor) = site();
            match resolve(video, c, want, &visitor) {
                Ok(s) => {
                    lock(&STREAMS).insert(key, (s.clone(), now_ms()));
                    if store::PREFS.get("visitor").as_ref() != Some(&visitor) {
                        store::PREFS.set("visitor", &visitor);
                    }
                    return Ok(s);
                }
                Err(e) => {
                    log("YT", format!("{video} {}: {e}", c.name));
                    let refused = e.starts_with(REFUSED) || e.starts_with("Bot olmadığınızı");
                    err = e;
                    if !refused {
                        break;
                    }
                    drop_visitor(&visitor);
                }
            }
        }
    }
    Err(err)
}

const REFUSED: &str = "akış reddedildi";

fn resolve(video: &str, c: &Client, want: Want, visitor: &str) -> Res<Stream> {
    let mut client: Value = serde_json::from_str(c.extra).unwrap_or_default();
    client["clientName"] = c.name.into();
    client["clientVersion"] = c.version.into();
    client["hl"] = "tr".into();
    client["gl"] = "TR".into();
    client["visitorData"] = visitor.into();
    let body = json!({"videoId": video, "contentCheckOk": true, "racyCheckOk": true, "context": {"client": client}});
    let mut r = HTTP
        .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
        .header("Content-Type", "application/json")
        .header("User-Agent", c.ua)
        .header("X-Goog-Visitor-Id", visitor)
        .send(body.to_string())
        .map_err(net)?;
    if r.status() != 200 {
        return Err(format!("YouTube HTTP {}", r.status().as_u16()));
    }
    let v: Value = serde_json::from_str(&r.body_mut().read_to_string().map_err(net)?).map_err(net)?;
    let s = pick(&v, want)?;
    // Bazı adresler yalnız başını veriyor; şarkı ortasında kesilmesin diye son baytı iste.
    let end = s.len.saturating_sub(1);
    let probe = HTTP.get(&s.url).header("Range", format!("bytes={end}-{end}")).call().map_err(net)?;
    if probe.status() != 206 {
        return Err(format!("{REFUSED} (HTTP {})", probe.status().as_u16()));
    }
    Ok(s)
}

fn pick(v: &Value, want: Want) -> Res<Stream> {
    let st = &v["playabilityStatus"];
    if st["status"] != "OK" {
        return Err(str_of(&st["reason"]).unwrap_or("çalınamıyor").into());
    }
    let kind = if want == Want::Video { "video/" } else { "audio/" };
    let all: Vec<&Value> = v["streamingData"]["adaptiveFormats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["mimeType"].as_str().is_some_and(|m| m.starts_with(kind)) && f["url"].is_string())
        .collect();
    // Dublajlı / sesli betimleme izleri değil, orijinal ses.
    let original: Vec<&Value> = all
        .iter()
        .copied()
        .filter(|f| f["audioTrack"].is_null() || f["url"].as_str().is_some_and(|u| u.contains("acont%3Doriginal")))
        .collect();
    let from = if original.is_empty() { all } else { original };
    let rate = |f: &&&Value| f["averageBitrate"].as_i64().or(f["bitrate"].as_i64()).unwrap_or(0);
    let size = |f: &Value| (f["width"].as_u64().unwrap_or(0) as u32, f["height"].as_u64().unwrap_or(0) as u32);
    let short = |f: &Value| size(f).0.min(size(f).1);
    let f = match want {
        Want::Low => from.iter().min_by_key(rate),
        Want::Best => from.iter().max_by_key(rate),
        // AV1'i açmak işlemciyi daha çok yorar.
        Want::Video => from.iter().filter(|f| (1..=720).contains(&short(f))).max_by_key(|f| (short(f), !f["mimeType"].as_str().unwrap_or("").contains("av01"))),
    }
    .ok_or("akış bulunamadı")?;
    Ok(Stream {
        url: f["url"].as_str().unwrap_or("").into(),
        ext: if f["mimeType"].as_str().is_some_and(|m| m.contains("webm")) { "webm" } else { "m4a" },
        len: f["contentLength"].as_str().and_then(|l| l.parse().ok()).ok_or("akış boyutu bilinmiyor")?,
        size: size(f),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_parsers() {
        assert_eq!((duration("3:58"), duration("1:02:03"), duration("Albüm")), (238, 3723, 0));
        assert_eq!(artist_of("Şarkı • Radiohead • 3:58"), "Radiohead");
        assert_eq!((artist_of("Şarkı • 3:58"), artist_of("3:58")), (String::new(), String::new()));
        assert_eq!(artist_of("Sıla - Topic"), "Sıla");
        assert_eq!(slim_cookie("A=1; ST-x=2; A=3;B=4"), "A=1; B=4");
        assert_eq!(sized("https://lh3.googleusercontent.com/abc=w60-h60-l90-rj", 120), "https://lh3.googleusercontent.com/abc=w120-h120-l90-rj");
        assert_eq!(sized("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg?x", 120), video_thumb("dQw4w9WgXcQ"));
        assert_eq!(parse_link("https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=q"), Some(Err("dQw4w9WgXcQ".into())));
        assert_eq!(parse_link("https://youtube.com/playlist?list=PLab-1"), Some(Ok("PLab-1".into())));
        assert_eq!(parse_link("radiohead"), None);
    }

    #[test]
    fn finds_the_same_song_as_video() {
        let s = |title: &str, artist: &str| Song { title: title.into(), artist: artist.into(), ..Default::default() };
        let same = |a: &str, b: &str| same_song(&s(a, "Duman"), &s(b, "Duman"));
        assert!(same("Her Şeyi Yak", "Duman - Her Şeyi Yak (Official Video)"));
        assert!(same("Gece (feat. Ada)", "GECE"));
        assert!(!same("Her Şeyi Yak", "Her Şeyi Yak (Live)"));
        assert!(!same("Sky Pt. 2", "Sky Pt. 3") && !same("7", "8"));
        assert!(!same_song(&s("Creep", "Radiohead"), &s("Creep", "Jennel Garcia")));
    }

    #[test]
    fn hides_videos() {
        let row = |id: &str, kind: &str| {
            json!({"musicTwoRowItemRenderer": {"title": {"runs": [{"text": id}]}, "navigationEndpoint": {"watchEndpoint": {"videoId": id,
                "watchEndpointMusicSupportedConfigs": {"watchEndpointMusicConfig": {"musicVideoType": kind}}}}}})
        };
        let r = json!({"musicCarouselShelfRenderer": {"header": {"musicCarouselShelfBasicHeaderRenderer": {"title": {"runs": [{"text": "x"}]}}},
            "contents": [row("a", "MUSIC_VIDEO_TYPE_ATV"), row("b", "MUSIC_VIDEO_TYPE_OMV"), row("c", "MUSIC_VIDEO_TYPE_UGC")]}});
        let v = shelves(&r);
        assert!(matches!(&v[0].items[..], [Item::Song(s)] if s.id == "yt:a"), "{v:?}");
    }

    #[test]
    fn lyrics_timed_and_plain() {
        let t = json!({"x": {"timedLyricsModel": {"lyricsData": {"timedLyricsData": [
            {"lyricLine": "bir", "cueRange": {"startTimeMilliseconds": "1200"}}, {"lyricLine": " iki ", "cueRange": {}}], "sourceMessage": "Kaynak: X"}}}});
        assert_eq!(parse_lyrics(&t).unwrap(), Lyrics { lines: vec![(Some(1200), "bir".into()), (None, "iki".into())], source: "Kaynak: X".into() });
        let p = json!({"musicDescriptionShelfRenderer": {"description": {"runs": [{"text": "bir\r\n\niki"}]}, "footer": {"runs": [{"text": "Kaynak: Y"}]}}});
        let l = parse_lyrics(&p).unwrap();
        assert_eq!((l.lines.len(), l.lines[2].1.as_str(), l.source.as_str()), (3, "iki", "Kaynak: Y"));
        assert!(parse_lyrics(&json!({"messageRenderer": {}})).is_none());
    }

    #[test]
    fn session_needs_login_cookies() {
        let c = |n: &str| (n.to_owned(), "v".to_owned());
        assert!(session_cookie(&[c("SAPISID"), c("SID")]).is_some());
        assert!(session_cookie(&[c("SAPISID")]).is_none());
        assert!(session_cookie(&[c("PREF"), c("SID")]).is_none());
        // Ad öneki başka çerezle karışmasın.
        assert_eq!(cookie_val("__Secure-3PSIDTS=x; SID=y", "SID"), Some("y"));
    }

    #[test]
    fn picks_original_audio_by_quality() {
        let f = |rate: i64, mime: &str, url: &str, track: Value| json!({"mimeType": mime, "url": url, "averageBitrate": rate, "contentLength": "10", "audioTrack": track});
        let v = json!({"playabilityStatus": {"status": "OK"}, "streamingData": {"adaptiveFormats": [
            f(999, "video/mp4", "v", Value::Null),
            f(200, "audio/webm; codecs=opus", "dub?xtags=acont%3Ddubbed-auto", json!({"id": "en"})),
            f(130, "audio/webm; codecs=opus", "hi?xtags=acont%3Doriginal", json!({"id": "tr"})),
            f(50, "audio/mp4", "lo?xtags=acont%3Doriginal", json!({"id": "tr"})),
        ]}});
        assert!(pick(&v, Want::Best).unwrap().url.starts_with("hi"));
        let lo = pick(&v, Want::Low).unwrap();
        assert!(lo.url.starts_with("lo") && lo.ext == "m4a");
        assert_eq!(pick(&json!({"playabilityStatus": {"status": "ERROR", "reason": "Yok"}}), Want::Best).unwrap_err(), "Yok");
    }

    /// Gerçek YouTube'a karşı: `cargo test -- --ignored`
    #[test]
    #[ignore = "ağ gerekir"]
    fn live() {
        std::thread::scope(|s| {
            s.spawn(|| {
                let h = home("").unwrap();
                assert!(!h.shelves.is_empty() && !h.chips.is_empty(), "ana sayfa boş");
            });
            s.spawn(|| {
                let p = search("radiohead", "").unwrap();
                let items = &p.shelves[0].items;
                let songs = || items.iter().filter_map(|i| if let Item::Song(s) = i { Some(s) } else { None });
                assert!(songs().count() > 3 && songs().all(|s| !s.artist.is_empty() && duration(&s.artist) == 0), "{items:#?}");
                for k in ["songs", "artists", "playlists"] {
                    let r = search_kind("radiohead", k).unwrap();
                    let ok = |i: &Item| matches!((k, i), ("artists", Item::Artist(_)) | ("playlists", Item::List(_)) | ("songs", Item::Song(_)));
                    assert!(!r.shelves[0].items.is_empty() && r.shelves[0].items.iter().all(ok), "{k}: {r:#?}");
                    assert!(k != "songs" || r.shelves[0].items.iter().any(|i| matches!(i, Item::Song(s) if s.secs > 0)), "süre yok");
                }
                let albums = search_kind("radiohead", "albums").unwrap();
                let Some(Item::List(a)) = albums.shelves[0].items.first() else { panic!("albüm yok") };
                let a = list(&a.id).unwrap();
                assert!(a.songs.len() > 3 && a.songs[0].artist.contains("Radiohead") && a.songs[0].secs > 0, "{a:#?}");
                let top = p.top.as_ref().expect("üst sonuç yok");
                let Item::Artist(r) = &top.item else { panic!("{top:?}") };
                assert!(!top.songs.is_empty() && !top.shuffle.is_empty() && !top.radio.is_empty(), "{top:?}");
                let r = artist(&r.id).unwrap();
                assert!(!r.banner.is_empty() && !r.subs.is_empty() && r.meta.iter().any(|(v, a)| !v.is_empty() && !a.is_empty()), "{:?} {:?}", r.meta, r.subs);
                assert!(!r.songs.is_empty() && !r.shelves.is_empty() && !r.title.is_empty());
                let (songs, chips) = radio(r.songs[0].video_id().unwrap(), None).unwrap();
                assert!(songs.len() > 10 && chips.len() > 2, "{chips:?}");
            });
            s.spawn(|| {
                let song = |title: &str, artist: &str| Song { id: "yt:x".into(), title: title.into(), artist: artist.into(), ..Default::default() };
                assert_eq!(video_of(&song("INTO THE FLOOR", "RomancePlanet")).unwrap().0, "31Iy304zNn8");
                assert_eq!(video_of(&song("Her Şeyi Yak", "Duman")).unwrap().0, "mGr_5vbL80Y");
                assert_eq!(video_of(&song("Creep", "Radiohead")).map(|v| v.0).filter(|v| v == "qISirGv3Mho"), None, "başkasının yorumu");
                let v = video("31Iy304zNn8").unwrap();
                assert_eq!(v.size, (960, 720));
            });
            s.spawn(|| {
                let l = lyrics("JQhVutggvvE").unwrap().unwrap();
                assert!(l.lines.len() > 10 && l.lines[1].0.is_some() && !l.source.is_empty(), "{:?}", l.lines.len());
            });
            for v in ["dQw4w9WgXcQ", "kXYiU_JCYtU", "u5CVsCnxyXg"] {
                s.spawn(move || assert!(audio(v).unwrap().len > 1_000_000));
            }
        });
        // Kimlik reddedilmiş gibi: yenisi (kötüsü çıksa da) bulunup saklanmalı, yeniden açılışta aynısı gelmeli.
        for _ in 0..3 {
            drop_visitor(&site().1);
            assert_eq!(store::PREFS.get("visitor").unwrap(), "");
            forget("V7N6I-W2dVU");
            audio("V7N6I-W2dVU").unwrap();
            let good = site().1;
            *lock(&SITE) = None;
            assert_eq!(site().1, good);
        }
    }
}
