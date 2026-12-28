//! Sayfaların ortak parçaları: şarkı satırı, raflar, kartlar, yalnız görünen satırları çizen uzun liste.

use super::*;

/// Şarkı satırı yüksekliği (rem).
pub const ROW: f32 = 3.;

/// Satırın yerine göre değişen yanları.
#[derive(Clone, Default)]
pub struct Look {
    /// "liste-sıra": sondaki sayıdan öncesi seçimin ve sıralamanın anahtarı.
    pub id: String,
    /// Tablo: sıra no ve sanatçı kendi sütununda.
    pub table: bool,
    /// (dinlenme, albüm): sanatçı sayfasındaki ek sütunlar.
    pub meta: Option<(String, String)>,
    /// Satırın içinde kaydığı alan (klavyeyle gezinirken görünür tutulur).
    pub scroll: Option<ScrollHandle>,
    /// Sürükleyerek sıralanabilir (`scroll` da gerekir).
    pub sort: Option<Moved>,
    /// ＋ farklı bir şey yapıyorsa (öneriyi listeye ekle).
    pub add: Option<Act>,
}

/// Bir raf ya da ana sayfa bölümü.
#[derive(Clone)]
pub struct Section {
    pub key: String,
    pub title: String,
    pub strap: String,
    pub avatar: String,
    pub wide: bool,
    pub rows: bool,
    pub items: Vec<Item>,
    pub at: At,
}

/// En az `min` enli kaç sütun sığar.
pub fn cols(width: f32, min: f32, gap: f32) -> u16 {
    (((width + gap) / (min + gap)).floor() as u16).max(1)
}

/// Liste kaynağı etiketi: YT / SC (kendi listelerinde yok).
pub fn tag(p: &Playlist) -> Option<AnyElement> {
    let (t, c, line) = if p.is_sc() { ("SC", ORANGE, 0xff7a2f73) } else { ("YT", RED, RED_LINE) };
    p.src.as_ref()?;
    Some(div().flex_none().px(rems(0.3)).py(rems(0.15)).border_1().border_color(rgba(line)).fs(0.58, 1.).bold().fg(c).child(t).into_any_element())
}

/// YouTube ana sayfasında düz yazı tipi (`sans` boyunda), başka her yerde eş aralıklı.
fn lettered(d: gpui::Div, ytm: bool, sans: f32, mono: f32, line: f32) -> gpui::Div {
    if ytm { d.font_family(SANS).fs(sans, line) } else { d.fs(mono, line) }
}

/// Öğenin (ad, alt yazı, kapak).
pub fn face(it: &Item) -> (String, String, String) {
    match it {
        Item::Song(s) => {
            let s = song(&s.id).unwrap_or_else(|| s.clone());
            (s.title, s.artist, s.thumb)
        }
        Item::List(c) | Item::Artist(c) => (c.title.clone(), c.sub.clone(), c.thumb.clone()),
    }
}

pub fn songs_of(items: &[Item]) -> Vec<Song> {
    items.iter().filter_map(|i| if let Item::Song(s) = i { Some(s.clone()) } else { None }).collect()
}

/// Karşılaştırma anahtarı: küçük harf, aksansız.
pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'ı' | 'î' | 'í' | 'ì' | 'ï' => 'i',
            'ş' => 's',
            'ç' => 'c',
            'ğ' => 'g',
            'ö' | 'ó' | 'ô' | 'ò' => 'o',
            'ü' | 'û' | 'ú' | 'ù' => 'u',
            'â' | 'á' | 'à' | 'ä' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// 1234567 → "1,2 Mn"
pub fn short(n: i64) -> String {
    let f = n as f64;
    match n {
        10_000_000.. => format!("{:.0} Mn", f / 1e6),
        1_000_000.. => format!("{:.1} Mn", f / 1e6).replace('.', ","),
        10_000.. => format!("{:.0} B", f / 1e3),
        1000.. => format!("{:.1} B", f / 1e3).replace('.', ","),
        _ => n.to_string(),
    }
}

