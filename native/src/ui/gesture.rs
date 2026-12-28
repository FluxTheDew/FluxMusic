//! Fare: satır seçme, sürükleyip bırakma (sıralama, listeye ya da sıraya atma), kayan raflar.

use super::*;
use std::collections::BTreeSet;

/// Seçili satırlar; aynı anda tek listede olur.
pub struct Picks {
    pub key: SharedString,
    pub rows: BTreeSet<usize>,
    /// Shift ile seçimin başladığı ve en son gelinen satır.
    from: usize,
    last: usize,
    pub at: At,
    pub list: Rc<Vec<Song>>,
    scroll: Option<ScrollHandle>,
}

impl Picks {
    pub fn songs(&self) -> Vec<Song> {
        self.rows.iter().filter_map(|k| self.list.get(*k).cloned()).collect()
    }
}

/// Basılı satır: biraz sürüklenince `Drag` olur.
pub struct Press {
    from: Point<Pixels>,
    songs: Rc<Vec<Song>>,
    sort: Option<Sort>,
}

/// Liste içinde yer değiştirme.
#[derive(Clone)]
pub struct Sort {
    pub key: SharedString,
    pub from: usize,
    pub to: usize,
    pub n: usize,
    /// Satırın üstüne göre tutulan yer.
    pub grip: f32,
    h: f32,
    scroll: ScrollHandle,
    done: Moved,
}

/// Sürüklenen şarkılar nereye bırakılabilir.
#[derive(Clone, PartialEq)]
pub enum Target {
    Queue,
    List(String),
}

pub struct Drag {
    pub songs: Rc<Vec<Song>>,
    pub at: Point<Pixels>,
    pub over: Option<Target>,
    pub sort: Option<Sort>,
}

impl Drag {
    /// İmleç listenin dışındaysa sıralama değil taşımadır.
    pub fn sorting(&self) -> Option<&Sort> {
        self.sort.as_ref().filter(|s| {
            let b = s.scroll.bounds();
            (b.left()..b.right()).contains(&self.at.x)
        })
    }
}

/// Shift basılıyken `from`'dan `to`'ya kadar olan satırlar.
fn span(from: usize, to: usize) -> BTreeSet<usize> {
    (from.min(to)..=from.max(to)).collect()
}

impl Ui {
    pub fn scroll(&mut self, key: &str) -> ScrollHandle {
        self.scrolls.entry(key.to_owned()).or_default().clone()
    }

    pub fn slot(&self, key: &str) -> Rc<Cell<f32>> {
        self.slots.borrow_mut().entry(key.to_owned()).or_insert_with(|| Rc::new(Cell::new(f32::NAN))).clone()
    }

    // --- seçim ------------------------------------------------------------------------------------------------

    pub fn picked(&self, key: &str, k: usize, id: &str) -> bool {
        self.picks.as_ref().is_some_and(|p| p.key == key && p.rows.contains(&k) && p.list.get(k).is_some_and(|s| s.id == id))
    }

    /// Tıklanan satırı seç; Ctrl ekler/çıkarır, Shift aradakileri alır.
    pub fn pick_row(&mut self, key: &SharedString, ctx: &Ctx, scroll: Option<ScrollHandle>, m: gpui::Modifiers, cx: &mut Context<Self>) {
        let k = ctx.k;
        let old = self.picks.take().filter(|p| p.key == *key && p.list.len() == ctx.list.len());
        let (rows, from) = match old {
            Some(p) if m.shift => (span(p.from, k), p.from),
            Some(mut p) if m.control => {
                if !p.rows.remove(&k) {
                    p.rows.insert(k);
                }
                (p.rows, k)
            }
            _ => (span(k, k), k),
        };
        self.picks = Some(Picks { key: key.clone(), rows, from, last: k, at: ctx.at.clone(), list: ctx.list.clone(), scroll });
        cx.notify();
    }

    pub fn pick_all(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.picks {
            p.rows = (0..p.list.len()).collect();
            cx.notify();
        }
    }

