//! Hesaplar ve müzik klasörü: giriş, çıkış, eşitleme, tarama.

use super::*;

/// Süren eşitlemelerin ilerlemesi (YouTube, SoundCloud); arka plandan yazılır.
pub static SYNC: [Mutex<Option<String>>; 2] = [Mutex::new(None), Mutex::new(None)];

impl Ui {
    pub fn sign_in(&mut self, s: login::Service, cx: &mut Context<Self>) {
        if self.set.login.is_some() {
            return login::cancel();
        }
        if self.offline(cx) {
            return;
        }
        if !self.is(Over::Settings) || self.set.page != "acct" {
            self.open_settings(Some("acct"), cx);
        }
        self.set.login = Some(s);
        self.say(format!("tarayıcında {} hesabına giriş yap", s.name()), cx);
        self.job(
            move || {
                let Some(key) = login::run(s)? else { return Ok(false) };
                match s {
                    login::Service::Youtube => {
                        ACCOUNT.set("cookie", &key);
                        yt::fetch_account()?;
                    }
                    login::Service::SoundCloud => sc::save(&key)?,
                }
                Ok(true)
            },
            move |u, r: Res<bool>, cx| {
                u.set.login = None;
                match r {
                    Ok(true) => {
                        u.sync(s, cx);
                        u.say(format!("◉ {} bağlandı — kitaplık eşitleniyor", s.name()), cx);
                        u.load_home(false, cx);
                    }
                    Ok(false) => u.say("giriş tamamlanmadı", cx),
                    Err(e) => u.warn(format!("giriş: {e}"), cx),
                }
            },
            cx,
        );
    }

    pub fn sync(&mut self, s: login::Service, cx: &mut Context<Self>) {
        let slot = &SYNC[s as usize];
        if lock(slot).is_some() || self.offline(cx) {
            return;
        }
        *lock(slot) = Some(String::new());
        self.job(
            move || {
                let step = |t| *lock(slot) = Some(t);
                let r = match s {
                    login::Service::Youtube => yt::sync(step),
                    login::Service::SoundCloud => sc::sync(step),
                };
                *lock(slot) = None;
                r
            },
            |u, r, cx| match r {
                Ok(t) => {
                    u.lib.downloads = false;
                    u.say(format!("↻ {t}"), cx);
                }
                Err(e) => u.warn(format!("eşitlenemedi: {e}"), cx),
            },
            cx,
        );
        cx.notify();
    }

    pub fn sign_out(&mut self, s: login::Service, cx: &mut Context<Self>) {
        let text = format!("{} hesabından çıkılsın mı? Eşitlenmiş listeler ve indirilenler bilgisayarda kalır.", s.name());
        self.confirm(
            text,
            act(move |u, _, cx| {
                match s {
                    login::Service::Youtube => ACCOUNT.clear(),
                    login::Service::SoundCloud => sc::logout(),
                }
                std::thread::spawn(move || login::forget(s));
                u.say("çıkış yapıldı", cx);
                u.load_home(false, cx);
            }),
            cx,
        );
    }

    /// Sistemin klasör (ya da resim) seçme penceresi.
    pub fn pick(&mut self, folder: bool, done: impl FnOnce(&mut Self, std::path::PathBuf, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        let ask = cx.prompt_for_paths(gpui::PathPromptOptions { files: !folder, directories: folder, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let got = ask.await;
            let _ = this.update(cx, |u, cx| match got {
                Ok(Ok(Some(mut p))) if !p.is_empty() => done(u, p.remove(0), cx),
                Ok(Err(e)) => u.warn(format!("seçim penceresi açılamadı: {e}"), cx),
                _ => {}
            });
        })
        .detach();
    }

    pub fn pick_local(&mut self, cx: &mut Context<Self>) {
        self.open_settings(Some("local"), cx);
        self.pick(
            true,
            |u, dir, cx| {
                PREFS.set("localDir", &dir.to_string_lossy());
                u.scan(cx);
            },
            cx,
        );
    }

    pub fn scan(&mut self, cx: &mut Context<Self>) {
        if self.set.scanning {
            return;
        }
        self.set.scanning = true;
        self.job(
            crate::local::scan,
            |u, n, cx| {
                u.set.scanning = false;
                u.say(format!("◆ {n} yerel şarkı bulundu"), cx);
            },
            cx,
        );
        cx.notify();
    }
}