impl Ui {
    /// YouTube Music ana sayfası mı?
    fn ytm(&self, at: &At) -> bool {
        self.mode == Mode::Yt && *at == At::Home
    }

    /// Dikey kayan sayfa.
    pub fn page(&mut self, key: &str) -> gpui::Stateful<gpui::Div> {
        div().id(SharedString::from(format!("page-{key}"))).size_full().overflow_y_scroll().track_scroll(&self.scroll(key))
    }

    /// Şarkının bilinen (kitaplıktaki) hâli.
    pub fn fresh(&self, s: &Song) -> Song {
        song(&s.id).unwrap_or_else(|| s.clone())
    }

    /// Üstüne gelince beliren katman (150 ms). `el` kapsayıcısı `group(id)` olmalı.
    pub fn veil(&self, id: &SharedString, el: gpui::Div, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let state: Entity<bool> = self.hover(id, cx);
        let show = on || *state.read(cx);
        div()
            .id(SharedString::from(format!("{id}-veil")))
            .absolute()
            .inset_0()
            .on_hover(move |h, _, cx| {
                state.update(cx, |s, cx| {
                    *s = *h;
                    cx.notify();
                })
            })
            .child(anim::follow(el.absolute().inset_0(), SharedString::from(format!("{id}-fade")), if show { 1. } else { 0. }, |d, v| d.opacity(v.clamp(0., 1.))))
            .into_any_element()
    }

    fn hover(&self, id: &SharedString, cx: &mut Context<Self>) -> Entity<bool> {
        if let Some(e) = self.hovers.borrow().get(id) {
            return e.clone();
        }
        let e = cx.new(|_| false);
        cx.observe(&e, |_, _, cx| cx.notify()).detach();
        self.hovers.borrow_mut().insert(id.clone(), e.clone());
        e
    }

