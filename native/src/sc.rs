//! SoundCloud: api-v2.soundcloud.com'a sitenin kendi oturum anahtarıyla (oauth_token çerezi) istek
//! atar. Şifre uygulamaya hiç gelmez. Şarkı kimlikleri "sc:<parçaId>". Çağrılar engelleyicidir.

use crate::store::{self, Kv, Res, SCYT, SOUND, Song, edit, lock, log, now_ms, song};
use crate::yt::{self, Card, HTTP, Item, Shelf};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

const API: &str = "https://api-v2.soundcloud.com";
const SITE: &str = "https://soundcloud.com";
const UA: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub song: Song,
    pub plays: i64,
    pub likes: i64,
    pub reposts: i64,
    pub comments: i64,
    pub genre: String,
    pub created: String,
    pub waveform: String,
    pub user: User,
    /// Burada tam çalınamıyorsa: "go+" (yalnız önizleme) ya da "geo" (ülke engeli).
    pub limited: Option<&'static str>,
    /// Akışta: kim paylaştı.
    pub by: String,
    pub repost: bool,
    pub url: String,
    pub desc: String,
    pub commentable: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct User {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub followers: i64,
    pub tracks: i64,
    pub city: String,
    pub verified: bool,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    pub id: String,
    pub title: String,
    pub by: String,
    pub count: i64,
    pub thumb: String,
    pub album: bool,
    pub likes: i64,
    pub reposts: i64,
    pub genre: String,
    pub created: String,
    pub year: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Track(Track),
    User(User),
    List(List),
}

#[derive(Clone, Debug, Default)]
pub struct Artist {
    pub user: User,
    pub full: String,
    pub banner: String,
    pub pro: bool,
    pub followings: i64,
    pub desc: String,
    /// Sırasıyla popüler, parçalar, albümler, listeler, repostlar.
    pub tabs: [Feed; 5],
    pub related: Vec<User>,
    pub fans: Vec<User>,
    pub following: bool,
}

/// Kaydırdıkça uzayan liste; `next` boşsa sonu.
#[derive(Clone, Debug, Default)]
pub struct Feed {
    pub items: Vec<Entry>,
    pub next: String,
}

#[derive(Clone, Debug, Default)]
pub struct Library {
    pub recent: Vec<Entry>,
    pub likes: Vec<Entry>,
    pub playlists: Vec<Entry>,
    pub albums: Vec<Entry>,
    pub following: Vec<Entry>,
    pub history: Vec<Entry>,
}

#[derive(Clone, Debug, Default)]
pub struct Comment {
    pub user: String,
    pub avatar: String,
    pub body: String,
    pub at: i64,
    pub created: String,
}

pub struct Stream {
    pub url: String,
    pub ext: &'static str,
}

// --- oturum ---------------------------------------------------------------------------------------

fn acc() -> &'static Kv {
    &SOUND
}

fn token() -> String {
    acc().get("token").unwrap_or_default()
}

pub fn logged_in() -> bool {
    !token().is_empty()
}

/// Anahtarı kaydet ve profili çekerek doğrula; geçersizse kaydetme.
pub fn save(token: &str) -> Res<()> {
    acc().set("token", token);
    if let Err(e) = fetch_info() {
        acc().clear();
        return Err(format!("SoundCloud girişi doğrulanamadı: {e}"));
    }
    *lock(&MINE) = None;
    log("SYS", "SoundCloud hesabına giriş yapıldı");
    Ok(())
}

pub fn logout() {
    acc().clear();
    *lock(&MINE) = None;
    log("SYS", "SoundCloud hesabından çıkış yapıldı");
}

pub fn fetch_info() -> Res<()> {
    let me = get("/me")?;
    let name = [s(&me, "full_name"), s(&me, "username")].into_iter().find(|n| !n.is_empty()).unwrap_or_default();
    let handle = s(&me, "permalink");
    acc().set("id", &me["id"].to_string());
    acc().set("name", &name);
    acc().set("handle", &if handle.is_empty() { handle } else { format!("@{handle}") });
    acc().set("photo", &big(&s(&me, "avatar_url")));
    Ok(())
}

fn my_id() -> Res<String> {
    if acc().get("id").is_none() {
        fetch_info()?;
    }
    acc().get("id").ok_or_else(|| "profil yok".into())
}

// --- istek -------------------------------------------------------------------------------------------

static CLIENT: Mutex<Option<String>> = Mutex::new(None);

