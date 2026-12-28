//! Ana sayfa: hesabın rafları ve kitaplıktan çıkan bölümler; SoundCloud akışı.

use super::parts::{Look, Section};
use super::*;
use crate::yt::{Chip, Shelf};
use serde::{Deserialize, Serialize};

const FRESH_MS: i64 = 20 * 60_000;

/// Diske yazılan son ana sayfa: açılışta beklemeden görünür.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Cached {
    at: i64,
    logged: bool,
    chips: Vec<Chip>,
    shelves: Vec<Shelf>,
}

pub struct Home {
    pages: [Option<Cached>; 2],
    /// Süren istek; true: ekranda bekleme göster.
    busy: Option<(Instant, bool)>,
    /// Seçili ruh hali ve süzülmüş rafları.
    mood: Option<(String, Option<Vec<Shelf>>)>,
    /// Hesaplanmış bölümler; anahtar değişince yenilenir.
    ready: Option<(Key, Rc<Vec<Section>>)>,
    feed: Rc<Vec<sc::Track>>,
    feed_at: Option<Instant>,
    feed_busy: Option<Instant>,
    feed_error: String,
}

type Key = (u64, Mode, bool, i64, usize);

fn file(m: Mode) -> std::path::PathBuf {
    store::dir().join(if m == Mode::Sc { "home-sc.json" } else { "home-yt.json" })
}

fn logged(m: Mode) -> bool {
    if m == Mode::Sc { sc::logged_in() } else { yt::logged_in() }
}

impl Home {
    pub fn load() -> Self {
        let read = |m| std::fs::read(file(m)).ok().and_then(|b| serde_json::from_slice(&b).ok());
        Home {
            pages: [read(Mode::Yt), read(Mode::Sc)],
            busy: None,
            mood: None,
            ready: None,
            feed: Rc::default(),
            feed_at: None,
            feed_busy: None,
            feed_error: String::new(),
        }
    }
}

fn mine(title: &str, strap: &str, songs: Vec<Song>) -> Section {
    Section {
        key: format!("home-{title}"),
        title: title.into(),
        strap: strap.into(),
        avatar: String::new(),
        rows: false,
        items: songs.into_iter().map(Item::Song).collect(),
        at: At::Home,
    }
}

pub fn section(prefix: &str, i: usize, s: &Shelf, at: At) -> Section {
    Section {
        key: format!("{prefix}-{i}-{}", s.title),
        title: s.title.clone(),
        strap: s.strap.clone(),
        avatar: s.avatar.clone(),
        rows: s.rows,
        items: s.items.clone(),
        at,
    }
}

impl Ui {
    /// 20 dakikada bir tazelenir; `force` hemen getirir.
    pub fn load_home(&mut self, force: bool, cx: &mut Context<Self>) {
        let m = self.mode;
        let auth = logged(m);
        if !self.online {
            if force {
                self.offline(cx);
            }
            return;
        }
        let old = &self.home.pages[m as usize];
        let fresh = old.as_ref().is_some_and(|c| store::now_ms() - c.at < FRESH_MS && c.logged == auth);
        if self.home.busy.is_some() || !force && fresh {
            return;
        }
        self.home.busy = Some((Instant::now(), force || old.is_none()));
        self.job(
            move || {
                let (chips, shelves) = match m {
                    Mode::Yt => yt::home("").map(|p| (p.chips, p.shelves))?,
                    Mode::Sc => (vec![], sc::home()?),
                };
                let c = Cached { at: store::now_ms(), logged: auth, chips, shelves };
                if let Ok(b) = serde_json::to_vec(&c) {
                    let _ = store::write_atomic(&file(m), &b);
                }
                Ok(c)
            },
            move |u, r: Res<Cached>, cx| {
                u.home.busy = None;
                match r {
                    Ok(c) => u.home.pages[m as usize] = Some(c),
                    Err(e) if force => u.warn(format!("ana sayfa alınamadı: {e}"), cx),
                    Err(e) => log("ERR", format!("ana sayfa alınamadı: {e}")),
                }
                if u.mode != m {
                    u.load_home(false, cx);
                }
            },
            cx,
        );
        cx.notify();
    }

