//! Kitaplık: listeler (satır ya da kart), indirilenler ve SoundCloud kitaplığı.

use super::parts::fold;
use super::*;

#[derive(Default)]
pub struct Library {
    /// İndirilenler görünümü (değilse listeler).
    pub downloads: bool,
    pub grid: bool,
    pub size: f32,
    searching: bool,
    /// Arama kutusunda indirilenlerin ipucu yazıyor.
    hint: bool,
    /// Görünen indirilenler: (sürüm, arama) değişince yenilenir.
    shown: Option<((u64, String), Rc<Vec<Song>>)>,
}

impl Library {
    pub fn load() -> Self {
        let size = PREFS.get("libSize").and_then(|v| v.parse().ok()).filter(|v| (0.7..=1.8).contains(v)).unwrap_or(1.);
        Library { grid: PREFS.get("libView").as_deref() == Some("grid"), size, ..Default::default() }
    }
}

impl Ui {
    /// Listenin kitaplıktaki şarkıları, sırasıyla.
    pub fn songs_in(&self, p: &Playlist) -> Vec<Song> {
        let l = lib();
        p.songs.iter().filter_map(|i| l.songs.get(i).cloned()).collect()
    }

    fn lib_query(&self, cx: &App) -> String {
        if self.lib.searching { fold(self.lib_box.read(cx).value().trim()) } else { String::new() }
    }

    fn downloaded(&mut self, q: &str) -> Rc<Vec<Song>> {
        let key = (self.rev, q.to_owned());
        if let Some((k, v)) = &self.lib.shown
            && *k == key {
                return v.clone();
            }
        let mut v: Vec<Song> = lib().songs.values().filter(|s| s.offline() && (q.is_empty() || fold(&format!("{} {}", s.title, s.artist)).contains(q))).cloned().collect();
        v.sort_by_key(|s| std::cmp::Reverse(s.added_at));
        let v = Rc::new(v);
        self.lib.shown = Some((key, v.clone()));
        v
    }