/// Sitenin herkese açık istemci kimliği; zamanla değiştiği için sayfadan okunur ve saklanır.
fn client_id() -> Res<String> {
    static IN_PAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""apiClient","data":\{"id":"(\w{32})""#).unwrap());
    static IN_JS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"client_id[:=]"(\w{32})""#).unwrap());
    static SCRIPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"src="(https://[\w-]+\.sndcdn\.com/[^"]+\.js)""#).unwrap());
    let mut id = lock(&CLIENT);
    if let Some(c) = &*id {
        return Ok(c.clone());
    }
    let text = |u: &str| -> Res<String> {
        HTTP.get(u).header("User-Agent", UA).call().map_err(net)?.body_mut().read_to_string().map_err(net)
    };
    let page = text(SITE)?;
    let found = IN_PAGE.captures(&page).map(|m| m[1].to_owned()).or_else(|| {
        let js: Vec<_> = SCRIPT.captures_iter(&page).map(|m| m[1].to_owned()).collect();
        js.iter().rev().find_map(|u| IN_JS.captures(&text(u).ok()?).map(|m| m[1].to_owned()))
    });
    Ok(id.insert(found.ok_or("SoundCloud istemci kimliği bulunamadı")?).clone())
}

fn net(e: impl std::fmt::Display) -> String {
    format!("bağlantı hatası: {e}")
}

fn get(path: &str) -> Res<Value> {
    req("GET", path, None)
}

/// Yazma işlemleri (beğen, yorum) giriş ister.
fn req(method: &str, path: &str, body: Option<Value>) -> Res<Value> {
    let base = if path.starts_with(API) { path.to_owned() } else { format!("{API}{path}") };
    let tok = token();
    if tok.is_empty() && method != "GET" {
        return Err("önce SoundCloud'a giriş yap".into());
    }
    for fresh in [false, true] {
        let id = client_id()?;
        let url = format!("{base}{}client_id={id}", if base.contains('?') { "&" } else { "?" });
        let mut b = ureq::http::Request::builder()
            .method(method)
            .uri(&url)
            .header("User-Agent", UA)
            .header("Origin", SITE)
            .header("Referer", format!("{SITE}/"));
        if !tok.is_empty() {
            b = b.header("Authorization", format!("OAuth {tok}"));
        }
        let mut r = match (&body, method) {
            (Some(j), _) => HTTP.run(b.header("Content-Type", "application/json; charset=utf-8").body(j.to_string()).map_err(net)?),
            (None, "GET" | "DELETE") => HTTP.run(b.body(()).map_err(net)?),
            _ => HTTP.run(b.body(String::new()).map_err(net)?),
        }
        .map_err(net)?;
        let text = r.body_mut().with_config().limit(32 << 20).read_to_string().map_err(net)?;
        match r.status().as_u16() {
            200..=299 if text.trim().is_empty() => return Ok(json!({})),
            200..=299 => {
                let v: Value = serde_json::from_str(&text).map_err(|e| format!("SoundCloud yanıtı anlaşılamadı: {e}"))?;
                return Ok(if v.is_array() { json!({"collection": v}) } else { v });
            }
            // İstemci kimliği eskimiş olabilir: bir kez tazele.
            401 | 403 if !fresh => {
                let mut c = lock(&CLIENT);
                if c.as_ref() == Some(&id) {
                    *c = None;
                }
            }
            401 if !tok.is_empty() => {
                log("ERR", "SoundCloud oturumu geçersiz, tekrar giriş yap");
                return Err("SoundCloud oturumu sona ermiş: tekrar giriş yap".into());
            }
            c => return Err(format!("SoundCloud HTTP {c}")),
        }
    }
    unreachable!("ikinci denemede her yol döner")
}

/// next_href'leri izleyerek en çok `limit` öğe topla.
fn collect(first: &str, limit: usize) -> Res<Vec<Value>> {
    let mut out = vec![];
    let mut url = first.to_owned();
    while !url.is_empty() && out.len() < limit {
        let mut r = get(&url)?;
        let next = s(&r, "next_href");
        let Value::Array(a) = r["collection"].take() else { break };
        if a.is_empty() && next == url {
            break;
        }
        out.extend(a);
        url = if next.starts_with(API) { next } else { String::new() };
    }
    out.truncate(limit);
    Ok(out)
}

fn enc(q: &str) -> String {
    q.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Adresin yolunda kullanılacak kimlik: yalnız rakam (dışarıdan gelen metin yolu değiştiremesin).
fn num(id: &str) -> Res<&str> {
    let id = id.trim_start_matches("sc:");
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) { Ok(id) } else { Err("geçersiz SoundCloud kimliği".into()) }
}

// --- dönüştürme -----------------------------------------------------------------------------------------

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().map(str::trim).unwrap_or("").to_owned()
}

fn n(v: &Value, k: &str) -> i64 {
    v[k].as_i64().unwrap_or(0)
}

/// "-large" 100px → 500px.
fn big(u: &str) -> String {
    u.replace("-large.", "-t500x500.").replace("-small.", "-t500x500.")
}

fn or(a: String, b: impl FnOnce() -> String) -> String {
    if a.is_empty() { b() } else { a }
}

