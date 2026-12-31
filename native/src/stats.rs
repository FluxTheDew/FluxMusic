//! Dinleme istatistikleri: neyi, ne zaman, ne kadar dinledin. Yalnız bu bilgisayarda sayılır (stats.db),
//! hiçbir yere gönderilmez. Süre çalarken gerçekten duyulan süredir; duraklatma ve bekleme sayılmaz.

use crate::os;
use crate::store::{Res, dir, lock, log, now_ms, song};
use rusqlite::{Connection, params};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Bundan kısası şarkı atlarken geçilmiştir, hiç yazılmaz.
const LEAST: i64 = 5_000;
/// Bu kadar ya da şarkının yarısı duyulduysa "bir kez dinlendi" sayılır.
const PLAYED: i64 = 30_000;

static DB: Mutex<Option<Connection>> = Mutex::new(None);
static REV: AtomicU64 = AtomicU64::new(1);

/// Yeni dinleme yazıldıkça artar.
pub fn rev() -> u64 {
    REV.load(Relaxed)
}

fn with<T>(f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Res<T> {
    let mut db = lock(&DB);
    if db.is_none() {
        let c = Connection::open(dir().join("stats.db")).map_err(|e| e.to_string())?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS plays(id INTEGER PRIMARY KEY, song TEXT NOT NULL, title TEXT NOT NULL, artist TEXT NOT NULL,
               at INTEGER NOT NULL, ms INTEGER NOT NULL, counted INTEGER NOT NULL);",
        )
        .map_err(|e| e.to_string())?;
        *db = Some(c);
    }
    f(db.as_ref().ok_or("istatistik dosyası açılamadı")?).map_err(|e| e.to_string())
}

/// Bütün geçmişi sil.
pub fn clear() -> Res<()> {
    with(|c| c.execute("DELETE FROM plays", []))?;
    REV.fetch_add(1, Relaxed);
    Ok(())
}

// --- sayaç -------------------------------------------------------------------------------------------

/// Çalar her turda [`Meter::tick`] der; çalan şarkının duyulan süresi birikir.
#[derive(Default)]
pub struct Meter {
    cur: Option<Open>,
    last: Option<Instant>,
}

struct Open {
    song: String,
    turn: u64,
    at: i64,
    ms: i64,
    dur: i64,
    row: Option<i64>,
    saved: i64,
}

impl Meter {
    /// `turn` her yeni yüklemede değişir. `playing`: şu an gerçekten ses geliyor.
    pub fn tick(&mut self, id: Option<&str>, turn: u64, playing: bool, pos: i64, dur: i64) {
        let gone = self.last.replace(Instant::now()).map_or(Duration::ZERO, |t| t.elapsed());
        self.step(id, turn, playing, pos, dur, gone);
    }

    fn step(&mut self, id: Option<&str>, turn: u64, playing: bool, pos: i64, dur: i64, gone: Duration) {
        if let Some(o) = &mut self.cur
            && (o.turn != turn || Some(o.song.as_str()) != id)
        {
            // Videoya geçmek ya da kopan bağlantı aynı şarkıyı ortasından yeniden yükler: aynı dinleme.
            if Some(o.song.as_str()) == id && pos > LEAST {
                o.turn = turn;
            } else {
                self.finish();
            }
        }
        let Some(id) = id.filter(|_| playing) else { return };
        let o = self.cur.get_or_insert_with(|| Open { song: id.into(), turn, at: now_ms(), ms: 0, dur, row: None, saved: 0 });
        // Bilgisayar uyuduysa aradaki süre dinlenmedi.
        o.ms += gone.as_millis().min(1000) as i64;
        o.dur = dur;
        if o.ms >= LEAST && (o.row.is_none() || o.ms - o.saved >= 10_000) {
            o.save();
        }
    }

    /// Süren dinlemeyi kapat.
    pub fn finish(&mut self) {
        if let Some(mut o) = self.cur.take().filter(|o| o.ms >= LEAST) {
            o.save();
            REV.fetch_add(1, Relaxed);
        }
    }
}

