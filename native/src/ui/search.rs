//! Arama: YouTube'da üst sonuç kartı ve diğerleri, SoundCloud'da kişiler ve dalga formlu parçalar.

use super::parts::short;
use super::*;
use crate::sc::Entry;

#[derive(Default)]
pub struct Search {
    filter: &'static str,
    /// Son aranan: (yazı, süzgeç).
    last: (String, &'static str),
    seq: usize,
    busy: Option<Instant>,
    page: Option<Rc<yt::Page>>,
    items: Rc<Vec<Item>>,
    sound: Option<(Rc<Vec<Entry>>, i64)>,
}

impl Search {
    pub fn reset(&mut self) {
        *self = Search { filter: self.filter, seq: self.seq + 1, ..Default::default() };
    }
}

const YT: [(&str, &str); 5] = [("", "Tümü"), ("songs", "Şarkılar"), ("albums", "Albümler"), ("artists", "Sanatçılar"), ("playlists", "Listeler")];
const SC: [(&str, &str); 5] = [("", "HEPSİ"), ("songs", "PARÇALAR"), ("artists", "KİŞİLER"), ("albums", "ALBÜMLER"), ("playlists", "LİSTELER")];

fn is_link(q: &str) -> bool {
    let q = q.trim_start_matches("https://").trim_start_matches("http://");
    let host = q.split('/').next().unwrap_or("");
    q.contains('/') && ["youtube.com", "youtu.be"].iter().any(|h| host == *h || host.ends_with(&format!(".{h}")))
}

impl Ui {
    pub fn query(&self, cx: &App) -> String {
        self.search_box.read(cx).value().trim().to_owned()
    }

    /// Yazarken 0,6 sn durunca ara.
    pub fn typed_search(&mut self, cx: &mut Context<Self>) {
        let q = self.query(cx);
        if q.chars().count() < 2 || is_link(&q) {
            return;
        }
        self.later(
            600,
            move |u, cx| {
                if u.query(cx) == q {
                    u.do_search(true, None, cx);
                }
            },
            cx,
        );
    }

    /// `auto`: yazarken; aynı aramayı yinelemez. `window` verilirse arama kutusundan çıkılır.
    pub fn do_search(&mut self, auto: bool, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let q = self.query(cx);
        let kind = self.find.filter;
        if q.is_empty() || auto && self.find.last == (q.clone(), kind) {
            return;
        }
        if let Some(w) = window {
            self.focus.focus(w, cx);
        }
        if is_link(&q) {
            return self.import_link(&q, cx);
        }
        self.close_all(cx);
        if self.tab != Tab::Search {
            self.go(Tab::Search, cx);
        }
        if self.offline(cx) {
            return;
        }
        let seq = self.next_seq();
        self.find = Search { filter: kind, last: (q.clone(), kind), seq, busy: Some(Instant::now()), ..Default::default() };
        cx.notify();
        let failed = move |u: &mut Self, e: String, cx: &mut Context<Self>| {
            u.find.busy = None;
            u.warn(format!("arama başarısız: {e}"), cx);
        };
        if self.mode == Mode::Sc {
            return self.job(
                move || sc::search(&q, kind),
                move |u, r, cx| match r {
                    _ if u.find.seq != seq => {}
                    Ok((v, total)) => {
                        u.find.busy = None;
                        u.find.sound = Some((Rc::new(v), total));
                    }
                    Err(e) => failed(u, e.to_string(), cx),
                },
                cx,
            );
        }
        self.job(
            move || yt::search_kind(&q, kind),
            move |u, r, cx| match r {
                _ if u.find.seq != seq => {}
                Ok(p) => {
                    u.find.busy = None;
                    u.find.items = Rc::new(p.shelves.iter().flat_map(|s| s.items.clone()).collect());
                    u.find.page = Some(Rc::new(p));
                }
                Err(e) => failed(u, e.to_string(), cx),
            },
            cx,
        );
    }