/// Eksik (yalnız kimlikli) nesnelerde None.
fn to_song(t: &Value) -> Option<Song> {
    let id = t["id"].as_i64().filter(|i| *i > 0)?;
    let title = Some(s(t, "title")).filter(|x| !x.is_empty())?;
    let ms = t["full_duration"].as_i64().or(t["duration"].as_i64()).unwrap_or(0);
    Some(Song {
        id: format!("sc:{id}"),
        title,
        artist: or(s(&t["publisher_metadata"], "artist"), || s(&t["user"], "username")),
        secs: ms / 1000,
        thumb: big(&or(s(t, "artwork_url"), || s(&t["user"], "avatar_url"))),
        ..Default::default()
    })
}

fn limited(t: &Value) -> Option<&'static str> {
    match t["policy"].as_str()? {
        "SNIP" if s(t, "monetization_model").contains("SUB_HIGH_TIER") => Some("go+"),
        "SNIP" | "BLOCK" => Some("geo"),
        _ => None,
    }
}

fn to_track(t: &Value) -> Option<Track> {
    Some(Track {
        song: to_song(t)?,
        plays: n(t, "playback_count"),
        likes: n(t, "likes_count"),
        reposts: n(t, "reposts_count"),
        comments: n(t, "comment_count"),
        genre: s(t, "genre"),
        created: s(t, "created_at"),
        waveform: s(t, "waveform_url"),
        user: to_user(&t["user"]),
        limited: limited(t),
        url: s(t, "permalink_url"),
        desc: s(t, "description"),
        commentable: t["commentable"].as_bool().unwrap_or(true),
        ..Default::default()
    })
}

fn to_user(u: &Value) -> User {
    User {
        id: format!("sc:{}", n(u, "id")),
        name: s(u, "username"),
        avatar: big(&s(u, "avatar_url")),
        followers: n(u, "followers_count"),
        tracks: n(u, "track_count"),
        city: s(u, "city"),
        verified: u["verified"] == true || u["badges"]["verified"] == true,
        url: s(u, "permalink_url"),
    }
}

fn to_list(p: &Value) -> List {
    let created = or(s(p, "release_date"), || s(p, "created_at"));
    List {
        id: format!("sc:{}", n(p, "id")),
        title: s(p, "title"),
        by: s(&p["user"], "username"),
        count: n(p, "track_count"),
        thumb: big(&or(s(p, "artwork_url"), || s(&p["user"], "avatar_url"))),
        album: p["is_album"] == true,
        likes: n(p, "likes_count"),
        reposts: n(p, "reposts_count"),
        genre: s(p, "genre"),
        year: created.chars().take(4).collect(),
        created,
    }
}

/// Parça, liste, kişi ya da bunları saran repost / geçmiş öğesi. Kişisel karışıklar ("Weekly") atlanır:
/// kimlikleri sürekli değişiyor.
fn entry(o: &Value) -> Option<Entry> {
    match o["kind"].as_str() {
        Some("track") => to_track(o).map(Entry::Track),
        Some("playlist") => Some(Entry::List(to_list(o))),
        Some("user") => Some(Entry::User(to_user(o))),
        _ => ["track", "playlist", "user"].iter().find(|k| o[**k]["id"].is_i64()).and_then(|k| match *k {
            "track" => to_track(&o["track"]).map(Entry::Track),
            "playlist" => Some(Entry::List(to_list(&o["playlist"]))),
            _ => Some(Entry::User(to_user(&o["user"]))),
        }),
    }
}

fn entries(first: &str, limit: usize) -> Res<Vec<Entry>> {
    Ok(collect(first, limit)?.iter().filter_map(entry).collect())
}

/// Tek sayfa; devamı `next`te.
pub fn page(url: &str) -> Res<Feed> {
    let r = get(url)?;
    let next = s(&r, "next_href");
    let items = r["collection"].as_array().into_iter().flatten().filter_map(entry).collect();
    Ok(Feed { items, next: if next.starts_with(API) { next } else { String::new() } })
}

/// Liste nesnelerindeki eksik parçaları (yalnız id) toplu doldur, sırayı koru.
fn fill(tracks: &Value) -> Res<Vec<Track>> {
    let ids: Vec<i64> = tracks.as_array().into_iter().flatten().map(|t| n(t, "id")).collect();
    let mut full: HashMap<i64, Track> = HashMap::new();
    let mut take = |a: &Value| full.extend(a.as_array().into_iter().flatten().filter_map(|t| Some((n(t, "id"), to_track(t)?))));
    take(tracks);
    let has: HashSet<i64> = tracks.as_array().into_iter().flatten().filter(|t| to_song(t).is_some()).map(|t| n(t, "id")).collect();
    let missing: Vec<String> = ids.iter().filter(|i| **i > 0 && !has.contains(i)).map(i64::to_string).collect();
    for chunk in missing.chunks(50) {
        take(&get(&format!("/tracks?ids={}", chunk.join(",")))?["collection"]);
    }
    Ok(ids.iter().filter_map(|i| full.get(i).cloned()).collect())
}

// --- sayfalar -----------------------------------------------------------------------------------------------