    /// ↑ ↓ ile seçimi gezdir, satırı görünür tut.
    pub fn pick_step(&mut self, by: isize, shift: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(p) = &mut self.picks else { return };
        p.last = p.last.saturating_add_signed(by).min(p.list.len().saturating_sub(1));
        if !shift {
            p.from = p.last;
        }
        p.rows = span(p.from, p.last);
        let (key, last, scroll) = (p.key.clone(), p.last, p.scroll.clone());
        if let Some(s) = scroll {
            let h = self.row_height(&key, window);
            let (view, o) = (s.bounds(), s.offset());
            let top = self.slot(&key).get() + f32::from(o.y) + last as f32 * h;
            let (lo, hi) = (f32::from(view.top()), f32::from(view.bottom()) - h);
            if top < lo || top > hi {
                s.set_offset(point(o.x, o.y + px(top.clamp(lo, hi.max(lo)) - top)));
            }
        }
        cx.notify();
    }

    pub fn play_picked(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.picks else { return };
        if p.rows.len() > 1 && p.at != At::Queue {
            return self.enqueue(&p.songs(), How::Replace(0), cx);
        }
        let ctx = Ctx { at: p.at.clone(), k: p.last, list: p.list.clone() };
        if let Some(s) = ctx.list.get(ctx.k).cloned() {
            self.tap(&s, &ctx, cx);
        }
    }

    /// Delete: seçilenleri sıradan ya da açık listeden çıkar.
    pub fn drop_picked(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.picks else { return };
        let songs = p.songs();
        match p.at.clone() {
            At::Queue => {
                for (k, s) in p.rows.clone().into_iter().zip(&songs).rev() {
                    self.queue_remove(k, s, cx);
                }
            }
            At::Local(pid) => {
                for s in &songs {
                    crate::remote::remove(&pid, &s.id);
                }
                self.say(if songs.len() > 1 { format!("{} şarkı listeden çıkarıldı", songs.len()) } else { "listeden çıkarıldı".into() }, cx);
            }
            _ => return,
        }
        self.picks = None;
    }

    // --- sürükleme --------------------------------------------------------------------------------------------

    /// Listenin satır yüksekliği; sıra büyük sayfada iri çizilir.
    fn row_height(&self, key: &str, window: &Window) -> f32 {
        parts::ROW * f32::from(window.rem_size()) * if key == "queue" { self.slide.zoom() } else { 1. }
    }

    /// Satıra basıldı. Seçili satırsa seçimin tamamı taşınır.
    pub fn press(&mut self, key: &SharedString, s: &Song, ctx: &Ctx, sort: Option<(ScrollHandle, Moved)>, at: Point<Pixels>, window: &Window) {
        let all = self.picks.as_ref().filter(|p| p.rows.len() > 1 && self.picked(key, ctx.k, &s.id)).map(Picks::songs);
        let sort = sort.filter(|_| all.is_none()).map(|(scroll, done)| {
            let h = self.row_height(key, window);
            let top = self.slot(key).get() + f32::from(scroll.offset().y) + ctx.k as f32 * h;
            Sort { key: key.clone(), from: ctx.k, to: ctx.k, n: ctx.list.len(), grip: f32::from(at.y) - top, h, scroll, done }
        });
        self.press = Some(Press { from: at, songs: Rc::new(all.unwrap_or_else(|| vec![s.clone()])), sort });
    }

    /// Sürüklenen şarkılar bu hedefin üstünde.
    pub fn drag_over(&mut self, to: Target, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.drag {
            d.over = Some(to);
            cx.notify();
        }
    }

    fn moved(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        self.mouse = e.position;
        if let Some(d) = &mut self.drag {
            (d.at, d.over) = (e.position, None);
            return cx.notify();
        }
        let far = |p: &Press| f32::from(e.position.x - p.from.x).hypot(f32::from(e.position.y - p.from.y)) >= 6.;
        if self.press.as_ref().is_some_and(far) && e.pressed_button == Some(MouseButton::Left)
            && let Some(p) = self.press.take()
        {
            self.drag = Some(Drag { songs: p.songs, at: e.position, over: None, sort: p.sort });
            cx.notify();
        }
    }