impl Open {
    fn save(&mut self) {
        let counted = self.ms >= PLAYED || self.dur > 0 && self.ms * 2 >= self.dur;
        self.saved = self.ms;
        let r = match self.row {
            Some(r) => with(|c| c.execute("UPDATE plays SET ms = ?1, counted = ?2 WHERE id = ?3", params![self.ms, counted, r])).map(|_| r),
            None => {
                let s = song(&self.song).unwrap_or_default();
                with(|c| {
                    c.execute(
                        "INSERT INTO plays(song, title, artist, at, ms, counted) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![self.song, s.title, s.artist, self.at, self.ms, counted],
                    )?;
                    Ok(c.last_insert_rowid())
                })
            }
        };
        match r {
            Ok(r) => self.row = Some(r),
            Err(e) => log("ERR", format!("istatistik yazılamadı: {e}")),
        }
    }
}

// --- sayfa -------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Range {
    Week,
    #[default]
    Month,
    Year,
    All,
}

/// Bir dinleme; zamanı yerel takvime göre.
struct Play {
    song: String,
    title: String,
    artist: String,
    ms: i64,
    counted: bool,
    /// 1970'ten beri gün.
    day: i64,
    hour: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Top {
    /// Şarkının kimliği; sanatçıda en çok dinlenen şarkısınınki (kapağı için).
    pub song: String,
    pub title: String,
    pub artist: String,
    pub plays: i64,
    pub ms: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub label: String,
    pub full: String,
    pub ms: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub range: Range,
    /// Hiç kayıt yok.
    pub empty: bool,
    /// İlk dinlemenin günü, ör. "3 Ocak 2027".
    pub since: String,
    pub ms: i64,
    /// Önceki eşit dönem; "tümü"nde ve o dönem hiç dinlenmediyse yok.
    pub before: Option<i64>,
    pub plays: i64,
    pub songs: usize,
    /// Bu dönemde ilk kez dinlenen şarkılar.
    pub fresh: usize,
    pub artists: usize,
    /// Arka arkaya dinlenen günler: süren ve en uzun.
    pub streak: (i64, i64),
    pub bars: Vec<Bar>,
    pub top_songs: Vec<Top>,
    pub top_artists: Vec<Top>,
    /// `hours[gün * 24 + saat]` ms; gün 0 = Pazartesi.
    pub hours: Vec<i64>,
}

pub const MONTHS: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
pub const DAYS: [&str; 7] = ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"];
/// İlk üç harf yetmez: Pazar ile Pazartesi, Cuma ile Cumartesi karışır.
pub const SHORT_DAYS: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];

