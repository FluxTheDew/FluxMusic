//! SoundCloud sanatçı sayfası: sekmeler, benzer sanatçılar, takip.

use super::parts::short;
use super::sheet::Sheet;
use super::sound::*;
use super::*;
use crate::sc::{Artist, Feed, User};

const ARTIST_TABS: [&str; 6] = ["Hepsi", "Popüler parçalar", "Parçalar", "Albümler", "Listeler", "Repostlar"];

impl Ui {
    /// Sekmenin sonuna yaklaşınca devamını getir.
    fn artist_more(&mut self, key: usize, tab: usize, cx: &mut Context<Self>) {
        let Some(s) = self.sheet_mut(key).filter(|s| !s.more_busy) else { return };
        let Some(url) = s.sound.as_ref().map(|a| a.tabs[tab - 1].next.clone()).filter(|u| !u.is_empty()) else { return };
        s.more_busy = true;
        self.job(
            move || sc::page(&url),
            move |u, r, cx| {
                let failed = r.as_ref().err().map(|e| format!("devamı alınamadı: {e}"));
                if let Some(s) = u.sheet_mut(key) {
                    s.more_busy = false;
                    if let Some(a) = &mut s.sound {
                        let t = &mut Rc::make_mut(a).tabs[tab - 1];
                        let got: Feed = r.unwrap_or_default();
                        let seen: HashSet<String> = t.items.iter().map(|e| key_of(e).to_owned()).collect();
                        t.items.extend(got.items.into_iter().filter(|e| !seen.contains(key_of(e))));
                        t.next = got.next;
                    }
                }
                if let Some(e) = failed {
                    u.warn(e, cx);
                }
            },
            cx,
        );
    }

    fn follow(&mut self, key: usize, id: String, cx: &mut Context<Self>) {
        let Some(s) = self.sheet_mut(key) else { return };
        let me = s.sound.as_ref().is_some_and(|a| a.user.id == id);
        let on = if me { s.sound.as_ref().is_some_and(|a| a.following) } else { s.follows.get(&id).copied().unwrap_or(false) };
        let i = id.clone();
        self.job(
            move || sc::follow(&i, !on),
            move |u, r, cx| {
                if let Err(e) = r {
                    return u.warn(format!("olmadı: {e}"), cx);
                }
                if let Some(s) = u.sheet_mut(key) {
                    match s.sound.as_mut().filter(|_| me) {
                        Some(a) => Rc::make_mut(a).following = !on,
                        None => {
                            s.follows.insert(id, !on);
                        }
                    }
                }
                u.say(if on { "takip bırakıldı" } else { "♟ takip edildi" }, cx);
            },
            cx,
        );
    }

