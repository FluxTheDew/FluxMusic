//! SoundCloud ekranları: dalga formlu parça ve liste kartları, kitaplık, sanatçı sayfası.

use super::parts::short;
use super::*;
use crate::sc::{Entry, List, Track};

enum Slot<T> {
    Wait,
    Ready(Rc<T>),
    Failed,
}

#[derive(Default)]
pub struct Sound {
    waves: RefCell<HashMap<String, Slot<Vec<f32>>>>,
    cards: RefCell<HashMap<String, Slot<(List, Vec<Track>)>>>,
    lib: Option<Rc<sc::Library>>,
    lib_at: Option<Instant>,
    lib_busy: bool,
    lib_error: String,
    /// Kitaplık sekmesi; 0: genel bakış.
    tab: usize,
}

const TABS: [&str; 6] = ["Genel bakış", "Beğeniler", "Listeler", "Albümler", "Takip edilenler", "Geçmiş"];

/// "2024-05-01T10:20:30Z" → epoch saniye.
fn epoch(iso: &str) -> Option<i64> {
    let n: Vec<i64> = iso.split(|c: char| !c.is_ascii_digit()).take(6).map(|p| p.parse().unwrap_or(-1)).collect();
    let [y, m, d, h, min, s] = n[..] else { return None };
    if n.iter().any(|v| *v < 0) || !(1..=12).contains(&m) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let days = y * 365 + y / 4 - y / 100 + y / 400 + doy - 719_468;
    Some(days * 86_400 + h * 3600 + min * 60 + s)
}

fn ago_secs(d: i64) -> String {
    let r = |by: i64| ((d as f64 / by as f64).round() as i64).max(1);
    match d {
        ..3600 => format!("{} dk önce", r(60)),
        3600..86_400 => format!("{} saat önce", r(3600)),
        86_400..2_592_000 => format!("{} gün önce", r(86_400)),
        2_592_000..31_536_000 => format!("{} ay önce", r(2_592_000)),
        _ => format!("{} yıl önce", r(31_536_000)),
    }
}

pub fn ago(iso: &str) -> String {
    epoch(iso).map_or(String::new(), |t| ago_secs(store::now_ms() / 1000 - t))
}

/// Doğrulanmış hesap işareti.
pub fn check(side: f32) -> gpui::Div {
    div().size(rems(side)).flex_none().bg(rgb(0x3897f0)).flex().items_center().justify_center().font_family(SANS).fs(side * 0.58, 1.).bold().fg(0xffffff).child("✓")
}

/// Dalga formu. `mini`: kartlardaki ince, kırmızı dolgulu hâli.
pub fn wave(bars: Option<Rc<Vec<f32>>>, frac: f32, mini: bool) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            if !window.content_mask().bounds.intersects(&b) {
                return;
            }
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let bars = bars.as_deref().filter(|b| !b.is_empty());
            let n = if mini { ((w / 3.) as usize).max(40) } else { bars.map_or(120, |b| b.len()) };
            let step = w / n as f32;
            let thick = if mini { 2. } else { (step - 1.).max(1.) };
            let (base, low, none) = if mini { (h * 0.7, 0.05, 0.08) } else { (h * 0.68, 0.04, 0.06) };
            let (played, dim) = if mini { (RED, 0.3) } else { (TEXT, 0.35) };
            for i in 0..n {
                let v = bars.map_or(none, |b| b[i * b.len() / n].max(low));
                let c = if (i as f32 / n as f32) < frac { played } else { TEXT3 };
                let x = b.origin.x + px(i as f32 * step);
                let mut bar = |y: f32, tall: f32, a: f32| {
                    window.paint_quad(gpui::fill(Bounds::new(point(x, b.origin.y + px(y)), size(px(thick), px(tall))), alpha(c, a)));
                };
                bar(base - v * base, v * base, 1.);
                bar(base + 1., v * (h - base - 1.), dim);
            }
        },
    )
}

