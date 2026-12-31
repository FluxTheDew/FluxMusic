//! Görünüm: siyah-beyaz + biraz kırmızı, köşeler kare. Renkler ve ölçüler web arayüzündeki style.css ile aynı.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AssetSource, Bounds, Canvas, CursorStyle, Div, ElementId, FontWeight, Hitbox, HitboxBehavior, Hsla, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Rgba, SharedString, Stateful, Window, canvas, div, fill, point, px, relative, rems, rgb,
    rgba, size, svg,
};
use gpui_component::Theme;
use gpui_component::theme::ThemeMode;
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

pub const BG: u32 = 0x050505;
pub const PANEL: u32 = 0x0b0b0b;
pub const LINE: u32 = 0x262626;
pub const LINE2: u32 = 0x3b3b3b;
pub const TEXT: u32 = 0xf0f0f0;
pub const TEXT2: u32 = 0xb8b8b8;
pub const TEXT3: u32 = 0x8c8c8c;
pub const RED: u32 = 0xff2a3d;
pub const ORANGE: u32 = 0xff7a2f;
pub const MONO: &str = "JetBrains Mono";
pub const SANS: &str = "Noto Sans";

/// Yarı saydam renkler (0xRRGGBBAA).
pub const HOVER: u32 = 0xffffff0f;
pub const ACCENT_SOFT: u32 = 0xffffff14;
pub const ACCENT_LINE: u32 = 0xffffff52;
pub const RED_SOFT: u32 = 0xff2a3d1f;
pub const RED_LINE: u32 = 0xff2a3d73;

