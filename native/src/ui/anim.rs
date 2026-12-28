//! Geçişler. Süreleri ve açık/kapalı durumları Ayarlar → Animasyonlar'dan gelir; eğriler style.css ile aynı.

use super::theme::*;
use crate::store::PREFS;
use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, SpringAnimation, SpringConfig, Window,
    div, px, relative, rems, rgb, rgba,
};
use std::time::{Duration, Instant};

pub struct Anim {
    pub key: &'static str,
    pub name: &'static str,
    base: u64,
}

pub const ANIMS: [Anim; 5] = [
    Anim { key: "tab", name: "Sekme ve içerik", base: 200 },
    Anim { key: "over", name: "Kayan sayfalar ve panel", base: 260 },
    Anim { key: "menu", name: "Menüler", base: 140 },
    Anim { key: "modal", name: "Pencereler", base: 170 },
    Anim { key: "toast", name: "Bildirimler", base: 180 },
];

/// (açık mı, hız ×)
pub fn setting(key: &str) -> (bool, f32) {
    let v = PREFS.get(&format!("anim.{key}")).unwrap_or_default();
    let (on, speed) = v.split_once(' ').unwrap_or(("on", "1"));
    (on == "on", speed.parse().ok().filter(|s| (0.25..=3.).contains(s)).unwrap_or(1.))
}

pub fn set(key: &str, on: bool, speed: f32) {
    PREFS.set(&format!("anim.{key}"), &format!("{} {speed}", if on { "on" } else { "off" }));
}

/// Süre; kapalıysa 0.
pub fn ms(key: &str) -> u64 {
    let (on, speed) = setting(key);
    let base = ANIMS.iter().find(|a| a.key == key).map_or(0, |a| a.base);
    if on { (base as f32 / speed).round() as u64 } else { 0 }
}

type Curve = [f32; 4];
pub const GLIDE: Curve = [0.2, 0.8, 0.2, 1.];
pub const OUT: Curve = [0., 0., 0.58, 1.];
pub const IN: Curve = [0.42, 0., 1., 1.];

/// CSS cubic-bezier: x'ten y.
pub fn bezier([x1, y1, x2, y2]: Curve, x: f32) -> f32 {
    let at = |a: f32, b: f32, t: f32| 3. * a * t * (1. - t) * (1. - t) + 3. * b * t * t * (1. - t) + t * t * t;
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..20 {
        let t = (lo + hi) / 2.;
        if at(x1, x2, t) < x { lo = t } else { hi = t }
    }
    at(y1, y2, (lo + hi) / 2.)
}

/// `f(öğe, 0→1)`; animasyon kapalıysa doğrudan son hâli.
pub fn play<E: IntoElement + 'static>(el: E, id: impl Into<ElementId>, key: &str, curve: Curve, f: impl Fn(E, f32) -> E + 'static) -> AnyElement {
    match ms(key) {
        0 => f(el, 1.).into_any_element(),
        t => el.with_animation(id, Animation::new(Duration::from_millis(t)).with_easing(move |x| bezier(curve, x)), f).into_any_element(),
    }
}

/// Hedef değişince ~120 ms'de yeni değere geçer (ilk çizimde yerinde başlar).
pub fn follow<E: IntoElement + 'static>(el: E, id: impl Into<ElementId>, to: f32, f: impl FnOnce(E, f32) -> E + 'static) -> AnyElement {
    el.with_spring(id, SpringAnimation::new(SpringConfig::new(2500., 100., 1.)).to(to), f).into_any_element()
}

/// İçerik bekleme yazısının yerine gelince belirir; beklemeden açılan sayfada oynamaz.
pub fn arrive(el: Div, id: impl Into<ElementId>, busy: bool) -> AnyElement {
    follow(el, id, if busy { 0. } else { 1. }, move |d, v| if busy || ms("tab") == 0 { d } else { d.relative().opacity(v.clamp(0., 1.)).top(px(10. * (1. - v))) })
}

/// Seçili satırın soldan açılan zemini ve kırmızı çizgisi; satır `relative` ve sol kenarlıklı olmalı.
pub fn mark(id: impl Into<ElementId>, on: bool) -> AnyElement {
    let el = div().absolute().top_0().bottom_0().left(px(-2.)).border_l_2().border_color(rgb(RED)).bg(rgba(ACCENT_SOFT));
    follow(el, id, if on { 1. } else { 0. }, |d, v| d.w(relative(v.clamp(0., 1.))).opacity(v.clamp(0., 1.)))
}

/// Yan yana `n` eş seçenekten `k`. seçili olanın altında kayan beyaz zemin.
pub fn thumb(id: impl Into<ElementId>, k: usize, n: usize) -> AnyElement {
    follow(div().absolute().top_0().h_full().w(relative(1. / n as f32)).bg(rgb(0xffffff)), id, k as f32 / n as f32, |d, v| d.left(relative(v)))
}

/// Küçükten büyüyerek gelen simge: `id` değişince yeniden oynar.
pub fn pop(el: AnyElement, id: impl Into<ElementId>) -> AnyElement {
    play(scaled(el), id, "tab", GLIDE, |mut s, t| {
        s.by = 0.6 + 0.4 * t;
        s
    })
}

