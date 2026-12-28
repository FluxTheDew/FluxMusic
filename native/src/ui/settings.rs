//! Ayarlar: solda başlıklar, sağda seçilenin denetimleri.

use super::*;
use crate::downloads::Status;
use crate::login::Service;
use crate::store::{Kv, SOUND};
use futures::{SinkExt, StreamExt};
use std::sync::Arc;

#[derive(Default)]
pub struct Settings {
    /// Seçili başlık; boşsa ilki.
    pub page: &'static str,
    seq: usize,
    /// Tarayıcıda giriş bekleniyor.
    pub login: Option<Service>,
    pub scanning: bool,
    checking: bool,
    /// Son denetlemenin sonucu.
    checked: String,
    /// Hareketli resmin şu anki karesi ve en son ne zaman çizildiği.
    boy: Option<Arc<gpui::RenderImage>>,
    boy_seen: Option<Instant>,
    /// (kitaplık sürümü, bayt, indirili, yerel)
    stats: Option<(u64, u64, usize, usize)>,
}

const PAGES: [(&str, &str, &str); 9] = [
    ("acct", "◉", "Hesap"),
    ("play", "▶", "Çalma"),
    ("dl", "↓", "İndirme"),
    ("local", "◆", "Yerel müzik"),
    ("discord", "◎", "Discord"),
    ("anim", "≈", "Animasyonlar"),
    ("upd", "⇡", "Güncelleme"),
    ("how", "?", "Nasıl çalışır"),
    ("log", ">_", "Olaylar"),
];

/// "12 Ara 21:05"
fn day_time(ms: i64) -> String {
    const MONTHS: [&str; 12] = ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"];
    let t = crate::os::local_time(ms);
    format!("{} {} {:02}:{:02}", t.day, MONTHS[(t.month as usize + 11) % 12], t.hour, t.min)
}

fn bytes(n: u64) -> String {
    if n > 1 << 30 { format!("{:.2} GB", n as f64 / (1u64 << 30) as f64) } else { format!("{:.0} MB", n as f64 / (1u64 << 20) as f64) }
}

/// Ayar satırı: ad, isteğe bağlı yol ve sağda denetim.
fn opt(name: &'static str, first: bool) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(rems(0.9))
        .pb(rems(0.75))
        .pt(rems(if first { 0.2 } else { 0.75 }))
        .when(!first, |d| d.border_t_1().border_color(rgb(LINE)))
        .child(div().flex_1().min_w_0().fs(0.9, 1.3).child(name))
}

/// Alt alta: ad ve altında denetim.
fn opt_col(name: &'static str, first: bool, control: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(rems(0.7))
        .pb(rems(0.75))
        .pt(rems(if first { 0.2 } else { 0.75 }))
        .when(!first, |d| d.border_t_1().border_color(rgb(LINE)))
        .child(div().fs(0.9, 1.3).child(name))
        .child(control)
}

fn path_text(p: String) -> gpui::Div {
    div().mt(rems(0.15)).fs(0.82, 1.45).fg(TEXT3).child(p)
}

fn buttons() -> gpui::Div {
    div().flex().flex_wrap().gap(rems(0.5)).mt(rems(0.6))
}

impl Ui {
    pub fn open_settings(&mut self, page: Option<&'static str>, cx: &mut Context<Self>) {
        self.hide(Over::Player, cx);
        if !self.is(Over::Settings) {
            self.show(Over::Settings, cx);
        }
        self.set_page(page.unwrap_or(if self.set.page.is_empty() { PAGES[0].0 } else { self.set.page }), cx);
    }

