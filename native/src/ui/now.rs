//! Sağdaki panel: çalan şarkı, sıra ve öneriler. SoundCloud parçasının sayfası track.rs'te.

use super::parts::{Look, ROW};
use super::track::TrackPage;
use super::*;
use std::sync::Arc;

#[derive(Default)]
pub struct Now {
    pub track: Option<TrackPage>,
    /// Dalga formunun ekrandaki yeri (sol, en).
    pub wave_at: Rc<Cell<(f32, f32)>>,
    pub hint: String,
    waiting: Option<Instant>,
    /// Sıradaki şarkılar; sıra ya da kitaplık değişince yenilenir.
    songs: Option<(u64, Arc<Vec<String>>, Rc<Vec<Song>>)>,
}

/// Sırada `from` → `to` taşınınca `c` nereye gelir.
fn moved(c: usize, from: usize, to: usize) -> usize {
    match c {
        c if c == from => to,
        c if from < c && to >= c => c - 1,
        c if from > c && to <= c => c + 1,
        c => c,
    }
}

impl Ui {
    pub fn toggle_dock(&mut self, cx: &mut Context<Self>) {
        self.dock = !self.dock;
        PREFS.set("dock", if self.dock { "true" } else { "false" });
        cx.notify();
    }

    /// Çubuktaki şarkıya tıklandı: SoundCloud'da parçanın sayfası, YouTube'da sıra paneli.
    pub fn open_player(&mut self, cx: &mut Context<Self>) {
        if !self.track_open() {
            return self.toggle_dock(cx);
        }
        if self.is(Over::Player) { self.hide(Over::Player, cx) } else { self.show(Over::Player, cx) }
        self.watch_track(cx);
    }

    pub fn open_current_artist(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.snap.current().and_then(|i| song(i)).filter(|s| !s.id.starts_with("local:")) {
            self.open_artist_by_name(&s.artist, s.is_sc(), cx);
        }
    }

    // --- sıra ---------------------------------------------------------------------------------------------------

    /// Sırayı ekranda hemen değiştir; oynatıcı aynısını yapınca zaten eşitlenir.
    fn queue_show(&mut self, f: impl FnOnce(&mut Vec<String>, &mut usize)) {
        let mut ids = self.snap.ids.to_vec();
        f(&mut ids, &mut self.snap.index);
        self.snap.ids = std::sync::Arc::new(ids);
    }

    pub fn queue_move(&mut self, from: usize, to: usize) {
        let Some(id) = self.snap.ids.get(from).cloned() else { return };
        self.queue_show(|ids, cur| {
            let x = ids.remove(from);
            ids.insert(to, x);
            *cur = moved(*cur, from, to);
        });
        post(move |p| if p.items.get(from) == Some(&id) { p.move_item(from, to) });
    }

    /// Menü ya da çekme sürerken sıra ilerlemiş olabilir: yalnız o yerde hâlâ o şarkı varsa.
    pub fn queue_next(&mut self, i: usize, id: &str, cx: &mut Context<Self>) {
        let cur = self.snap.index;
        if i == cur || i == cur + 1 {
            return self.say("zaten sırada", cx);
        }
        if self.snap.ids.get(i).is_some_and(|x| x == id) {
            self.queue_move(i, if i < cur { cur } else { cur + 1 });
            self.say("↳ sıradaki", cx);
        }
    }

    pub fn queue_remove(&mut self, i: usize, s: &Song, cx: &mut Context<Self>) {
        if self.snap.ids.get(i) != Some(&s.id) {
            return;
        }
        let id = s.id.clone();
        post(move |p| if p.items.get(i) == Some(&id) { p.remove(i) });
        self.queue_show(|ids, cur| {
            ids.remove(i);
            if i < *cur {
                *cur -= 1;
            }
        });
        self.say(format!("✕ çıkarıldı: {}", s.title), cx);
    }

    fn queue_songs(&mut self) -> Rc<Vec<Song>> {
        if let Some((rev, ids, v)) = &self.now.songs
            && *rev == self.rev
            && Arc::ptr_eq(ids, &self.snap.ids)
        {
            return v.clone();
        }
        let one = |id: &String| song(id).unwrap_or_else(|| Song { id: id.clone(), title: id.clone(), ..Default::default() });
        let v = Rc::new(self.snap.ids.iter().map(one).collect::<Vec<_>>());
        self.now.songs = Some((self.rev, self.snap.ids.clone(), v.clone()));
        v
    }