    fn released(&mut self, cx: &mut Context<Self>) {
        self.press = None;
        let Some(d) = self.drag.take() else { return };
        cx.notify();
        // Bırakmanın ardından gelen tıklama seçimi bozmasın.
        self.dropped = Some(Instant::now());
        let own = d.sort.as_ref().is_some_and(|s| s.key == "queue");
        match d.over.clone() {
            Some(Target::List(pid)) => {
                let name = self.lists.iter().find(|p| p.id == pid).map(|p| p.name.clone()).unwrap_or_default();
                self.add_to_list(&pid, &name, &d.songs, cx);
            }
            Some(Target::Queue) if !own => self.enqueue(&d.songs, How::End, cx),
            _ => {
                if let Some(s) = d.sorting().filter(|s| s.to != s.from).cloned() {
                    self.picks = None;
                    (s.done)(self, s.from, s.to, cx);
                }
            }
        }
    }

    pub fn just_dropped(&self) -> bool {
        self.dropped.is_some_and(|t| t.elapsed() < Duration::from_millis(100))
    }

    /// Sürüklenen satırın yeni yeri; kenara yaklaşınca liste kendiliğinden kayar.
    fn drag_step(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.drag else { return };
        let Some(s) = d.sorting().cloned() else { return };
        let y = f32::from(d.at.y);
        let view = s.scroll.bounds();
        let (lo, hi) = (f32::from(view.top()) + 40., f32::from(view.bottom()) - 40.);
        let by = if y < lo { -((lo - y) / 6.).ceil() } else if y > hi { ((y - hi) / 6.).ceil() } else { 0. };
        if by != 0. {
            let o = s.scroll.offset();
            let max = f32::from(s.scroll.max_offset().y);
            s.scroll.set_offset(point(o.x, px((f32::from(o.y) - by).clamp(-max, 0.))));
        }
        let top = self.slot(&s.key).get() + f32::from(s.scroll.offset().y);
        let to = (((y - s.grip - top) / s.h).round().max(0.) as usize).min(s.n.saturating_sub(1));
        if let Some(s) = self.drag.as_mut().and_then(|d| d.sort.as_mut()) {
            s.to = to;
        }
        cx.notify();
    }

    /// İmlecin yanında giden etiket.
    pub fn drag_tag(&self) -> Option<AnyElement> {
        let d = self.drag.as_ref()?;
        if d.sorting().is_some() && d.over.as_ref().is_none_or(|o| *o == Target::Queue) {
            return None;
        }
        let text = if d.songs.len() > 1 { format!("{} şarkı", d.songs.len()) } else { d.songs.first()?.title.clone() };
        let el = div()
            .absolute()
            .left(d.at.x + px(12.))
            .top(d.at.y + px(8.))
            .max_w(rems(18.))
            .px(rems(0.7))
            .py(rems(0.4))
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgba(if d.over.is_some() { RED_LINE } else { ACCENT_LINE }))
            .shadow_lg()
            .fs(0.78, 1.3)
            .child(div().truncate().child(text));
        Some(el.into_any_element())
    }

    /// Rafı yumuşakça kaydır.
    pub fn slide(&mut self, h: &ScrollHandle, dir: f32, cx: &mut Context<Self>) {
        let o = h.offset();
        self.glide_to(h, point(o.x - h.bounds().size.width * 0.9 * dir, o.y), cx);
    }

    /// Alanı `to` konumuna yumuşakça kaydır.
    pub fn glide_to(&mut self, h: &ScrollHandle, to: Point<Pixels>, cx: &mut Context<Self>) {
        let max = h.max_offset();
        let to = point(to.x.clamp(-max.x, px(0.)), to.y.clamp(-max.y, px(0.)));
        self.glide = Some((h.clone(), h.offset(), to, Instant::now()));
        cx.notify();
    }

    /// Fare hareketlerini pencerenin her yerinde dinler, süren kaydırmaları ilerletir.
    pub fn gestures(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        if let Some((h, from, to, at)) = &self.glide {
            let k = (at.elapsed().as_secs_f32() / 0.35).min(1.);
            h.set_offset(*from + (*to - *from) * (1. - (1. - k).powi(3)));
            if k >= 1. {
                self.glide = None;
            }
            // Kayan alan başka parçada olabilir: hepsi yenilenir.
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        if self.drag.is_some() {
            cx.on_next_frame(window, |u, _, cx| u.drag_step(cx));
        }
        let ui = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let u = ui.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        u.update(cx, |u, cx| u.moved(e, cx));
                    }
                });
                let u = ui.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        u.update(cx, |u, cx| match e.button {
                            MouseButton::Left => u.released(cx),
                            MouseButton::Navigate(NavigationDirection::Back) => u.nav_back(cx),
                            MouseButton::Navigate(NavigationDirection::Forward) => u.nav_fwd(cx),
                            _ => {}
                        });
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}

