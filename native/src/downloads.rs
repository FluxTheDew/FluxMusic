//! Çevrimdışı dinlemek için indirme. Yarıda kalan .part dosyası kaldığı yerden devam eder.

use crate::store::{Res, Song, edit, lock, log, music_dir, song};
use crate::{sc, yt};
use crate::yt::HTTP;
use regex::Regex;
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::{BufRead, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Wait,
    Run(u8),
    Done,
    Failed(String),
}

#[derive(Clone)]
pub struct Job {
    pub id: String,
    pub title: String,
    pub status: Status,
}

static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
/// YouTube uzun istekleri yavaşlatıyor; parça parça hızlı iner.
const CHUNK: u64 = 1 << 20;
const WORKERS: usize = 2;

pub fn jobs() -> Vec<Job> {
    lock(&JOBS).iter().cloned().collect()
}

fn set(id: &str, status: Status) {
    if let Some(j) = lock(&JOBS).iter_mut().find(|j| j.id == id && j.active()) {
        j.status = status;
    }
}

/// Sıraya al; kaç yeni indirme eklendiğini döner.
pub fn enqueue(ids: &[String]) -> usize {
    let songs: Vec<Song> = ids.iter().filter_map(|i| song(i)).filter(|s| s.remote() && !s.offline()).collect();
    let mut jobs = lock(&JOBS);
    let mut added = 0;
    for s in songs {
        if jobs.iter().any(|j| j.id == s.id && j.active()) {
            continue;
        }
        jobs.retain(|j| j.id != s.id);
        jobs.push_back(Job { id: s.id, title: s.title, status: Status::Wait });
        added += 1;
    }
    let running = jobs.iter().filter(|j| matches!(j.status, Status::Run(_))).count();
    for _ in running..WORKERS.min(running + added) {
        std::thread::spawn(work);
    }
    added
}

/// Bitenleri ve olmayanları listeden at.
pub fn clear_finished() {
    lock(&JOBS).retain(|j| j.active());
}

/// Sürenler sıradaki parçada durur; .part dosyası sonraki denemede kaldığı yerden devam eder.
pub fn cancel_all() {
    for j in lock(&JOBS).iter_mut().filter(|j| j.active()) {
        j.status = Status::Failed(CANCELLED.into());
    }
}

const CANCELLED: &str = "iptal";

impl Job {
    pub fn active(&self) -> bool {
        matches!(self.status, Status::Wait | Status::Run(_))
    }
}

/// İndirme sürüyorsa ilerlemesini yaz; durdurulduysa hata.
fn progress(id: &str, pct: u8) -> Res<()> {
    match lock(&JOBS).iter_mut().find(|j| j.id == id) {
        Some(j) if matches!(j.status, Status::Run(_)) => {
            j.status = Status::Run(pct);
            Ok(())
        }
        _ => Err(CANCELLED.into()),
    }
}

fn work() {
    loop {
        let id = {
            let mut jobs = lock(&JOBS);
            let running = jobs.iter().filter(|j| matches!(j.status, Status::Run(_))).count();
            let Some(j) = jobs.iter_mut().find(|j| j.status == Status::Wait).filter(|_| running < WORKERS) else { return };
            j.status = Status::Run(0);
            j.id.clone()
        };
        let done = match song(&id) {
            Some(s) => download(&s),
            None => Err("şarkı kitaplıkta yok".into()),
        };
        set(&id, match done {
            Ok(()) => Status::Done,
            Err(e) => {
                if e != CANCELLED {
                    log("ERR", format!("indirilemedi: {e}"));
                }
                Status::Failed(e)
            }
        });
    }
}

fn download(s: &Song) -> Res<()> {
    let dir = music_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("klasör açılamadı: {e}"))?;
    // SoundCloud'da burada tam inmeyen parça: aynı şarkı YouTube'dan.
    let match_id;
    let v = match s.video_id() {
        Some(v) => v,
        None => {
            if let Some(st) = sc::stream(&s.id)? {
                return download_sc(s, &st, &dir);
            }
            match_id = sc::video_for(s)?;
            &match_id
        }
    };
    let mut st = yt::audio(v)?;
    let base = format!("{} [{v}]", file_name(s));
    let part = dir.join(format!("{base}.{}.part", st.ext));
    if let Err(e) = fetch(&st, &part, &s.id) {
        if e == CANCELLED {
            return Err(e);
        }
        // Adresin süresi dolmuş olabilir: tazesiyle bir kez daha, kaldığı yerden.
        yt::forget(v);
        let fresh = yt::audio(v).map_err(|_| e)?;
        if fresh.ext != st.ext || fresh.len != st.len {
            let _ = std::fs::remove_file(&part);
        }
        st = fresh;
        let part = dir.join(format!("{base}.{}.part", st.ext));
        fetch(&st, &part, &s.id)?;
    }
    let dest = dir.join(format!("{base}.{}", st.ext));
    finish(s, &dir.join(format!("{base}.{}.part", st.ext)), &dest)
}