    fn set_page(&mut self, page: &'static str, cx: &mut Context<Self>) {
        self.set.page = page;
        self.set.seq = self.next_seq();
        self.scroll("settings").set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    pub fn pref_switch(&self, key: &'static str, label: &'static str, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let on = pref_on(key);
        switch(SharedString::from(format!("sw-{key}")), label, on).on_click(cx.listener(move |_, _, _, cx| {
            PREFS.set(key, if on { "false" } else { "true" });
            if key == "radio" {
                post(move |p| {
                    p.queue_changed();
                    if !on {
                        p.refresh_suggestions();
                    }
                });
            }
            cx.notify();
        }))
    }

    /// Yan yana seçenekler; seçili olan beyaz.
    fn seg(&self, key: &'static str, all: &[(&'static str, &'static str)], cx: &mut Context<Self>) -> gpui::Div {
        let now = pref(key);
        let k = all.iter().position(|o| o.0 == now).unwrap_or(0);
        div().relative().flex().border_1().border_color(rgb(LINE2)).child(anim::thumb(SharedString::from(format!("seg-{key}")), k, all.len())).children(all.iter().enumerate().map(|(i, &(v, label))| {
            let on = now == v;
            tappable(SharedString::from(format!("seg-{key}-{v}")), label)
                .flex_1()
                .flex()
                .justify_center()
                .px(rems(0.4))
                .py(rems(0.6))
                .fs(0.78, 1.)
                .when(i > 0, |d| d.border_l_1().border_color(rgb(LINE2)))
                .when(!on, |d| d.hover(|s| s.bg(rgba(HOVER))))
                .fg(if on { 0 } else { TEXT3 })
                .child(label)
                .on_click(cx.listener(move |_, _, _, cx| {
                    PREFS.set(key, v);
                    cx.notify();
                }))
        }).collect::<Vec<_>>())
    }

    fn stats(&mut self) -> (u64, usize, usize) {
        if let Some((_, b, d, l)) = self.set.stats.filter(|s| s.0 == self.rev) {
            return (b, d, l);
        }
        let files: Vec<String> = lib().songs.values().filter(|s| s.remote()).filter_map(|s| s.file.clone()).collect();
        let size = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
        let local = lib().songs.values().filter(|s| s.id.starts_with("local:")).count();
        self.set.stats = Some((self.rev, size, files.len(), local));
        (size, files.len(), local)
    }

    pub fn settings_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let page = self.set.page;
        let body = match page {
            "acct" => {
                let y = self.account_panel(Service::Youtube, cx);
                let s = self.account_panel(Service::SoundCloud, cx);
                div().flex().flex_col().gap(rems(1.)).child(y).child(s).into_any_element()
            }
            "play" => self.play_panel(cx),
            "dl" => self.download_panel(cx),
            "local" => self.local_panel(cx),
            "discord" => self.discord_panel(cx),
            "anim" => self.anim_panel(cx),
            "upd" => self.update_panel(cx),
            "how" => how_panel(),
            _ => self.log_panel(cx),
        };
        let fresh = matches!(update::now().phase, Phase::Available | Phase::Ready);
        let rows = PAGES.map(|(k, glyph, name)| {
            let on = k == page;
            tappable(k, name)
                .flex()
                .items_center()
                .gap(rems(0.7))
                .h(rems(2.3))
                .px(rems(0.7))
                .relative()
                .border_l_2()
                .border_color(rgba(0))
                .child(anim::mark((k, 1usize), on))
                .hover(|s| s.bg(rgba(HOVER)))
                .fs(0.82, 1.)
                .fg(if on { TEXT } else { TEXT2 })
                .child(div().w(rems(1.4)).flex_none().flex().justify_center().fg(if on { RED } else { TEXT3 }).child(glyph))
                .child(div().flex_1().child(name))
                .when(k == "upd" && fresh, |d| d.child(div().size(px(6.)).bg(rgb(RED))))
                .on_click(cx.listener(move |u, _, _, cx| u.set_page(k, cx)))
        });
        if self.set.boy_seen.replace(Instant::now()).is_none() {
            self.play_boy(cx);
        }
        let boy = div().size(rems(11.)).children(self.set.boy.clone().map(|i| gpui::img(i).size_full()));
        let nav = div()
            .w(rems(14.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .px(rems(0.7))
            .py(rems(1.2))
            .border_r_1()
            .border_color(rgb(LINE))
            .child(slashed("AYARLAR", 0.95, 1.2).px(rems(0.7)).pb(rems(0.9)))
            .children(rows)
            .child(div().flex_1())
            .child(div().flex().flex_col().items_center().gap(rems(0.6)).child(boy).child(div().fs(0.7, 1.).fg(TEXT3).child(format!("sürüm {}", update::VERSION))));
        let body = play(div().relative().w_full().max_w(rems(46.)).child(body), ("set", self.set.seq), "tab", OUT, |d, t| d.opacity(t).left(px(40. * (1. - t))));
        let page = self.page("settings").w_auto().flex_1().min_w_0().px(rems(2.)).pt(rems(1.4)).pb(rems(3.)).child(body);
        div().size_full().flex().child(nav).child(page).into_any_element()
    }

    /// Kareler sırayla çözülür, bellekte yalnız ekrandaki durur (727 karenin hepsi 727 MB); ayarlar kapanınca biter.
    fn play_boy(&mut self, cx: &mut Context<Self>) {
        let (mut tx, mut rx) = futures::channel::mpsc::channel(0);
        std::thread::spawn(move || {
            let webp = &include_bytes!("../../../app/src/main/assets/web/fluxboy.webp")[..];
            loop {
                let Ok(d) = image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(webp)) else { return };
                for mut f in image::AnimationDecoder::into_frames(d).flatten() {
                    let wait = Duration::from(f.delay());
                    f.buffer_mut().pixels_mut().for_each(|p| p.0.swap(0, 2)); // GPUI BGRA bekliyor
                    if futures::executor::block_on(tx.send((Arc::new(gpui::RenderImage::new(vec![f])), wait))).is_err() {
                        return;
                    }
                }
            }
        });
        cx.spawn(async move |ui, cx| {
            while let Some((frame, wait)) = rx.next().await {
                let on = ui.update(cx, |u, cx| {
                    let on = u.set.boy_seen.is_some_and(|t| t.elapsed() < Duration::from_secs(1));
                    let old = std::mem::replace(&mut u.set.boy, on.then_some(frame));
                    if !on {
                        u.set.boy_seen = None;
                    }
                    if let Some(old) = old {
                        cx.drop_image(old, None);
                    }
                    cx.notify();
                    on
                });
                if !on.unwrap_or(false) {
                    return;
                }
                cx.background_executor().timer(wait).await;
            }
        })
        .detach();
    }

    fn account_panel(&mut self, s: Service, cx: &mut Context<Self>) -> AnyElement {
        let is_yt = s == Service::Youtube;
        let (name, kv, on): (_, &Kv, _) = if is_yt { ("YOUTUBE MUSIC", &ACCOUNT, yt::logged_in()) } else { ("SOUNDCLOUD", &SOUND, sc::logged_in()) };
        let get = |k: &str| kv.get(k).filter(|v| !v.is_empty());
        let id = |k: &str| SharedString::from(format!("{}-{k}", s.name()));
        let waiting = self.set.login == Some(s);
        let label = |idle: &'static str| if waiting { "TARAYICIDA GİRİŞ BEKLENİYOR… (İPTAL)" } else { idle };
        let out = panel().child(panel_head(name).child(badge(if on { "BAĞLI" } else { "GİRİŞ YOK" }, on)));
        if !on {
            return out.child(div().flex().child(btn(id("login"), label("GİRİŞ YAP"), Btn::Solid).on_click(cx.listener(move |u, _, _, cx| u.sign_in(s, cx))))).into_any_element();
        }
        let syncing = lock(&SYNC[s as usize]).clone();
        let when = match (&syncing, get("syncedAt").and_then(|t| t.parse().ok())) {
            (Some(t), _) => format!("eşitleniyor {t}"),
            (_, Some(t)) => format!("son eşitleme {}", day_time(t)),
            _ => "henüz eşitlenmedi".into(),
        };
        let sub = get("handle").map_or(when.clone(), |h| format!("{h} · {when}"));
        out.child(
            div()
                .flex()
                .items_center()
                .gap(rems(0.75))
                .mb(rems(0.4))
                .child(covers::cover(&get("photo").unwrap_or_default(), 3., cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().fs(0.95, 1.3).bold().child(get("name").unwrap_or_else(|| format!("{} hesabı", s.name()))))
                        .child(div().fs(0.75, 1.4).fg(TEXT3).child(sub)),
                ),
        )
        .children(syncing.is_some().then(|| anim::spinner(self.layer(Over::Settings).since)))
        .child(
            buttons()
                .child(btn(id("sync"), "↻ KİTAPLIĞI EŞİTLE", Btn::Solid).when(syncing.is_some(), |d| d.opacity(0.4)).on_click(cx.listener(move |u, _, _, cx| u.sync(s, cx))))
                .child(btn(id("relink"), label("⟲ BAĞLANTIYI YENİLE"), Btn::Plain).on_click(cx.listener(move |u, _, _, cx| u.sign_in(s, cx))))
                .child(btn(id("logout"), "ÇIKIŞ", Btn::Danger).on_click(cx.listener(move |u, _, _, cx| u.sign_out(s, cx)))),
        )
        .into_any_element()
    }

    fn play_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let start = self.seg("startMode", &[("last", "EN SON KULLANILAN"), ("yt", "YOUTUBE MUSIC"), ("sc", "SOUNDCLOUD")], cx);
        let tap = self.seg("tap", &[("now", "HEMEN ÇAL"), ("next", "SIRADAKİ"), ("end", "SONA EKLE")], cx);
        panel()
            .child(panel_head("ÇALMA"))
            .child(opt_col("Açılışta", true, start))
            .child(opt_col("Şarkıya çift tıklayınca", false, tap))
            .child(opt("İnternetsizken atla", false).child(self.pref_switch("skipOffline", "İnternetsizken atla", cx)))
            .into_any_element()
    }

