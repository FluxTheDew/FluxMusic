//! Sağ tık ve düğme menüleri, ad sorma, onay ve güncelleme pencereleri.

use super::*;
use crate::remote;

/// Açılıp kapanırken animasyon oynayan pencere.
pub struct Pop<T> {
    pub what: T,
    seq: usize,
    out: bool,
}

pub struct Menu {
    title: String,
    sub: String,
    art: Option<String>,
    items: Vec<Entry>,
    at: Point<Pixels>,
    seq: usize,
}

#[derive(Clone)]
pub struct Entry {
    glyph: &'static str,
    label: String,
    danger: bool,
    run: Act,
}

type OnText = Rc<dyn Fn(&mut Ui, String, &mut Window, &mut Context<Ui>)>;

pub enum Modal {
    Ask { title: &'static str, ok: &'static str, done: OnText },
    Confirm { text: String, run: Act },
    Update,
}

fn entry(glyph: &'static str, label: impl Into<String>, run: impl Fn(&mut Ui, &mut Window, &mut Context<Ui>) + 'static) -> Entry {
    Entry { glyph, label: label.into(), danger: false, run: Rc::new(run) }
}

impl Entry {
    fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

/// Şarkıdan istenen işi yapan menü öğesi.
fn on_song(glyph: &'static str, label: &str, s: &Song, f: impl Fn(&mut Ui, &Song, &mut Context<Ui>) + 'static) -> Entry {
    let s = s.clone();
    entry(glyph, label, move |u, _, cx| f(u, &s, cx))
}

fn on_songs(glyph: &'static str, label: &str, s: &Rc<Vec<Song>>, how: How) -> Entry {
    let s = s.clone();
    entry(glyph, label, move |u, _, cx| u.enqueue(&s, how, cx))
}

impl Ui {
    // --- açma / kapama ------------------------------------------------------------------------------------

    fn open_menu(&mut self, title: impl Into<String>, sub: impl Into<String>, art: Option<String>, items: Vec<Entry>, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let seq = self.next_seq();
        self.menu = Some(Menu { seq, title: title.into(), sub: sub.into(), art, items, at: at.unwrap_or(self.mouse) });
        cx.notify();
    }

    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = self.menu.take() {
            let seq = m.seq;
            self.menu_out = Some(m);
            self.later(anim::ms("menu"), move |u, _| u.menu_out = u.menu_out.take().filter(|m| m.seq != seq), cx);
        }
        cx.notify();
    }