thread_local! {
    /// Tekerlekten gelip henüz kaydırılmamış yol ve son adımın zamanı.
    static WHEEL: Cell<(Point<Pixels>, Option<Instant>)> = Cell::default();
}

/// Tekerleğin çentikleri tek sıçrama yerine karelere yayılır; bütün kayan alanlarda geçerli.
pub fn smooth_wheel() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            let line = window.line_height();
            window.on_mouse_event(move |e: &gpui::ScrollEvent, phase, window, cx| {
                // Dokunmatik yüzey (ve aşağıda yayılan adımlar) piksel verir: olduğu gibi geçer.
                if !phase.capture() || e.delta.precise() || cx.reduce_motion() {
                    return;
                }
                cx.stop_propagation();
                let (rest, at) = WHEEL.get();
                let add = e.delta.pixel_delta(line);
                // Yön değişince eskisi beklenmez.
                let join = |rest: Pixels, add: Pixels| if f32::from(rest) * f32::from(add) < 0. { add } else { rest + add };
                WHEEL.set((point(join(rest.x, add.x), join(rest.y, add.y)), at.or(Some(cx.background_executor().now()))));
                if at.is_none() {
                    window.on_next_frame(wheel_step);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Kalan yolun `secs` saniyede gidilecek kısmı; bir pikselin altı birden biter.
fn wheel_part(rest: f32, secs: f32) -> f32 {
    if rest.abs() < 1. { rest } else { rest * (1. - (-secs / 0.06).exp()) }
}

fn wheel_step(window: &mut Window, cx: &mut gpui::App) {
    let (rest, at) = WHEEL.get();
    let now = cx.background_executor().now();
    let secs = at.map_or(0., |t| now.saturating_duration_since(t).as_secs_f32()).max(0.004);
    let go = point(px(wheel_part(rest.x.into(), secs)), px(wheel_part(rest.y.into(), secs)));
    let left = rest - go;
    let more = left != Point::default();
    WHEEL.set((left, more.then_some(now)));
    if more {
        window.on_next_frame(wheel_step);
    }
    let e = gpui::ScrollEvent { position: window.mouse_position(), delta: gpui::ScrollDelta::Pixels(go), modifiers: window.modifiers(), ..Default::default() };
    window.dispatch_event(gpui::PlatformInput::Scroll(e), cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_covers_the_whole_way() {
        for hz in [60., 180.] {
            let (mut rest, mut frames) = (-51.0_f32, 0);
            while rest != 0. {
                rest -= wheel_part(rest, 1. / hz);
                frames += 1;
            }
            assert!((0.15..0.35).contains(&(frames as f32 / hz)), "{hz} Hz: {frames} kare");
        }
    }

    #[test]
    fn shift_selects_both_ways() {
        assert_eq!(span(2, 5).into_iter().collect::<Vec<_>>(), [2, 3, 4, 5]);
        assert_eq!(span(5, 2), span(2, 5));
        assert_eq!(span(3, 3).len(), 1);
    }
}