/// (kişiler ve parçalar, toplam). `filter` boşsa her şey.
pub fn search(q: &str, filter: &str) -> Res<(Vec<Entry>, i64)> {
    let kind = match filter {
        "songs" => "/tracks",
        "artists" => "/users",
        "albums" => "/albums",
        "playlists" => "/playlists_without_albums",
        _ => "",
    };
    let r = get(&format!("/search{kind}?q={}&limit={}", enc(q), if kind.is_empty() { 40 } else { 30 }))?;
    let items = r["collection"].as_array().into_iter().flatten().filter_map(entry).collect();
    Ok((items, n(&r, "total_results")))
}

/// Öneriler için benzer parçalar. Burada tam çalınamayanlar atlanır: YouTube'dan tahminle çalınırdı.
pub fn related(id: &str) -> Res<Vec<Song>> {
    let r = get(&format!("/tracks/{}/related?limit=40", num(id)?))?;
    Ok(r["collection"].as_array().into_iter().flatten().filter(|t| limited(t).is_none()).filter_map(to_song).collect())
}

/// Liste ya da albüm: bilgisi + bütün parçaları.
pub fn list(id: &str) -> Res<(List, Vec<Track>)> {
    let p = get(&format!("/playlists/{}?representation=full", num(id)?))?;
    Ok((to_list(&p), fill(&p["tracks"])?))
}

pub fn track(id: &str) -> Res<Track> {
    to_track(&get(&format!("/tracks/{}", num(id)?))?).ok_or_else(|| "parça bulunamadı".into())
}

pub fn artist(id: &str) -> Res<Artist> {
    let id = num(id)?;
    let u = get(&format!("/users/{id}"))?;
    let paths = ["toptracks", "tracks", "albums", "playlists_without_albums"].map(|p| format!("/users/{id}/{p}"));
    let [a, b, c, d] = paths;
    let urls = [a, b, c, d, format!("/stream/users/{id}/reposts")];
    // Bir sekme alınamazsa sayfa yine açılsın.
    let people = |p: &str| -> Vec<User> {
        let e = entries(&format!("/users/{id}/{p}?limit=12&linked_partitioning=1"), 12).unwrap_or_default();
        e.into_iter().filter_map(|e| if let Entry::User(u) = e { Some(u) } else { None }).collect()
    };
    std::thread::scope(|sc| {
        let tabs = urls.map(|u| sc.spawn(move || page(&format!("{u}?limit=20&linked_partitioning=1")).unwrap_or_default()));
        let related = sc.spawn(|| people("relatedartists"));
        let fans = sc.spawn(|| people("followers"));
        let b = &u["badges"];
        Ok(Artist {
            user: to_user(&u),
            full: s(&u, "full_name"),
            banner: s(&u["visuals"]["visuals"][0], "visual_url"),
            pro: ["pro", "pro_unlimited", "creator_mid_tier"].iter().any(|k| b[*k] == true),
            followings: n(&u, "followings_count"),
            desc: s(&u, "description"),
            tabs: tabs.map(|t| t.join().unwrap_or_default()),
            related: related.join().unwrap_or_default(),
            fans: fans.join().unwrap_or_default(),
            following: is_following(id),
        })
    })
}

/// Sitedeki kitaplık: son çalınanlar, beğeniler, listeler, albümler, takip edilenler, geçmiş.
pub fn library() -> Res<Library> {
    if !logged_in() {
        return Err("önce SoundCloud'a giriş yap".into());
    }
    let me = &my_id()?;
    let e = |path: String, limit: usize| entries(&format!("{path}&linked_partitioning=1"), limit).unwrap_or_default();
    std::thread::scope(|sc| {
        let recent = sc.spawn(|| e("/me/play-history/contexts?limit=12".into(), 12));
        let likes = sc.spawn(|| e(format!("/users/{me}/track_likes?limit=48"), 48));
        let lists = sc.spawn(|| e("/me/library/all?limit=50".into(), 200));
        let following = sc.spawn(|| e(format!("/users/{me}/followings?limit=48"), 48));
        let history = sc.spawn(|| e("/me/play-history/tracks?limit=48".into(), 48));
        let lists: Vec<Entry> = lists.join().unwrap_or_default().into_iter().filter(|e| matches!(e, Entry::List(_))).collect();
        let (albums, playlists) = lists.into_iter().partition(|e| matches!(e, Entry::List(l) if l.album));
        Ok(Library {
            recent: recent.join().unwrap_or_default(),
            likes: likes.join().unwrap_or_default(),
            playlists,
            albums,
            following: following.join().unwrap_or_default(),
            history: history.join().unwrap_or_default(),
        })
    })
}

/// Takip ettiklerinin paylaşımları ve repostları.
pub fn feed() -> Res<Vec<Track>> {
    if !logged_in() {
        return Ok(vec![]);
    }
    let r = get("/stream?limit=60")?;
    let items = r["collection"].as_array().into_iter().flatten();
    Ok(items
        .filter_map(|i| {
            let by = s(&i["user"], "username");
            Some(Track { by, repost: s(i, "type").contains("repost"), ..to_track(&i["track"])? })
        })
        .collect())
}