    fn pick_mood(&mut self, params: String, cx: &mut Context<Self>) {
        if self.home.mood.as_ref().is_some_and(|m| m.0 == params) {
            self.home.mood = None;
            return cx.notify();
        }
        self.home.mood = Some((params.clone(), None));
        let p = params.clone();
        self.job(
            move || yt::home(&p),
            move |u, r, cx| {
                let Some(m) = u.home.mood.as_mut().filter(|m| m.0 == params) else { return };
                match r {
                    Ok(p) => m.1 = Some(p.shelves),
                    Err(e) => {
                        u.home.mood = None;
                        u.warn(format!("açılamadı: {e}"), cx);
                    }
                }
            },
            cx,
        );
        cx.notify();
    }

    /// Bölümler: hesabın ana sayfası geldiyse YouTube'da yalnız o; yoksa kitaplıktan çıkanlar.
    fn home_sections(&mut self) -> Rc<Vec<Section>> {
        let page = self.home.pages[self.mode as usize].as_ref().filter(|_| self.online);
        let mood = self.home.mood.as_ref().filter(|_| self.mode == Mode::Yt).and_then(|m| m.1.as_ref());
        let stamp = mood.map_or(0, |m| m.as_ptr() as usize);
        let key = (self.rev, self.mode, self.online, page.map_or(0, |p| p.at), stamp);
        if let Some((k, v)) = &self.home.ready
            && *k == key {
                return v.clone();
            }
        let shelves = mood.or(page.map(|p| &p.shelves)).map(|s| &s[..]).unwrap_or_default();
        let web: Vec<Section> = shelves.iter().enumerate().map(|(i, s)| section("web", i, s, At::Home)).collect();
        let v = if self.mode == Mode::Yt && !web.is_empty() { web } else { self.own_sections(web) };
        let v = Rc::new(v);
        self.home.ready = Some((key, v.clone()));
        v
    }

    fn own_sections(&self, web: Vec<Section>) -> Vec<Section> {
        let is_sc = self.mode == Mode::Sc;
        let all: Vec<Song> = lib().songs.values().filter(|s| s.is_sc() == is_sc).cloned().collect();
        let top_n = |mut v: Vec<Song>, n: usize| {
            v.truncate(n);
            v
        };
        let sorted = |mut v: Vec<Song>, key: fn(&Song) -> (i64, i64)| {
            v.sort_by_key(|s| std::cmp::Reverse(key(s)));
            v
        };
        let played: Vec<Song> = all.iter().filter(|s| s.played_at > 0).cloned().collect();
        let recent = top_n(sorted(played.clone(), |s| (s.played_at, 0)), 20);
        let top = top_n(sorted(played, |s| (s.plays, s.played_at)), 27);
        let old = store::now_ms() - 14 * 86_400_000;
        let lost = all.iter().filter(|s| (s.liked || s.plays >= 3) && s.played_at < old).cloned().collect();
        let lost = top_n(sorted(lost, |s| (s.plays, 0)), 20);
        let added = top_n(sorted(all, |s| (s.added_at, 0)), 20);

        let has_web = !web.is_empty();
        let mut v = vec![];
        if !has_web {
            v.push(mine("Hızlı seçim", "en çok dinlediklerin", top.clone()));
        }
        v.extend(web);
        v.push(mine("Son dinlenenler", "bu bilgisayarda", recent));
        v.push(mine("Unutulan favoriler", "bir süredir çalmadın", lost));
        let lists = self.lists.iter().filter(|p| p.is_sc() == is_sc);
        let cards = lists.map(|p| {
            let src = if p.src.is_none() { "" } else if p.is_sc() { " · SC" } else { " · YT" };
            Item::List(yt::Card {
                id: format!("pl:{}", p.id),
                title: p.name.clone(),
                sub: format!("{} şarkı{src}", p.songs.len()),
                thumb: covers::playlist_cover(p),
            })
        });
        v.push(Section { items: cards.collect(), ..mine("Listelerin", "", vec![]) });
        if has_web {
            v.push(mine("Çok dinlediklerin", "", top));
        }
        v.push(mine("Yeni eklenenler", "", added));
        v.retain(|s| !s.items.is_empty());
        v
    }

