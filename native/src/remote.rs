//! Beğeni ve liste değişiklikleri: yereli hemen değiştir, hesaptakini arka planda yaz.
//! Böylece music.youtube.com'da da aynısı görünür; hata olay kaydına düşer.

use crate::downloads;
use crate::store::{self, Res, edit, lib, log, pref, song};
use crate::{sc, yt};

fn spawn(what: &'static str, work: impl FnOnce() -> Res<()> + Send + 'static) {
    std::thread::spawn(move || {
        if let Err(e) = work() {
            log("ERR", format!("{what} hesaba yazılamadı: {e}"));
        }
    });
}

fn bg(what: &'static str, work: impl FnOnce() -> Res<()> + Send + 'static) {
    if yt::logged_in() {
        spawn(what, work);
    }
}

/// SoundCloud liste düzenlemeyi uygulama dışından bot doğrulamasıyla engelliyor; aşmaya çalışmıyoruz.
/// Beğeni ve takip çalışıyor, listeler yalnız burada değişir.
fn sc_lists_local_only() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        log("SYS", "SoundCloud listeleri sadece uygulamada değişir: SoundCloud liste düzenlemeyi uygulama dışından engelliyor (beğeniler hesaba yazılıyor)")
    });
}

/// Ayar açıksa sıraya ya da listeye eklenenler kendiliğinden insin.
pub fn auto_download(ids: &[String]) {
    if matches!(pref("autoDl").as_str(), "always" | "wifi") {
        downloads::enqueue(ids);
    }
}

fn video(id: &str) -> Option<String> {
    id.strip_prefix("yt:").map(Into::into)
}

pub fn like(id: &str, on: bool) {
    edit(|l| if let Some(s) = l.songs.get_mut(id) { s.liked = on });
    if let Some(v) = video(id) {
        bg("YouTube beğenisi", move || yt::rate(&v, on));
    } else if id.starts_with("sc:") && sc::logged_in() {
        let id = id.to_owned();
        spawn("SoundCloud beğenisi", move || sc::like(&id, on));
    }
}

/// YouTube'daki karşılığı; yalnız bu cihazdaysa None.
fn account_list(pid: &str) -> Option<String> {
    let src = lib().lists.get(pid)?.src.clone()?;
    if src.starts_with("sc:") {
        sc_lists_local_only();
    }
    src.strip_prefix("yt:").map(Into::into)
}

/// Yeni liste; SoundCloud modunda yalnız burada, yoksa YouTube'da da oluşur.
pub fn create(name: &str, songs: Vec<String>) -> String {
    auto_download(&songs);
    let videos: Vec<String> = songs.iter().filter_map(|i| video(i)).collect();
    let pid = store::create_playlist(name, songs);
    if pref("mode") == "sc" {
        sc_lists_local_only();
        return pid;
    }
    let (name, id) = (name.to_owned(), pid.clone());
    bg("yeni liste", move || {
        let yt_id = yt::create_playlist(&name, &videos.iter().map(String::as_str).collect::<Vec<_>>())?;
        edit(|l| if let Some(p) = l.lists.get_mut(&id) { p.src = Some(format!("yt:{yt_id}")) });
        Ok(())
    });
    pid
}

/// Listeye ekle; zaten varsa false.
pub fn add(pid: &str, id: &str) -> bool {
    let added = edit(|l| match l.lists.get_mut(pid) {
        Some(p) if !p.songs.iter().any(|s| s == id) => {
            p.songs.push(id.into());
            true
        }
        _ => false,
    });
    if added {
        auto_download(&[id.to_owned()]);
    }
    match (added, account_list(pid), video(id)) {
        (true, Some(rid), _) if rid == "LM" => like(id, true),
        (true, Some(rid), Some(v)) => bg("listeye ekleme", move || yt::add_to_playlist(&rid, &v)),
        _ => {}
    }
    added
}

pub fn remove(pid: &str, id: &str) {
    edit(|l| if let Some(p) = l.lists.get_mut(pid) { p.songs.retain(|s| s != id) });
    match (account_list(pid), video(id)) {
        (Some(rid), _) if rid == "LM" => like(id, false),
        (Some(rid), Some(v)) => bg("listeden çıkarma", move || yt::remove_from_playlist(&rid, &v)),
        _ => {}
    }
}

pub fn rename(pid: &str, name: &str) {
    edit(|l| if let Some(p) = l.lists.get_mut(pid) { p.name = name.into() });
    if let Some(rid) = account_list(pid).filter(|r| r != "LM") {
        let name = name.to_owned();
        bg("liste adı", move || yt::rename_playlist(&rid, &name));
    }
}

/// Listeyi buradan ve hesaptan kalıcı sil.
pub fn delete_list(pid: &str) {
    let rid = account_list(pid).filter(|r| r != "LM");
    edit(|l| l.lists.shift_remove(pid));
    if let Some(rid) = rid {
        bg("liste silme", move || yt::delete_playlist(&rid));
    }
}

/// Şarkıyı kitaplıktan ve yerel listelerden kaldır, indirilen dosyasını sil.
pub fn forget_song(id: &str) {
    store::delete_download(id);
    if song(id).is_some_and(|s| s.file.is_some()) {
        return; // dosya silinemedi; kaydını kaybetmeyelim
    }
    edit(|l| {
        l.songs.shift_remove(id);
        for p in l.lists.values_mut() {
            p.songs.retain(|s| s != id);
        }
    });
}