pub fn card(l: &List) -> Item {
    Item::List(Card { id: l.id.clone(), title: l.title.clone(), sub: l.by.clone(), thumb: l.thumb.clone() })
}

/// SoundCloud modunun ana sayfası (YouTube ana sayfasıyla aynı biçim).
pub fn home() -> Res<Vec<Shelf>> {
    let sec = |title: &str, strap: &str, items: Vec<Item>| Shelf { title: title.into(), strap: strap.into(), items, ..Default::default() };
    let mut out = vec![];
    if logged_in() {
        out.push(sec("Akışından", "takip ettiklerin", feed().unwrap_or_default().into_iter().take(30).map(|t| Item::Song(t.song)).collect()));
        let likes = my_id().and_then(|me| entries(&format!("/users/{me}/track_likes?limit=24&linked_partitioning=1"), 24)).unwrap_or_default();
        let songs = likes.into_iter().filter_map(|e| if let Entry::Track(t) = e { Some(Item::Song(t.song)) } else { None });
        out.push(sec("Beğendiklerin", &acc().get("name").unwrap_or_default(), songs.collect()));
        let lists = playlists().unwrap_or_default();
        let card = |l: &List| Item::List(Card { id: l.id.clone(), title: l.title.clone(), sub: "liste".into(), thumb: l.thumb.clone() });
        out.push(sec("Listelerin", "kitaplık", lists.iter().take(24).map(card).collect()));
    }
    // Keşfet: SoundCloud'un seçkileri (girişsiz de çalışır).
    match get("/mixed-selections?limit=10") {
        Ok(r) => out.extend(r["collection"].as_array().into_iter().flatten().map(|m| {
            let lists = m["items"]["collection"].as_array().into_iter().flatten().filter(|p| p["kind"] != "system-playlist" && p["id"].is_i64());
            let items = lists.map(to_list).map(|l| card(&l)).collect();
            sec(&or(s(m, "title"), || "Keşfet".into()), "SoundCloud", items)
        })),
        Err(e) if out.is_empty() => return Err(e),
        Err(_) => {}
    }
    out.retain(|s| !s.items.is_empty());
    Ok(out)
}

/// 0..1 arası 180 çubuk.
pub fn waveform(url: &str) -> Res<Vec<f32>> {
    if !["https://wave.sndcdn.com/", "https://wv.sndcdn.com/"].iter().any(|p| url.starts_with(p)) {
        return Err("dalga formu adresi tanınmadı".into());
    }
    let u = url.strip_suffix(".png").map_or(url.to_owned(), |b| format!("{b}.json"));
    let text = HTTP.get(&u).header("User-Agent", UA).call().map_err(net)?.body_mut().read_to_string().map_err(net)?;
    let v: Value = serde_json::from_str(&text).map_err(|_| "dalga formu okunamadı")?;
    let samples: Vec<f32> = v["samples"].as_array().into_iter().flatten().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
    Ok(bars(&samples, v["height"].as_f64().filter(|h| *h > 0.0).unwrap_or(140.0) as f32, 180))
}

fn bars(samples: &[f32], height: f32, n: usize) -> Vec<f32> {
    let len = samples.len();
    if len == 0 {
        return vec![];
    }
    (0..n)
        .map(|i| {
            let a = i * len / n;
            let b = ((i + 1) * len / n).max(a + 1).min(len);
            samples[a..b].iter().fold(0.0f32, |m, x| m.max(*x)) / height
        })
        .collect()
}

/// Zamanlı yorumlar (en yeniler önce).
pub fn comments(id: &str) -> Res<Vec<Comment>> {
    let all = collect(&format!("/tracks/{}/comments?threaded=0&filter_replies=0&limit=200&linked_partitioning=1", num(id)?), 600)?;
    Ok(all
        .iter()
        .map(|c| Comment {
            user: s(&c["user"], "username"),
            avatar: s(&c["user"], "avatar_url"),
            body: s(c, "body"),
            at: c["timestamp"].as_i64().unwrap_or(-1),
            created: s(c, "created_at"),
        })
        .collect())
}

// --- hesaba yazma ---------------------------------------------------------------------------------------------

/// Beğenilen parçalar ve takip edilenler; bir kez çekilir.
static MINE: Mutex<Option<(HashSet<i64>, HashSet<i64>)>> = Mutex::new(None);