/// Web arayüzünün ikonları (24×24).
const ICONS: &[(&str, &str)] = &[
    ("play", r##"<path d="M7 4.6v14.8c0 .8.9 1.3 1.6.8l11.3-7.4c.6-.4.6-1.3 0-1.7L8.6 3.8C7.9 3.3 7 3.8 7 4.6z" fill="currentColor"/>"##),
    ("pause", r##"<rect x="6" y="4.5" width="4.2" height="15" rx="1" fill="currentColor"/><rect x="13.8" y="4.5" width="4.2" height="15" rx="1" fill="currentColor"/>"##),
    ("prev", r##"<rect x="5" y="5" width="2.6" height="14" rx="1" fill="currentColor"/><path d="M19 6.1v11.8c0 .8-.9 1.3-1.6.8L9.6 13.1a1.3 1.3 0 0 1 0-2.2l7.8-5.6c.7-.5 1.6 0 1.6.8z" fill="currentColor"/>"##),
    ("next", r##"<rect x="16.4" y="5" width="2.6" height="14" rx="1" fill="currentColor"/><path d="M5 6.1v11.8c0 .8.9 1.3 1.6.8l7.8-5.6a1.3 1.3 0 0 0 0-2.2L6.6 5.3C5.9 4.8 5 5.3 5 6.1z" fill="currentColor"/>"##),
    ("shuffle", r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7h3.5c2 0 3.2.9 4.3 2.6l2.4 4.8c1.1 1.7 2.3 2.6 4.3 2.6H21"/><path d="M3 17h3.5c1.5 0 2.5-.5 3.4-1.5M14.1 8.5C15 7.5 16 7 17.5 7H21"/><path d="M18 4l3 3-3 3M18 14l3 3-3 3"/></g>"##),
    ("repeat", r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 2.5l3 3-3 3"/><path d="M4 11.5V10a4.5 4.5 0 0 1 4.5-4.5H20"/><path d="M7 21.5l-3-3 3-3"/><path d="M20 12.5V14a4.5 4.5 0 0 1-4.5 4.5H4"/></g>"##),
    ("repeat1", r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M17 2.5l3 3-3 3"/><path d="M4 11.5V10a4.5 4.5 0 0 1 4.5-4.5H20"/><path d="M7 21.5l-3-3 3-3"/><path d="M20 12.5V14a4.5 4.5 0 0 1-4.5 4.5H4"/></g><path d="M11 10.2l1.6-1.2h1v6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"##),
    ("heart", r##"<path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.2a4.3 4.3 0 0 1 7.5 2.6C19.5 15.4 12 20 12 20z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"##),
    ("heartOn", r##"<path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.2a4.3 4.3 0 0 1 7.5 2.6C19.5 15.4 12 20 12 20z" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/>"##),
    ("more", r##"<circle cx="5" cy="12" r="1.9" fill="currentColor"/><circle cx="12" cy="12" r="1.9" fill="currentColor"/><circle cx="19" cy="12" r="1.9" fill="currentColor"/>"##),
    ("down", r##"<path d="M5 9l7 7 7-7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"##),
    ("up", r##"<path d="M5 15l7-7 7 7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"##),
    ("vol", r##"<path d="M4 9.5v5h3.5L12 19V5L7.5 9.5z" fill="currentColor"/><path d="M15.5 8.5a5 5 0 0 1 0 7M18 6a8.5 8.5 0 0 1 0 12" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"##),
    ("back", r##"<path d="M19 12H5.5M11 5.5L4.5 12l6.5 6.5" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>"##),
    ("fwd", r##"<path d="M5 12h13.5M13 5.5l6.5 6.5-6.5 6.5" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>"##),
    ("close", r##"<path d="M6 6l12 12M18 6L6 18" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/>"##),
    ("mute", r##"<path d="M4 9.5v5h3.5L12 19V5L7.5 9.5z" fill="currentColor"/><path d="M16 9.5l5 5M21 9.5l-5 5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"##),
    ("yt", r##"<circle cx="12" cy="12" r="10" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="12" cy="12" r="5.6" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M10.4 9.4v5.2l4.4-2.6z" fill="currentColor"/>"##),
    ("sc", r##"<g transform="translate(0 6.35) scale(.7059)" fill="currentColor"><rect x="0" y="9" width="1.6" height="6"/><rect x="2.6" y="7" width="1.6" height="8"/><rect x="5.2" y="5" width="1.6" height="10"/><rect x="7.8" y="6" width="1.6" height="9"/><rect x="10.4" y="3" width="1.6" height="12"/><path d="M13 15V3.2A6.6 6.6 0 0 1 25.4 5.6 4.7 4.7 0 1 1 29 15z"/></g>"##),
    ("mic", r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><rect x="9" y="2.8" width="6" height="11.4" rx="3"/><path d="M5.2 11.5a6.8 6.8 0 0 0 13.6 0M12 18.4v3M8.6 21.4h6.8"/></g>"##),
    ("menu", r##"<path d="M4 6h16M4 12h16M4 18h16" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>"##),
    ("gear", r##"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="3.2"/><circle cx="12" cy="12" r="6.6"/><path d="M12 2.5v2.9M12 18.6v2.9M2.5 12h2.9M18.6 12h2.9M5.3 5.3l2 2M16.7 16.7l2 2M18.7 5.3l-2 2M7.3 16.7l-2 2"/></g>"##),
    ("left", r##"<path d="M15 5l-7 7 7 7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"##),
    ("right", r##"<path d="M9 5l7 7-7 7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"##),
    ("refresh", r##"<path d="M20 12a8 8 0 1 1-2.5-5.8M20 3.5v4.7h-4.7" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"##),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        // Bileşen kütüphanesinin istediği birkaç ikon da bunlardan.
        let path = match path {
            "icons/chevron-right.svg" => "right",
            "icons/chevron-down.svg" => "down",
            "icons/close.svg" | "icons/circle-x.svg" => "close",
            p => p,
        };
        let icon = ICONS.iter().find(|(n, _)| *n == path);
        Ok(icon.map(|(_, body)| Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{body}</svg>"#).into_bytes())))
    }
    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

macro_rules! font {
    ($f:literal) => {
        &include_bytes!(concat!("../../", $f, ".woff2"))[..]
    };
}

pub fn init(cx: &mut App) {
    // GPUI woff2 okuyamadığı için açılışta çevrilir. Aynı adlı yazı tipi tek dosyada olmalı: web'deki gibi
    // latin/latin-ext diye bölününce Windows harfleri karıştırıyor (İ → Ó). Simgeler (＋ ▶ ⚙ …) de içinde:
    // sistemde bulunmayabilir.
    let fonts = [
        font!("../app/src/main/assets/web/fonts/noto-Regular"),
        font!("../app/src/main/assets/web/fonts/noto-Medium"),
        font!("../app/src/main/assets/web/fonts/noto-Bold"),
        font!("fonts/jbm-400"),
        font!("fonts/jbm-700"),
    ];
    let ttf = fonts.iter().filter_map(|f| wuff::decompress_woff2(f).ok()).map(Cow::Owned).collect();
    if let Err(e) = cx.text_system().add_fonts(ttf) {
        crate::store::log("ERR", format!("yazı tipleri yüklenemedi: {e}"));
    }
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |t| {
        let c = |v: u32| Hsla::from(rgb(v));
        t.font_family = MONO.into();
        t.mono_font_family = MONO.into();
        t.font_size = px(15.); // rem'in tabanı
        t.radius = px(0.);
        t.radius_lg = px(0.);
        t.background = c(BG);
        t.foreground = c(TEXT);
        t.popover = c(PANEL);
        t.popover_foreground = c(TEXT);
        t.border = c(LINE2);
        t.accent = c(0x1c1c1c);
        t.accent_foreground = c(TEXT);
        t.muted = c(LINE);
        t.muted_foreground = c(TEXT3);
        t.primary = c(RED);
        t.slider_bar = c(RED);
        t.slider_thumb = c(RED);
        t.caret = c(RED);
        t.ring = c(RED);
        t.selection = c(RED).opacity(0.5);
    });
}

/// Kısaltmalar: yazı boyu (rem) + satır yüksekliği, kalın, renk.
pub trait Fx: Styled + Sized {
    fn fs(self, size: f32, line: f32) -> Self {
        self.text_size(rems(size)).line_height(relative(line))
    }
    fn bold(self) -> Self {
        self.font_weight(FontWeight::BOLD)
    }
    fn fg(self, c: u32) -> Self {
        self.text_color(rgb(c))
    }
}
impl<T: Styled> Fx for T {}

pub fn icon(name: &'static str, rem: f32, color: u32) -> AnyElement {
    svg().path(name).size(rems(rem)).flex_none().text_color(rgb(color)).into_any_element()
}

/// Ekran okuyucu etiketi + el imleci: tıklanan her kutu bundan geçer.
pub fn tappable(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).cursor_pointer().active(|s| s.opacity(0.6)).role(gpui::Role::Button).aria_label(label)
}

/// Kare ikon düğmesi (`side` rem).
pub fn icon_btn(id: impl Into<ElementId>, name: &'static str, label: &'static str, side: f32, size: f32, color: u32) -> Stateful<Div> {
    square_btn(id, label, side).child(icon(name, size, color))
}

/// İçi boş kare düğme; adı üstüne gelince yazar.
pub fn square_btn(id: impl Into<ElementId>, label: &'static str, side: f32) -> Stateful<Div> {
    tappable(id, label)
        .size(rems(side))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(label).build(w, cx))
}

/// Kare yazı düğmesi (✕ ＋ ⋯ gibi).
pub fn glyph_btn(id: impl Into<ElementId>, glyph: &'static str, label: &'static str, side: f32, color: u32) -> Stateful<Div> {
    tappable(id, label).size(rems(side)).flex_none().flex().items_center().justify_center().fs(1., 1.).fg(color).child(glyph)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    Plain,
    Solid,
    Ghost,
    Danger,
}

/// Çerçeveli yazı düğmesi.
pub fn btn(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: Btn) -> Stateful<Div> {
    let label = label.into();
    let (fg, line, bg) = match kind {
        Btn::Plain => (rgb(TEXT), ACCENT_LINE, ACCENT_SOFT),
        Btn::Solid => (rgb(0), 0xffffffff, 0xffffffff),
        Btn::Ghost => (rgb(TEXT2), 0x3b3b3bff, 0),
        Btn::Danger => (rgb(RED), RED_LINE, 0),
    };
    tappable(id, label.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .px(rems(0.85))
        .py(rems(0.6))
        .border_1()
        .border_color(rgba(line))
        .bg(rgba(bg))
        .text_color(fg)
        .fs(0.78, 1.)
        .bold()
        .whitespace_nowrap()
        .when(kind != Btn::Solid, |d| d.hover(|s| s.border_color(rgba(ACCENT_LINE))))
        .child(label)
}

pub fn badge(text: impl Into<SharedString>, red: bool) -> Div {
    div()
        .flex_none()
        .px(rems(0.45))
        .py(rems(0.3))
        .border_1()
        .border_color(rgba(if red { RED_LINE } else { 0x3b3b3bff }))
        .when(red, |d| d.bg(rgba(RED_SOFT)))
        .fg(if red { RED } else { TEXT2 })
        .fs(0.68, 1.)
        .whitespace_nowrap()
        .child(text.into())
}

pub fn panel() -> Div {
    div().w_full().bg(rgb(PANEL)).border_1().border_color(rgb(LINE)).px(rems(1.05)).pt(rems(1.)).pb(rems(1.1))
}

/// "// BAŞLIK" ve sağında ekler.
pub fn panel_head(title: &'static str) -> Div {
    div().flex().items_center().gap(rems(0.75)).mb(rems(0.55)).child(slashed(title, 0.85, 1.2).flex_1())
}

/// Kırmızı "// " ile başlayan kalın başlık.
pub fn slashed(title: impl Into<SharedString>, size: f32, line: f32) -> Div {
    div().flex().fs(size, line).bold().child(div().flex_none().fg(RED).font_weight(FontWeight::NORMAL).child("// ")).child(div().min_w_0().child(title.into()))
}

/// Kare anahtar; geçişi 120 ms.
pub fn switch(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let id = id.into();
    let knob = div().absolute().top(px(2.)).size(rems(1.35 - 0.4)).bg(rgb(if on { RED } else { TEXT3 }));
    tappable(id.clone(), label)
        .relative()
        .flex_none()
        .w(rems(2.6))
        .h(rems(1.35))
        .border_1()
        .border_color(rgb(if on { RED } else { LINE2 }))
        .bg(rgba(if on { RED_SOFT } else { 0x000000ff }))
        .child(super::anim::follow(knob, ElementId::from((id, "k")), if on { 1. } else { 0. }, |k, v| k.left(rems(0.13 + 1.25 * v))))
}

/// Boş liste yazısı ve yanıp sönen imleç.
pub fn empty_box(text: impl Into<SharedString>) -> Div {
    div().w_full().flex().justify_center().px(rems(1.)).py(rems(2.2)).fs(0.85, 1.6).fg(TEXT3).child(div().min_w_0().child(text.into())).child(super::anim::cursor())
}

/// "♪ 12 şarkı" gibi küçük bölüm yazısı.
pub fn sec(glyph: &'static str, text: impl Into<SharedString>) -> Div {
    div().flex().gap(rems(0.5)).pt(rems(0.4)).pb(rems(0.2)).fs(0.68, 1.).fg(TEXT3).child(div().fg(RED).child(glyph)).child(text.into())
}

// --- sürgü -------------------------------------------------------------------------------------------------

thread_local! {
    /// Sürüklenen sürgü ve değeri; aynı anda tek sürgü tutulur.
    static DRAG: RefCell<Option<(SharedString, f32)>> = const { RefCell::new(None) };
}

/// Sürüklenirken gösterilecek değer.
pub fn dragged(id: &str) -> Option<f32> {
    DRAG.with_borrow(|d| d.as_ref().filter(|(k, _)| k == id).map(|(_, v)| *v))
}

#[derive(Clone, Copy)]
pub struct Track {
    pub line: f32,
    pub thumb: f32,
    /// Kırmızı çerçeveli (alttaki konum çubuğu).
    pub ring: bool,
    /// Yalnız üstüne gelince görünsün.
    pub on_hover: bool,
    pub rest: u32,
    pub filled: bool,
}

pub const THIN: Track = Track { line: 3., thumb: 11., ring: false, on_hover: false, rest: LINE2, filled: true };

/// 0..1 arası sürgü. `on(değer, bırakıldı mı)`.
pub fn range(id: impl Into<SharedString>, value: f32, t: Track, on: impl Fn(f32, bool, &mut Window, &mut App) + 'static) -> Canvas<Hitbox> {
    let id = id.into();
    let on = Rc::new(on);
    canvas(
        |b, window, _| window.insert_hitbox(b, HitboxBehavior::Normal),
        move |b, hit, window, cx| {
            let held = dragged(&id);
            let v = held.unwrap_or(value).clamp(0., 1.);
            let hover = hit.is_hovered(window) || held.is_some();
            window.set_cursor_style(CursorStyle::PointingHand, &hit);
            let mid = b.origin.y + b.size.height / 2.;
            let x = b.origin.x + (b.size.width - px(t.thumb)) * v + px(t.thumb / 2.);
            let line = |from: Pixels, to: Pixels, c: u32| fill(Bounds::new(point(from, mid - px(t.line / 2.)), size(to - from, px(t.line))), rgb(c));
            window.paint_quad(line(b.origin.x, b.right(), t.rest));
            if t.filled {
                window.paint_quad(line(b.origin.x, x, RED));
            }
            if !t.on_hover || hover {
                let mut square = |s: f32, c: u32| window.paint_quad(fill(Bounds::centered_at(point(x, mid), size(px(s), px(s))), rgb(c)));
                let s = if t.ring && hover { t.thumb * 1.25 } else { t.thumb };
                if t.ring {
                    square(s + 4., RED);
                }
                square(s, if held.is_some() && !t.ring { RED } else { 0xffffff });
            }
            let at = move |x: Pixels| ((x - b.origin.x - px(t.thumb / 2.)) / (b.size.width - px(t.thumb))).clamp(0., 1.);
            let set = |id: &SharedString, v: Option<f32>| DRAG.set(v.map(|v| (id.clone(), v)));
            let (i, f) = (id.clone(), on.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase.bubble() && e.button == MouseButton::Left && hit.is_hovered(window) {
                    set(&i, Some(at(e.position.x)));
                    f(at(e.position.x), false, window, cx);
                    cx.stop_propagation();
                    window.refresh();
                }
            });
            let (i, f) = (id.clone(), on.clone());
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase.bubble() && dragged(&i).is_some() {
                    set(&i, Some(at(e.position.x)));
                    f(at(e.position.x), false, window, cx);
                    window.refresh();
                }
            });
            let (i, f) = (id.clone(), on.clone());
            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                if phase.bubble() && dragged(&i).is_some() {
                    set(&i, None);
                    f(at(e.position.x), true, window, cx);
                    window.refresh();
                }
            });
            let _ = cx;
        },
    )
}

pub fn alpha(c: u32, a: f32) -> Rgba {
    rgba(c << 8 | (a * 255.) as u32)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    /// Arayüzde geçen her simge gömülü yazı tipinde olmalı; yoksa Windows'ta boş kutu çıkar.
    #[test]
    fn every_symbol_is_embedded() {
        fn files(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
                if e.is_dir() { files(&e, out) } else { out.push(e) }
            }
        }
        let mut all = vec![];
        files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        let used: HashSet<char> = all
            .iter()
            .flat_map(|f| std::fs::read_to_string(f).unwrap().lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|l| l.chars().collect::<Vec<_>>()).collect::<Vec<_>>())
            .filter(|c| matches!(*c, '\u{2190}'..='\u{2bff}' | '\u{ff01}'..='\u{ff5e}' | 'Ğ' | 'ğ' | 'İ' | 'ı' | 'Ş' | 'ş'))
            .collect();
        for f in [font!("fonts/jbm-400"), font!("fonts/jbm-700")] {
            let ttf = wuff::decompress_woff2(f).unwrap();
            let has = cmap(&ttf);
            let missing: String = used.iter().filter(|c| !has.contains(&(**c as u32))).collect();
            assert!(missing.is_empty(), "yazı tipinde yok: {missing}");
        }
    }

    /// Yazı tipindeki karakterler (cmap tablosu, biçim 4).
    fn cmap(ttf: &[u8]) -> HashSet<u32> {
        let u16_at = |i: usize| u16::from_be_bytes([ttf[i], ttf[i + 1]]) as usize;
        let u32_at = |i: usize| u16_at(i) << 16 | u16_at(i + 2);
        let table = (0..u16_at(4)).map(|i| 12 + i * 16).find(|t| &ttf[*t..*t + 4] == b"cmap").map(|t| u32_at(t + 8)).unwrap();
        let sub = (0..u16_at(table + 2)).map(|i| table + u32_at(table + 4 + i * 8 + 4)).find(|s| u16_at(*s) == 4).unwrap();
        let n = u16_at(sub + 6);
        (0..n / 2).flat_map(|i| (u16_at(sub + 16 + n + i * 2) as u32..=u16_at(sub + 14 + i * 2) as u32).filter(|c| *c != 0xffff)).collect()
    }
}