    pub fn open_modal(&mut self, what: Modal, cx: &mut Context<Self>) {
        let seq = self.next_seq();
        self.modal = Some(Pop { what, seq, out: false });
        cx.notify();
    }

    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.modal.as_mut().filter(|m| !m.out) else { return };
        m.out = true;
        let seq = m.seq;
        self.later(anim::ms("modal"), move |u, _| u.modal = u.modal.take().filter(|m| m.seq != seq), cx);
        cx.notify();
    }

    /// Yazı sor.
    #[allow(clippy::too_many_arguments)]
    pub fn ask(
        &mut self,
        title: &'static str,
        value: &str,
        hint: &'static str,
        ok: &'static str,
        done: impl Fn(&mut Ui, String, &mut Window, &mut Context<Ui>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask.update(cx, |i, cx| {
            i.set_placeholder(if hint.is_empty() { "isim" } else { hint }, window, cx);
            i.set_value(value.to_owned(), window, cx);
            i.focus(window, cx);
            i.select_all(window, cx);
        });
        self.open_modal(Modal::Ask { title, ok, done: Rc::new(done) }, cx);
    }

    pub fn submit_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.ask.read(cx).value().trim().to_owned();
        let Some(Pop { what: Modal::Ask { done, .. }, out: false, .. }) = &self.modal else { return };
        if v.is_empty() {
            return;
        }
        let done = done.clone();
        self.close_modal(cx);
        self.focus.focus(window, cx);
        done(self, v, window, cx);
    }

    pub fn confirm(&mut self, text: impl Into<String>, run: Act, cx: &mut Context<Self>) {
        self.open_modal(Modal::Confirm { text: text.into(), run }, cx);
    }

    // --- menüler ------------------------------------------------------------------------------------------

    pub fn song_menu(&mut self, s: &Song, ctx: &Ctx, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let known = song(&s.id);
        let in_lib = known.is_some();
        let s = known.unwrap_or_else(|| s.clone());
        let one = Rc::new(vec![s.clone()]);
        let mut items = vec![
            on_songs("▶", "Şimdi çal", &one, How::Now),
            on_songs("↳", "Sıradaki", &one, How::Next),
            on_songs("＋", "Sıranın sonuna ekle", &one, How::End),
        ];
        if ctx.list.len() > 1 && ctx.at != At::Search {
            items.push(on_songs("⏵", "Buradan itibaren çal", &ctx.list, How::Replace(ctx.k)));
        }
        if !s.id.starts_with("local:") {
            items.push(if s.offline() {
                on_song("✕", "İndirmeyi sil", &s, |u, s, cx| {
                    store::delete_download(&s.id);
                    u.say("indirme silindi", cx);
                })
            } else {
                on_song("↓", "İndir", &s, |u, s, cx| u.download(std::slice::from_ref(s), cx))
            });
        }
        items.push(on_song(if s.liked { "♡" } else { "♥" }, if s.liked { "Beğeniyi kaldır" } else { "Beğen" }, &s, |u, s, cx| {
            upsert(std::slice::from_ref(s));
            remote::like(&s.id, !s.liked);
            u.say(if s.liked { "beğeni kaldırıldı" } else { "♥ beğenildi" }, cx);
        }));
        items.push(on_song("≡", "Listeye ekle", &s, |u, s, cx| u.pick_list(vec![s.clone()], cx)));
        if let At::Local(pid) = &ctx.at {
            let pid = pid.clone();
            items.push(
                on_song("−", "Listeden çıkar", &s, move |u, s, cx| {
                    remote::remove(&pid, &s.id);
                    u.say("listeden çıkarıldı", cx);
                })
                .danger(),
            );
        }
        if in_lib && ctx.at == At::Lib {
            items.push(
                on_song("✕", "Kitaplıktan sil", &s, |u, s, cx| {
                    let id = s.id.clone();
                    let text = format!("“{}” kitaplıktan, listelerden ve indirmelerden silinsin mi?", s.title);
                    u.confirm(
                        text,
                        act(move |u, _, cx| {
                            remote::forget_song(&id);
                            u.say("silindi", cx);
                        }),
                        cx,
                    );
                })
                .danger(),
            );
        }
        if ctx.at == At::Now && !self.snap.ids.is_empty() {
            items.push(entry("✕", "Sırayı temizle", |u, _, cx| u.clear_queue(cx)).danger());
        }
        self.open_menu(s.title.clone(), s.artist.clone(), Some(s.thumb.clone()), items, at, cx);
    }

    pub fn clear_queue(&mut self, cx: &mut Context<Self>) {
        post(|p| p.clear());
        self.say("sıra temizlendi", cx);
    }

    fn pick_list(&mut self, songs: Vec<Song>, cx: &mut Context<Self>) {
        let songs = Rc::new(songs);
        let sub = if songs.len() > 1 { format!("{} şarkı", songs.len()) } else { songs[0].title.clone() };
        let all = songs.clone();
        let mut items = vec![entry("＋", "Yeni liste…", move |u, window, cx| {
            let songs = all.clone();
            u.ask(
                "YENİ LİSTE",
                "",
                "",
                "TAMAM",
                move |u, name, _, cx| {
                    upsert(&songs);
                    remote::create(&name, songs.iter().map(|s| s.id.clone()).collect());
                    u.say(format!("≡ {name} oluşturuldu"), cx);
                },
                window,
                cx,
            );
        })];
        items.extend(self.lists.iter().map(|p| {
            let (pid, name, songs) = (p.id.clone(), p.name.clone(), songs.clone());
            entry("≡", p.name.clone(), move |u, _, cx| {
                u.add_to_list(&pid, &name, &songs, cx);
            })
        }));
        self.open_menu("LİSTEYE EKLE", sub, None, items, None, cx);
    }

    pub fn add_to_list(&mut self, pid: &str, name: &str, songs: &[Song], cx: &mut Context<Self>) {
        upsert(songs);
        let added = songs.iter().filter(|s| remote::add(pid, &s.id)).count();
        self.say(if added > 0 { format!("≡ {name} listesine eklendi") } else { "zaten listede".into() }, cx);
    }

    /// Birden çok seçili şarkının menüsü.
    pub fn many_menu(&mut self, songs: Vec<Song>, place: &At, at: Point<Pixels>, cx: &mut Context<Self>) {
        let title = format!("{} şarkı", songs.len());
        let songs = Rc::new(songs);
        let (a, b) = (songs.clone(), songs.clone());
        let mut items = vec![
            on_songs("▶", "Çal", &songs, How::Replace(0)),
            on_songs("↳", "Sıradaki olarak ekle", &songs, How::Next),
            on_songs("＋", "Sıranın sonuna ekle", &songs, How::End),
            entry("↓", "İndir", move |u, _, cx| u.download(&a, cx)),
            entry("≡", "Listeye ekle", move |u, _, cx| u.pick_list(b.to_vec(), cx)),
        ];
        if matches!(place, At::Queue | At::Local(_)) {
            let label = if *place == At::Queue { "Sıradan çıkar" } else { "Listeden çıkar" };
            items.push(entry("✕", label, |u, _, cx| u.drop_picked(cx)).danger());
        }
        self.open_menu(title, "", None, items, Some(at), cx);
    }

    /// `side`: sol menüden açıldı; eşitleme öğeleri de gelsin.
    pub fn list_menu(&mut self, pid: &str, at: Option<Point<Pixels>>, side: bool, cx: &mut Context<Self>) {
        let Some(p) = self.lists.iter().find(|p| p.id == pid).cloned() else { return };
        let songs = Rc::new(self.songs_in(&p));
        let id = || p.id.clone();
        let mut items = vec![
            on_songs("▶", "Çal", &songs, How::Replace(0)),
            on_songs("⤮", "Karışık çal", &songs, How::Shuffle),
            on_songs("↳", "Sıradaki olarak ekle", &songs, How::Next),
            on_songs("＋", "Sıranın sonuna ekle", &songs, How::End),
        ];
        let all = songs.clone();
        items.push(entry("↓", "Hepsini indir", move |u, _, cx| u.download(&all, cx)));
        if p.src.is_some() {
            let from = if p.is_sc() { "SoundCloud'dan tazele" } else { "YouTube'dan tazele" };
            let q = p.clone();
            items.push(entry("↻", from, move |u, _, cx| u.sync_list(&q, cx)));
        }
        let pid = id();
        items.push(entry("▣", "Kapak resmi", move |u, _, cx| u.cover_menu(&pid, cx)));
        let (pid, name) = (id(), p.name.clone());
        items.push(entry("✎", "Yeniden adlandır", move |u, window, cx| {
            let pid = pid.clone();
            u.ask("LİSTEYİ YENİDEN ADLANDIR", &name, "", "TAMAM", move |_, name, _, _| remote::rename(&pid, &name), window, cx);
        }));
        let (pid, name) = (id(), p.name.clone());
        items.push(
            entry("✕", "Listeyi sil", move |u, _, cx| {
                let pid = pid.clone();
                let text = format!("“{name}” silinsin mi? Şarkılar kitaplıkta kalır.");
                u.confirm(
                    text,
                    act(move |u, _, cx| {
                        remote::delete_list(&pid);
                        if u.sheets.last().is_some_and(|s| s.pid() == Some(&pid)) {
                            u.close_sheets(cx);
                        }
                        u.say("liste silindi", cx);
                    }),
                    cx,
                );
            })
            .danger(),
        );
        if side {
            items.extend(self.side_items());
        }
        self.open_menu(p.name.clone(), format!("{} şarkı", p.songs.len()), None, items, at, cx);
    }

    fn sync_list(&mut self, p: &Playlist, cx: &mut Context<Self>) {
        if self.offline(cx) {
            return;
        }
        self.say("↻ tazeleniyor…", cx);
        let p = p.clone();
        self.job(
            move || {
                let (src, thumb) = (p.src.unwrap_or_default(), p.thumb.unwrap_or_default());
                match src.strip_prefix("yt:") {
                    Some(id) => yt::list(id).map(|l| {
                        store::sync_playlist(&src, &p.name, &l.songs, &thumb);
                        l.songs.len()
                    }),
                    None => sc::sync_one(&src, &p.name, &thumb),
                }
            },
            |u, r, cx| match r {
                Ok(n) => u.say(format!("↻ {n} şarkı"), cx),
                Err(e) => u.warn(e, cx),
            },
            cx,
        );
    }

    pub fn cover_menu(&mut self, pid: &str, cx: &mut Context<Self>) {
        let Some(name) = self.lists.iter().find(|p| p.id == pid).map(|p| p.name.clone()) else { return };
        let id = pid.to_owned();
        let mut items = vec![entry("▣", "Resim seç", move |u, _, cx| {
            let id = id.clone();
            u.pick(
                false,
                move |u, file, cx| {
                    covers::forget(&store::cover_file(&id).to_string_lossy(), cx);
                    match store::set_cover(&id, Some(&file)) {
                        Ok(()) => u.say("▣ kapak değişti", cx),
                        Err(e) => u.warn(e, cx),
                    }
                },
                cx,
            );
        })];
        if store::cover_file(pid).exists() {
            let id = pid.to_owned();
            items.push(entry("✕", "Kendi kapağımı kaldır", move |u, _, cx| {
                covers::forget(&store::cover_file(&id).to_string_lossy(), cx);
                match store::set_cover(&id, None) {
                    Ok(()) => u.say("kapak kaldırıldı", cx),
                    Err(e) => u.warn(e, cx),
                }
            }));
        }
        self.open_menu("KAPAK", name, None, items, None, cx);
    }

    /// Sol menünün sağ tık öğeleri.
    fn side_items(&self) -> Vec<Entry> {
        let mut v = vec![];
        if yt::logged_in() {
            v.push(entry("↻", "YouTube listelerini yenile", |u, _, cx| u.sync(login::Service::Youtube, cx)));
        }
        if sc::logged_in() {
            v.push(entry("↻", "SoundCloud listelerini yenile", |u, _, cx| u.sync(login::Service::SoundCloud, cx)));
        }
        v.push(entry("＋", "Yeni liste", |u, window, cx| u.ask_new_list(window, cx)));
        v
    }

    pub fn side_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let items = self.side_items();
        self.open_menu("Listeler", "", None, items, Some(at), cx);
    }

    pub fn ask_new_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(
            "YENİ LİSTE",
            "",
            "",
            "TAMAM",
            |u, name, _, cx| {
                remote::create(&name, vec![]);
                u.lib.downloads = false;
                u.say(format!("≡ oluşturuldu: {name}"), cx);
            },
            window,
            cx,
        );
    }

    /// Kitaplıktaki ＋.
    pub fn add_menu(&mut self, cx: &mut Context<Self>) {
        let mut items = vec![
            entry("≡", "Yeni liste", |u, window, cx| u.ask_new_list(window, cx)),
            entry("⇣", "YouTube linkinden al", |u, window, cx| {
                let hint = "https://music.youtube.com/playlist?list=…";
                u.ask("YOUTUBE / YT MUSIC LİNKİ", "", hint, "AL", |u, url, _, cx| u.import_link(&url, cx), window, cx)
            }),
        ];
        if yt::logged_in() {
            items.push(entry("↻", "YouTube kitaplığını eşitle", |u, _, cx| u.sync(login::Service::Youtube, cx)));
        }
        if sc::logged_in() {
            items.push(entry("↻", "SoundCloud kitaplığını eşitle", |u, _, cx| u.sync(login::Service::SoundCloud, cx)));
        }
        items.push(entry("◆", "Müzik klasörü seç", |u, _, cx| u.pick_local(cx)));
        self.open_menu("EKLE", "", None, items, None, cx);
    }

    /// Sağ üstteki profil: iki hesap birlikte.
    pub fn account_menu(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        use login::Service::{SoundCloud, Youtube};
        let get = |kv: &store::Kv, k: &str| kv.get(k).filter(|v| !v.is_empty());
        let (y, s) = (yt::logged_in(), sc::logged_in());
        let name = |kv| get(kv, "name").or_else(|| get(kv, "handle")).unwrap_or_else(|| "hesap".into());
        let mut items = vec![];
        for (svc, on, glyph, kv, label, lib, out) in [
            (Youtube, y, "▶", &ACCOUNT, "YouTube Music", "YouTube kitaplığını eşitle", "YouTube'dan çıkış yap"),
            (SoundCloud, s, "☁", &store::SOUND, "SoundCloud", "SoundCloud kitaplığını eşitle", "SoundCloud'dan çıkış yap"),
        ] {
            if on {
                items.push(entry(glyph, format!("{label} · {}", name(kv)), |u, _, cx| u.open_settings(Some("acct"), cx)));
                items.push(entry("↻", lib, move |u, _, cx| u.sync(svc, cx)));
                items.push(entry("⏻", out, move |u, _, cx| u.sign_out(svc, cx)).danger());
            } else {
                items.push(entry(if svc == Youtube { "◉" } else { "☁" }, format!("{} ile giriş yap", svc.name()), move |u, _, cx| u.sign_in(svc, cx)));
            }
        }
        items.push(entry("⌂", "Ana sayfayı yenile", |u, _, cx| u.load_home(true, cx)));
        items.push(entry("⚙", "Ayarlar", |u, _, cx| u.open_settings(None, cx)));
        let title = if y { name(&ACCOUNT) } else if s { name(&store::SOUND) } else { "Giriş yapılmadı".into() };
        let subs: Vec<String> = [
            y.then(|| get(&ACCOUNT, "handle").unwrap_or_else(|| "YouTube Music".into())),
            s.then(|| get(&store::SOUND, "handle").unwrap_or_else(|| "SoundCloud".into())),
        ]
        .into_iter()
        .flatten()
        .collect();
        let photo = get(&ACCOUNT, "photo").or_else(|| get(&store::SOUND, "photo"));
        self.open_menu(title, subs.join(" · "), photo, items, None, cx);
    }

    pub fn save_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.snap.ids.is_empty() {
            return self.say("sıra boş", cx);
        }
        let ids = self.snap.ids.clone();
        let t = crate::os::local_time(store::now_ms());
        let name = format!("sıra {:02}.{:02}.{}", t.day, t.month, t.year);
        self.ask(
            "SIRAYI LİSTE OLARAK KAYDET",
            &name,
            "",
            "TAMAM",
            move |u, name, _, cx| {
                remote::create(&name, ids.to_vec());
                u.say(format!("≡ kaydedildi: {name}"), cx);
            },
            window,
            cx,
        );
    }

    pub fn clear_menu(&mut self, cx: &mut Context<Self>) {
        if self.snap.ids.is_empty() {
            return;
        }
        let next = self.snap.ids.len().saturating_sub(self.snap.index + 1);
        let mut items = vec![];
        if next > 0 {
            items.push(entry("⇣", "Sadece sıradakileri sil", |u, _, cx| {
                post(|p| p.clear_upcoming());
                u.say("sıradakiler silindi", cx);
            }));
        }
        items.push(entry("✕", "Tüm sırayı sil", |u, _, cx| u.clear_queue(cx)).danger());
        self.open_menu("SIRAYI TEMİZLE", "", None, items, None, cx);
    }

    /// Sıradaki satırın menüsü.
    pub fn queue_menu(&mut self, i: usize, s: &Song, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let id = s.id.clone();
        let items = vec![
            // Menü açıkken sıra ilerlemiş olabilir: yalnız o yerde hâlâ o şarkı varsa.
            entry("▶", "Şimdi çal", move |_, _, _| {
                let id = id.clone();
                post(move |p| if p.items.get(i) == Some(&id) { p.jump(i) })
            }),
            on_song("↳", "Sıradaki yap", s, move |u, s, cx| u.queue_next(i, &s.id, cx)),
            on_song("≡", "Listeye ekle", s, |u, s, cx| u.pick_list(vec![s.clone()], cx)),
            on_song("✕", "Sıradan çıkar", s, move |u, s, cx| u.queue_remove(i, s, cx)).danger(),
        ];
        self.open_menu(s.title.clone(), s.artist.clone(), Some(s.thumb.clone()), items, at, cx);
    }

    /// Kaydedilmemiş sayfanın ⋯ menüsü.
    pub fn page_menu(&mut self, name: &str, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let items = vec![
            entry("≡", "Liste olarak kaydet", |u, _, cx| u.save_sheet(false, cx)),
            entry("↓", "Kaydet ve hepsini indir", |u, _, cx| u.save_sheet(true, cx)),
        ];
        self.open_menu(name, "", None, items, at, cx);
    }

    // --- çizim --------------------------------------------------------------------------------------------------

    /// Pencerenin tamamını örten menü ve pencereler.
    pub fn popups(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        for (m, gone) in [(&self.menu_out, true), (&self.menu, false)] {
            out.extend(m.as_ref().map(|m| self.menu_view(m, gone, window, cx)));
        }
        if let Some(m) = &self.modal {
            out.push(self.modal_view(m, cx));
        }
        out
    }

    fn menu_view(&self, m: &Menu, gone: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(rems(0.7))
            .px(rems(0.8))
            .py(rems(0.5))
            .border_b_1()
            .border_color(rgb(LINE))
            .children(m.art.as_ref().map(|a| covers::cover(a, 2., cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().fs(0.82, 1.3).bold().child(m.title.clone()))
                    .when(!m.sub.is_empty(), |d| d.child(div().truncate().fs(0.72, 1.3).fg(TEXT3).child(m.sub.clone()))),
            );
        let items = m.items.iter().enumerate().map(|(i, it)| {
            let run = it.run.clone();
            tappable(("menu-item", i), it.label.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap(rems(0.7))
                .px(rems(0.8))
                .py(rems(0.42))
                .fs(0.8, 1.2)
                .fg(if it.danger { RED } else { TEXT })
                .hover(|s| s.bg(rgba(ACCENT_SOFT)))
                .child(div().w(rems(1.2)).flex_none().flex().justify_center().fg(RED).child(it.glyph))
                .child(div().flex_1().min_w_0().truncate().child(it.label.clone()))
                .on_click(cx.listener(move |u, _, window, cx| {
                    // Solarken gelen ikinci tık işi yeniden yapmasın.
                    if u.menu.is_none() {
                        return;
                    }
                    u.close_menu(cx);
                    run(u, window, cx);
                }))
        });
        let list = div()
            .id("menu")
            .flex()
            .flex_col()
            .when(!gone, |d| d.occlude())
            .overflow_y_scroll()
            .min_w(rems(15.))
            .max_w(rems(22.))
            .max_h(window.viewport_size().height * 0.7)
            .pb(rems(0.25))
            .bg(rgb(0x121212))
            .border_1()
            .border_color(rgb(LINE2))
            .shadow_lg()
            .child(head)
            .children(items);
        let list = play(div().relative().child(list), ("menu-pop", m.seq * 2 + gone as usize), "menu", if gone { IN } else { GLIDE }, move |d, t| {
            let t = if gone { 1. - t } else { t };
            d.opacity(t).top(px(-10. * (1. - t)))
        });
        let list = gpui::anchored().position(m.at).snap_to_window_with_margin(px(4.)).child(list);
        if gone {
            return div().absolute().inset_0().child(list).into_any_element();
        }
        div()
            .id("scrim")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|u, _, _, cx| u.close_menu(cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|u, _, _, cx| u.close_menu(cx)))
            .child(list)
            .into_any_element()
    }

    fn modal_view(&self, m: &Pop<Modal>, cx: &mut Context<Self>) -> AnyElement {
        let desc = |t: String| div().fs(0.9, 1.5).font_family(SANS).fg(TEXT3).child(t);
        let buttons = || div().flex().flex_wrap().justify_end().gap(rems(0.5)).mt(rems(0.9));
        let cancel = |label: &'static str| btn("modal-x", label, Btn::Ghost).on_click(cx.listener(|u, _, window, cx| {
            u.close_modal(cx);
            u.focus.focus(window, cx);
        }));
        let (title, body, row): (String, Vec<AnyElement>, _) = match &m.what {
            Modal::Ask { title, ok, .. } => (
                (*title).into(),
                vec![div().border_1().border_color(rgb(0xffffff)).bg(rgb(0)).px(rems(0.2)).child(Input::new(&self.ask).appearance(false)).into_any_element()],
                buttons().child(cancel("VAZGEÇ")).child(btn("modal-ok", *ok, Btn::Solid).on_click(cx.listener(|u, _, window, cx| u.submit_ask(window, cx)))),
            ),
            Modal::Confirm { text, run } => {
                let run = run.clone();
                let ok = btn("modal-ok", "SİL", Btn::Danger).on_click(cx.listener(move |u, _, window, cx| {
                    u.close_modal(cx);
                    run(u, window, cx);
                }));
                ("EMİN MİSİN?".into(), vec![desc(text.clone()).into_any_element()], buttons().child(cancel("VAZGEÇ")).child(ok))
            }
            Modal::Update => self.update_modal(cx),
        };
        let shut = !matches!(m.what, Modal::Update);
        let card = div()
            .id("modal")
            .w(rems(26.))
            .p(rems(1.))
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgba(ACCENT_LINE))
            .occlude()
            .child(slashed(title, 0.85, 1.2).mb(rems(0.8)))
            .children(body)
            .child(row);
        let k = m.seq * 2 + m.out as usize;
        let out = m.out;
        let pop = anim::scaled(card);
        let card = if out { pop.into_any_element() } else { play(pop, ("modal-pop", k), "modal", GLIDE, |mut p, t| {
            p.by = 0.92 + 0.08 * t;
            p
        }) };
        let back = div().absolute().inset_0().flex().items_center().justify_center().bg(rgba(0x000000b3)).child(card);
        div()
            .id("modal-back")
            .absolute()
            .inset_0()
            .occlude()
            .when(shut, |d| d.on_mouse_down(MouseButton::Left, cx.listener(|u, _, _, cx| u.close_modal(cx))))
            .child(play(back, ("modal-fade", k), "modal", if out { IN } else { OUT }, move |d, t| d.opacity(if out { 1. - t } else { t })))
            .into_any_element()
    }

    fn update_modal(&self, cx: &mut Context<Self>) -> (String, Vec<AnyElement>, gpui::Div) {
        let u = update::now();
        let desc = |t: String| div().fs(0.9, 1.5).font_family(SANS).fg(TEXT3).child(t).into_any_element();
        let ready = u.phase == Phase::Ready;
        let mut body = vec![desc(if ready {
            "Yeni sürüm indirildi. Şimdi yeniden başlatabilir ya da sonra kapatıp açınca geçmesini bekleyebilirsin.".into()
        } else {
            format!("Kurulu: {}. Kitaplığın, listelerin ve indirdiklerin yerinde kalır.", update::VERSION)
        })];
        if !u.notes.is_empty() {
            let notes: String = u.notes.chars().take(600).collect();
            body.push(
                div().id("notes").mt(rems(0.7)).p(rems(0.7)).max_h(rems(12.)).overflow_y_scroll().bg(rgb(0)).border_1().border_color(rgb(LINE)).fs(0.78, 1.5).fg(TEXT2).child(notes).into_any_element(),
            );
        }
        let state = match &u.phase {
            Phase::Downloading => "indiriliyor…".into(),
            Phase::Failed(e) => format!("hata: {e}"),
            _ => String::new(),
        };
        if !state.is_empty() {
            body.push(desc(state));
        }
        let later = if u.phase == Phase::Downloading { "ARKA PLANDA" } else { "SONRA" };
        let row = div()
            .flex()
            .justify_end()
            .gap(rems(0.5))
            .mt(rems(0.9))
            .child(btn("modal-x", later, Btn::Ghost).on_click(cx.listener(|u, _, _, cx| u.close_modal(cx))))
            .when(ready, |d| {
                d.child(btn("modal-ok", "YENİDEN BAŞLAT", Btn::Solid).on_click(|_, _, cx| {
                    RESTART.store(true, Relaxed);
                    cx.quit();
                }))
            })
            .when(matches!(u.phase, Phase::Available | Phase::Failed(_)), |d| {
                let label = if u.phase == Phase::Available { "ŞİMDİ GÜNCELLE" } else { "TEKRAR DENE" };
                d.child(btn("modal-ok", label, Btn::Solid).on_click(cx.listener(|_, _, _, cx| {
                    std::thread::spawn(update::install);
                    cx.notify();
                })))
            });
        (if ready { format!("GÜNCELLEME HAZIR: {}", u.version) } else { format!("YENİ SÜRÜM: {}", u.version) }, body, row)
    }
}
