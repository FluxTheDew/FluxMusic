//! Alttaki çalar çubuğu. İçerikten ayrı çizilir: saniyede birkaç kez yalnız o yenilenir.

use super::*;
use crate::player::State;

pub struct Bar {
    ui: Entity<Ui>,
    seen: (i64, bool),
}

const SEEK: theme::Track = theme::Track { line: 3., thumb: 11., ring: false, on_hover: true, rest: LINE2, filled: true };

impl Bar {
    pub fn new(ui: Entity<Ui>, cx: &mut Context<Self>) -> Self {
        cx.observe(&ui, |_, _, cx| cx.notify()).detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let r = this.update(cx, |b, cx| {
                    let s = player::snapshot();
                    let now = (s.pos, s.playing);
                    if now != b.seen {
                        b.seen = now;
                        cx.notify();
                    }
                });
                if r.is_err() {
                    return;
                }
            }
        })
        .detach();
        Bar { ui, seen: (0, false) }
    }
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = player::snapshot();
        let Some(song) = s.current().and_then(|i| song(i)) else { return div().into_any_element() };
        let (liked, open, big) = {
            let u = self.ui.read(cx);
            (u.liked(&song.id), u.dock, u.is(Over::Player))
        };
        let on_ui = |f: fn(&mut Ui, &mut Context<Ui>)| {
            let ui = self.ui.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                ui.update(cx, f)
            }
        };
        let b = |id: &'static str, ic: &'static str, label: &'static str, c: u32| icon_pop(id, ic, label, 2.2, c);
        let dur = if s.dur > 0 { s.dur } else { song.secs * 1000 };
        let frac = if dur > 0 { (s.pos as f32 / dur as f32).min(1.) } else { 0. };
        let pos = dragged("pb-seek").map_or(s.pos, |v| (v * dur as f32) as i64);
        let total = s.dur;
        let seek = range("pb-seek", frac, SEEK, move |v, done, _, _| {
            if done && total > 0 {
                post(move |p| p.seek((v as f64 * total as f64) as i64));
            }
        });
        let playing = s.want && s.state != State::Ended;
        let volume = dragged("pb-vol").map_or(s.volume, |v| (v * 130.).round() as i64);
        let vol = range("pb-vol", s.volume as f32 / 130., SEEK, |v, _, _, _| {
            let v = (v * 130.).round() as i64;
            post(move |p| p.set_volume(v));
        });
        let rep = s.repeat != Repeat::Off;
        let time = |ms: i64| div().w(rems(3.2)).flex_none().flex().justify_center().fs(0.72, 1.).fg(TEXT3).child(clock(ms));
        let ctl = div()
            .flex()
            .self_center()
            .occlude()
            .items_center()
            .gap(rems(0.5))
            .child(b("pb-shuf", "shuffle", "sıradakileri karıştır", TEXT2).on_click(on_ui(|u, cx| u.shuffle_next(cx))))
            .child(b("pb-prev", "prev", "önceki (Ctrl+←)", TEXT).on_click(|_, _, _| post(|p| p.prev())))
            .child(
                icon_pop("pb-play", if playing { "pause" } else { "play" }, "çal / duraklat (boşluk)", 2.3, 0)
                    .mx(rems(0.3))
                    .bg(rgb(0xffffff))
                    .hover(|s| s.bg(rgb(TEXT2)))
                    .on_click(|_, _, _| post(|p| p.toggle())),
            )
            .child(b("pb-next", "next", "sonraki (Ctrl+→)", TEXT).on_click(|_, _, _| post(|p| p.next())))
            .child(b("pb-rep", if s.repeat == Repeat::One { "repeat1" } else { "repeat" }, "tekrar", if rep { RED } else { TEXT2 }).on_click(on_ui(|u, cx| u.cycle_repeat(cx))));
        let center = div()
            .flex_1()
            .min_w_0()
            .max_w(rems(44.))
            .flex()
            .flex_col()
            .gap(rems(0.25))
            .child(ctl)
            .child(div().flex().items_center().child(time(pos)).child(div().flex_1().min_w_0().h(rems(1.)).occlude().child(seek.size_full())).child(time(dur)));
        let now = div()
            .relative()
            .min_w_0()
            .flex()
            .items_center()
            .gap(rems(0.8))
            .child(tappable("pb-song", "çalan şarkı").flex_none().child(covers::cover(&song.thumb, 3.4, cx)).on_click(on_ui(|u, cx| u.open_player(cx))))
            .child(
                div()
                    .min_w_0()
                    .child(tappable("pb-title", song.title.clone()).truncate().fs(0.88, 1.35).hover(|s| s.underline()).child(song.title.clone()).on_click(on_ui(|u, cx| u.open_player(cx))))
                    .child(tappable("pb-artist", song.artist.clone()).truncate().fs(0.74, 1.35).fg(TEXT3).hover(|s| s.underline().text_color(rgb(TEXT))).child(if song.artist.is_empty() { "—".into() } else { song.artist.clone() }).on_click(on_ui(|u, cx| u.open_current_artist(cx)))),
            );
        // Şarkı değişince kapak ve adı soldan belirir.
        let now = play(now, SharedString::from(format!("now-{}", song.id)), "tab", OUT, |d, t| d.opacity(t).left(px(-12. * (1. - t))));
        let info = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(rems(0.8))
            .child(now)
            .child(b("pb-like", if liked { "heartOn" } else { "heart" }, "beğen", if liked { RED } else { TEXT2 }).on_click(on_ui(|u, cx| u.like_current(cx))));
        let tab = |id, ic, label, d| b(id, ic, label, if open == Some(d) { RED } else { TEXT2 });
        let right = div()
            .flex()
            .flex_none()
            .occlude()
            .items_center()
            .gap(rems(0.3))
            .child(tab("pb-lyrics", "mic", "şarkı sözleri (L)", Dock::Lyrics).on_click(on_ui(|u, cx| u.toggle_dock(Dock::Lyrics, cx))))
            .child(tab("pb-queue", "menu", "sıra (Ctrl+J)", Dock::Queue).on_click(on_ui(|u, cx| u.toggle_dock(Dock::Queue, cx))))
            .child(b("pb-mute", if volume == 0 { "mute" } else { "vol" }, "ses (M)", TEXT2).on_click(|_, _, _| toggle_mute()))
            .child(div().w(rems(7.)).h(rems(1.)).child(vol.size_full()))
            .child(b("pb-big", if big { "down" } else { "up" }, "çalma sayfası", TEXT2).on_click(on_ui(|u, cx| u.open_player(cx))));
        let menu = self.ui.clone();
        div()
            .id("bar")
            .flex()
            .flex_none()
            .items_center()
            .gap(rems(1.2))
            .h(rems(5.2))
            .px(rems(0.9))
            .bg(rgb(0x0e0e0e))
            .border_t_1()
            .border_color(rgb(LINE))
            // Düğme olmayan yeri: büyük çalma sayfası.
            .cursor_pointer()
            .on_click(on_ui(|u, cx| u.open_player(cx)))
            .on_mouse_down(MouseButton::Right, move |e, _, cx| menu.update(cx, |u, cx| u.current_menu(Some(e.position), cx)))
            .child(info)
            .child(center)
            .child(div().flex_1().min_w_0().flex().justify_end().child(right))
            .into_any_element()
    }
}

/// Simgesi değişince büyüyerek gelen düğme.
fn icon_pop(id: &'static str, name: &'static str, label: &'static str, side: f32, color: u32) -> gpui::Stateful<gpui::Div> {
    square_btn(id, label, side).child(anim::pop(icon(name, 1.15, color), name))
}

/// Sesi kapat; yeniden açınca kısılmadan önceki sese döner.
pub fn toggle_mute() {
    let volume = player::snapshot().volume;
    let to = if volume > 0 {
        PREFS.set("unmute", &volume.to_string());
        0
    } else {
        PREFS.get("unmute").and_then(|v| v.parse().ok()).unwrap_or(100)
    };
    post(move |p| p.set_volume(to));
}