fn finish(s: &Song, part: &Path, dest: &Path) -> Res<()> {
    std::fs::rename(part, dest).map_err(|e| format!("dosya taşınamadı: {e}"))?;
    let path = dest.to_string_lossy().into_owned();
    edit(|l| if let Some(x) = l.songs.get_mut(&s.id) { x.file = Some(path) });
    let kb = dest.metadata().map_or(0, |m| m.len()) / 1024;
    log("DL", format!("{} ▸ indirildi ({kb} KB)", s.title));
    Ok(())
}

/// ffmpeg hem HLS'yi hem doğrudan dosyayı yeniden kodlamadan tek dosyaya yazar.
fn download_sc(s: &Song, st: &sc::Stream, dir: &Path) -> Res<()> {
    let base = format!("{} [{}]", file_name(s), s.id.replace(':', "_"));
    let (part, dest) = (dir.join(format!("{base}.{}.part", st.ext)), dir.join(format!("{base}.{}", st.ext)));
    let fmt = match st.ext {
        "mp3" => "mp3",
        "opus" => "ogg",
        _ => "ipod",
    };
    let mut c = crate::os::command("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-progress", "pipe:1", "-y", "-i", &st.url, "-vn", "-c", "copy", "-f", fmt])
        .arg(&part)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("ffmpeg açılamadı (kurulu mu?): {e}"))?;
    for line in std::io::BufReader::new(c.stdout.take().ok_or("ffmpeg çıktısı yok")?).lines().map_while(Result::ok) {
        let us = line.strip_prefix("out_time_us=").and_then(|u| u.parse::<i64>().ok());
        let Some(us) = us.filter(|_| s.secs > 0) else { continue };
        if let Err(e) = progress(&s.id, (us / 10_000 / s.secs).clamp(0, 100) as u8) {
            let _ = c.kill();
            let _ = c.wait();
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    }
    let ok = c.wait().map_err(|e| e.to_string())?;
    if !ok.success() || part.metadata().map_or(0, |m| m.len()) == 0 {
        let _ = std::fs::remove_file(&part);
        return Err("ffmpeg indiremedi".into());
    }
    finish(s, &part, &dest)
}

fn fetch(st: &yt::Stream, part: &Path, id: &str) -> Res<()> {
    let io = |e: std::io::Error| format!("dosya yazılamadı: {e}");
    let mut f = OpenOptions::new().create(true).append(true).open(part).map_err(io)?;
    let mut pos = f.seek(SeekFrom::End(0)).map_err(io)?;
    if pos > st.len {
        // Windows yalnız ekleme için açılmış dosyayı kısalttırmaz.
        drop(f);
        std::fs::remove_file(part).map_err(io)?;
        f = OpenOptions::new().create(true).append(true).open(part).map_err(io)?;
        pos = 0;
    }
    while pos < st.len {
        let end = (pos + CHUNK).min(st.len) - 1;
        let mut r = HTTP.get(&st.url).header("Range", format!("bytes={pos}-{end}")).call().map_err(|e| format!("bağlantı hatası: {e}"))?;
        if r.status() != 206 {
            return Err(format!("HTTP {}", r.status().as_u16()));
        }
        let b = r.body_mut().with_config().limit(CHUNK + 1).read_to_vec().map_err(|e| format!("bağlantı hatası: {e}"))?;
        if b.len() as u64 != end - pos + 1 {
            return Err("eksik veri geldi".into());
        }
        f.write_all(&b).map_err(io)?;
        pos = end + 1;
        progress(id, (pos * 100 / st.len) as u8)?;
    }
    Ok(())
}

/// "Sanatçı - Başlık"; dosya sistemlerinin sevmediği karakterler atılır.
fn file_name(s: &Song) -> String {
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[\\/:*?"<>|\x00-\x1f\s]+"#).unwrap());
    let parts = [&s.artist, &s.title].map(|t| BAD.replace_all(t, " ").trim_matches(['.', ' ']).to_owned());
    let name = parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" - ");
    // Dosya adı sınırı 255 bayt; Türkçe/CJK harfler çok baytlı.
    let mut end = name.len().min(200);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe() {
        let s = |a: &str, t: &str| file_name(&Song { artist: a.into(), title: t.into(), ..Default::default() });
        assert_eq!(s("AC/DC", "Back: in \"Black\"?"), "AC DC - Back in Black");
        assert_eq!(s("", "../../x"), "x");
        assert!(s("ş", &"ğ".repeat(300)).len() <= 200);
    }
}