    fn download_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (size, n, _) = self.stats();
        let quality = self.seg("quality", &[("high", "YÜKSEK"), ("low", "DÜŞÜK · AZ YER")], cx);
        let auto = self.seg("autoDl", &[("off", "KAPALI"), ("always", "HER ZAMAN")], cx);
        let jobs = downloads::jobs();
        let active = jobs.iter().filter(|j| j.active()).count();
        let rows = jobs.iter().take(60).map(|j| {
            let (state, c) = match &j.status {
                Status::Wait => ("bekliyor".into(), TEXT3),
                Status::Run(p) => (format!("%{p}"), RED),
                Status::Done => ("✓ indi".into(), TEXT),
                Status::Failed(e) => (e.clone(), RED),
            };
            let bar = if let Status::Run(p) = j.status { Some(p) } else { None };
            div()
                .flex()
                .items_center()
                .gap(rems(0.6))
                .py(rems(0.45))
                .border_t_1()
                .border_color(rgb(LINE))
                .fs(0.78, 1.3)
                .child(div().flex_1().min_w_0().truncate().fg(TEXT2).child(j.title.clone()))
                .children(bar.map(|p| div().w(rems(4.)).h(px(4.)).flex_none().bg(rgb(LINE2)).child(div().h_full().w(relative(p as f32 / 100.)).bg(rgb(RED)))))
                .child(div().flex_none().max_w(rems(20.)).truncate().fg(c).child(state))
        });
        let rows: Vec<_> = rows.collect();
        let none = rows.is_empty();
        panel()
            .child(panel_head("İNDİRME").child(badge(format!("{} · {n} şarkı", bytes(size)), false)))
            .child(opt_col("Ses kalitesi", true, quality))
            .child(opt_col("Otomatik indir", false, auto))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rems(0.9))
                    .py(rems(0.75))
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(div().flex_1().min_w_0().child(div().fs(0.9, 1.3).child("İndirme klasörü")).child(path_text(store::music_dir().to_string_lossy().into_owned())))
                    .child(btn("dl-dir-pick", "DEĞİŞTİR", Btn::Plain).on_click(cx.listener(|u, _, _, cx| {
                        u.pick(
                            true,
                            |u, dir, cx| {
                                PREFS.set("dlDir", &dir.to_string_lossy());
                                u.say("↓ yeni indirmeler bu klasöre", cx);
                            },
                            cx,
                        )
                    }))),
            )
            .child(
                div()
                    .mt(rems(0.4))
                    .pt(rems(0.9))
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(
                        div().flex().mb(rems(0.5)).child(div().flex_1().fs(0.9, 1.3).child("İndirmeler")).child(
                            div().fs(0.85, 1.).fg(RED).child(if active > 0 { format!("{active} aktif") } else { jobs.len().to_string() }),
                        ),
                    )
                    .children(rows)
                    .when(none, |d| d.child(div().fs(0.78, 1.4).fg(TEXT3).child("indirme yok")))
                    .child(
                        buttons()
                            .child(btn("dl-clear", "BİTENLERİ TEMİZLE", Btn::Ghost).on_click(cx.listener(|_, _, _, cx| {
                                downloads::clear_finished();
                                cx.notify();
                            })))
                            .child(btn("dl-cancel", "HEPSİNİ DURDUR", Btn::Danger).on_click(cx.listener(|u, _, _, cx| {
                                downloads::cancel_all();
                                u.say("indirmeler durduruldu", cx);
                            }))),
                    ),
            )
            .into_any_element()
    }

    fn local_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (_, _, n) = self.stats();
        let scan = if self.set.scanning { "TARANIYOR…" } else { "YENİDEN TARA" };
        panel()
            .child(panel_head("YEREL MÜZİK").child(badge(format!("{n} şarkı"), false)))
            .child(div().pt(rems(0.2)).pb(rems(0.75)).child(div().fs(0.9, 1.3).child("Müzik klasörü")).child(path_text(crate::local::root().to_string_lossy().into_owned())))
            .child(
                buttons()
                    .child(btn("local-pick", "KLASÖR SEÇ", Btn::Solid).on_click(cx.listener(|u, _, _, cx| u.pick_local(cx))))
                    .child(btn("scan", scan, Btn::Plain).on_click(cx.listener(|u, _, _, cx| u.scan(cx)))),
            )
            .into_any_element()
    }

    fn discord_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let list = [
            ("discord", "Discord'da göster"),
            ("discordTitle", "Şarkının adı"),
            ("discordArtist", "Sanatçının adı"),
            ("discordCover", "Kapak"),
            ("discordButton", "\"Dinle\" düğmesi"),
            ("discordPaused", "Duraklatınca da göster"),
        ];
        let rows: Vec<_> = list.iter().enumerate().map(|(i, &(k, name))| opt(name, i == 0).child(self.pref_switch(k, name, cx))).collect();
        let status = self.seg("discordStatus", &[("app", "FLUX MUSIC"), ("title", "ŞARKI"), ("artist", "SANATÇI")], cx);
        let id = div().border_1().border_color(rgb(LINE2)).bg(rgb(0x111111)).child(Input::new(&self.app_id).appearance(false));
        panel()
            .child(panel_head("DISCORD").child(badge(crate::discord::status(), false)))
            .children(rows)
            .child(opt_col("Üye listesinde", false, status))
            .child(opt_col("Uygulama kimliği", false, id))
            .into_any_element()
    }

    fn anim_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<_> = anim::ANIMS
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let k = a.key;
                let (on, speed) = anim::setting(k);
                let val = if on { format!("{}×", format!("{speed:.2}").trim_end_matches('0').trim_end_matches('.')) } else { "kapalı".into() };
                let ui = cx.entity().downgrade();
                let slider = range(format!("an-{k}"), (speed - 0.25) / 2.75, THIN, move |v, _, _, cx| {
                    let s = ((0.25 + v * 2.75) * 4.).round() / 4.;
                    if on {
                        anim::set(k, on, s);
                        let _ = ui.update(cx, |_, cx| cx.notify());
                    }
                });
                div()
                    .py(rems(0.75))
                    .when(i > 0, |d| d.border_t_1().border_color(rgb(LINE)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rems(0.75))
                            .child(div().flex_1().fs(0.9, 1.3).child(a.name))
                            .child(div().fs(0.8, 1.).fg(RED).child(val))
                            .child(switch(SharedString::from(format!("an-sw-{k}")), a.name, on).on_click(cx.listener(move |_, _, _, cx| {
                                anim::set(k, !on, speed);
                                cx.notify();
                            }))),
                    )
                    .child(div().mt(rems(0.3)).when(!on, |d| d.opacity(0.35)).child(slider.w_full().h(rems(1.4))))
                    .child(div().flex().mt(rems(0.3)).child(btn(SharedString::from(format!("an-demo-{k}")), "DENE ▶", Btn::Ghost).on_click(cx.listener(move |u, _, w, cx| u.demo(k, w, cx)))))
            })
            .collect();
        panel()
            .child(panel_head("ANİMASYONLAR").child(btn("anim-reset", "VARSAYILAN", Btn::Ghost).on_click(cx.listener(|u, _, _, cx| {
                for a in &anim::ANIMS {
                    anim::set(a.key, true, 1.);
                }
                u.say("animasyonlar varsayılana döndü", cx);
            }))))
            .children(rows)
            .into_any_element()
    }

    fn demo(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            "modal" => self.confirm("Bu bir örnek pencere.", act(|_, _, _| {}), cx),
            "toast" => self.say("örnek bildirim", cx),
            "menu" => self.account_menu(window, cx),
            "over" => {
                self.close_all(cx);
                self.later(anim::ms("over") + 150, |u, cx| u.open_settings(None, cx), cx);
            }
            _ => self.set_page("anim", cx),
        }
    }

    fn update_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let u = update::now();
        let fresh = matches!(u.phase, Phase::Available | Phase::Ready);
        let info = match &u.phase {
            Phase::Idle if self.set.checking => "kontrol ediliyor…".into(),
            Phase::Idle => self.set.checked.clone(),
            Phase::Available => format!("yeni sürüm {}", u.version),
            Phase::Downloading => "indiriliyor…".into(),
            Phase::Ready => format!("{} indirildi, yeniden başlatınca geçer", u.version),
            Phase::Failed(e) => e.clone(),
        };
        let install = match u.phase {
            Phase::Ready => Some("YENİDEN BAŞLAT VE GÜNCELLE".to_owned()),
            Phase::Available | Phase::Failed(_) => Some(format!("İNDİR VE KUR {}", u.version)),
            _ => None,
        };
        panel()
            .child(panel_head("GÜNCELLEME").children(fresh.then(|| badge("YENİ", true))))
            .child(
                div()
                    .flex()
                    .fs(0.85, 1.5)
                    .fg(TEXT3)
                    .mb(rems(0.5))
                    .child("kurulu: ")
                    .child(div().bold().fg(TEXT).child(update::VERSION))
                    .when(!info.is_empty(), |d| d.child(" · ").child(div().fg(if fresh || matches!(u.phase, Phase::Failed(_)) { RED } else { TEXT2 }).child(info))),
            )
            .when(u.phase == Phase::Available && !u.notes.is_empty(), |d| {
                d.child(div().id("upd-notes").mb(rems(0.4)).px(rems(0.75)).py(rems(0.6)).max_h(rems(9.)).overflow_y_scroll().border_1().border_color(rgb(LINE)).fs(0.78, 1.45).fg(TEXT2).child(u.notes.clone()))
            })
            .child(opt("Otomatik güncelle", false).child(self.pref_switch("autoUpdate", "Otomatik güncelle", cx)))
            .child(
                buttons()
                    .child(btn("upd-check", "GÜNCELLEMELERİ KONTROL ET", Btn::Ghost).on_click(cx.listener(|u, _, _, cx| u.check_update(cx))))
                    .children(install.map(|t| {
                        btn("upd-install", t, Btn::Solid).on_click(cx.listener(|_, _, _, cx| {
                            if update::now().phase == Phase::Ready {
                                RESTART.store(true, Relaxed);
                                return cx.quit();
                            }
                            std::thread::spawn(update::install);
                            cx.notify();
                        }))
                    })),
            )
            .into_any_element()
    }

    fn check_update(&mut self, cx: &mut Context<Self>) {
        if self.set.checking || self.offline(cx) || matches!(update::now().phase, Phase::Downloading | Phase::Ready) {
            return;
        }
        if update::VERSION == "dev" {
            return self.say("bu elde derlenmiş sürüm: kendini güncellemez", cx);
        }
        self.set.checking = true;
        self.job(
            update::check,
            |u, r, _| {
                u.set.checking = false;
                u.set.checked = match r {
                    Ok(_) => "güncel".into(),
                    Err(e) => format!("denetlenemedi: {e}"),
                };
            },
            cx,
        );
        cx.notify();
    }

    fn log_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let lines: Vec<_> = store::logs()
            .into_iter()
            .rev()
            .take(40)
            .map(|l| {
                let err = l.tag == "ERR";
                div()
                    .flex()
                    .gap(rems(0.5))
                    .child(div().flex_none().fg(TEXT3).child(l.time))
                    .child(div().flex_none().px(rems(0.2)).when(err, |d| d.bg(rgb(RED)).fg(0)).child(l.tag))
                    .child(div().flex_1().min_w_0().child(l.text))
            })
            .collect();
        let none = lines.is_empty();
        panel()
            .child(panel_head("OLAYLAR").child(btn("log-clear", "TEMİZLE", Btn::Ghost).on_click(cx.listener(|_, _, _, cx| {
                store::clear_logs();
                cx.notify();
            }))))
            .child(
                div()
                    .id("term")
                    .max_h(rems(32.))
                    .overflow_y_scroll()
                    .px(rems(0.75))
                    .py(rems(0.65))
                    .bg(rgba(0x000000d1))
                    .border_1()
                    .border_color(rgb(LINE2))
                    .fs(0.78, 1.55)
                    .fg(TEXT2)
                    .children(lines)
                    .when(none, |d| d.child(div().flex().fg(TEXT3).child("olay yok").child(anim::cursor()))),
            )
            .into_any_element()
    }
}