/// İki renk arası.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let one = |s: u32| ((a >> s & 255) as f32 + ((b >> s & 255) as f32 - (a >> s & 255) as f32) * t.clamp(0., 1.)).round() as u32;
    one(16) << 16 | one(8) << 8 | one(0)
}

/// Çizerken sorulan, zamanla `to`'ya varan değer.
#[derive(Clone, Copy)]
pub struct Tween {
    from: f32,
    pub to: f32,
    start: Option<Instant>,
}

impl Tween {
    pub fn still(to: f32) -> Self {
        Tween { from: to, to, start: None }
    }

    pub fn go(&mut self, to: f32, now: Instant) {
        *self = Tween { from: self.at(now), to, start: Some(now) };
    }

    pub fn at(&self, now: Instant) -> f32 {
        let t = ran(self.start, "over", now);
        if t >= 1. { self.to } else { self.from + (self.to - self.from) * bezier(GLIDE, t) }
    }

    pub fn done(&self, now: Instant) -> bool {
        ran(self.start, "over", now) >= 1.
    }

    /// Yolun iki ucundan büyüğü.
    pub fn widest(&self) -> f32 {
        self.from.max(self.to)
    }
}

/// `start`'ta başlayan geçişin geçen payı (0→1, eğrisiz).
pub fn ran(start: Option<Instant>, key: &str, now: Instant) -> f32 {
    match (start, ms(key)) {
        (Some(s), t) if t > 0 => (now.saturating_duration_since(s).as_secs_f32() * 1000. / t as f32).min(1.),
        _ => 1.,
    }
}

/// Yanıp sönen parça (yalnız adım değişince çizilir).
pub fn blink(el: Div, id: &'static str, secs: f32, low: f32) -> AnyElement {
    let a = Animation::new(Duration::from_secs_f32(secs)).repeat_synced().with_steps(2);
    el.with_animation(id, a, move |d, t| if t < 0.5 { d } else { d.opacity(low) }).into_any_element()
}

pub fn cursor() -> AnyElement {
    blink(div().ml(rems(0.18)).fg(RED).child("█"), "cursor", 1., 0.25)
}

const VERBS: [&str; 7] =
    ["Aranıyor", "Kazılıyor", "Plaklar karıştırılıyor", "Frekans ayarlanıyor", "Kasetler sarılıyor", "Dalga boyu ölçülüyor", "Ritim yakalanıyor"];
const PULSE: [char; 10] = ['░', '▒', '▓', '█', '▓', '▒', '░', '░', '░', '░'];

/// ■ Aranıyor… ░▒▓█▓▒░░ 3s
pub fn spinner(since: Instant) -> AnyElement {
    let tick = Animation::new(Duration::from_millis(1100)).repeat_synced().with_steps(10);
    div()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(rems(0.6))
        .fs(0.85, 1.3)
        .with_animation("spinner", tick, move |d, _| {
            let t = since.elapsed().as_millis() as usize;
            let frame = t / 110;
            let bar: String = (0..8).map(|j| PULSE[(j + 10 - frame % 10) % 10]).collect();
            d.child(div().w(rems(0.8)).fg(RED).child(["▄", "■", "▀", "■"][frame % 4]))
                .child(format!("{}…", VERBS[(t / 1800 * 5 + 2) % 7]))
                .child(div().fg(RED).child(bar))
                .child(div().fg(TEXT3).child(format!("{}s", t / 1000)))
        })
        .into_any_element()
}

/// İçeriği olduğu gibi küçültüp büyütür (CSS scale): bütün ölçüler rem olduğu için rem'i ölçekler.
pub struct Scaled {
    pub by: f32,
    child: AnyElement,
}

pub fn scaled(child: impl IntoElement) -> Scaled {
    Scaled { by: 1., child: child.into_any_element() }
}

impl Scaled {
    fn rem(&self, window: &Window) -> Option<Pixels> {
        Some(px(f32::from(window.rem_size()) * self.by))
    }
}

impl Element for Scaled {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let rem = self.rem(window);
        (window.with_rem_size(rem, |w| self.child.request_layout(w, cx)), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let rem = self.rem(window);
        window.with_rem_size(rem, |w| self.child.prepaint(w, cx));
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let rem = self.rem(window);
        window.with_rem_size(rem, |w| self.child.paint(w, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_match_css() {
        for c in [GLIDE, OUT, IN] {
            assert!(bezier(c, 0.) < 0.001 && bezier(c, 1.) > 0.999);
        }
        assert_eq!([mix(0x102030, 0xffffff, 0.), mix(0x102030, 0xffffff, 1.), mix(0, 0x646464, 0.5)], [0x102030, 0xffffff, 0x323232]);
        // Tarayıcıdaki değerler: ease-out(.5) ≈ .685, ease-in(.5) ≈ .315
        assert!((bezier(OUT, 0.5) - 0.685).abs() < 0.01 && (bezier(IN, 0.5) - 0.315).abs() < 0.01);
    }
}