    fn filters(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let all: &[(&'static str, &'static str)] = if self.mode == Mode::Yt { &YT } else { &SC };
        all.iter()
            .map(|&(k, label)| {
                let on = self.find.filter == k;
                tappable(SharedString::from(format!("filter-{k}")), label)
                    .px(rems(0.95))
                    .py(rems(0.55))
                    .border_1()
                    .border_color(rgba(if on { 0xffffffff } else { 0x3b3b3bff }))
                    .fs(0.74, 1.)
                    .bold()
                    .map(|d| if on { d.bg(rgb(0xffffff)).fg(0) } else { d.fg(TEXT2).hover(|s| s.border_color(rgba(ACCENT_LINE)).text_color(rgb(TEXT))) })
                    .child(label)
                    .on_click(cx.listener(move |u, _, _, cx| {
                        u.find.filter = k;
                        u.do_search(false, None, cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect()
    }

    pub fn search_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_yt = self.mode == Mode::Yt;
        let mut out = div().flex().flex_col().gap(rems(1.)).child(div().flex().flex_wrap().gap(rems(0.45)).children(self.filters(cx)));
        if !self.online {
            out = out.child(
                panel()
                    .child(panel_head("ÇEVRİMDIŞI"))
                    .child(div().fs(0.9, 1.5).font_family(SANS).fg(TEXT3).mb(rems(0.8)).child("İnternet yok. Arama yapılamaz ama indirdiğin şarkılarla sıra kurmaya, listeleri düzenlemeye devam edebilirsin."))
                    .child(div().flex().child(btn("to-lib", "KİTAPLIĞA GİT →", Btn::Plain).on_click(cx.listener(|u, _, _, cx| u.go(Tab::Lib, cx))))),
            );
        }
        let q = self.find.last.0.clone();
        let body = div().map(|d| match self.find.busy {
            Some(t) => d.child(anim::spinner(t)),
            None if is_yt => d.children(self.yt_results(&q, self.width(window) > 58., cx)),
            None => d.children(self.sc_results(&q, window, cx)),
        });
        out = out.child(anim::arrive(body, "found", self.find.busy.is_some()));
        self.page("search").px(rems(2.)).pt(rems(1.4)).pb(rems(3.)).child(out).into_any_element()
    }

    fn yt_results(&self, q: &str, wide: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.find.page.clone()?;
        let items = self.find.items.clone();
        let songs = Rc::new(parts::songs_of(&items));
        let mut out = div().flex().flex_col();
        if let Some(t) = &page.top {
            out = out.child(self.top_card(t, wide, cx));
        }
        if items.is_empty() && page.top.is_none() {
            return Some(empty_box(format!("“{q}” için sonuç yok")).into_any_element());
        }
        let title = if page.top.is_some() { "Diğer sonuçlar" } else { "Sonuçlar" };
        let mut k = 0;
        let rows: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let ctx = Ctx { at: At::Search, k, list: songs.clone() };
                match it {
                    Item::Song(s) => {
                        k += 1;
                        self.song_row(s, &ctx, Self::plain(format!("s-{i}")), cx)
                    }
                    it => self.item_row(format!("s-{i}"), it, ctx, None, cx),
                }
            })
            .collect();
        if !rows.is_empty() {
            out = out.child(slashed(title, 1.35, 1.2).mt(rems(0.4)).mb(rems(0.5))).children(rows);
        }
        Some(out.into_any_element())
    }

    /// En iyi sonuç: solda büyük kart, sağda (dar pencerede altında) şarkıları.
    fn top_card(&self, t: &yt::Top, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let (title, _, thumb) = parts::face(&t.item);
        let list = |id: String, shuffle: bool| {
            cx.listener(move |u: &mut Self, _: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                u.play_list(id.clone(), shuffle, cx);
            })
        };
        let mut btns = div().flex().flex_wrap().gap(rems(0.5)).mt(rems(1.));
        if !t.shuffle.is_empty() {
            btns = btns.child(btn("top-shuffle", "⤮ KARIŞTIR", Btn::Solid).on_click(list(t.shuffle.clone(), true)));
        }
        if !t.radio.is_empty() {
            btns = btns.child(btn("top-radio", "◉ MIX", Btn::Plain).on_click(list(t.radio.clone(), false)));
        }
        let ctx = Ctx { at: At::Search, k: 0, list: Rc::new(parts::songs_of(std::slice::from_ref(&t.item))) };
        if let Item::Song(s) = &t.item {
            let s = s.clone();
            btns = btns.child(btn("top-play", "▶ ÇAL", Btn::Solid).on_click(cx.listener(move |u, _, _, cx| {
                cx.stop_propagation();
                u.enqueue(std::slice::from_ref(&s), How::Now, cx);
            })));
        }
        let open = t.item.clone();
        let card = tappable("top", title.clone())
            .when(wide, |d| d.flex_1())
            .min_w_0()
            .flex()
            .items_center()
            .gap(rems(1.4))
            .p(rems(1.6))
            .hover(|s| s.bg(rgba(HOVER)))
            .child(covers::cover(&thumb, 8.5, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().fs(1.55, 1.2).bold().child(title))
                    .child(div().mt(rems(0.35)).fs(0.82, 1.35).fg(TEXT2).child(t.sub.clone()))
                    .child(btns),
            )
            .on_click(cx.listener(move |u, _, _, cx| match &open {
                Item::Song(s) => u.enqueue(std::slice::from_ref(s), How::Now, cx),
                it => u.open_item(it, &ctx, cx),
            }));
        let songs = Rc::new(t.songs.clone());
        let rows: Vec<AnyElement> = (0..songs.len())
            .map(|k| self.song_row(&songs[k], &Ctx { at: At::Search, k, list: songs.clone() }, Self::plain(format!("top-{k}")), cx))
            .collect();
        div()
            .flex()
            .mb(rems(1.8))
            .border_1()
            .border_color(rgb(LINE))
            .bg(rgb(0x111111))
            .when(!wide, |d| d.flex_col())
            .child(card)
            .when(!rows.is_empty(), |d| d.child(div().map(|d| if wide { d.w(relative(0.535)).border_l_1() } else { d.w_full().border_t_1() }).flex_none().border_color(rgb(LINE)).flex().flex_col().justify_center().px(rems(0.4)).py(rems(0.6)).children(rows)))
            .into_any_element()
    }

    fn sc_results(&mut self, q: &str, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (items, total) = self.find.sound.clone()?;
        let n = if total > 0 { short(total) } else { items.len().to_string() };
        let head = sec(">", format!("“{q}” · {n} sonuç")).fs(0.82, 1.2);
        if items.is_empty() {
            return Some(div().child(head).child(empty_box("sonuç yok")).into_any_element());
        }
        let cards: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(k, e)| match e {
                Entry::User(u) => self.sc_user_row(u, k, cx),
                Entry::List(l) => {
                    let kind = if l.album { "albüm" } else { "liste" };
                    let mut sub = format!("{kind} · {}", l.by);
                    if l.count > 0 {
                        sub += &format!(" · {} parça", l.count);
                    }
                    if l.likes > 0 {
                        sub += &format!(" · ♥ {}", short(l.likes));
                    }
                    self.item_row(format!("sc-{k}"), &sc::card(l), Ctx { at: At::Search, k: 0, list: Rc::default() }, Some(sub), cx)
                }
                Entry::Track(t) => self.sc_card(t, &format!("sr-{k}"), At::Search, window, cx),
            })
            .collect();
        Some(div().flex().flex_col().child(head).children(cards).into_any_element())
    }

    fn sc_user_row(&self, u: &sc::User, k: usize, cx: &mut Context<Self>) -> AnyElement {
        let mut sub = format!("♟ {} takipçi", short(u.followers));
        if u.tracks > 0 {
            sub += &format!(" · {} parça", short(u.tracks));
        }
        if !u.city.is_empty() {
            sub += &format!(" · {}", u.city);
        }
        let user = u.clone();
        tappable(("sc-user", k), u.name.clone())
            .group("sc-user")
            .flex()
            .items_center()
            .gap(rems(1.4))
            .pt(rems(1.2))
            .pb(rems(1.6))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(covers::cover(&u.avatar, 9., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().flex().items_center().gap(rems(0.5)).fs(1.2, 1.25).bold().child(div().truncate().child(u.name.clone())).children(u.verified.then(|| sound::check(1.1))))
                    .child(div().mt(rems(0.35)).fs(0.78, 1.35).fg(TEXT3).child(sub)),
            )
            .child(btn(("sc-profile", k), "PROFİL →", Btn::Plain))
            .on_click(cx.listener(move |u, _, _, cx| u.open_artist(user.id.clone(), &user.name, &user.avatar, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::is_link;

    #[test]
    fn only_youtube_links() {
        assert!(is_link("https://music.youtube.com/playlist?list=PL1") && is_link("youtu.be/abc"));
        assert!(!is_link("youtube.com") && !is_link("ac/dc") && !is_link("https://notyoutube.com/x"));
    }
}