fn mine<T>(f: impl FnOnce(&mut (HashSet<i64>, HashSet<i64>)) -> T) -> T {
    if lock(&MINE).is_none() && logged_in() {
        let ids = |path: &str| -> HashSet<i64> {
            let r = get(path).unwrap_or_default();
            r["collection"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect()
        };
        let follows = my_id().map(|me| ids(&format!("/users/{me}/followings/ids?limit=5000"))).unwrap_or_default();
        let v = (ids("/me/track_likes/ids?limit=5000"), follows);
        *lock(&MINE) = Some(v);
    }
    f(lock(&MINE).get_or_insert_default())
}

pub fn is_liked(id: &str) -> bool {
    num(id).ok().and_then(|i| i.parse().ok()).is_some_and(|i| mine(|m| m.0.contains(&i)))
}

fn is_following(id: &str) -> bool {
    num(id).ok().and_then(|i| i.parse().ok()).is_some_and(|i| mine(|m| m.1.contains(&i)))
}

fn put(set: &mut HashSet<i64>, id: &str, on: bool) {
    if let Ok(i) = id.parse() {
        if on { set.insert(i) } else { set.remove(&i) };
    }
}

pub fn like(id: &str, on: bool) -> Res<()> {
    let id = num(id)?;
    req(if on { "PUT" } else { "DELETE" }, &format!("/users/{}/track_likes/{id}", my_id()?), None)?;
    mine(|m| put(&mut m.0, id, on));
    log("SYS", if on { "SoundCloud: parça beğenildi" } else { "SoundCloud: parça beğenisi kaldırıldı" });
    Ok(())
}

pub fn follow(id: &str, on: bool) -> Res<()> {
    let id = num(id)?;
    req(if on { "POST" } else { "DELETE" }, &format!("/me/followings/{id}"), None)?;
    mine(|m| put(&mut m.1, id, on));
    log("SYS", format!("SoundCloud: {} ({id})", if on { "takip edildi" } else { "takip bırakıldı" }));
    Ok(())
}

pub fn comment(id: &str, body: &str, at_ms: i64) -> Res<()> {
    if body.trim().is_empty() {
        return Err("yorum boş".into());
    }
    let body: String = body.chars().take(1000).collect();
    req("POST", &format!("/tracks/{}/comments", num(id)?), Some(json!({"comment": {"body": body, "timestamp": at_ms.max(0)}})))?;
    log("SYS", "SoundCloud: yorum gönderildi");
    Ok(())
}

// --- eşitleme ---------------------------------------------------------------------------------------------------

/// Kitaplıktaki listeler (kendi listelerin + beğendiğin listeler / albümler).
fn playlists() -> Res<Vec<List>> {
    let mut out: Vec<List> = vec![];
    for e in entries("/me/library/all?limit=50&linked_partitioning=1", 5000)? {
        if let Entry::List(l) = e
            && !out.iter().any(|o| o.id == l.id) {
                out.push(l);
            }
    }
    Ok(out)
}

fn sync_likes() -> Res<usize> {
    let all = entries(&format!("/users/{}/track_likes?limit=200&linked_partitioning=1", my_id()?), 5000)?;
    let songs: Vec<Song> = all.into_iter().filter_map(|e| if let Entry::Track(t) = e { Some(t.song) } else { None }).collect();
    store::sync_playlist("sc:likes", "SoundCloud beğenilenler", &songs, "");
    Ok(songs.len())
}

/// Tek listeyi ("sc:<id>" ya da "sc:likes") hesaptan tazele.
pub fn sync_one(src: &str, name: &str, thumb: &str) -> Res<usize> {
    if src == "sc:likes" {
        return sync_likes();
    }
    let (_, tracks) = list(src)?;
    let songs: Vec<Song> = tracks.into_iter().map(|t| t.song).collect();
    store::sync_playlist(src, name, &songs, thumb);
    Ok(songs.len())
}

pub fn sync(progress: impl Fn(String)) -> Res<String> {
    if !logged_in() {
        return Err("önce SoundCloud'a giriş yap".into());
    }
    progress("beğenilenler".into());
    let mut songs = sync_likes()?;
    let lists = playlists()?;
    let mut done = 1;
    for (i, l) in lists.iter().enumerate() {
        progress(format!("{}/{} · {}", i + 1, lists.len(), l.title));
        match sync_one(&l.id, &l.title, &l.thumb) {
            Ok(n) => (songs, done) = (songs + n, done + 1),
            Err(e) => log("ERR", format!("SoundCloud listesi alınamadı ({}): {e}", l.title)),
        }
    }
    acc().set("syncedAt", &now_ms().to_string());
    log("SYS", format!("SoundCloud eşitlendi: {done} liste, {songs} şarkı"));
    Ok(format!("SoundCloud: {done} liste · {songs} şarkı"))
}

// --- akış ----------------------------------------------------------------------------------------------------------

/// None: burada tam çalınamıyor (ülke engeli ya da yalnız şifreli akış); [`video_for`] ile YouTube'dan bulunur.
pub fn stream(id: &str) -> Res<Option<Stream>> {
    let t = get(&format!("/tracks/{}", num(id)?))?;
    let Some((url, ext, _)) = pick(&t) else { return Ok(None) };
    let auth = s(&t, "track_authorization");
    let sep = if url.contains('?') { "&" } else { "?" };
    let url = if auth.is_empty() { url } else { format!("{url}{sep}track_authorization={auth}") };
    if !url.starts_with(API) {
        return Err("SoundCloud: akış adresi tanınmadı".into()); // oturum anahtarı başka siteye gitmesin
    }
    let url = s(&get(&url)?, "url");
    if url.is_empty() { Err("SoundCloud: akış adresi alınamadı".into()) } else { Ok(Some(Stream { url, ext })) }
}

/// Önizleme olmayan, şifresiz en iyi akış: önce doğrudan dosya; sonra kalite, AAC > MP3 > Opus, bit hızı.
fn pick(t: &Value) -> Option<(String, &'static str, bool)> {
    let f = |o: &Value, k: &str| s(&o["format"], k);
    let codec = |o: &Value| match f(o, "mime_type") {
        m if m.contains("mp4") => 3,
        m if m.contains("mpeg") => 2,
        _ => 1,
    };
    let rate = |o: &Value| -> i64 {
        let p = s(o, "preset");
        p.split('_').find_map(|x| x.strip_suffix('k')?.parse().ok()).unwrap_or(0)
    };
    let all = t["media"]["transcodings"].as_array()?;
    let best = all
        .iter()
        // "abr_*" uyarlamalı ana listeler bu API ile açılmıyor; protokol adında "encrypted" geçenler şifreli.
        .filter(|o| o["snipped"] != true && !s(o, "url").is_empty() && !s(o, "preset").starts_with("abr") && !f(o, "mime_type").contains("mpegurl"))
        .filter(|o| matches!(f(o, "protocol").as_str(), "progressive" | "hls"))
        .max_by_key(|o| (f(o, "protocol") == "progressive", s(o, "quality") == "hq", codec(o), rate(o)))?;
    let ext = match codec(best) {
        3 => "m4a",
        2 => "mp3",
        _ => "opus",
    };
    Some((s(best, "url"), ext, f(best, "protocol") == "hls"))
}

// --- YouTube karşılığı ------------------------------------------------------------------------------------------------

/// Burada çalınamayan parça için aynı şarkının YouTube kimliği. Arayüz parçayı SoundCloud parçası olarak
/// göstermeye devam eder; yalnız ses oradan gelir. Bulunan hatırlanır.
pub fn video_for(sg: &Song) -> Res<String> {
    if let Some(v) = SCYT.get(&sg.id).filter(|v| !v.is_empty()) {
        return Ok(v);
    }
    let Some((_, vid)) = same_on_youtube(sg)?.filter(|b| b.0 >= 0.5) else {
        return Err("SoundCloud'da burada çalınamıyor, YouTube'da da bulunamadı".into());
    };
    SCYT.set(&sg.id, &vid);
    log("SYS", format!("{}: SoundCloud'da engelli, YouTube'dan çalınıyor", sg.title));
    Ok(vid)
}

/// Aynı şarkının YouTube'daki en yakın karşılığı: (benzerlik 0–2, kimlik).
pub fn same_on_youtube(sg: &Song) -> Res<Option<(f64, String)>> {
    static NOISE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)[\[(](official|audio|video|lyrics?|visuali[sz]er|hd|hq|free download|out now)[^\])]*[\])]").unwrap());
    let title = NOISE.replace_all(&sg.title, "").split_whitespace().collect::<Vec<_>>().join(" ");
    // Başlık çoğu zaman "Sanatçı - Parça"; öyleyse sanatçıyı tekrar ekleme.
    let q = if title.contains(" - ") { title.clone() } else { format!("{} {title}", sg.artist) };
    let found = yt::search_songs(&q)?;
    let best = found.iter().take(10).map(|c| (score(sg, &title, c), c)).max_by(|a, b| a.0.total_cmp(&b.0));
    Ok(best.and_then(|(n, c)| Some((n, c.video_id()?.to_owned()))))
}

