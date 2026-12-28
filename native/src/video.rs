//! Şarkının videosu. Ayrı bir mpv süreci yalnız kareleri çözüp borudan ham verir; kareler çaların ses
//! saatine göre gösterilir. Ses hep çalardan gelir, durdurma ve sarma da ondan: burada kontrol yok.

use crate::os;
use crate::player::{self, State};
use crate::store::{Res, lock, log};
use crate::yt;
use futures::channel::mpsc::{Receiver, Sender, channel};
use futures::{SinkExt, executor::block_on};
use std::io::Read;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FPS: i64 = 30;

pub enum Msg {
    Frame(Frame),
    Failed(String),
}

pub struct Frame {
    pub size: (u32, u32),
    /// Sıkı dizilmiş BGRA.
    pub data: Vec<u8>,
}

/// Bırakılınca çözme durur.
pub struct Video(Arc<Shared>);

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    child: Mutex<Option<Child>>,
}

impl Shared {
    fn kill(&self) {
        if let Some(mut c) = lock(&self.child).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
        self.0.kill(); // borudan okuyan iş parçacığı da uyanır
    }
}

pub fn open(id: String) -> (Video, Receiver<Msg>) {
    let shared = Arc::new(Shared::default());
    let (mut tx, rx) = channel(0);
    let s = shared.clone();
    std::thread::spawn(move || {
        if let Err(e) = run(&id, &s, &mut tx)
            && !s.stop.load(Relaxed)
        {
            log("ERR", format!("video {id}: {e}"));
            yt::forget(&id);
            let _ = block_on(tx.send(Msg::Failed(e)));
        }
        s.kill();
    });
    (Video(shared), rx)
}

/// `start` ms'den başlayıp saniyede [`FPS`] ham kare yazan mpv.
fn frames(url: &str, (w, h): (u32, u32), start: i64) -> std::process::Command {
    let mut c = os::command("mpv");
    c.args(["--no-config", "--ytdl=no", "--load-scripts=no", "--no-audio", "--hr-seek=yes", "--of=rawvideo", "--ovc=rawvideo", "--o=-"])
        .args(["--demuxer-max-bytes=8MiB", "--demuxer-max-back-bytes=1MiB"])
        .arg(format!("--user-agent={}", yt::CLIENTS[0].ua))
        .arg(format!("--start={}", start as f64 / 1000.))
        .arg(format!("--vf=lavfi=[fps={FPS},scale={w}:{h}],format=bgra"))
        .args(["--", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    c
}

fn run(id: &str, s: &Shared, tx: &mut Sender<Msg>) -> Res<()> {
    let st = yt::video(id)?;
    let bytes = (st.size.0 * st.size.1 * 4) as usize;
    let nap = || std::thread::sleep(Duration::from_millis(15));
    let stopped = || s.stop.load(Relaxed);
    let mut empty = 0;
    loop {
        // Ses henüz yükleniyorsa nereden başlayacağı belli değil.
        while !stopped() && player::snapshot().state == State::Loading {
            nap();
        }
        let start = player::snapshot().clock();
        let mut clock = Clock::new(start);
        let mut child = os::spawn_tied(&mut frames(&st.url, st.size, start)).map_err(|e| format!("mpv açılamadı: {e}"))?;
        let mut out = child.stdout.take().ok_or("mpv çıktısı yok")?;
        *lock(&s.child) = Some(child);
        let (mut k, mut late) = (0, 0);
        loop {
            if stopped() {
                return Ok(());
            }
            let mut data = vec![0; bytes];
            if out.read_exact(&mut data).is_err() {
                break;
            }
            let at = start + k * 1000 / FPS;
            k += 1;
            let mut now = player::snapshot().clock();
            // İlk kare beklemez: duraklatılmışken saat başlangıcın az gerisinde kalabilir.
            while !clock.jumped(now) && now < at && k > 1 && !stopped() {
                nap();
                now = player::snapshot().clock();
            }
            if clock.seek {
                break;
            }
            // Geride kaldıysa yetişmek için kare atla; büsbütün donmasın.
            late = if now - at > 100 && k > 1 { late + 1 } else { 0 };
            if late % 10 == 0 && block_on(tx.send(Msg::Frame(Frame { size: st.size, data }))).is_err() {
                return Ok(());
            }
        }
        s.kill();
        empty = if k == 0 { empty + 1 } else { 0 };
        if empty == 3 && !stopped() {
            return Err("görüntü alınamadı".into());
        }
        // Video bitti: geri sarılırsa oradan devam.
        while k > 0 && !clock.seek && !stopped() {
            nap();
            clock.jumped(player::snapshot().clock());
        }
    }
}

/// Ses saatini izler; kendi akışının dışına çıkarsa sarılmıştır.
struct Clock {
    pos: i64,
    at: Instant,
    seek: bool,
}

impl Clock {
    fn new(pos: i64) -> Self {
        Clock { pos, at: Instant::now(), seek: false }
    }

    fn jumped(&mut self, now: i64) -> bool {
        let gone = self.at.elapsed().as_millis() as i64;
        self.seek |= now < self.pos - 700 || now > self.pos + gone + 700;
        (self.pos, self.at) = (now, Instant::now());
        self.seek
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_sees_seeks_only() {
        let mut c = Clock::new(1000);
        assert!(!c.jumped(1400) && !c.jumped(1000), "küçük oynama sarma değil");
        assert!(c.jumped(60_000));
        assert!(Clock::new(60_000).jumped(10));
    }

    /// Kurulu mpv'yle: `cargo test mpv_ -- --ignored`
    #[test]
    #[ignore = "mpv gerekir"]
    fn mpv_writes_raw_frames() {
        let size = (320, 180);
        let out = frames("av://lavfi:testsrc=size=640x360:rate=25:duration=3", size, 1000).output().unwrap().stdout;
        let frame = (size.0 * size.1 * 4) as usize;
        assert_eq!(out.len() % frame, 0);
        assert!((55..=65).contains(&(out.len() / frame)), "{} kare", out.len() / frame);
        assert!(out.as_chunks::<4>().0.iter().all(|p| p[3] == 255), "saydam piksel");
    }
}
