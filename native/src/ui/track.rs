//! Çalan SoundCloud parçasının sayfası: dalga formu, yorumlar, sanatçı.

use super::parts::short;
use super::*;
use crate::player::State;
use crate::sc::{Comment, Track};
use crate::store::SOUND;

/// Açık SoundCloud parçası.
pub struct TrackPage {
    pub id: String,
    pub data: Option<Rc<Track>>,
    pub liked: bool,
    comments: Rc<Vec<Comment>>,
    busy: Option<Instant>,
    /// Dalganın üstünde beliren yorum: (zamanı, ne zaman).
    bubble: Option<(i64, Instant)>,
}

impl TrackPage {
    pub fn like(&mut self, on: bool) {
        self.liked = on;
        if let Some(d) = &mut self.data {
            Rc::make_mut(d).likes += if on { 1 } else { -1 };
        }
    }
}

impl Ui {
    pub fn track_open(&self) -> bool {
        self.snap.current().is_some_and(|c| c.starts_with("sc:"))
    }

    /// Çalan SoundCloud parçasının bilgisi ve yorumları; ayrıca zamanı gelen yorum balonu.
    pub fn watch_track(&mut self, cx: &mut Context<Self>) {
        if !self.is(Over::Player) || !self.track_open() {
            return;
        }
        let Some(id) = self.snap.current().cloned() else { return };
        if self.now.track.as_ref().is_none_or(|t| t.id != id) {
            self.now.track = Some(TrackPage { id: id.clone(), data: None, liked: false, comments: Rc::default(), busy: Some(Instant::now()), bubble: None });
            self.scroll("track").set_offset(point(px(0.), px(0.)));
            let (a, b, want) = (id.clone(), id.clone(), id.clone());
            self.job(
                move || sc::track(&a).map(|t| (t, sc::is_liked(&a))),
                move |u, r, cx| {
                    if let Err(e) = &r {
                        u.warn(format!("parça bilgisi alınamadı: {e}"), cx);
                    }
                    if let (Ok((t, liked)), Some(p)) = (r, u.now.track.as_mut().filter(|p| p.id == want)) {
                        p.data = Some(Rc::new(t));
                        p.liked = liked;
                    }
                },
                cx,
            );
            self.job(
                move || sc::comments(&b).unwrap_or_default(),
                move |u, v, _| {
                    if let Some(p) = u.now.track.as_mut().filter(|p| p.id == id) {
                        p.comments = Rc::new(v);
                        p.busy = None;
                    }
                },
                cx,
            );
            return cx.notify();
        }
        let pos = self.snap.pos;
        let Some(t) = &mut self.now.track else { return };
        let hit = t.comments.iter().find(|c| c.at >= 0 && c.at <= pos && pos - c.at < 2500).map(|c| c.at);
        if hit.is_some() && hit != t.bubble.map(|b| b.0) {
            t.bubble = hit.map(|at| (at, Instant::now()));
            cx.notify();
        }
    }

    pub fn send_comment(&mut self, cx: &mut Context<Self>) {
        let text = self.comment_box.read(cx).value().trim().to_owned();
        let Some(id) = self.now.track.as_ref().map(|t| t.id.clone()).filter(|_| !text.is_empty()) else { return };
        let (at, body, i) = (self.snap.pos, text.clone(), id.clone());
        self.job(
            move || sc::comment(&i, &body, at),
            move |u, r, cx| {
                if let Err(e) = r {
                    return u.warn(format!("yorum gönderilemedi: {e}"), cx);
                }
                u.clear_comment = true;
                if let Some(t) = u.now.track.as_mut().filter(|t| t.id == id) {
                    let user = SOUND.get("name").unwrap_or_else(|| "sen".into());
                    let mine = Comment { user, avatar: SOUND.get("photo").unwrap_or_default(), body: text, at, created: String::new() };
                    Rc::make_mut(&mut t.comments).insert(0, mine);
                    if let Some(d) = &mut t.data {
                        Rc::make_mut(d).comments += 1;
                    }
                }
                u.say("✓ yorum gönderildi", cx);
            },
            cx,
        );
    }