    fn quick(&mut self, what: &str, cx: &mut Context<Self>) {
        let all: Vec<Song> = lib().songs.values().cloned().collect();
        let play = |u: &mut Self, v: Vec<Song>, none: &'static str, cx: &mut Context<Self>| {
            if v.is_empty() { u.say(none, cx) } else { u.enqueue(&v, How::Shuffle, cx) }
        };
        match what {
            "shuffle" => {
                let pool = all.into_iter().filter(|s| self.online || s.offline()).collect();
                play(self, pool, "kitaplık boş — arama çubuğundan şarkı ekle", cx);
            }
            "dl" => {
                self.lib.downloads = true;
                self.go(Tab::Lib, cx);
            }
            "liked" => match self.lists.iter().find(|p| p.src.as_deref() == Some("yt:LM")).map(|p| p.id.clone()) {
                Some(id) => self.open_playlist(&id, cx),
                None => {
                    let liked: Vec<Song> = all.into_iter().filter(|s| s.liked).collect();
                    if liked.is_empty() { self.say("beğenilen yok", cx) } else { self.open_liked(liked, cx) }
                }
            },
            "local" => play(self, all.into_iter().filter(|s| s.id.starts_with("local:")).collect(), "yerel şarkı yok", cx),
            _ => self.load_home(true, cx),
        }
    }

    pub fn home_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_yt = self.mode == Mode::Yt;
        let secs = self.home_sections();
        let width = self.width(window) - 4.;
        let moods = match &self.home.pages[0] {
            Some(p) if is_yt && self.online => p.chips.clone(),
            _ => vec![],
        };
        let mood = self.home.mood.clone();
        // SoundCloud'da içerik ortalı ve en çok 84rem.
        let side = if is_yt { 2. } else { 2. + ((width - 80.) / 2.).max(0.) };
        let inner = self.width(window) - 2. * side;
        let mut page = self.page("home").flex().flex_col().gap(rems(1.4)).pt(rems(1.4)).pb(rems(3.));
        if moods.is_empty() {
            let all = [("shuffle", "⤮ KARIŞIK"), ("dl", "↓ İNDİRİLENLER"), ("liked", "♥ BEĞENİLENLER"), ("local", "◆ YEREL"), ("refresh", "↻ YENİLE")];
            page = page.child(div().flex().flex_wrap().gap(rems(0.45)).px(rems(side)).children(all.map(|(k, label)| {
                tappable(k, label)
                    .px(rems(0.95))
                    .py(rems(0.6))
                    .border_1()
                    .border_color(rgb(LINE2))
                    .bg(rgb(PANEL))
                    .fs(0.75, 1.)
                    .bold()
                    .fg(TEXT2)
                    .hover(|s| s.border_color(rgba(ACCENT_LINE)).text_color(rgb(TEXT)))
                    .child(label)
                    .on_click(cx.listener(move |u, _, _, cx| u.quick(k, cx)))
            })));
        } else {
            page = page.child(div().flex().flex_wrap().gap(rems(0.7)).px(rems(side)).children(moods.into_iter().enumerate().map(|(i, c)| {
                let on = mood.as_ref().is_some_and(|m| m.0 == c.params);
                tappable(("mood", i), c.title.clone())
                    .px(rems(0.95))
                    .py(rems(0.5))
                    .bg(rgba(if on { 0xf0f0f0ff } else { 0xffffff1a }))
                    .when(!on, |d| d.hover(|s| s.bg(rgba(0xffffff2e))))
                    .font_family(SANS)
                    .fs(0.92, 1.2)
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .fg(if on { 0 } else { TEXT })
                    .child(c.title)
                    .on_click(cx.listener(move |u, _, _, cx| u.pick_mood(c.params.clone(), cx)))
            })));
        }
        let wait = self.home.busy.filter(|b| b.1).map(|b| b.0).or(mood.filter(|m| m.1.is_none()).and(Some(self.home_clock())));
        page = page.children(wait.map(anim::spinner));
        let busy = wait.is_some();
        if secs.is_empty() {
            let yt_in = yt::logged_in();
            return page
                .child(
                    div().px(rems(side)).child(
                        panel()
                            .child(panel_head("HOŞ GELDİN"))
                            .child(div().fs(0.9, 1.5).font_family(SANS).fg(TEXT3).child(
                                "Henüz dinlediğin bir şey yok. Hesabınla giriş yaparsan sana özel ana sayfa ve listelerin gelir; ya da üstten şarkı ara, bilgisayardaki müzikleri tara.",
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap(rems(0.5))
                                    .mt(rems(0.9))
                                    .when(!yt_in, |d| {
                                        d.child(btn("he-login", "◉ GİRİŞ YAP", Btn::Solid).on_click(cx.listener(|u, _, _, cx| {
                                            let s = if u.mode == Mode::Sc { login::Service::SoundCloud } else { login::Service::Youtube };
                                            u.sign_in(s, cx)
                                        })))
                                    })
                                    .child(btn("he-scan", "◆ MÜZİK KLASÖRÜ SEÇ", Btn::Ghost).on_click(cx.listener(|u, _, _, cx| u.pick_local(cx)))),
                            ),
                    ),
                )
                .into_any_element();
        }
        let shelves: Vec<AnyElement> = secs.iter().map(|s| self.shelf(s, side, inner, cx)).collect();
        page.child(anim::arrive(div().flex().flex_col().gap(rems(2.6)).children(shelves), "shelves", busy)).into_any_element()
    }

    /// Ruh hali beklerken geçen süre için sabit başlangıç.
    fn home_clock(&mut self) -> Instant {
        self.home.busy.map_or_else(|| self.layers[0].since, |b| b.0)
    }

    // --- akış (SoundCloud) ------------------------------------------------------------------------------------

    pub fn load_feed(&mut self, force: bool, cx: &mut Context<Self>) {
        let fresh = !self.home.feed.is_empty() && self.home.feed_at.is_some_and(|t| t.elapsed() < Duration::from_secs(300));
        if !sc::logged_in() || self.home.feed_busy.is_some() || !force && fresh || self.offline(cx) {
            return;
        }
        self.home.feed_busy = Some(Instant::now());
        self.job(
            sc::feed,
            |u, r, _| {
                u.home.feed_busy = None;
                match r {
                    Ok(v) => {
                        u.home.feed = Rc::new(v);
                        u.home.feed_at = Some(Instant::now());
                        u.home.feed_error.clear();
                    }
                    Err(e) => u.home.feed_error = format!("akış alınamadı: {e}"),
                }
            },
            cx,
        );
        cx.notify();
    }

    pub fn feed_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let side = self.sc_side(window);
        let head = div()
            .flex()
            .items_center()
            .gap(rems(1.))
            .pb(rems(0.6))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(slashed("Akış", 1.6, 1.2))
            .child(div().flex_1().fs(0.78, 1.3).fg(TEXT3).child("takip ettiklerinin yeni paylaşımları"))
            .child(btn("feed-refresh", "↻ YENİLE", Btn::Ghost).on_click(cx.listener(|u, _, _, cx| u.load_feed(true, cx))));
        let page = self.page("feed").px(rems(side)).pt(rems(1.4)).pb(rems(3.)).flex().flex_col().gap(rems(0.4)).child(head);
        if !sc::logged_in() {
            return page
                .child(
                    panel().mt(rems(1.)).child(panel_head("AKIŞ")).child(div().fs(0.85, 1.5).fg(TEXT3).mb(rems(0.8)).child("Akış için SoundCloud hesabınla giriş yap.")).child(
                        div().flex().child(btn("feed-login", "GİRİŞ YAP", Btn::Solid).on_click(cx.listener(|u, _, _, cx| u.open_settings(Some("acct"), cx)))),
                    ),
                )
                .into_any_element();
        }
        if let Some(t) = self.home.feed_busy {
            return page.child(anim::spinner(t)).into_any_element();
        }
        let feed = self.home.feed.clone();
        if feed.is_empty() {
            let text = if self.home.feed_error.is_empty() { "akış boş".into() } else { self.home.feed_error.clone() };
            return page.child(empty_box(text)).into_any_element();
        }
        let scroll = self.scroll("feed");
        let list = self.windowed("feed", feed.len(), 13.6, &scroll, window, cx, |u, i, cx| u.feed_item(&feed[i], i, cx));
        page.child(list).into_any_element()
    }

    fn feed_item(&self, t: &sc::Track, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let cur = self.snap.current() == Some(&t.song.id);
        let (song, m) = (t.song.clone(), t.song.clone());
        let ctx = Ctx { at: At::Search, k: 0, list: Rc::default() };
        let play = tappable(("feed-play", i), "çal")
            .size(rems(3.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0xffffff))
            .child(icon(if cur && self.snap.playing { "pause" } else { "play" }, 1.3, 0))
            .on_click(cx.listener(move |u, _, _, cx| {
                if u.snap.current() == Some(&song.id) { post(|p| p.toggle()) } else { u.enqueue(std::slice::from_ref(&song), How::Now, cx) }
            }));
        let genre = if t.genre.is_empty() { String::new() } else { format!("#{} · ", t.genre) };
        let c = ctx.clone();
        div()
            .h(rems(13.6))
            .py(rems(1.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                div()
                    .flex()
                    .fs(0.76, 1.3)
                    .fg(TEXT3)
                    .mb(rems(0.55))
                    .child(div().bold().fg(TEXT).child(if t.by.is_empty() { t.song.artist.clone() } else { t.by.clone() }))
                    .child(if t.repost { " repostladı" } else { " parça paylaştı" }),
            )
            .child(
                div().flex().gap(rems(1.)).child(covers::cover(&t.song.thumb, 9.5, cx)).child(
                    div().flex_1().min_w_0().flex().gap(rems(0.85)).child(play).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().fs(0.8, 1.3).fg(TEXT3).child(t.song.artist.clone()))
                            .child(div().fs(1.05, 1.3).bold().line_clamp(3).text_ellipsis().fg(if cur { RED } else { TEXT }).child(t.song.title.clone()))
                            .child(div().mt(rems(0.55)).fs(0.72, 1.3).fg(TEXT3).child(format!(
                                "{genre}▶ {} · ♥ {} · {}",
                                parts::short(t.plays),
                                parts::short(t.likes),
                                clock(t.song.secs * 1000)
                            ))),
                    ),
                )
                .child(
                    glyph_btn(("feed-more", i), "⋯", "menü", 2.3, TEXT2)
                        .border_1()
                        .border_color(rgb(LINE2))
                        .on_click(cx.listener(move |u, _, _, cx| u.song_menu(&m, &c, None, cx))),
                ),
            )
            .into_any_element()
    }

    /// SoundCloud sayfalarının yan boşluğu: içerik en çok 80rem ve ortalı.
    pub fn sc_side(&self, window: &Window) -> f32 {
        ((self.width(window) - 80.) / 2.).max(2.)
    }

    /// Yatay raf dışındaki satırlar için kısa görünüm.
    pub fn plain(id: impl Into<String>) -> Look {
        Look { id: id.into(), ..Default::default() }
    }
}