/// Ad benzerliği + süre yakınlığı; süresi çok farklı olan (başka sürüm) elenir.
fn score(sg: &Song, title: &str, c: &Song) -> f64 {
    let want = words(&format!("{title} {}", sg.artist));
    let have = words(&format!("{} {}", c.title, c.artist));
    if want.is_empty() || have.is_empty() {
        return 0.0;
    }
    let same = want.intersection(&have).count() as f64 / want.len() as f64;
    let time = match (sg.secs - c.secs).abs() {
        _ if sg.secs <= 0 || c.secs <= 0 => 0.0,
        0..=4 => 1.0,
        5..=12 => 0.6,
        13..=30 => 0.1,
        _ => -0.8,
    };
    same + time
}

pub fn words(t: &str) -> HashSet<String> {
    // shortcut: yalnız Latin aksanları; başka yazılar olduğu gibi karşılaştırılır.
    const FROM: &str = "çğışöüâîûáéíóúàèìòùäëïñãõåêô";
    const TO: &str = "cgisouaiuaeiouaeiouaeinaoaeo";
    let fold = |c: char| FROM.chars().position(|f| f == c).and_then(|i| TO.chars().nth(i)).unwrap_or(c);
    let t: String = t.to_lowercase().replace('\u{307}', "").chars().map(fold).collect();
    let skip = ["feat", "ft", "the", "and", "ve", "official", "audio", "video", "remastered", "remaster"];
    t.split(|c: char| !c.is_alphanumeric()).filter(|w| (w.chars().count() > 1 || w.parse::<u8>().is_ok()) && !skip.contains(w)).map(Into::into).collect()
}