    pub fn track_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let side = self.sc_side(window);
        let hero = self.track_hero(window, cx);
        let comments = self.track_comments(cx);
        let info = self.track_side(cx);
        let w = ((self.width(window) - 2. * side) * 0.3).clamp(18., 22.);
        self.page("track")
            .px(rems(side))
            .pt(rems(1.4))
            .pb(rems(3.))
            .flex()
            .flex_col()
            .gap(rems(1.4))
            .child(hero)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(rems(1.4))
                    .child(div().flex_1().min_w_0().child(comments))
                    .child(div().w(rems(w)).flex_none().flex().flex_col().gap(rems(1.4)).child(info)),
            )
            .into_any_element()
    }

    fn track_hero(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let id = self.snap.current().cloned().unwrap_or_default();
        let s = song(&id).unwrap_or_default();
        let page = self.now.track.as_ref().filter(|t| t.id == id);
        let d = page.and_then(|t| t.data.clone());
        let liked = page.is_some_and(|t| t.liked);
        let bubble = page.and_then(|t| t.bubble).filter(|b| b.1.elapsed() < Duration::from_millis(3500));
        let comments = page.map(|t| t.comments.clone()).unwrap_or_default();
        let known = d.as_ref().map_or(s.secs, |d| d.song.secs) * 1000;
        let dur = if self.snap.dur > 0 { self.snap.dur } else { known }.max(1);
        let bars = d.as_ref().and_then(|d| self.wave_of(&d.waveform, cx));
        let playing = self.snap.want && self.snap.state != State::Ended;
        let extra = d.as_ref().map_or(String::new(), |d| {
            let g = if d.genre.is_empty() { String::new() } else { format!(" · #{}", d.genre) };
            let a = sound::ago(&d.created);
            if a.is_empty() { g } else { format!("{g} · {a}") }
        });
        let user = d.as_ref().map(|d| d.user.clone());
        let name = user.as_ref().map_or(s.artist.clone(), |u| u.name.clone());
        let title = d.as_ref().map_or(s.title.clone(), |d| d.song.title.clone());
        let head = div()
            .flex()
            .gap(rems(1.))
            .child(
                tappable("sc-play", "çal / duraklat")
                    .size(rems(3.8))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(0xffffff))
                    .child(icon(if playing { "pause" } else { "play" }, 1.7, 0))
                    .on_click(|_, _, _| post(|p| p.toggle())),
            )
            .child(
                div().flex_1().min_w_0().child(div().fs(1.55, 1.25).bold().line_clamp(3).text_ellipsis().child(title)).child(
                    div()
                        .flex()
                        .mt(rems(0.35))
                        .fs(0.8, 1.3)
                        .fg(TEXT3)
                        .child(tappable("sc-artist", name.clone()).fg(TEXT2).hover(|s| s.underline().text_color(rgb(TEXT))).child(name).on_click(cx.listener(move |u, _, _, cx| {
                            let Some(p) = user.clone().filter(|p| !p.id.is_empty()) else { return };
                            u.hide(Over::Player, cx);
                            u.open_artist(p.id, &p.name, &p.avatar, cx);
                        })))
                        .child(extra),
                ),
            );
        let wave = self.track_wave(&comments, bubble.map(|b| b.0), bars, dur, cx);
        let acts = self.track_actions(d.as_deref(), liked, window, cx);
        let thumb = d.as_ref().map_or(s.thumb.clone(), |d| d.song.thumb.clone());
        let side = (self.width(window) * 0.24).clamp(14., 20.);
        div()
            .flex()
            .gap(rems(1.6))
            .p(rems(1.4))
            .bg(rgb(0x101010))
            .border_1()
            .border_color(rgb(LINE))
            .on_mouse_down(MouseButton::Right, cx.listener(|u, e: &MouseDownEvent, _, cx| u.current_menu(Some(e.position), cx)))
            .child(div().flex_1().min_w_0().flex().flex_col().child(head).child(wave).child(acts))
            .child(covers::cover(&thumb, side, cx))
            .into_any_element()
    }

    /// Dalga formu: tıklanan yere atlar; altında yorum yapanlar zamanına göre.
    fn track_wave(&self, comments: &[Comment], bubble: Option<i64>, bars: Option<Rc<Vec<f32>>>, dur: i64, cx: &mut Context<Self>) -> gpui::Div {
        let at = self.now.wave_at.clone();
        let store_at = at.clone();
        let frac = self.snap.pos as f32 / dur as f32;
        let total = self.snap.dur;
        let marks: Vec<AnyElement> = comments
            .iter()
            .filter(|c| c.at >= 0)
            .take(120)
            .enumerate()
            .map(|(i, c)| {
                let (t, tip) = (c.at, SharedString::from(format!("{}: {}", c.user, c.body)));
                tappable(("sc-mark", i), "yorumun yerine git")
                    .absolute()
                    .top_0()
                    .left(relative((c.at as f32 / dur as f32).min(0.995)))
                    .ml(rems(-0.65))
                    .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
                    .child(covers::cover(&c.avatar, 1.3, cx).border_color(rgb(0)))
                    .hover(|s| s.opacity(0.75))
                    .on_click(move |_, _, _| post(move |p| p.seek(t)))
                    .into_any_element()
            })
            .collect();
        let time = |t: String| div().absolute().bottom(rems(7. * 0.32 + 0.13)).px(rems(0.3)).py(rems(0.1)).bg(rgb(0)).fs(0.72, 1.2).fg(TEXT2).child(t);
        let bubble = bubble.and_then(|t| comments.iter().find(|c| c.at == t)).map(|c| {
            div()
                .absolute()
                .top_0()
                .left(relative((c.at as f32 / dur as f32).min(0.8)))
                .max_w(rems(24.))
                .flex()
                .gap(rems(0.4))
                .px(rems(0.6))
                .py(rems(0.35))
                .bg(rgb(PANEL))
                .border_1()
                .border_color(rgb(LINE2))
                .fs(0.76, 1.35)
                .fg(TEXT2)
                .child(div().flex_none().bold().fg(TEXT).child(c.user.clone()))
                .child(div().min_w_0().truncate().child(c.body.replace('\n', " ")))
        });
        div()
            .relative()
            .mt_auto()
            .pt(rems(1.6))
            .child(
                div()
                    .id("sc-wave")
                    .relative()
                    .w_full()
                    .h(rems(7.))
                    .cursor_pointer()
                    .child(canvas(move |b, _, _| store_at.set((b.origin.x.into(), b.size.width.into())), |_, _, _, _| {}).absolute().size_full())
                    .child(sound::wave(bars, frac, false).size_full())
                    .on_mouse_down(MouseButton::Left, move |e, _, _| {
                        let (x, w) = at.get();
                        let f = ((f32::from(e.position.x) - x) / w.max(1.)).clamp(0., 1.);
                        if total > 0 {
                            post(move |p| p.seek((f as f64 * total as f64) as i64));
                        }
                    }),
            )
            .child(div().absolute().left_0().right_0().h(rems(1.3)).bottom(rems(7. * 0.32 - 1.45)).children(marks))
            .child(time(clock(self.snap.pos)).left_0())
            .child(time(clock(dur)).right_0())
            .children(bubble)
    }

    /// Beğeni, yorum kutusu, kopyala, listeye ekle, menü.
    fn track_actions(&mut self, d: Option<&Track>, liked: bool, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let hint = format!("{}'da yorum yap", clock(self.snap.pos));
        if self.now.hint != hint {
            self.now.hint.clone_from(&hint);
            self.comment_box.update(cx, |b, cx| b.set_placeholder(hint, window, cx));
        }
        let round = |id: &'static str, glyph: &'static str, label: &'static str| {
            glyph_btn(id, glyph, label, 2.35, TEXT2).border_1().border_color(rgb(LINE2)).hover(|s| s.border_color(rgba(ACCENT_LINE)).text_color(rgb(TEXT)))
        };
        let url = d.map(|d| d.url.clone()).unwrap_or_default();
        let form = d.filter(|d| d.commentable && sc::logged_in()).map(|_| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(rems(0.55))
                .px(rems(0.5))
                .border_1()
                .border_color(rgb(LINE2))
                .bg(rgb(0))
                .child(covers::cover(&SOUND.get("photo").unwrap_or_default(), 1.75, cx))
                .child(div().flex_1().min_w_0().child(Input::new(&self.comment_box).appearance(false)))
                .child(tappable("sc-send", "gönder").px(rems(0.3)).fs(0.95, 1.).fg(TEXT2).hover(|s| s.text_color(rgb(TEXT))).child("➤").on_click(cx.listener(|u, _, _, cx| u.send_comment(cx))))
        });
        let has_form = form.is_some();
        div()
            .flex()
            .items_center()
            .gap(rems(0.55))
            .mt(rems(1.1))
            .child(
                btn("sc-like", format!("{} {}", if liked { "♥" } else { "♡" }, d.map_or("—".into(), |d| short(d.likes))), if liked { Btn::Danger } else { Btn::Ghost }).on_click(cx.listener(|u, _, _, cx| {
                    if sc::logged_in() { u.like_current(cx) } else { u.say("beğenmek için SoundCloud'a giriş yap", cx) }
                })),
            )
            .children(form)
            .when(!has_form, |d| d.child(div().flex_1()))
            .child(round("sc-copy", "⧉", "bağlantıyı kopyala").on_click(cx.listener(move |u, _, _, cx| {
                if !url.is_empty() {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
                    u.say("⧉ bağlantı kopyalandı", cx);
                }
            })))
            .child(round("sc-add", "＋", "listeye ekle").on_click(cx.listener(|u, _, _, cx| u.current_menu(None, cx))))
            .child(round("sc-more", "⋯", "diğer").on_click(cx.listener(|u, _, _, cx| u.current_menu(None, cx))))
    }

    fn track_comments(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(t) = &self.now.track else { return div().into_any_element() };
        let (list, busy) = (t.comments.clone(), t.busy);
        let n = t.data.as_ref().map_or(list.len() as i64, |d| d.comments.max(list.len() as i64));
        let scroll = self.scroll("track");
        // Kaydırdıkça daha çok yorum çizilir.
        let seen = (-f32::from(scroll.offset().y) / 60.) as usize + 30;
        let rows = list.iter().take(seen).enumerate().map(|(i, c)| {
            let at = c.at;
            div()
                .flex()
                .gap(rems(0.85))
                .py(rems(0.85))
                .border_b_1()
                .border_color(rgb(LINE))
                .child(covers::cover(&c.avatar, 2.6, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .fs(0.76, 1.3)
                                .fg(TEXT3)
                                .child(div().bold().fg(TEXT).child(c.user.clone()))
                                .when(at >= 0, |d| {
                                    d.child(" · ").child(tappable(("sc-at", i), "o ana git").fg(RED).hover(|s| s.underline()).child(clock(at)).on_click(move |_, _, _| post(move |p| p.seek(at))))
                                })
                                .child(match sound::ago(&c.created) {
                                    a if a.is_empty() => " · şimdi".to_owned(),
                                    a => format!(" · {a}"),
                                }),
                        )
                        .child(div().mt(rems(0.25)).font_family(SANS).fs(0.92, 1.45).child(c.body.clone())),
                )
        });
        let rows: Vec<_> = rows.collect();
        let empty = rows.is_empty() && busy.is_none();
        div()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pb(rems(0.55))
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .fs(0.78, 1.)
                    .child(div().bold().child(format!("{} YORUM", short(n))))
                    .child(div().fs(0.72, 1.).fg(TEXT3).child("en yeni")),
            )
            .children(busy.map(anim::spinner))
            .children(rows)
            .when(empty, |d| d.child(div().py(rems(0.9)).fs(0.8, 1.4).fg(TEXT3).child("henüz yorum yok")))
            .into_any_element()
    }

    fn track_side(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let d = self.now.track.as_ref().and_then(|t| t.data.clone()).unwrap_or_default();
        let u = d.user.clone();
        let stat = |n: i64, t: &'static str| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .gap(rems(0.25))
                .px(rems(0.4))
                .py(rems(0.8))
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(PANEL))
                .child(div().fs(1.25, 1.).bold().child(short(n)))
                .child(div().fs(0.6, 1.).fg(TEXT3).child(t))
        };
        let city = if u.city.is_empty() { String::new() } else { format!(" · {}", u.city) };
        let sub = format!("{} takipçi · {} parça{city}", short(u.followers), short(u.tracks));
        let open = u.clone();
        div()
            .flex()
            .flex_col()
            .gap(rems(0.6))
            .child(
                tappable("sc-user", u.name.clone())
                    .flex()
                    .items_center()
                    .gap(rems(0.9))
                    .p(rems(1.))
                    .border_1()
                    .border_color(rgb(LINE))
                    .bg(rgb(PANEL))
                    .child(covers::cover(&u.avatar, 4., cx))
                    .child(div().flex_1().min_w_0().child(div().fs(1., 1.25).bold().child(if u.name.is_empty() { "—".into() } else { u.name.clone() })).child(div().mt(rems(0.2)).fs(0.72, 1.4).fg(TEXT3).child(sub)))
                    .on_click(cx.listener(move |u, _, _, cx| {
                        if !open.id.is_empty() {
                            u.hide(Over::Player, cx);
                            u.open_artist(open.id.clone(), &open.name, &open.avatar, cx);
                        }
                    })),
            )
            .child(div().flex().gap(rems(0.5)).child(stat(d.plays, "DİNLENME")).child(stat(d.likes, "BEĞENİ")).child(stat(d.reposts, "REPOST")))
            .when(!d.desc.is_empty(), |x| {
                x.child(
                    div().id("sc-desc").max_h(rems(14.)).overflow_y_scroll().px(rems(1.)).py(rems(0.8)).border_1().border_color(rgb(LINE)).bg(rgb(PANEL)).font_family(SANS).fs(0.84, 1.5).fg(TEXT2).child(d.desc.clone()),
                )
            })
            .into_any_element()
    }
}