pub fn load(range: Range) -> Res<Stats> {
    let rows = with(|c| {
        let mut st = c.prepare("SELECT song, title, artist, at, ms, counted FROM plays ORDER BY at")?;
        let rows = st.query_map([], |r| {
            let t = os::local_time(r.get(3)?);
            Ok(Play { song: r.get(0)?, title: r.get(1)?, artist: r.get(2)?, ms: r.get(4)?, counted: r.get(5)?, day: day_of(t.year.into(), t.month.into(), t.day.into()), hour: t.hour as usize % 24 })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
    })?;
    let t = os::local_time(now_ms());
    Ok(shape(&rows, range, day_of(t.year.into(), t.month.into(), t.day.into())))
}

fn shape(all: &[Play], range: Range, today: i64) -> Stats {
    let first = all.iter().map(|p| p.day).min();
    let month = |d: i64| {
        let (y, m, _) = date_of(d);
        y * 12 + m - 1
    };
    // Kaçıncı dönem geride: 0 bu dönem, 1 bir önceki.
    let age = |d: i64| match range {
        Range::Week => (today - d).max(0) / 7,
        Range::Month => (today - d).max(0) / 30,
        Range::Year => (month(today) - month(d)).max(0) / 12,
        Range::All => 0,
    };
    let now: Vec<&Play> = all.iter().filter(|p| age(p.day) == 0).collect();
    let before: i64 = all.iter().filter(|p| age(p.day) == 1).map(|p| p.ms).sum();
    let older: HashSet<&str> = all.iter().filter(|p| age(p.day) > 0).map(|p| p.song.as_str()).collect();

    let mut hours = vec![0; 7 * 24];
    let mut songs: HashMap<&str, Top> = HashMap::new();
    for p in &now {
        hours[(p.day + 3).rem_euclid(7) as usize * 24 + p.hour] += p.ms;
        let t = songs.entry(&p.song).or_insert_with(|| Top { song: p.song.clone(), title: p.title.clone(), artist: p.artist.clone(), ..Default::default() });
        t.plays += i64::from(p.counted);
        t.ms += p.ms;
    }
    let fresh = songs.keys().filter(|s| !older.contains(*s)).count();
    let songs = ranked(songs.into_values().collect());
    let artists = artists(&songs);
    Stats {
        range,
        empty: all.is_empty(),
        since: first.map_or_else(String::new, long_date),
        ms: now.iter().map(|p| p.ms).sum(),
        before: (before > 0).then_some(before),
        plays: now.iter().filter(|p| p.counted).count() as i64,
        songs: songs.len(),
        fresh,
        artists: artists.len(),
        streak: streak(all, today),
        bars: bars(&now, range, first.unwrap_or(today), today),
        top_songs: songs.into_iter().take(10).collect(),
        top_artists: artists.into_iter().take(10).collect(),
        hours,
    }
}

/// En çok dinlenen önce.
fn ranked(mut v: Vec<Top>) -> Vec<Top> {
    v.sort_by(|a, b| (b.plays, b.ms, &a.title).cmp(&(a.plays, a.ms, &b.title)));
    v
}

/// "A, B & C" ortak işi, tek başına da dinlenmiş her sanatçıya yazılır; hiçbiri öyle değilse
/// bütünü tek addır ("Simon & Garfunkel", "Tyler, The Creator").
fn artists(songs: &[Top]) -> Vec<Top> {
    let known: HashSet<&str> = songs.iter().map(|s| s.artist.trim()).collect();
    let mut by: HashMap<&str, Top> = HashMap::new();
    for s in songs.iter().filter(|s| !s.artist.trim().is_empty()) {
        let whole = s.artist.trim();
        let mut names: Vec<&str> = whole.split(", ").flat_map(|p| p.split(" & ")).flat_map(|p| p.split(" ve ")).map(str::trim).filter(|p| *p != whole && known.contains(p)).collect();
        if names.is_empty() {
            names.push(whole);
        }
        names.dedup();
        for n in names {
            // Şarkılar çoktan aza: ilk gelen sanatçının en çok dinlenen şarkısı.
            let t = by.entry(n).or_insert_with(|| Top { song: s.song.clone(), title: n.into(), ..Default::default() });
            t.plays += s.plays;
            t.ms += s.ms;
        }
    }
    ranked(by.into_values().collect())
}

/// (süren, en uzun). Bugün henüz bitmedi: dün dinlendiyse seri sürüyor.
fn streak(all: &[Play], today: i64) -> (i64, i64) {
    let mut days: Vec<i64> = all.iter().map(|p| p.day).collect();
    days.sort_unstable();
    days.dedup();
    let (mut run, mut best, mut prev) = (0, 0, i64::MIN);
    for d in days {
        run = if d - 1 == prev { run + 1 } else { 1 };
        best = best.max(run);
        prev = d;
    }
    (if prev >= today - 1 { run } else { 0 }, best)
}

/// Gün, ay ya da (uzun geçmişte) yıl başına bir çubuk; boş olanlar da durur.
fn bars(now: &[&Play], range: Range, first: i64, today: i64) -> Vec<Bar> {
    let ym = |d: i64| {
        let (y, m, _) = date_of(d);
        y * 12 + m - 1
    };
    let (from, by) = match range {
        Range::Week => (today - 6, 'd'),
        Range::Month => (today - 29, 'd'),
        Range::Year => (ym(today) - 11, 'm'),
        Range::All if today - first < 31 => (first.max(today - 30), 'd'),
        Range::All if ym(today) - ym(first) < 24 => (ym(first), 'm'),
        Range::All => (date_of(first).0, 'y'),
    };
    let slot = |d: i64| match by {
        'd' => d,
        'm' => ym(d),
        _ => date_of(d).0,
    };
    let mut sums = vec![0; (slot(today) - from + 1).max(1) as usize];
    for p in now {
        if let Some(s) = usize::try_from(slot(p.day) - from).ok().and_then(|i| sums.get_mut(i)) {
            *s += p.ms;
        }
    }
    let name = |k: i64| match by {
        'd' if range == Range::Week => (SHORT_DAYS[(k + 3).rem_euclid(7) as usize].into(), long_date(k)),
        'd' => (date_of(k).2.to_string(), long_date(k)),
        'm' => {
            let m = MONTHS[k.rem_euclid(12) as usize];
            (m.chars().take(3).collect(), format!("{m} {}", k.div_euclid(12)))
        }
        _ => (k.to_string(), k.to_string()),
    };
    sums.into_iter()
        .enumerate()
        .map(|(i, ms)| {
            let (label, full) = name(from + i as i64);
            Bar { label, full, ms }
        })
        .collect()
}

fn long_date(d: i64) -> String {
    let (y, m, d) = date_of(d);
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

/// Takvim günü → 1970'ten beri gün (Gregoryen; mart başlangıçlı yıl hesabı).
fn day_of(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn date_of(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// Çizim denemesi için geçmiş uydur.
#[cfg(all(test, target_os = "linux"))]
pub fn pretend(rows: &[(String, i64, i64)]) {
    with(|c| {
        for (id, at, ms) in rows {
            let s = song(id).unwrap_or_default();
            c.execute("INSERT INTO plays(song, title, artist, at, ms, counted) VALUES (?1, ?2, ?3, ?4, ?5, 1)", params![id, s.title, s.artist, at, ms])?;
        }
        Ok(())
    })
    .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(song: &str, artist: &str, day: i64, hour: usize, secs: i64) -> Play {
        Play { song: song.into(), title: song.into(), artist: artist.into(), ms: secs * 1000, counted: secs >= 30, day, hour }
    }

    #[test]
    fn calendar_roundtrip() {
        assert_eq!((day_of(1970, 1, 1), day_of(2000, 3, 1), day_of(2024, 2, 29)), (0, 11_017, 19_782));
        for d in (-800_000..800_000).step_by(137) {
            let (y, m, dd) = date_of(d);
            assert_eq!(day_of(y, m, dd), d);
        }
    }

    #[test]
    fn windows_tops_streaks_and_hours() {
        let today = day_of(2026, 12, 31); // Perşembe
        let all = [
            play("eski", "A", today - 40, 9, 200),
            play("a", "A", today - 8, 9, 100),
            play("a", "A", today - 2, 9, 200),
            play("b", "B", today - 1, 23, 200),
            play("c", "A, B", today, 23, 200),
            play("d", "Simon & Garfunkel", today, 23, 10),
        ];
        let w = shape(&all, Range::Week, today);
        assert_eq!((w.ms, w.before, w.plays, w.songs, w.fresh), (610_000, Some(100_000), 3, 4, 3));
        assert_eq!((w.bars.len(), w.bars[6].label.as_str(), w.bars[6].ms), (7, "Per", 210_000));
        assert_eq!(w.streak, (3, 3));
        assert_eq!(w.hours[3 * 24 + 23], 210_000);
        // Ortak şarkı ikisine de yazılır; "Simon & Garfunkel" bölünmez.
        let names: Vec<_> = w.top_artists.iter().map(|a| (a.title.as_str(), a.plays)).collect();
        assert_eq!((names.len(), names[2]), (3, ("Simon & Garfunkel", 0)));
        assert!(names[..2].iter().all(|n| n.1 == 2));
        let y = shape(&all, Range::Year, today);
        assert_eq!((y.bars.len(), y.bars[11].full.as_str(), y.before), (12, "Aralık 2026", None));
        assert_eq!(shape(&all, Range::All, today).bars.len(), 2);
        assert_eq!(shape(&all, Range::All, today + 5).streak, (0, 3));
        assert!(shape(&[], Range::Month, today).empty);
    }

    #[test]
    fn meter_counts_only_heard_time() {
        let mut m = Meter::default();
        let s = Duration::from_secs(1);
        for i in 0..40 {
            m.step(Some("x:sayac"), 1, i % 2 == 0, i * 500, 100_000, s);
        }
        // Videoya geçiş aynı dinlemeyi sürdürür; uyku sayılmaz.
        m.step(Some("x:sayac"), 2, true, 20_000, 100_000, Duration::from_secs(9000));
        // Baştan yeniden çalmak yeni dinlemedir; 5 saniyeden kısası yazılmaz.
        m.step(Some("x:sayac"), 3, true, 0, 100_000, s);
        m.finish();
        let rows = with(|c| c.prepare("SELECT ms, counted FROM plays WHERE song = 'x:sayac'")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<(i64, bool)>>>());
        assert_eq!(rows.unwrap(), [(21_000, false)]);
    }
}
