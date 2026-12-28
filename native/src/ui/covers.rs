//! Kapak resimleri: arka planda indirilir, küçültülür, diskte ve bellekte (sınırlı) tutulur.

use super::anim::{OUT, play};
use super::theme::{LINE, PANEL};
use crate::store::{cover_file, dir, lock, write_atomic};
use crate::yt::{HTTP, sized};
use futures::StreamExt;
use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Global, ObjectFit, RenderImage, SharedString, div, img, rems, rgb};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Adres ve istenen en, boy (piksel).
type Key = (String, u32, u32);

struct Slot {
    image: Option<Arc<RenderImage>>,
    asked: Instant,
    used: Instant,
}

pub struct Covers {
    map: HashMap<Key, Slot>,
    ask: Sender<Key>,
    /// Yüksek çözünürlüklü ekran.
    pub sharp: bool,
}

impl Global for Covers {}

/// Bellekte tutulacak en çok piksel verisi.
const BUDGET: usize = 24 << 20;

fn bytes(k: &Key) -> usize {
    (k.1 * k.2 * 4) as usize
}

pub fn init(cx: &mut App) {
    let (ask, jobs) = channel::<Key>();
    let jobs = Arc::new(Mutex::new(jobs));
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    for _ in 0..6 {
        let (jobs, tx) = (jobs.clone(), tx.clone());
        std::thread::spawn(move || {
            loop {
                let Ok(key) = lock(&jobs).recv() else { return };
                let image = load(&key);
                if tx.unbounded_send((key, image)).is_err() {
                    return;
                }
            }
        });
    }
    cx.set_global(Covers { map: HashMap::new(), ask, sharp: false });
    cx.spawn(async move |cx| {
        while let Some(first) = rx.next().await {
            // Peş peşe gelenleri tek çizimde göster.
            cx.background_executor().timer(Duration::from_millis(30)).await;
            let mut got = vec![first];
            while let Ok(more) = rx.try_recv() {
                got.push(more);
            }
            cx.update(|cx| {
                let c = cx.global_mut::<Covers>();
                for (key, image) in got {
                    if let Some(s) = c.map.get_mut(&key) {
                        s.image = image;
                        s.asked = Instant::now();
                    }
                }
                for old in c.evict() {
                    cx.drop_image(old, None);
                }
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

impl Covers {
    /// Resim ve daha yeni mi geldiği.
    fn get(&mut self, url: &str, w: u32, h: u32) -> Option<(Arc<RenderImage>, bool)> {
        let key = (url.to_owned(), w, h);
        let slot = self.map.entry(key.clone()).or_insert_with(|| {
            let _ = self.ask.send(key.clone());
            Slot { image: None, asked: Instant::now(), used: Instant::now() }
        });
        slot.used = Instant::now();
        // İnmeyen kapağı (ör. çevrimdışıyken) yarım dakika sonra yeniden dene.
        if slot.image.is_none() && slot.asked.elapsed() > Duration::from_secs(30) {
            slot.asked = Instant::now();
            let _ = self.ask.send(key);
        }
        slot.image.clone().map(|i| (i, slot.asked.elapsed() < Duration::from_millis(250)))
    }

    fn evict(&mut self) -> Vec<Arc<RenderImage>> {
        let mut total: usize = self.map.iter().filter(|(_, s)| s.image.is_some()).map(|(k, _)| bytes(k)).sum();
        let mut dropped = vec![];
        if total > BUDGET {
            let mut by_age: Vec<(Instant, Key)> = self.map.iter().filter(|(_, s)| s.image.is_some()).map(|(k, s)| (s.used, k.clone())).collect();
            by_age.sort();
            for (used, k) in by_age {
                // Ekrandakiler atılmaz: yoksa yeniden istenip birbirlerini kovalar.
                if total <= BUDGET * 3 / 4 || used.elapsed() < Duration::from_secs(2) {
                    break;
                }
                total -= bytes(&k);
                dropped.extend(self.map.remove(&k).and_then(|s| s.image));
            }
        }
        dropped
    }
}

// shortcut: diskteki kapak önbelleği sınırsız büyür (~10 KB/kapak); on binlerce kapağa ulaşırsa en eskiler silinmeli.
fn load((url, w, h): &Key) -> Option<Arc<RenderImage>> {
    let data = if std::path::Path::new(url).is_absolute() {
        std::fs::read(url).ok()?
    } else {
        // Geniş kapaklar istenen boyutta gelir; kareler boyuta göre küçültülmüş istenir.
        let url = if w == h { sized(url, *w) } else { url.clone() };
        let name: String = Sha1::digest(&url).iter().map(|b| format!("{b:02x}")).collect();
        let file = dir().join("art").join(name);
        match std::fs::read(&file) {
            Ok(b) => b,
            Err(_) => {
                let mut r = HTTP.get(&url).call().ok().filter(|r| r.status() == 200)?;
                let b = r.body_mut().read_to_vec().ok()?;
                let _ = file.parent().map(std::fs::create_dir_all);
                let _ = write_atomic(&file, &b);
                b
            }
        }
    };
    let mut rgba = image::load_from_memory(&data).ok()?.resize_to_fill(*w, *h, image::imageops::FilterType::Triangle).into_rgba8();
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2); // GPUI BGRA bekliyor
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}

/// Ekranda kaplayacağı kadar piksel; farklı boyutlar aynı üç önbellekte buluşsun.
fn bucket(side: f32, sharp: bool) -> u32 {
    let n = if side <= 3.4 { 56 } else if side <= 14. { 224 } else { 416 };
    if sharp { n * 2 } else { n }
}

fn find(url: &str, w: u32, h: u32, cx: &mut App) -> Option<AnyElement> {
    let (i, new) = if url.is_empty() { None } else { cx.global_mut::<Covers>().get(url, w, h) }?;
    let i = img(i).size_full().object_fit(ObjectFit::Cover);
    // Yeni gelen birden belirmesin.
    Some(if new { play(i, SharedString::from(url.to_owned()), "tab", OUT, |i, t| i.opacity(t)) } else { i.into_any_element() })
}

/// Kapak resmi, kutusunu doldurur. `side`: yaklaşık kenar (rem).
pub fn picture(url: &str, side: f32, cx: &mut App) -> Option<AnyElement> {
    let n = bucket(side, cx.global::<Covers>().sharp);
    find(url, n, n, cx)
}

/// Geniş resim (sanatçı kapağı, video rafı).
pub fn wide(url: &str, w: u32, h: u32, cx: &mut App) -> Option<AnyElement> {
    find(url, w, h, cx)
}

/// `side` rem'lik kare kapak; gelene kadar boş kutu.
pub fn cover(url: &str, side: f32, cx: &mut App) -> Div {
    div().size(rems(side)).flex_none().overflow_hidden().bg(rgb(PANEL)).border_1().border_color(rgb(LINE)).children(picture(url, side, cx))
}

/// Listenin kendi seçilmiş kapağı (covers/<id>.jpg), yoksa hesaptaki, o da yoksa ilk şarkınınki.
pub fn playlist_cover(p: &crate::store::Playlist) -> String {
    let own = cover_file(&p.id);
    if own.exists() {
        return own.to_string_lossy().into_owned();
    }
    let first = || p.songs.first().and_then(|i| crate::store::song(i)).map(|s| s.thumb);
    // YouTube'un kendi ürettiği liste kapaklarının (pl_c) adresi birkaç günde ölüyor.
    p.thumb.clone().filter(|t| !t.is_empty() && !t.contains("/pl_c/")).or_else(first).unwrap_or_default()
}

/// Seçilen kapak aynı yolda kaldığı için bellekteki eski hâli atılır.
pub fn forget(path: &str, cx: &mut App) {
    let c = cx.global_mut::<Covers>();
    let keys: Vec<Key> = c.map.keys().filter(|k| k.0 == path).cloned().collect();
    let old: Vec<_> = keys.iter().filter_map(|k| c.map.remove(k)?.image).collect();
    for i in old {
        cx.drop_image(i, None);
    }
}
