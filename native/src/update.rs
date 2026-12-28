//! Güncelleme: GitHub'daki son sürümde bu sistemin paketi varsa indirir, uygulama dosyasının yerine koyar.
//! Yeniden başlatınca yeni sürüm gelir; kitaplık ayrı klasörde, dokunulmaz.

use crate::store::{Res, lock, log, pref_on};
use crate::yt::HTTP;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

const API: &str = "https://api.github.com/repos/FluxTheDew/FluxMusic/releases/latest";
const FROM: &str = "https://github.com/FluxTheDew/FluxMusic/releases/download/";
const ASSET: &str = if cfg!(windows) { "Flux-Music-windows-x86_64.zip" } else { "Flux-Music-linux-x86_64.tar.gz" };
/// Paketin içindeki uygulama.
const BIN: &str = if cfg!(windows) { "flux-music/flux-music.exe" } else { "flux-music/flux-music" };

/// Yayında CI yazar; elde derlenen "dev" kendini güncellemez.
pub const VERSION: &str = match option_env!("FLUX_VERSION") {
    Some(v) => v,
    None => "dev",
};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    /// Yeni sürüm var: sorulacak.
    Available,
    Downloading,
    /// Kuruldu, yeniden başlatmayı bekliyor.
    Ready,
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct Update {
    pub phase: Phase,
    pub version: String,
    pub notes: String,
    url: String,
}

static NOW: Mutex<Option<Update>> = Mutex::new(None);

pub fn now() -> Update {
    lock(&NOW).clone().unwrap_or_default()
}

fn set(phase: Phase) {
    lock(&NOW).get_or_insert_default().phase = phase;
}

/// Kurulu dosya; yanına yazılamıyorsa (ör. sistem klasörü) None.
fn target() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let probe = exe.with_extension("probe");
    std::fs::File::create(&probe).and_then(|_| std::fs::remove_file(&probe)).ok()?;
    Some(exe)
}

/// Açılıştan biraz sonra ve 6 saatte bir bak; ayar açıksa kendiliğinden kur.
pub fn start() {
    if VERSION == "dev" {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(8));
        loop {
            if !matches!(now().phase, Phase::Downloading | Phase::Ready) {
                match check() {
                    Ok(true) if pref_on("autoUpdate") => install(),
                    Ok(_) => {}
                    Err(e) => log("ERR", format!("güncelleme denetlenemedi: {e}")),
                }
            }
            std::thread::sleep(Duration::from_secs(6 * 3600));
        }
    });
}