fn genre(g: &str) -> Option<gpui::Div> {
    (!g.is_empty()).then(|| div().px(rems(0.45)).py(rems(0.2)).border_1().border_color(rgb(LINE2)).fg(TEXT2).child(format!("#{g}")))
}

fn pill(text: String) -> gpui::Div {
    div().flex_none().px(rems(0.6)).py(rems(0.4)).border_1().border_color(rgb(LINE2)).fs(0.74, 1.).bold().fg(TEXT2).child(text)
}

pub fn key_of(e: &Entry) -> &str {
    match e {
        Entry::Track(t) => &t.song.id,
        Entry::User(u) => &u.id,
        Entry::List(l) => &l.id,
    }
}

pub fn tracks(v: &[Entry]) -> Vec<Song> {
    v.iter().filter_map(|e| if let Entry::Track(t) = e { Some(t.song.clone()) } else { None }).collect()
}

impl Ui {
    /// Dalga formu; ilk istekte arkada çekilir.
    pub fn wave_of(&self, url: &str, cx: &mut Context<Self>) -> Option<Rc<Vec<f32>>> {
        if url.is_empty() {
            return None;
        }
        match self.sound.waves.borrow().get(url) {
            Some(Slot::Ready(w)) => return Some(w.clone()),
            Some(_) => return None,
            None => {}
        }
        self.sound.waves.borrow_mut().insert(url.to_owned(), Slot::Wait);
        let (key, url) = (url.to_owned(), url.to_owned());
        self.job(
            move || sc::waveform(&url),
            move |u, r, _| {
                let slot = r.map_or(Slot::Failed, |w| Slot::Ready(Rc::new(w)));
                u.sound.waves.borrow_mut().insert(key, slot);
            },
            cx,
        );
        None
    }

    /// Çalan parçanın konumu (0..1); başka parça için 0.
    pub fn progress(&self, id: &str) -> f32 {
        let s = &self.snap;
        if s.current().is_some_and(|c| c == id) && s.dur > 0 { s.pos as f32 / s.dur as f32 } else { 0. }
    }

    fn wave_box(&self, url: &str, song: Option<&Song>, cx: &mut Context<Self>) -> gpui::Div {
        let frac = song.map_or(0., |s| self.progress(&s.id));
        let dur = song.map(|s| clock(s.secs * 1000));
        div().relative().mt_auto().pt(rems(0.6)).child(wave(self.wave_of(url, cx), frac, true).w_full().h(rems(3.6))).children(
            dur.map(|d| div().absolute().right_0().bottom(rems(3.6 * 0.3 + 0.13)).px(rems(0.3)).py(rems(0.05)).bg(rgb(0)).fs(0.68, 1.3).fg(TEXT2).child(d)),
        )
    }

    fn play_square(&self, id: SharedString, on: bool) -> gpui::Stateful<gpui::Div> {
        tappable(id, "çal").size(rems(2.9)).flex_none().flex().items_center().justify_center().bg(rgb(0xffffff)).child(icon(if on { "pause" } else { "play" }, 1.25, 0))
    }