    pub fn sound_artist(&mut self, s: &Sheet, a: Rc<Artist>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page_key = format!("sheet-{}", s.key);
        let key = s.key;
        let scroll = self.scroll(&page_key);
        let (off, max) = (-f32::from(scroll.offset().y), f32::from(scroll.max_offset().y));
        if s.tab > 0 && off + 900. > max {
            self.artist_more(key, s.tab, cx);
        }
        let tag = |t: String, size: f32| div().px(rems(0.6)).py(rems(0.25)).bg(rgba(0x000000d1)).fs(size, 1.2).fg(0xdddddd).child(t);
        let u = &a.user;
        let hero = div()
            .relative()
            .w_full()
            .h(rems(20.))
            .overflow_hidden()
            .bg(gpui::linear_gradient(135., gpui::linear_color_stop(rgb(0x3a3a3a), 0.), gpui::linear_color_stop(rgb(0x121212), 1.)))
            .children(covers::wide(&a.banner, 1240, 260, cx).map(|i| div().absolute().inset_0().child(i)))
            .child(
                div()
                    .absolute()
                    .left(rems(2.4))
                    .right(rems(2.4))
                    .bottom(rems(2.))
                    .flex()
                    .items_center()
                    .gap(rems(1.8))
                    .child(covers::cover(&u.avatar, 12.5, cx).border_1().border_color(rgba(0xffffff1f)))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(rems(0.4))
                            .child(div().flex().items_center().gap(rems(0.6)).child(tag(u.name.clone(), 1.6).bold().fg(0xffffff)).children(u.verified.then(|| check(1.3))))
                            .when(!a.full.is_empty() && a.full != u.name, |d| d.child(tag(a.full.clone(), 0.95)))
                            .when(!u.city.is_empty(), |d| d.child(tag(u.city.clone(), 0.95)))
                            .when(a.pro, |d| d.child(div().px(rems(0.5)).py(rems(0.2)).bg(rgb(0xffffff)).fs(0.7, 1.3).bold().fg(0).child("ARTIST PRO"))),
                    ),
            );
        let tabs: Vec<_> = ARTIST_TABS
            .iter()
            .enumerate()
            .map(|(i, t)| {
                big_tab(("sca-tab", i), t, i == s.tab, 1.05).on_click(cx.listener(move |u, _, _, cx| {
                    if let Some(s) = u.sheet_mut(key) {
                        s.tab = i;
                    }
                    u.scroll(&format!("sheet-{key}")).set_offset(point(px(0.), px(0.)));
                    cx.notify();
                }))
            })
            .collect();
        let me = a.following;
        let (id, url) = (u.id.clone(), u.url.clone());
        let name = u.name.clone();
        let mut pool = tracks(&a.tabs[0].items);
        pool.extend(tracks(&a.tabs[1].items));
        let mut seen = HashSet::new();
        pool.retain(|s| seen.insert(s.id.clone()));
        let bar = div()
            .flex()
            .flex_wrap()
            .items_end()
            .justify_between()
            .gap(rems(1.))
            .mb(rems(1.6))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(div().flex().flex_wrap().gap(rems(1.6)).children(tabs))
            .child(
                div()
                    .flex()
                    .gap(rems(0.5))
                    .pb(rems(0.7))
                    .child(btn("sca-station", "◉ İstasyon", Btn::Plain).on_click(cx.listener(move |u, _, _, cx| {
                        if pool.is_empty() {
                            return u.warn("parça yok", cx);
                        }
                        u.enqueue(&pool, How::Shuffle, cx);
                        u.say(format!("◉ {name} istasyonu"), cx);
                    })))
                    .child(btn("sca-follow", if me { "♟ Takiptesin" } else { "♟ Takip et" }, if me { Btn::Plain } else { Btn::Solid }).on_click(cx.listener(move |u, _, _, cx| u.follow(key, id.clone(), cx))))
                    .child(btn("sca-share", "↗ Paylaş", Btn::Plain).on_click(cx.listener(move |u, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
                        u.say("↗ bağlantı kopyalandı", cx);
                    }))),
            );

        let mut main = div().flex_1().min_w_0();
        let mut shown = 0;
        if s.tab == 0 {
            for (t, title, n) in [(1, "Son paylaşılanlar", 3), (0, "Popüler parçalar", 3), (2, "Albümler", 2), (3, "Listeler", 2), (4, "Repostlar", 3)] {
                let v = &a.tabs[t].items;
                if v.is_empty() {
                    continue;
                }
                let more = (v.len() > n).then(|| {
                    tappable(("sca-more", t), "hepsini gör").fs(0.82, 1.2).fg(TEXT2).hover(|s| s.underline().text_color(rgb(TEXT))).child("Hepsini gör").on_click(cx.listener(move |u, _, _, cx| {
                        if let Some(s) = u.sheet_mut(key) {
                            s.tab = t + 1;
                        }
                        u.scroll(&format!("sheet-{key}")).set_offset(point(px(0.), px(0.)));
                        cx.notify();
                    }))
                });
                main = main.child(div().flex().justify_between().mt(rems(if shown > 0 { 2. } else { 0.4 })).mb(rems(0.2)).child(div().fs(1.2, 1.2).bold().child(title)).children(more));
                shown += v.len().min(n);
                main = main.children(v.iter().take(n).enumerate().map(|(i, e)| self.sc_entry(e, &format!("sca-{key}-{t}-{i}"), window, cx)).collect::<Vec<_>>());
            }
        } else {
            let t = &a.tabs[s.tab - 1];
            shown = t.items.len();
            main = main.children(t.items.iter().enumerate().map(|(i, e)| self.sc_entry(e, &format!("sca-{key}-{}-{i}", s.tab - 1), window, cx)).collect::<Vec<_>>());
            if !t.next.is_empty() {
                main = main.child(div().py(rems(1.)).fs(0.8, 1.3).fg(TEXT3).child(if s.more_busy { "yükleniyor…" } else { "↓ kaydırdıkça devamı gelir" }));
            }
        }
        if shown == 0 {
            main = main.child(empty_box("burada bir şey yok"));
        }
        // Sağ sütun kaydırınca ekranda kalır (CSS sticky).
        let rem = f32::from(window.rem_size());
        let stick = if shown > 3 { (off - 24.2 * rem).max(0.) } else { 0. };
        let side = self.artist_side(s, &a, cx).relative().top(px(stick));
        let page = self.page(&page_key).child(hero).child(div().px(rems(2.4)).pb(rems(3.)).child(bar).child(div().flex().items_start().gap(rems(2.6)).child(main).child(side)));
        page.into_any_element()
    }

    /// Sayılar, açıklama, benzer sanatçılar (üçer üçer) ve takipçiler.
    fn artist_side(&self, s: &Sheet, a: &Artist, cx: &mut Context<Self>) -> gpui::Div {
        let key = s.key;
        let stat = |t: &'static str, n: i64, first: bool| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(rems(0.3))
                .when(!first, |d| d.pl(rems(0.8)).border_l_1().border_color(rgb(LINE)))
                .child(div().fs(0.78, 1.2).fg(TEXT3).child(t))
                .child(div().fs(1.35, 1.).bold().child(short(n)))
        };
        let head = |t: String| div().flex().items_center().justify_between().mt(rems(0.6)).pb(rems(0.45)).border_b_1().border_color(rgb(LINE)).fs(0.72, 1.2).fg(TEXT3).child(t);
        let mut out = div()
            .w(rems(21.))
            .flex_none()
            .flex()
            .flex_col()
            .gap(rems(0.9))
            .pl(rems(1.6))
            .border_l_1()
            .border_color(rgb(LINE))
            .child(div().flex().child(stat("Takipçi", a.user.followers, true)).child(stat("Takip", a.followings, false)).child(stat("Parça", a.user.tracks, false)));
        if !a.desc.is_empty() {
            out = out.child(div().id("sca-desc").max_h(rems(9.)).overflow_y_scroll().font_family(SANS).fs(0.84, 1.5).fg(TEXT2).child(a.desc.clone()));
        }
        let n = a.related.len();
        if n > 0 {
            out = out.child(head("♟ BENZER SANATÇILAR".into()).when(n > 3, |d| {
                d.child(tappable("sca-refresh", "yenile").hover(|s| s.text_color(rgb(TEXT))).child("↻ Yenile").on_click(cx.listener(move |u, _, _, cx| {
                    if let Some(s) = u.sheet_mut(key) {
                        s.related += 3;
                    }
                    cx.notify();
                })))
            }));
            for i in 0..n.min(3) {
                let u = &a.related[(s.related + i) % n];
                let on = s.follows.get(&u.id).copied().unwrap_or(false);
                let (user, id): (User, String) = (u.clone(), u.id.clone());
                out = out.child(
                    tappable(("sca-rel", i), u.name.clone())
                        .flex()
                        .items_center()
                        .gap(rems(0.8))
                        .child(covers::cover(&u.avatar, 3.6, cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().flex().items_center().gap(rems(0.3)).fs(0.88, 1.3).bold().child(div().truncate().child(u.name.clone())).children(u.verified.then(|| check(1.))))
                                .child(div().mt(rems(0.2)).fs(0.74, 1.3).fg(TEXT3).child(format!("♟ {} · ♫ {}", short(u.followers), short(u.tracks)))),
                        )
                        .child(
                            tappable(("sca-fbtn", i), "takip")
                                .px(rems(0.75))
                                .py(rems(0.4))
                                .flex_none()
                                .border_1()
                                .border_color(rgba(if on { RED_LINE } else { 0x3b3b3bff }))
                                .fs(0.75, 1.2)
                                .fg(if on { RED } else { TEXT })
                                .hover(|s| s.border_color(rgba(ACCENT_LINE)))
                                .child(if on { "Takiptesin" } else { "Takip et" })
                                .on_click(cx.listener(move |u, _, _, cx| {
                                    cx.stop_propagation();
                                    u.follow(key, id.clone(), cx);
                                })),
                        )
                        .on_click(cx.listener(move |u, _, _, cx| u.open_artist(user.id.clone(), &user.name, &user.avatar, cx))),
                );
            }
        }
        if !a.fans.is_empty() {
            let fans = a.fans.iter().enumerate().map(|(i, u)| {
                let user = u.clone();
                let name = SharedString::from(u.name.clone());
                tappable(("sca-fan", i), name.clone())
                    .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(name.clone()).build(w, cx))
                    .child(covers::cover(&u.avatar, 2.9, cx))
                    .on_click(cx.listener(move |u, _, _, cx| u.open_artist(user.id.clone(), &user.name, &user.avatar, cx)))
            });
            out = out.child(head(format!("♟ {} TAKİPÇİ", short(a.user.followers)))).child(div().flex().flex_wrap().gap(rems(0.3)).children(fans.collect::<Vec<_>>()));
        }
        out
    }
}