/// Yereldeki beğeniyi de işaretle.
pub fn set_local_like(id: &str, on: bool) {
    if song(id).is_some() {
        edit(|l| if let Some(x) = l.songs.get_mut(id) { x.liked = on });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_playable_stream() {
        let tr = |url: &str, proto: &str, mime: &str, preset: &str, q: &str, snip: bool| {
            json!({"url": url, "preset": preset, "quality": q, "snipped": snip, "format": {"protocol": proto, "mime_type": mime}})
        };
        let t = |v: Vec<Value>| json!({"media": {"transcodings": v}});
        let aac = || tr("aac", "hls", "audio/mp4; codecs=\"mp4a.40.2\"", "aac_160k", "sq", false);
        let mp3 = || tr("mp3", "hls", "audio/mpeg", "mp3_1_0", "sq", false);
        let drm = tr("drm", "ctr-encrypted-hls", "audio/mp4", "aac_256k", "hq", false);
        assert_eq!(pick(&t(vec![mp3(), drm.clone(), aac(), tr("abr", "hls", "audio/mpegurl", "abr_sq", "sq", false)])), Some(("aac".into(), "m4a", true)));
        assert_eq!(pick(&t(vec![aac(), tr("dosya", "progressive", "audio/mpeg", "mp3_0_0", "sq", false)])), Some(("dosya".into(), "mp3", false)));
        assert_eq!(pick(&t(vec![drm, tr("kisa", "progressive", "audio/mpeg", "mp3", "sq", true)])), None);
    }

    #[test]
    fn matches_same_song_on_youtube() {
        let sg = |t: &str, a: &str, secs| Song { title: t.into(), artist: a.into(), secs, ..Default::default() };
        let want = sg("Gülşen - Bangır Bangır", "gulsenofficial", 200);
        let ok = score(&want, &want.title, &sg("Bangır Bangır", "Gülşen", 201));
        assert!(ok >= 1.5, "{ok}");
        assert!(score(&want, &want.title, &sg("Bangır Bangır (Remix)", "Gülşen", 300)) < 0.5);
        assert!(score(&want, &want.title, &sg("Başka Şarkı", "Başkası", 500)) < 0.0);
    }

    #[test]
    fn helpers() {
        assert_eq!(bars(&[0.0, 70.0, 140.0, 35.0], 140.0, 2), vec![0.5, 1.0]);
        assert_eq!(bars(&[140.0], 140.0, 3), vec![1.0; 3]);
        assert_eq!(enc("a b&ş"), "a%20b%26%C5%9F");
        assert!(num("sc:12").is_ok() && num("sc:1/../me").is_err() && num("").is_err());
        assert!(to_song(&json!({"id": 5})).is_none(), "eksik nesne şarkı sayılmamalı");
    }

    /// Gerçek SoundCloud'a karşı, girişsiz: `cargo test -- --ignored`
    #[test]
    #[ignore = "ağ gerekir"]
    fn live() {
        let (all, total) = search("flume", "").unwrap();
        assert!(total > 100 && all.len() > 5);
        let (users, _) = search("flume", "artists").unwrap();
        let Entry::User(u) = &users[0] else { panic!("kişi değil") };
        let a = artist(&u.id).unwrap();
        assert!(!a.user.name.is_empty() && a.tabs[1].items.len() > 3 && !a.tabs[1].next.is_empty(), "{:?}", a.user);
        assert!(!page(&a.tabs[1].next).unwrap().items.is_empty());
        let (lists, _) = search("lofi", "playlists").unwrap();
        let Entry::List(l) = &lists[0] else { panic!("liste değil") };
        let (info, tracks) = list(&l.id).unwrap();
        assert!(!info.title.is_empty() && tracks.len() as i64 >= info.count.min(200) / 2, "{} / {}", tracks.len(), info.count);
        let (songs, _) = search("lofi hip hop", "songs").unwrap();
        let t: Vec<&Track> = songs.iter().filter_map(|e| if let Entry::Track(t) = e { Some(t) } else { None }).collect();
        let t = t.iter().find(|t| t.limited.is_none() && t.comments > 0).unwrap();
        assert!(waveform(&t.waveform).unwrap().iter().any(|b| *b > 0.2));
        assert!(!comments(&t.song.id).unwrap().is_empty());
        assert!(!related(&t.song.id).unwrap().is_empty());
        let st = stream(&t.song.id).unwrap().expect("akış");
        assert!(st.url.starts_with("https://"));
        assert!(!home().unwrap().is_empty());
        let vid = video_for(&Song { id: "sc:0".into(), title: "Radiohead - Creep".into(), artist: "xl".into(), secs: 238, ..Default::default() }).unwrap();
        assert_eq!(vid.len(), 11);
    }
}