    fn queue_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let songs = self.queue_songs();
        let n = songs.len();
        let scroll = self.scroll("now");
        let small = |id, glyph, label| glyph_btn(id, glyph, label, 1.8, TEXT2).hover(|s| s.bg(rgba(HOVER)));
        let head = div()
            .flex()
            .items_center()
            .px(rems(0.6))
            .pb(rems(0.4))
            .child(slashed(format!("SIRA · {n}"), 0.78, 1.2).flex_1())
            .child(small("q-save", "≡", "liste olarak kaydet").on_click(cx.listener(|u, _, window, cx| u.save_queue(window, cx))))
            .child(small("q-clear", "✕", "sırayı temizle").on_click(cx.listener(|u, _, _, cx| u.clear_menu(cx))));
        if n == 0 {
            return div().child(head).child(empty_box("sıra boş")).into_any_element();
        }
        let done: Moved = Rc::new(|u, a, b, _| u.queue_move(a, b));
        let list = self.windowed("queue", n, ROW, &scroll, window, cx, |u, k, cx| {
            let look = Look { id: format!("queue-{k}"), scroll: Some(scroll.clone()), sort: Some(done.clone()), ..Default::default() };
            u.song_row(&songs[k], &Ctx { at: At::Queue, k, list: songs.clone() }, look, cx)
        });
        div().child(head).child(list).into_any_element()
    }

    fn suggest_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let head = div().flex().items_center().gap(rems(0.5)).px(rems(0.6)).pb(rems(0.4)).child(slashed("ÖNERİLEN", 0.78, 1.2).flex_1());
        let switch = self.pref_switch("radio", "Benzer şarkılar öner", cx);
        if !pref_on("radio") {
            return head.child(switch).into_any_element();
        }
        let v = self.snap.suggest.clone();
        self.now.waiting = v.busy.then(|| self.now.waiting.unwrap_or_else(Instant::now));
        let chips: Vec<_> = v
            .chips
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let on = v.chip == Some(i) || v.chip.is_none() && i == 0 && c.on;
                tappable(("qs-chip", i), c.title.clone())
                    .px(rems(0.6))
                    .py(rems(0.35))
                    .flex_none()
                    .border_1()
                    .border_color(rgb(if on { 0xffffff } else { LINE2 }))
                    .bg(rgb(if on { 0xffffff } else { PANEL }))
                    .fs(0.68, 1.)
                    .fg(if on { 0 } else { TEXT2 })
                    .when(!on, |d| d.hover(|s| s.border_color(rgba(ACCENT_LINE)).text_color(rgb(TEXT))))
                    .child(c.title.clone())
                    .on_click(cx.listener(move |u, _, _, cx| {
                        if !u.offline(cx) {
                            post(move |p| p.set_chip(if on { None } else { Some(i) }));
                        }
                    }))
            })
            .collect();
        let list = Rc::new(v.songs.clone());
        let rows: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .map(|(k, s)| {
                let one = s.clone();
                let add = act(move |u, _, cx| u.enqueue(std::slice::from_ref(&one), How::End, cx));
                self.song_row(s, &Ctx { at: At::Other, k, list: list.clone() }, Look { id: format!("qs-{k}"), add: Some(add), ..Default::default() }, cx)
            })
            .collect();
        let refresh = glyph_btn("qs-refresh", "↻", "yeni öneriler", 1.8, TEXT2).hover(|s| s.bg(rgba(HOVER))).on_click(cx.listener(|u, _, _, cx| {
            if !u.offline(cx) {
                post(|p| p.refresh_suggestions());
            }
        }));
        let mut out = div().child(head.child(refresh).child(switch)).when(!chips.is_empty(), |d| d.child(div().flex().flex_wrap().gap(rems(0.35)).px(rems(0.6)).pb(rems(0.5)).children(chips)));
        if let Some(t) = self.now.waiting {
            out = out.child(anim::spinner(t));
        } else if rows.is_empty() {
            out = out.child(empty_box(if self.online { "öneri yok" } else { "internet yok" }));
        }
        out.children(rows).into_any_element()
    }

    /// Sağdaki panel. Listelerden buraya bırakılan şarkılar sıraya eklenir.
    pub fn dock_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let current = self.snap.current().and_then(|i| song(i));
        // Alçak pencerede sıraya yer kalsın.
        let tall = window.viewport_size().height / window.rem_size() > 50.;
        let cover = current.filter(|_| tall).map(|s| {
            let art = match covers::picture(&s.thumb, 16., cx) {
                Some(p) => p.into_any_element(),
                None => div().size_full().flex().items_center().justify_center().fs(3.5, 1.).fg(LINE2).child("♪").into_any_element(),
            };
            div().px(rems(0.6)).child(div().w_full().aspect_square().bg(rgb(PANEL)).border_1().border_color(rgb(LINE)).child(art))
        });
        let queue = self.queue_panel(window, cx);
        let sugg = self.suggest_panel(cx);
        let target = self.drag.as_ref().is_some_and(|d| d.over == Some(Target::Queue) && d.sort.as_ref().is_none_or(|s| s.key != "queue"));
        div()
            .id("dock")
            .w(rems(frame::DOCK))
            .flex_none()
            .h_full()
            .bg(rgb(if target { 0x1a0b0d } else { 0x0a0a0a }))
            .border_l_1()
            .border_color(if target { rgba(RED_LINE) } else { rgb(LINE) })
            .on_mouse_move(cx.listener(|u, _, _, cx| u.drag_over(Target::Queue, cx)))
            .child(self.page("now").px(rems(0.4)).pt(rems(0.9)).pb(rems(2.)).flex().flex_col().gap(rems(1.2)).children(cover).child(queue).child(sugg))
            .into_any_element()
    }

    pub fn current_menu(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        if let Some(s) = self.snap.current().and_then(|i| song(i)) {
            self.song_menu(&s, &Ctx { at: At::Now, k: 0, list: Rc::default() }, at, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn current_follows_moves() {
        let run = |cur: usize, from: usize, to: usize| {
            let mut v = vec![0, 1, 2, 3, 4];
            let x = v.remove(from);
            v.insert(to, x);
            v.iter().position(|i| *i == cur).unwrap()
        };
        for c in 0..5 {
            for a in 0..5 {
                for b in 0..5 {
                    assert_eq!(run(c, a, b), super::moved(c, a, b));
                }
            }
        }
    }
}