fn how_panel() -> AnyElement {
    let all = [
        "Sıra, listeler ve kitaplık tamamen bilgisayarda tutulur. İnternet olmadan da sıraya ekleyip çıkarabilir, sürükleyip sıralayabilirsin.",
        "Tek tık seçer, çift tık çalar. Ctrl ve Shift ile birden çok şarkı seçilir; sağ tık hepsinin menüsünü açar.",
        "Şarkıları sürükleyip sıralayabilir, soldaki bir listeye ya da sağdaki sıraya bırakabilirsin. Çalmak sırayı silmez.",
        "\"Sıradaki\" ile art arda eklenenler eklediğin sırayla çalar.",
        "İndirilen şarkılar kapağıyla birlikte saklanır. Sıradayken indirilen şarkı otomatik olarak dosyadan çalar.",
        "Uygulamayı kapatıp açınca sıra aynı şarkıdan, aynı saniyeden devam eder.",
    ];
    let rows = all.iter().enumerate().map(|(i, t)| {
        div()
            .flex()
            .gap(rems(0.6))
            .mt(rems(0.5))
            .child(div().flex_none().fs(0.86, 1.55).fg(RED).child(format!("{:02}", i + 1)))
            .child(div().flex_1().min_w_0().font_family(SANS).fs(0.86, 1.55).fg(TEXT2).child(*t))
    });
    let keys = [
        ("Boşluk", "çal / duraklat"),
        ("← →", "5 saniye geri / ileri"),
        ("Ctrl + ← →", "önceki / sonraki şarkı"),
        ("Ctrl + ↑ ↓", "ses"),
        ("M", "sesi kapat / aç"),
        ("L", "şarkı sözleri"),
        ("Ctrl + F", "ara"),
        ("Ctrl + J", "sıra panelini aç / kapat"),
        ("Ctrl + ,", "ayarlar"),
        ("Alt + ← →", "önceki / sonraki sayfa"),
        ("↑ ↓ · Enter", "listede gez · çal"),
        ("Ctrl + A · Delete", "hepsini seç · listeden çıkar"),
    ];
    let keys = keys.map(|(k, what)| {
        div().flex().gap(rems(1.)).py(rems(0.4)).fs(0.82, 1.3).child(div().w(rems(11.)).flex_none().fg(TEXT).child(k)).child(div().fg(TEXT3).child(what))
    });
    div()
        .flex()
        .flex_col()
        .gap(rems(1.))
        .child(panel().child(panel_head("NASIL ÇALIŞIR")).children(rows))
        .child(panel().child(panel_head("KISAYOLLAR")).children(keys))
        .into_any_element()
}