    /// Parça kartı: kapak, ▶, ad, dalga formu, sayılar.
    pub fn sc_card(&self, t: &Track, id: &str, at: At, _: &Window, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(id.to_owned());
        let cur = self.snap.current() == Some(&t.song.id);
        let ctx = Ctx { at, k: 0, list: Rc::new(vec![t.song.clone()]) };
        let sub_id = |s: &str| SharedString::from(format!("{id}-{s}"));
        let small = |k: &str, glyph: &'static str, label: &'static str| {
            tappable(sub_id(k), label).flex_none().px(rems(0.6)).py(rems(0.4)).border_1().border_color(rgb(LINE2)).fs(0.74, 1.).bold().fg(TEXT2).hover(|s| s.border_color(rgba(ACCENT_LINE)).text_color(rgb(TEXT))).child(glyph)
        };
        let (a, b, c, d, e) = (t.song.clone(), t.song.clone(), t.song.clone(), t.song.clone(), t.song.clone());
        let (c1, c2, c3) = (ctx.clone(), ctx.clone(), ctx);
        let who = if t.user.name.is_empty() { t.song.artist.clone() } else { t.user.name.clone() };
        let limited = t.limited.map(|l| if l == "geo" { "bu ülkede kapalı" } else { "önizleme" });
        tappable(id.clone(), t.song.title.clone())
            .w_full()
            .flex()
            .gap(rems(1.2))
            .py(rems(1.2))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(covers::cover(&t.song.thumb, 10., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .gap(rems(0.8))
                            .child(self.play_square(sub_id("play"), cur && self.snap.playing).on_click(cx.listener(move |u, _, _, cx| {
                                cx.stop_propagation();
                                if u.snap.current() == Some(&a.id) { post(|p| p.toggle()) } else { u.enqueue(std::slice::from_ref(&a), How::Now, cx) }
                            })))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().fs(0.78, 1.3).fg(TEXT3).child(who))
                                    .child(div().fs(1., 1.3).bold().line_clamp(2).text_ellipsis().fg(if cur { RED } else { TEXT }).child(t.song.title.clone())),
                            )
                            .child(
                                div().flex_none().flex().flex_col().items_end().gap(rems(0.35)).fs(0.72, 1.2).fg(TEXT3).child(ago(&t.created)).children(genre(&t.genre)).children(limited.map(|l| badge(l, true))),
                            ),
                    )
                    .child(self.wave_box(&t.waveform, Some(&t.song), cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rems(0.4))
                            .mt(rems(0.65))
                            .fs(0.74, 1.)
                            .child(pill(format!("♥ {}", short(t.likes))))
                            .child(pill(format!("⟲ {}", short(t.reposts))))
                            .child(small("add", "＋", "sıraya ekle").on_click(cx.listener(move |u, _, _, cx| {
                                cx.stop_propagation();
                                u.enqueue(std::slice::from_ref(&b), How::End, cx);
                            })))
                            .child(small("more", "⋯", "menü").on_click(cx.listener(move |u, _, _, cx| {
                                cx.stop_propagation();
                                u.song_menu(&c, &c1, None, cx);
                            })))
                            .child(div().flex_1())
                            .child(div().fg(TEXT3).child(format!("▶ {} · ✉ {}", short(t.plays), short(t.comments)))),
                    ),
            )
            .on_click(cx.listener(move |u, e: &gpui::ClickEvent, _, cx| {
                if e.click_count() == 2 {
                    u.tap(&d, &c2, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |u, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    u.song_menu(&e, &c3, Some(ev.position), cx);
                }),
            )
            .into_any_element()
    }

    /// Albüm / liste kartı: dalga formu ve numaralı parçalar.
    fn sc_list_card(&self, l: &List, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let known = match self.sound.cards.borrow().get(&l.id) {
            Some(Slot::Ready(d)) => Some(Ok(d.clone())),
            Some(Slot::Failed) => Some(Err(false)),
            Some(Slot::Wait) => Some(Err(true)),
            None => None,
        };
        if known.is_none() {
            self.sound.cards.borrow_mut().insert(l.id.clone(), Slot::Wait);
            let (key, lid) = (l.id.clone(), l.id.clone());
            self.job(
                move || sc::list(&lid),
                move |u, r, _| {
                    let slot = r.map_or(Slot::Failed, |d| Slot::Ready(Rc::new(d)));
                    u.sound.cards.borrow_mut().insert(key, slot);
                },
                cx,
            );
        }
        let data = known.clone().and_then(|r| r.ok());
        let songs: Rc<Vec<Song>> = Rc::new(data.iter().flat_map(|d| d.1.iter().map(|t| t.song.clone())).collect());
        let cur = songs.iter().any(|s| self.snap.current() == Some(&s.id));
        let info = data.as_ref().map_or(l, |d| &d.0);
        let sub_id = |s: &str| SharedString::from(format!("{id}-{s}"));
        let year = if info.year.is_empty() { String::new() } else { format!(" · {}", info.year) };
        let first = data.as_ref().and_then(|d| d.1.first());
        let shown = data.as_ref().and_then(|d| d.1.iter().find(|t| self.snap.current() == Some(&t.song.id))).or(first);
        let (v, v2) = (songs.clone(), songs.clone());
        let item = sc::card(l);
        let ctx = Ctx { at: At::Other, k: 0, list: Rc::default() };
        tappable(SharedString::from(id.to_owned()), l.title.clone())
            .w_full()
            .flex()
            .gap(rems(1.2))
            .py(rems(1.2))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(covers::cover(&l.thumb, 10., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .gap(rems(0.8))
                            .child(self.play_square(sub_id("play"), cur && self.snap.playing).on_click(cx.listener(move |u, _, _, cx| {
                                cx.stop_propagation();
                                if v.is_empty() {
                                    u.say("parçalar yükleniyor…", cx);
                                } else if v.iter().any(|s| u.snap.current() == Some(&s.id)) {
                                    post(|p| p.toggle());
                                } else {
                                    u.enqueue(&v, How::Replace(0), cx);
                                }
                            })))
                            .child(
                                div().flex_1().min_w_0().child(div().truncate().fs(0.78, 1.3).fg(TEXT3).child(l.by.clone())).child(
                                    div()
                                        .flex()
                                        .gap(rems(0.5))
                                        .child(div().min_w_0().truncate().fs(1., 1.3).bold().fg(if cur { RED } else { TEXT }).child(l.title.clone()))
                                        .child(div().flex_none().fs(0.82, 1.6).fg(TEXT3).child(format!("{}{year}", if l.album { "Albüm" } else { "Liste" }))),
                                ),
                            )
                            .child(div().flex_none().flex().flex_col().items_end().gap(rems(0.35)).fs(0.72, 1.2).fg(TEXT3).child(ago(&info.created)).children(genre(&info.genre))),
                    )
                    .child(self.wave_box(shown.map_or("", |t| &t.waveform), shown.map(|t| &t.song), cx))
                    .child(div().mt(rems(0.4)).mb(rems(0.2)).children(self.sc_list_tracks(id, data.as_deref(), known == Some(Err(false)), &songs, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rems(0.4))
                            .mt(rems(0.65))
                            .child(pill(format!("♥ {}", short(l.likes))))
                            .child(pill(format!("⟲ {}", if data.is_some() { short(info.reposts) } else { "–".into() })))
                            .child(
                                tappable(sub_id("add"), "hepsini sıraya ekle")
                                    .px(rems(0.6))
                                    .py(rems(0.4))
                                    .border_1()
                                    .border_color(rgb(LINE2))
                                    .fs(0.74, 1.)
                                    .bold()
                                    .fg(TEXT2)
                                    .hover(|s| s.border_color(rgba(ACCENT_LINE)).text_color(rgb(TEXT)))
                                    .child("＋")
                                    .on_click(cx.listener(move |u, _, _, cx| {
                                        cx.stop_propagation();
                                        if v2.is_empty() { u.say("parçalar yükleniyor…", cx) } else { u.enqueue(&v2, How::End, cx) }
                                    })),
                            )
                            .child(div().flex_1())
                            .when(l.count > 0, |d| d.child(div().fs(0.74, 1.).fg(TEXT3).child(format!("{} parça", l.count)))),
                    ),
            )
            .on_click(cx.listener(move |u, _, _, cx| u.open_item(&item, &ctx, cx)))
            .into_any_element()
    }

    /// Liste kartının içindeki parçalar: ilk beşi, "gör" deyince hepsi.
    fn sc_list_tracks(&self, id: &str, data: Option<&(List, Vec<Track>)>, failed: bool, songs: &Rc<Vec<Song>>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let open = self.open.contains(id);
        let note = |t: &'static str| div().py(rems(0.6)).fs(0.78, 1.3).fg(TEXT3).child(t).into_any_element();
        let sub_id = |s: &str| SharedString::from(format!("{id}-{s}"));
        let mut list = vec![];
        match data {
            None => list.push(note(if failed { "parçalar alınamadı" } else { "parçalar yükleniyor…" })),
            Some(d) if d.1.is_empty() => list.push(note("parça yok")),
            Some(d) => {
                let rows = d.1.iter().enumerate().map(|(i, t)| {
                    let v = songs.clone();
                    let on = self.snap.current() == Some(&t.song.id);
                    tappable(sub_id(&format!("t{i}")), t.song.title.clone())
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(rems(0.7))
                        .h(rems(2.9))
                        .px(rems(0.4))
                        .hover(|s| s.bg(rgba(HOVER)))
                        .child(covers::cover(&t.song.thumb, 2.2, cx))
                        .child(div().min_w(rems(2.)).flex_none().flex().justify_end().fs(0.8, 1.).fg(TEXT3).child(format!("{} ·", i + 1)))
                        .child(div().flex_1().min_w_0().truncate().fs(0.86, 1.3).bold().fg(if on { RED } else { TEXT }).child(t.song.title.clone()))
                        .child(div().flex_none().fs(0.74, 1.).fg(TEXT3).child(format!("▶ {}", short(t.plays))))
                        .on_click(cx.listener(move |u, _, _, cx| {
                            cx.stop_propagation();
                            u.enqueue(&v, How::Replace(i), cx);
                        }))
                });
                let rows: Vec<_> = if open { rows.collect() } else { rows.take(5).collect() };
                let body = div().id(sub_id("rows")).flex().flex_col().children(rows);
                list.push(if open { body.max_h(rems(24.)).overflow_y_scroll().into_any_element() } else { body.into_any_element() });
                if d.1.len() > 5 {
                    let key = id.to_owned();
                    let label = if open { "Daha az göster".to_owned() } else { format!("{} parçayı gör", d.1.len()) };
                    list.push(
                        div()
                            .flex()
                            .child(tappable(sub_id("toggle"), label.clone()).mt(rems(0.5)).fs(0.84, 1.2).bold().hover(|s| s.underline()).child(label).on_click(cx.listener(move |u, _, _, cx| {
                                cx.stop_propagation();
                                if !u.open.remove(&key) {
                                    u.open.insert(key.clone());
                                }
                                cx.notify();
                            })))
                            .into_any_element(),
                    );
                }
            }
        }
        list
    }

    /// Kitaplık ızgarasındaki kart.
    fn sc_tile(&self, e: &Entry, id: String, like: bool, ctx: Ctx, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(id);
        let (title, sub, thumb) = match e {
            Entry::Track(t) => (t.song.title.clone(), if t.user.name.is_empty() { t.song.artist.clone() } else { t.user.name.clone() }, t.song.thumb.clone()),
            Entry::User(u) => (u.name.clone(), format!("♟ {} takipçi", short(u.followers)), u.avatar.clone()),
            Entry::List(l) => (l.title.clone(), l.by.clone(), l.thumb.clone()),
        };
        let user = matches!(e, Entry::User(_));
        let cur = matches!(e, Entry::Track(t) if self.snap.current() == Some(&t.song.id));
        let veil = div().flex().items_center().justify_center().child(div().size(rems(3.)).bg(rgb(RED)).flex().items_center().justify_center().child(icon("play", 1.4, 0xffffff)));
        let art = div()
            .relative()
            .w(relative(if user { 0.88 } else { 1. }))
            .aspect_square()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(LINE))
            .children(covers::picture(&thumb, 10.5, cx))
            .when(!user, |d| d.child(self.veil(&id, veil, cur, cx)));
        let (open, menu, c2) = (e.clone(), e.clone(), ctx.clone());
        tappable(id, title.clone())
            .min_w_0()
            .flex()
            .flex_col()
            .when(user, |d| d.items_center())
            .child(art)
            .child(
                div()
                    .max_w_full()
                    .flex()
                    .mt(rems(0.6))
                    .fs(0.9, 1.3)
                    .bold()
                    .fg(if cur { RED } else { TEXT })
                    .when(like && matches!(e, Entry::Track(_)), |d| d.child(div().flex_none().mr(rems(0.35)).fg(TEXT3).child("♥")))
                    .child(div().min_w_0().truncate().child(title)),
            )
            .child(div().max_w_full().truncate().mt(rems(0.15)).fs(0.8, 1.3).fg(TEXT3).child(sub))
            .on_click(cx.listener(move |u, _, _, cx| u.open_entry(&open, &ctx, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |u, ev: &MouseDownEvent, _, cx| {
                    if let Entry::Track(t) = &menu {
                        cx.stop_propagation();
                        u.song_menu(&t.song, &c2, Some(ev.position), cx);
                    }
                }),
            )
            .into_any_element()
    }

    fn open_entry(&mut self, e: &Entry, ctx: &Ctx, cx: &mut Context<Self>) {
        match e {
            Entry::Track(t) => self.tap(&t.song, ctx, cx),
            Entry::List(l) => self.open_item(&sc::card(l), ctx, cx),
            Entry::User(u) => self.open_artist(u.id.clone(), &u.name, &u.avatar, cx),
        }
    }

    fn sc_grid(&self, key: &str, v: &[Entry], like: bool, width: f32, cx: &mut Context<Self>) -> gpui::Div {
        let songs = Rc::new(tracks(v));
        let mut k = 0;
        let tiles: Vec<AnyElement> = v
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let ctx = Ctx { at: At::Other, k, list: songs.clone() };
                k += matches!(e, Entry::Track(_)) as usize;
                self.sc_tile(e, format!("{key}-{i}"), like, ctx, cx)
            })
            .collect();
        div().grid().grid_cols(parts::cols(width, 10.5, 1.4)).gap_x(rems(1.4)).gap_y(rems(1.6)).children(tiles)
    }

    // --- kitaplık ---------------------------------------------------------------------------------------------

    fn load_sc_library(&mut self, cx: &mut Context<Self>) {
        let old = self.sound.lib_at.is_none_or(|t| t.elapsed() > Duration::from_secs(120));
        if self.sound.lib_busy || !old || !self.online {
            return;
        }
        self.sound.lib_busy = true;
        self.job(
            sc::library,
            |u, r, _| {
                u.sound.lib_busy = false;
                u.sound.lib_at = Some(Instant::now());
                match r {
                    Ok(l) => u.sound.lib = Some(Rc::new(l)),
                    Err(e) => u.sound.lib_error = format!("yüklenemedi: {e}"),
                }
            },
            cx,
        );
    }

    fn sc_lib_tab(&mut self, i: usize, cx: &mut Context<Self>) {
        self.sound.tab = i;
        self.scroll("sclib").set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    pub fn sc_library(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let side = self.sc_side(window);
        let width = self.width(window) - 2. * side;
        let tab = self.sound.tab;
        let tabs = TABS.iter().enumerate().map(|(i, t)| big_tab(("sclib-tab", i), t, i == tab, 1.35).on_click(cx.listener(move |u, _, _, cx| u.sc_lib_tab(i, cx))));
        let nav = div().flex().gap(rems(1.8)).mt(rems(0.4)).mb(rems(1.6)).border_b_1().border_color(rgb(LINE)).children(tabs.collect::<Vec<_>>());
        let page = self.page("sclib").px(rems(side)).pt(rems(1.4)).pb(rems(3.)).child(nav);
        if !sc::logged_in() {
            return page
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(rems(1.))
                        .py(rems(3.))
                        .font_family(SANS)
                        .fs(0.92, 1.5)
                        .fg(TEXT2)
                        .child("Beğendiğin parçalar, listelerin ve takip ettiklerin burada görünsün.")
                        .child(btn("sclib-login", "SoundCloud'a giriş yap", Btn::Solid).px(rems(1.3)).on_click(cx.listener(|u, _, _, cx| u.open_settings(Some("acct"), cx)))),
                )
                .into_any_element();
        }
        self.load_sc_library(cx);
        let Some(d) = self.sound.lib.clone() else {
            let e = self.sound.lib_error.clone();
            return page.child(empty_box(if e.is_empty() { "yükleniyor…".into() } else { e })).into_any_element();
        };
        let head = |t: &'static str| div().fs(1.1, 1.2).bold().child(t);
        let body = match tab {
            0 => {
                let all: [(&'static str, &Vec<Entry>, usize, usize); 5] = [
                    ("Son çalınanlar", &d.recent, 6, 0),
                    ("Beğeniler", &d.likes, 12, 1),
                    ("Listeler", &d.playlists, 6, 2),
                    ("Albümler", &d.albums, 6, 3),
                    ("Takip edilenler", &d.following, 6, 4),
                ];
                if all.iter().all(|a| a.1.is_empty()) {
                    return page.child(empty_box("kitaplığın boş")).into_any_element();
                }
                let secs = all.into_iter().filter(|a| !a.1.is_empty()).map(|(title, v, n, to)| {
                    let more = (to > 0 && v.len() > n).then(|| {
                        tappable(("sclib-all", to), "hepsini gör").fs(0.85, 1.2).fg(TEXT2).hover(|s| s.underline().text_color(rgb(TEXT))).child("Hepsini gör").on_click(cx.listener(move |u, _, _, cx| u.sc_lib_tab(to, cx)))
                    });
                    div()
                        .mb(rems(2.4))
                        .child(div().flex().justify_between().mb(rems(1.)).child(head(title)).children(more))
                        .child(self.sc_grid(&format!("sclib-{to}"), &v[..v.len().min(n)], to == 1, width, cx))
                });
                div().children(secs.collect::<Vec<_>>())
            }
            5 if d.history.is_empty() => empty_box("geçmiş boş"),
            5 => div().children(d.history.iter().enumerate().map(|(i, e)| self.sc_entry(e, &format!("hist-{i}"), window, cx)).collect::<Vec<_>>()),
            _ => {
                let v = [&d.likes, &d.playlists, &d.albums, &d.following][tab - 1];
                if v.is_empty() {
                    empty_box("burada bir şey yok")
                } else {
                    div()
                        .child(div().flex().justify_between().mb(rems(1.)).child(head(TABS[tab])).child(div().fs(0.85, 1.2).fg(TEXT3).child(v.len().to_string())))
                        .child(self.sc_grid(&format!("sclib-t{tab}"), v, tab == 1, width, cx))
                }
            }
        };
        page.child(body).into_any_element()
    }

    pub fn sc_entry(&self, e: &Entry, id: &str, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match e {
            Entry::Track(t) => self.sc_card(t, id, At::Other, window, cx),
            Entry::List(l) => self.sc_list_card(l, id, cx),
            Entry::User(_) => self.sc_tile(e, id.into(), false, Ctx { at: At::Other, k: 0, list: Rc::default() }, cx),
        }
    }
}

pub fn big_tab(id: impl Into<gpui::ElementId>, t: &'static str, on: bool, fs: f32) -> gpui::Stateful<gpui::Div> {
    let line = div().absolute().left_0().bottom_0().h(px(3.)).bg(rgb(TEXT));
    tappable(id, t)
        .relative()
        .pt(rems(0.5))
        .pb(rems(0.95))
        .child(anim::follow(line, "line", if on { 1. } else { 0. }, |d, v| d.w(relative(v.clamp(0., 1.)))))
        .fs(fs, 1.2)
        .bold()
        .fg(if on { TEXT } else { TEXT3 })
        .when(!on, |d| d.hover(|s| s.text_color(rgb(TEXT2))))
        .child(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(epoch("1970-01-02T00:00:05Z"), Some(86_405));
        assert_eq!(epoch("2024-02-29T12:00:00Z"), Some(1_709_208_000));
        assert_eq!(epoch(""), None);
        assert_eq!([50, 7200, 86_400 * 3, 86_400 * 800].map(ago_secs), ["1 dk önce", "2 saat önce", "3 gün önce", "2 yıl önce"]);
    }
}