/// GitHub'a bak; yeni sürüm bulunduysa true.
pub fn check() -> Res<bool> {
    let mut r = HTTP.get(API).header("Accept", "application/vnd.github+json").header("User-Agent", "Flux-Music").call().map_err(|e| e.to_string())?;
    if r.status() != 200 {
        return Err(format!("GitHub HTTP {}", r.status().as_u16()));
    }
    let v: Value = serde_json::from_str(&r.body_mut().read_to_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let Some(u) = parse(&v, VERSION).filter(|_| target().is_some()) else { return Ok(false) };
    *lock(&NOW) = Some(u);
    Ok(true)
}

fn parse(v: &Value, current: &str) -> Option<Update> {
    let version = v["tag_name"].as_str().filter(|t| newer(t, current))?;
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"] == ASSET)?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(FROM))?;
    let notes: Vec<&str> = v["body"].as_str().unwrap_or("").lines().filter(|l| !l.starts_with("**İndir")).collect();
    Some(Update { phase: Phase::Available, version: version.into(), notes: notes.join("\n").trim().into(), url: url.into() })
}

fn newer(tag: &str, cur: &str) -> bool {
    let parts = |v: &str| -> Vec<u32> { v.trim_start_matches(['v', 'V']).split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect() };
    parts(tag) > parts(cur)
}

/// İndir ve kur. Engelleyici.
pub fn install() {
    set(Phase::Downloading);
    let u = now();
    let done = target().ok_or_else(|| "kurulu klasöre yazılamıyor".into()).and_then(|exe| fetch(&u.url, &exe));
    match done {
        Ok(()) => {
            log("SYS", format!("güncelleme {} kuruldu ▸ yeniden başlatınca geçer", u.version));
            set(Phase::Ready);
        }
        Err(e) => {
            log("ERR", format!("güncellenemedi: {e}"));
            set(Phase::Failed(e));
        }
    }
}

fn fetch(url: &str, exe: &Path) -> Res<()> {
    let tmp = crate::store::dir().join("update");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let r = (|| {
        let mut r = HTTP.get(url).header("User-Agent", "Flux-Music").config().timeout_global(Some(Duration::from_secs(1200))).build().call().map_err(|e| e.to_string())?;
        if r.status() != 200 {
            return Err(format!("indirme HTTP {}", r.status().as_u16()));
        }
        let tar = tmp.join(ASSET);
        let mut f = std::fs::File::create(&tar).map_err(|e| e.to_string())?;
        std::io::copy(&mut r.body_mut().with_config().limit(1 << 30).reader(), &mut f).map_err(|e| e.to_string())?;
        unpack(&tar, &tmp, exe)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

fn unpack(tar: &Path, tmp: &Path, exe: &Path) -> Res<()> {
    let st = untar().arg("-xf").arg(tar).arg("-C").arg(tmp).arg(BIN).status().map_err(|e| e.to_string())?;
    let new = tmp.join(BIN);
    if !st.success() || !new.is_file() {
        return Err("paket bozuk".into());
    }
    // Çalışan dosyanın üstüne yazılamaz; yanına koyup yer değiştirince açık olan eskisiyle sürer.
    let side = exe.with_extension("new");
    std::fs::copy(&new, &side).map_err(|e| format!("kurulamadı: {e}"))?;
    // Windows çalışan dosyanın üstüne taşımaz ama adını değiştirtir; eskisi sonraki açılışta silinir.
    let old = exe.with_extension("old");
    if cfg!(windows) {
        let _ = std::fs::remove_file(&old);
        std::fs::rename(exe, &old).map_err(|e| format!("kurulamadı: {e}"))?;
    }
    std::fs::rename(&side, exe).map_err(|e| {
        if cfg!(windows) {
            let _ = std::fs::rename(&old, exe);
        }
        format!("kurulamadı: {e}")
    })
}

/// Windows'un kendi tar'ı zip de açar; PATH'te öne geçen GNU tar açamaz.
fn untar() -> Command {
    let own = std::env::var_os("SystemRoot").map(|r| Path::new(&r).join("System32/tar.exe")).filter(|p| cfg!(windows) && p.is_file());
    own.map_or_else(|| crate::os::command("tar"), |p| crate::os::command(&p.to_string_lossy()))
}

/// Uygulama kapanınca çağrılır: yeni sürümü aç.
pub fn relaunch() {
    // /proc/self/exe eski (silinmiş) dosyayı gösterir.
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.to_string_lossy().trim_end_matches(" (deleted)").to_owned();
    let mut cmd = crate::os::command(&exe);
    if crate::ui::WANT_GL.load(std::sync::atomic::Ordering::Relaxed) {
        cmd.env("FLUX_GL", "1");
    }
    let _ = cmd.args(std::env::args_os().skip(1)).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_newer_releases_with_our_package() {
        let rel = |tag: &str, name: &str, url: &str| json!({"tag_name": tag, "body": "**İndir:** x\n\nYenilik", "assets": [{"name": name, "browser_download_url": url}]});
        let ok = format!("{FROM}v0.1.12/{ASSET}");
        let u = parse(&rel("v0.1.12", ASSET, &ok), "0.1.9").unwrap();
        assert_eq!((u.version.as_str(), u.notes.as_str(), u.phase), ("v0.1.12", "Yenilik", Phase::Available));
        assert!(parse(&rel("v0.1.9", ASSET, &ok), "v0.1.9").is_none());
        assert!(parse(&rel("v0.1.12", "FluxTube-Music-linux.tar.gz", &ok), "0.1.9").is_none());
        assert!(parse(&rel("v0.1.12", ASSET, "https://example.com/x"), "0.1.9").is_none());
    }

    #[test]
    fn replaces_binary_from_package() {
        let d = crate::store::dir().join("guncelle");
        std::fs::create_dir_all(d.join("p/flux-music")).unwrap();
        std::fs::create_dir_all(d.join("t")).unwrap();
        std::fs::write(d.join("p").join(BIN), "yeni").unwrap();
        std::fs::write(d.join("uyg"), "eski").unwrap();
        let tar = d.join("a.tar.gz");
        assert!(untar().args(["-czf"]).arg(&tar).arg("-C").arg(d.join("p")).arg("flux-music").status().unwrap().success());
        unpack(&tar, &d.join("t"), &d.join("uyg")).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("uyg")).unwrap(), "yeni");
        std::fs::write(&tar, "bozuk").unwrap();
        std::fs::remove_dir_all(d.join("t")).unwrap();
        std::fs::create_dir_all(d.join("t")).unwrap();
        assert!(unpack(&tar, &d.join("t"), &d.join("uyg")).is_err());
    }
}