    pub fn lib_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.mode == Mode::Sc && !self.lib.downloads {
            return self.sc_library(window, cx);
        }
        let q = self.lib_query(cx);
        let dl = self.lib.downloads;
        let size = self.lib.size;
        let ib = |id: &'static str, glyph: &'static str, label: &'static str, on: bool, red: bool| {
            tappable(id, label)
                .size(rems(2.1))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(rgba(if on && red { RED_LINE } else if on { ACCENT_LINE } else { 0x3b3b3bff }))
                .bg(rgba(if on && !red { ACCENT_SOFT } else { 0x0b0b0bff }))
                .fs(0.95, 1.)
                .fg(if on && red { RED } else { TEXT })
                .hover(|s| s.border_color(rgba(ACCENT_LINE)))
                .child(glyph)
        };
        let top = div()
            .flex()
            .items_center()
            .gap(rems(0.45))
            .child(slashed(if dl { "İndirilenler" } else { "Kitaplık" }, 1.5, 1.2).flex_1())
            .child(ib("lib-find", "⌕", "ara", self.lib.searching, true).on_click(cx.listener(|u, _, window, cx| u.find_in_lib(window, cx))))
            .child(ib("lib-new", "＋", "yeni", false, false).on_click(cx.listener(|u, _, _, cx| u.add_menu(cx))));
        let top = if dl {
            top
        } else {
            top.child(
                div().w(rems(7.)).h(rems(2.1)).child(
                    range("lib-size", (size - 0.7) / 1.1, THIN, {
                        let ui = cx.entity().downgrade();
                        move |v, done, _, cx| {
                            let _ = ui.update(cx, |u, cx| {
                                u.lib.size = ((0.7 + v * 1.1) * 20.).round() / 20.;
                                if done {
                                    PREFS.set("libSize", &u.lib.size.to_string());
                                }
                                cx.notify();
                            });
                        }
                    })
                    .size_full(),
                ),
            )
            .children([("list", "☰", "liste görünümü", false), ("grid", "▦", "kart görünümü", true)].map(|(k, g, label, grid)| {
                ib(k, g, label, self.lib.grid == grid, false).on_click(cx.listener(move |u, _, _, cx| {
                    u.lib.grid = grid;
                    PREFS.set("libView", k);
                    cx.notify();
                }))
            }))
        };
        if self.lib.hint != dl {
            self.lib.hint = dl;
            self.lib_box.update(cx, |b, cx| b.set_placeholder(if dl { "şarkı ara (internetsiz çalışır)" } else { "listelerde ara" }, window, cx));
        }
        let search = self.lib.searching.then(|| {
            div()
                .flex()
                .items_center()
                .gap(rems(0.3))
                .pl(rems(0.8))
                .border_1()
                .border_color(rgb(LINE2))
                .bg(rgb(0))
                .child(div().fg(RED).child(">"))
                .child(div().flex_1().child(Input::new(&self.lib_box).appearance(false)))
                .child(icon_btn("lib-q-x", "close", "aramayı kapat", 2.3, 0.95, TEXT2).on_click(cx.listener(|u, _, window, cx| u.find_in_lib(window, cx))))
        });
        let body = if dl { self.lib_downloads(&q, window, cx) } else { self.lib_lists(&q, window, cx) };
        self.page("lib").px(rems(2.)).pt(rems(1.4)).pb(rems(3.)).flex().flex_col().gap(rems(1.)).child(top).children(search).child(body).into_any_element()
    }

    fn find_in_lib(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lib.searching = !self.lib.searching;
        let on = self.lib.searching;
        self.lib_box.update(cx, |b, cx| {
            if on { b.focus(window, cx) } else { b.set_value("", window, cx) }
        });
        if !on {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn lib_lists(&mut self, q: &str, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let lists = self.lists.clone();
        let shown: Vec<&Playlist> = lists.iter().filter(|p| q.is_empty() || fold(&p.name).contains(q)).collect();
        let head = sec("≡", format!("{} liste", lists.len()));
        if shown.is_empty() {
            return div().child(head).child(empty_box(if lists.is_empty() { "liste yok" } else { "eşleşen liste yok" })).into_any_element();
        }
        let width = self.width(window) - 4.;
        let (sound, own): (Vec<_>, Vec<_>) = shown.into_iter().partition(|p| p.is_sc());
        let mut out = div().child(head);
        for (title, lists, c) in [("YOUTUBE MUSIC", own, RED), ("SOUNDCLOUD", sound, ORANGE)] {
            if lists.is_empty() {
                continue;
            }
            let items: Vec<AnyElement> = lists.iter().map(|p| self.lib_list(p, cx)).collect();
            let n = parts::cols(width, 10. * self.lib.size, 1.1);
            out = out
                .child(
                    div()
                        .mt(rems(if c == ORANGE { 1.8 } else { 0.2 }))
                        .when(c == ORANGE, |d| d.pt(rems(1.1)).border_t_1())
                        .mb(rems(0.35))
                        .pb(rems(0.4))
                        .border_b_1()
                        .border_color(rgb(LINE))
                        .fs(0.7, 1.4)
                        .fg(c)
                        .child(format!("{title} · {}", lists.len())),
                )
                .child(if self.lib.grid { div().grid().grid_cols(n).gap_x(rems(1.1)).gap_y(rems(1.4)).py(rems(0.8)).children(items) } else { div().children(items) });
        }
        out.into_any_element()
    }

    fn lib_list(&self, p: &Playlist, cx: &mut Context<Self>) -> AnyElement {
        let z = self.lib.size;
        let off = {
            let l = lib();
            p.songs.iter().filter(|i| l.songs.get(*i).is_some_and(Song::offline)).count()
        };
        let n = p.songs.len();
        let sub = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(rems(0.35))
            .fs(0.72, 1.35)
            .fg(TEXT3)
            .children(parts::tag(p))
            .child(format!("{n} şarkı ·"))
            .child(if n > 0 && off == n { div().fg(RED).child("↓ hepsi indirili") } else { div().child(format!("{off} indirili")) });
        let (open, menu, more) = (p.id.clone(), p.id.clone(), p.id.clone());
        let group = SharedString::from(format!("lib-{}", p.id));
        let art = covers::playlist_cover(p);
        let card = self.lib.grid;
        let dots = glyph_btn(SharedString::from(format!("{group}-more")), "⋯", "menü", 2., if card { TEXT } else { TEXT2 }).on_click(cx.listener(move |u, _, _, cx| {
            cx.stop_propagation();
            u.list_menu(&more, None, false, cx);
        }));
        let el = tappable(group.clone(), p.name.clone())
            .group(group.clone())
            .on_click(cx.listener(move |u, _, _, cx| u.open_playlist(&open, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |u, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    u.list_menu(&menu, Some(e.position), false, cx);
                }),
            );
        let name = div().truncate().child(p.name.clone());
        if card {
            let pic = match covers::picture(&art, 10. * z, cx) {
                Some(i) => i.into_any_element(),
                None => div().size_full().flex().items_center().justify_center().fs(2., 1.).fg(LINE2).child("≡").into_any_element(),
            };
            return el
                .min_w_0()
                .child(
                    div()
                        .relative()
                        .w_full()
                        .aspect_square()
                        .bg(rgb(PANEL))
                        .border_1()
                        .border_color(rgb(LINE))
                        .child(pic)
                        .child(div().absolute().top(rems(0.4)).right(rems(0.4)).border_1().border_color(rgb(LINE2)).bg(rgba(0x000000b3)).invisible().group_hover(group, |s| s.visible()).child(dots)),
                )
                .child(name.mt(rems(0.55)).fs(0.88, 1.3).bold())
                .child(sub.mt(rems(0.2)))
                .into_any_element();
        }
        el.flex()
            .items_center()
            .gap(rems(0.65))
            .px(rems(0.25))
            .py(rems(0.45 * z))
            .border_b_1()
            .border_color(rgb(LINE))
            .hover(|s| s.bg(rgba(HOVER)))
            .child(covers::cover(&art, 3. * z, cx))
            .child(div().flex_1().min_w_0().child(name.fs(0.9 * (0.6 + 0.4 * z), 1.3)).child(sub))
            .child(dots)
            .into_any_element()
    }

    fn lib_downloads(&mut self, q: &str, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let songs = self.downloaded(q);
        let scroll = self.scroll("lib");
        let bar = self.bar_buttons("lib", &songs, cx);
        let out = div().flex().flex_col().gap(rems(0.6)).child(bar).child(sec("♪", format!("{} şarkı", songs.len())));
        if songs.is_empty() {
            return out.child(empty_box(if q.is_empty() { "indirilen yok" } else { "eşleşen şarkı yok" })).into_any_element();
        }
        out.child(self.song_list("lib-found", &songs, At::Lib, None, &scroll, window, cx)).into_any_element()
    }

    /// Hepsini çal / karışık / sıraya.
    fn bar_buttons(&self, id: &str, songs: &Rc<Vec<Song>>, cx: &mut Context<Self>) -> gpui::Div {
        let one = |k: &str, label: &'static str, kind, how: How, cx: &mut Context<Self>| {
            let s = songs.clone();
            btn(SharedString::from(format!("{id}-{k}")), label, kind).on_click(cx.listener(move |u, _, _, cx| {
                if s.is_empty() { u.say("liste boş", cx) } else { u.enqueue(&s, how, cx) }
            }))
        };
        div()
            .flex()
            .gap(rems(0.45))
            .child(one("play", "▶ HEPSİNİ ÇAL", Btn::Solid, How::Replace(0), cx))
            .child(one("shuf", "⤮ KARIŞIK", Btn::Plain, How::Shuffle, cx))
            .child(one("add", "＋ SIRAYA", Btn::Plain, How::End, cx))
    }
}