    /// ▶ katmanlı kapak kutusu.
    fn card_art(&self, id: &SharedString, thumb: &str, wide: bool, ytm: bool, on: bool, cx: &mut Context<Self>) -> gpui::Div {
        let pic = if wide { covers::wide(thumb, 640, 360, cx) } else { covers::picture(thumb, 13.5, cx) };
        let veil = div().flex().items_center().justify_center().fs(2., 1.).fg(0xffffff);
        let veil = if ytm { veil.bg(rgba(0x00000040)).child(icon("play", 3.4, 0xffffff)) } else { veil.bg(rgba(0x00000066)).child("▶") };
        div()
            .relative()
            .w_full()
            .map(|d| if wide { d.aspect_ratio(16. / 9.) } else { d.aspect_square() })
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(if on { RED } else { LINE }))
            .child(match pic {
                Some(p) => p.into_any_element(),
                None => div().size_full().flex().items_center().justify_center().fs(2., 1.).fg(LINE2).child("♪").into_any_element(),
            })
            .child(self.veil(id, veil, false, cx))
    }

    /// Raf ve ızgaralardaki kart.
    pub fn card(&self, id: String, it: &Item, ctx: Ctx, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = SharedString::from(id);
        let (title, sub, thumb) = face(it);
        let (cur, off) = match it {
            Item::Song(s) => (self.snap.current() == Some(&s.id), !self.online && !self.fresh(s).offline()),
            _ => (false, false),
        };
        let ytm = self.ytm(&ctx.at);
        let art = self.card_art(&id, &thumb, wide, ytm, cur, cx);
        let (open, menu) = (it.clone(), it.clone());
        let (c, c2) = (ctx.clone(), ctx);
        let base = tappable(id.clone(), title.clone())
            .w_full()
            .min_w_0()
            .when(off, |d| d.opacity(0.4))
            .on_click(cx.listener(move |u, _, _, cx| u.open_item(&open, &c, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |u, e: &MouseDownEvent, _, cx| {
                    match &menu {
                        Item::Song(s) => u.song_menu(s, &c2, Some(e.position), cx),
                        Item::List(l) => match l.id.strip_prefix("pl:") {
                            Some(p) => u.list_menu(p, Some(e.position), false, cx),
                            None => return,
                        },
                        _ => return,
                    }
                    cx.stop_propagation();
                }),
            );
        base.child(art)
            .child(lettered(div(), ytm, 1., 0.9, 1.3).mt(rems(0.6)).truncate().bold().child(title))
            .child(lettered(div(), ytm, 0.92, 0.76, 1.35).truncate().fg(TEXT3).child(sub))
            .into_any_element()
    }

    /// Başlık, ‹ › ve yatay kayan (ya da "Diğer" ile açılmış) kartlar. `width`: iç genişlik (rem).
    pub fn shelf(&mut self, sec: &Section, pad: f32, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let ytm = self.ytm(&sec.at);
        let all = self.open.contains(&sec.key);
        let scroll = self.scroll(&sec.key);
        let songs = Rc::new(songs_of(&sec.items));
        let ctx = |s: &Song| Ctx { at: sec.at.clone(), k: songs.iter().position(|x| x.id == s.id).unwrap_or(0), list: songs.clone() };
        let ctx_of = |it: &Item| match it {
            Item::Song(s) => ctx(s),
            _ => Ctx { at: sec.at.clone(), k: 0, list: songs.clone() },
        };
        let arrow = |id: &str, glyph: &'static str, dir: f32, this: &Self, cx: &mut Context<Self>| {
            let h = this.scrolls[&sec.key].clone();
            tappable(SharedString::from(format!("{}-{id}", sec.key)), if dir < 0. { "geri kaydır" } else { "ileri kaydır" })
                .size(rems(2.2))
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(rgb(LINE2))
                .when(all, |d| d.invisible())
                .hover(|s| s.border_color(rgba(ACCENT_LINE)))
                .child(icon(glyph, 1.05, TEXT2))
                .on_click(cx.listener(move |u, _, _, cx| u.slide(&h, dir, cx)))
        };
        let more = {
            let key = sec.key.clone();
            tappable(SharedString::from(format!("{key}-more")), "hepsini göster")
                .px(rems(0.85))
                .py(rems(0.5))
                .border_1()
                .border_color(rgb(LINE2))
                .when(ytm, |d| d.font_family(SANS))
                .fs(0.74, 1.)
                .bold()
                .hover(|s| s.border_color(rgba(ACCENT_LINE)))
                .child(if all { "Daralt" } else { "Diğer" })
                .on_click(cx.listener(move |u, _, _, cx| {
                    if !u.open.remove(&key) {
                        u.open.insert(key.clone());
                    }
                    cx.notify();
                }))
        };
        let titles = div()
            .flex_1()
            .min_w_0()
            .when(!sec.strap.is_empty(), |d| {
                let strap = sec.strap.replace('i', "İ").to_uppercase();
                d.child(lettered(div(), ytm, 0.9, 0.72, 1.4).truncate().fg(TEXT3).child(strap))
            })
            .child(if ytm {
                div().font_family(SANS).fs(1.5, 1.2).bold().truncate().child(sec.title.clone())
            } else {
                slashed(sec.title.clone(), 1.3, 1.2)
            });
        let head = div()
            .flex()
            .map(|d| if ytm { d.items_end() } else { d.items_center() })
            .gap(rems(0.9))
            .px(rems(pad))
            .pb(rems(0.9))
            .when(!sec.avatar.is_empty(), |d| d.child(covers::cover(&sec.avatar, 3.4, cx)))
            .child(titles)
            .when(!sec.rows, |d| d.child(div().flex().flex_none().items_center().gap(rems(0.4)).child(more).child(arrow("l", "left", -1., self, cx)).child(arrow("r", "right", 1., self, cx))));

        let body = if sec.rows {
            let side = (width * 0.32).max(24.);
            let mut columns = vec![];
            for (c, chunk) in sec.items.chunks(4).enumerate() {
                let rows: Vec<AnyElement> = chunk
                    .iter()
                    .enumerate()
                    .map(|(i, it)| match it {
                        Item::Song(s) => self.song_row(s, &ctx(s), Look { id: format!("{}-{}", sec.key, c * 4 + i), ..Default::default() }, cx),
                        it => self.item_row(format!("{}-{c}-{i}", sec.key), it, ctx_of(it), None, cx),
                    })
                    .collect();
                columns.push(div().w(rems(side)).flex_none().children(rows));
            }
            div().id(SharedString::from(sec.key.clone())).flex().gap(rems(0.8)).px(rems(pad)).overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&scroll).children(columns).into_any_element()
        } else {
            let (w, gap) = (if sec.wide { 20. } else { 13.5 }, 1.1);
            // Kayan rafta yalnız görünen kartlar (ve iki yandan birer ikişer) çizilir.
            let shown = width + 2. * pad;
            let view = f32::from(scroll.bounds().size.width);
            let left = if view > 0. { -f32::from(scroll.offset().x) / view * shown } else { 0. };
            let near = |i: usize| all || ((i + 2) as f32 * (w + gap) > left && (i as f32 - 1.) * (w + gap) < left + shown);
            let cards = sec.items.iter().enumerate().map(|(i, it)| if near(i) { self.card(format!("{}-{i}", sec.key), it, ctx_of(it), sec.wide, cx) } else { gpui::Empty.into_any_element() }).collect::<Vec<_>>();
            if all {
                div().px(rems(pad)).grid().grid_cols(cols(width, w, gap)).gap(rems(gap)).children(cards).into_any_element()
            } else {
                div()
                    .id(SharedString::from(sec.key.clone()))
                    .flex()
                    .gap(rems(gap))
                    .px(rems(pad))
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&scroll)
                    .children(cards.into_iter().map(|c| div().w(rems(w)).flex_none().child(c)))
                    .into_any_element()
            }
        };
        div().w_full().child(head).child(body).into_any_element()
    }

    /// Şarkı satırı: tık → seç, çift tık ya da ▶ → çal, sağ tık / ⋯ → menü, sürükle → sırala ya da listeye at.
    pub fn song_row(&self, s: &Song, ctx: &Ctx, look: Look, cx: &mut Context<Self>) -> AnyElement {
        let s = self.fresh(s);
        let ytm = self.ytm(&ctx.at);
        let id = SharedString::from(look.id.clone());
        let key = SharedString::from(look.id.rsplit_once('-').map_or("", |x| x.0).to_owned());
        let queue = ctx.at == At::Queue;
        let cur = if queue { ctx.k == self.snap.index } else { self.snap.current() == Some(&s.id) };
        let on = cur && self.snap.playing;
        let picked = self.picked(&key, ctx.k, &s.id);
        let off = !self.online && !s.offline();

        let play = {
            let (s, ctx) = (s.clone(), ctx.clone());
            tappable(SharedString::from(format!("{id}-play")), "çal").on_click(cx.listener(move |u, _, _, cx| {
                cx.stop_propagation();
                if cur { post(|p| p.toggle()) } else { u.tap(&s, &ctx, cx) }
            }))
        };
        let glyph = || icon(if on { "pause" } else { "play" }, 1., 0xffffff);
        let mark = |g: &'static str| div().flex_none().fs(0.72, 1.).fg(RED).child(g);
        let marks = [(s.id.starts_with("local:"), "◆"), (s.offline() && s.remote(), "↓"), (s.liked, "♥")];
        let marks = marks.into_iter().filter(|m| m.0).map(|m| mark(m.1)).collect::<Vec<_>>();
        let title = lettered(div(), ytm, 0.95, 0.86, 1.3).truncate().fg(if off { TEXT3 } else if cur { RED } else { TEXT }).when(off, |d| d.line_through()).child(s.title.clone());
        let by = if s.artist.is_empty() { "—".to_owned() } else { s.artist.clone() };
        let cell = |w: f32, t: String| div().w(relative(w)).flex_none().min_w_0().truncate().fs(0.78, 1.3).fg(TEXT3).child(t);

        let mut inner = div().size_full().flex().items_center().gap(rems(0.7)).px(rems(0.6));
        if look.table {
            inner = inner.child(
                play
                    .relative()
                    .w(rems(1.8))
                    .h_full()
                    .flex_none()
                    .child(div().absolute().inset_0().flex().items_center().justify_end().fs(0.74, 1.).fg(if cur { RED } else { TEXT3 }).group_hover(id.clone(), |s| s.invisible()).child(if cur { "▶".into() } else { (ctx.k + 1).to_string() }))
                    .child(div().absolute().inset_0().flex().items_center().justify_end().invisible().group_hover(id.clone(), |s| s.visible()).child(glyph())),
            );
            inner = inner.child(covers::cover(&s.thumb, 2.2, cx)).child(div().flex_1().min_w_0().flex().items_center().gap(rems(0.5)).child(div().min_w_0().child(title)).children(marks));
            inner = match look.meta.clone() {
                Some((plays, album)) => inner.child(cell(0.22, plays)).child(cell(0.24, album)),
                None => inner.child(cell(0.3, by)),
            };
        } else {
            let art = covers::cover(&s.thumb, 2.4, cx);
            let over = div().absolute().inset_0().flex().items_center().justify_center().bg(rgba(0x00000099)).when(!cur, |d| d.invisible().group_hover(id.clone(), |s| s.visible())).child(glyph());
            let sub = lettered(div(), ytm, 0.85, 0.72, 1.35).flex().items_center().gap(rems(0.35)).min_w_0().fg(TEXT3).children(marks).child(div().min_w_0().truncate().child(by));
            inner = inner.child(play.relative().flex_none().child(art).child(over)).child(div().flex_1().min_w_0().child(title).child(sub));
        }
        // Süre her zaman, düğmeler üstüne gelince.
        let button = |k: &str, glyph, label| glyph_btn(SharedString::from(format!("{id}-{k}")), glyph, label, 1.9, TEXT2).hover(|s| s.text_color(rgb(TEXT)).bg(rgba(HOVER)));
        let (one, more, more_ctx, add) = (s.clone(), s.clone(), ctx.clone(), look.add.clone());
        let (k, special) = (ctx.k, add.is_some());
        let act_btn = if queue {
            button("rm", "✕", "sıradan çıkar").on_click(cx.listener(move |u, _, _, cx| {
                cx.stop_propagation();
                u.queue_remove(k, &one, cx);
            }))
        } else {
            button("add", "＋", if special { "listeye ekle" } else { "sıraya ekle" }).when(special, |d| d.fg(RED)).on_click(cx.listener(move |u, _, window, cx| {
                cx.stop_propagation();
                match &add {
                    Some(f) => f(u, window, cx),
                    None => u.enqueue(std::slice::from_ref(&one), How::End, cx),
                }
            }))
        };
        let dots = button("more", "⋯", "menü").on_click(cx.listener(move |u, e: &gpui::ClickEvent, _, cx| {
            cx.stop_propagation();
            u.row_menu(&more, &more_ctx, e.position(), cx);
        }));
        let time = div().w(rems(2.9)).flex_none().flex().justify_end().fs(0.76, 1.).fg(TEXT3).when(s.secs > 0, |d| d.child(clock(s.secs * 1000)));
        inner = inner
            .child(div().flex().flex_none().when(!special, |d| d.invisible().group_hover(id.clone(), |s| s.visible())).child(act_btn).child(dots))
            .child(time);

        let sort = look.scroll.clone().zip(look.sort.clone());
        let scroll = look.scroll.clone();
        let (a, a_ctx, a_key) = (s.clone(), ctx.clone(), key.clone());
        let (b, b_ctx, b_key) = (s.clone(), ctx.clone(), key.clone());
        let (c, c_ctx, c_key, c_scroll) = (s.clone(), ctx.clone(), key, look.scroll);
        let bg = match (cur, picked) {
            (true, false) => RED_SOFT,
            (true, true) => 0xff2a3d38,
            (false, true) => 0xffffff24,
            _ => 0,
        };
        div()
            .id(id.clone())
            .role(gpui::Role::Button)
            .aria_label(s.title.clone())
            .group(id)
            .w_full()
            .h(rems(ROW))
            .overflow_hidden()
            .bg(rgba(bg))
            .when(bg == 0, |d| d.hover(|s| s.bg(rgba(HOVER))))
            .when(queue && ctx.k < self.snap.index, |d| d.opacity(0.45))
            .on_mouse_down(MouseButton::Left, cx.listener(move |u, e: &MouseDownEvent, window, _| u.press(&a_key, &a, &a_ctx, sort.clone(), e.position, window)))
            .on_click(cx.listener(move |u, e: &gpui::ClickEvent, window, cx| {
                if u.just_dropped() {
                    return;
                }
                u.focus.focus(window, cx);
                let m = e.modifiers();
                if e.click_count() == 2 && !m.shift && !m.control {
                    return u.tap(&b, &b_ctx, cx);
                }
                u.pick_row(&b_key, &b_ctx, scroll.clone(), m, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |u, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if !u.picked(&c_key, c_ctx.k, &c.id) {
                        u.pick_row(&c_key, &c_ctx, c_scroll.clone(), gpui::Modifiers::default(), cx);
                    }
                    u.row_menu(&c, &c_ctx, e.position, cx);
                }),
            )
            .child(inner)
            .into_any_element()
    }

    /// Satırın menüsü; birden çok satır seçiliyse hepsininki.
    fn row_menu(&mut self, s: &Song, ctx: &Ctx, at: Point<Pixels>, cx: &mut Context<Self>) {
        let many = self.picks.as_ref().filter(|p| p.rows.len() > 1 && p.rows.contains(&ctx.k) && p.list.len() == ctx.list.len() && p.list[ctx.k].id == s.id).map(|p| (p.songs(), p.at.clone()));
        match many {
            Some((songs, place)) => self.many_menu(songs, &place, at, cx),
            None if ctx.at == At::Queue => self.queue_menu(ctx.k, s, Some(at), cx),
            None => self.song_menu(s, ctx, Some(at), cx),
        }
    }

    /// Tablonun sütun başlıkları.
    pub fn table_head(meta: bool) -> gpui::Div {
        let cell = |w: f32, t: &'static str| div().w(relative(w)).flex_none().child(t);
        let d = div()
            .flex()
            .items_center()
            .gap(rems(0.7))
            .px(rems(0.6))
            .pb(rems(0.5))
            .mb(rems(0.3))
            .border_b_1()
            .border_color(rgb(LINE))
            .fs(0.68, 1.2)
            .fg(TEXT3)
            .child(div().w(rems(1.8)).flex_none().flex().justify_end().child("#"))
            .child(div().flex_1().child("ŞARKI"))
            .map(|d| if meta { d.child(cell(0.22, "DİNLENME")).child(cell(0.24, "ALBÜM")) } else { d.child(cell(0.3, "SANATÇI")) });
        // Düğmelerin ve sürenin yeri.
        d.child(div().w(rems(3.8)).flex_none()).child(div().w(rems(2.9)).flex_none().flex().justify_end().when(!meta, |d| d.child("SÜRE")))
    }

    /// Liste / sanatçı satırı.
    pub fn item_row(&self, id: String, it: &Item, ctx: Ctx, sub: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let (title, own, thumb) = face(it);
        let it = it.clone();
        let id = SharedString::from(id);
        tappable(id, title.clone())
            .w_full()
            .h(rems(3.4))
            .flex()
            .items_center()
            .gap(rems(0.65))
            .px(rems(0.6))
            .hover(|s| s.bg(rgba(HOVER)))
            .child(covers::cover(&thumb, 2.6, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().fs(0.88, 1.35).child(title))
                    .child(div().truncate().fs(0.72, 1.35).fg(TEXT3).child(sub.unwrap_or(own))),
            )
            .on_click(cx.listener(move |u, _, _, cx| u.open_item(&it, &ctx, cx)))
            .into_any_element()
    }

    /// Uzun liste: yalnız ekrandaki satırlar çizilir. Satırlar eşit yükseklikte (`h` rem).
    pub fn windowed(&self, key: &str, n: usize, h: f32, scroll: &ScrollHandle, window: &Window, cx: &mut Context<Self>, mut row: impl FnMut(&Self, usize, &mut Context<Self>) -> AnyElement) -> AnyElement {
        let h = h * f32::from(window.rem_size());
        let slot = self.slot(key);
        let view = scroll.bounds();
        let top = slot.get() + f32::from(scroll.offset().y);
        let (first, last) = if top.is_nan() || view.size.height <= px(0.) {
            (0, n.min(30))
        } else {
            let first = ((f32::from(view.top()) - top) / h).floor() - 8.;
            let last = ((f32::from(view.bottom()) - top) / h).ceil() + 8.;
            ((first.max(0.) as usize).min(n), (last.max(0.) as usize).min(n))
        };
        let drag = self.drag.as_ref().and_then(|d| Some((d.sorting().filter(|s| s.key == key)?, f32::from(d.at.y))));
        let mut rows: Vec<AnyElement> = vec![];
        for i in first..last {
            let y = i as f32 * h;
            let Some((d, _)) = drag else {
                rows.push(div().absolute().top(px(y)).w_full().child(row(self, i, cx)).into_any_element());
                continue;
            };
            if i == d.from {
                continue;
            }
            // Aradaki satırlar bir satır kayarak yer açar (120 ms).
            let by = if d.from < i && i <= d.to { -h } else if d.to <= i && i < d.from { h } else { 0. };
            let el = div().absolute().w_full().child(row(self, i, cx));
            rows.push(anim::follow(el, SharedString::from(format!("{key}-shift-{i}")), y + by, |d, v| d.top(px(v))));
        }
        if let Some((d, y)) = drag.filter(|(d, _)| d.from < n) {
            let y = y - d.grip - top;
            rows.push(
                div()
                    .absolute()
                    .top(px(y))
                    .w_full()
                    .bg(rgb(0x111111))
                    .border_1()
                    .border_color(rgba(ACCENT_LINE))
                    .shadow_lg()
                    .child(row(self, d.from, cx))
                    .into_any_element(),
            );
        }
        let handle = scroll.clone();
        div()
            .relative()
            .w_full()
            .flex_none()
            .h(px(h * n as f32))
            .child(
                canvas(
                    move |b, window, _| {
                        // Listenin sayfadaki yeri; ilk çizimde ve üstündekiler değişince öğrenilir.
                        let at = f32::from(b.origin.y - handle.offset().y);
                        if (slot.get() - at).abs() > 0.5 || slot.get().is_nan() {
                            slot.set(at);
                            window.on_next_frame(|w, _| w.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(rows)
            .into_any_element()
    }

    /// Sütun başlıklı şarkı listesi (yalnız görünenler çizilir).
    pub fn song_list(&self, key: &str, songs: &Rc<Vec<Song>>, at: At, sort: Option<Moved>, scroll: &ScrollHandle, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let list = self.windowed(key, songs.len(), ROW, scroll, window, cx, |u, k, cx| {
            let ctx = Ctx { at: at.clone(), k, list: songs.clone() };
            u.song_row(&songs[k], &ctx, Look { id: format!("{key}-{k}"), table: true, scroll: Some(scroll.clone()), sort: sort.clone(), meta: None, add: None }, cx)
        });
        div().child(Self::table_head(false)).child(list).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_search_keys() {
        assert_eq!([999, 1234, 45_600, 1_250_000, 12_000_000].map(short), ["999", "1,2 B", "46 B", "1,2 Mn", "12 Mn"]);
        assert_eq!(fold("Gülşen ÇIĞLIK İyi"), "gulsen ciglik iyi");
        assert_eq!((cols(50., 13.5, 1.1), cols(5., 13.5, 1.1)), (3, 1));
    }
}
