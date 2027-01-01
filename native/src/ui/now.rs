//! Sağdaki panel (sıra, öneriler, sözler) ve büyük çalma sayfası. SoundCloud parçasının sayfası track.rs'te.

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
    /// Panel kapalıydı, çalma sayfası için açıldı.
    pub lent: bool,
    lyrics: Option<LyricsOf>,
    /// Şarkıların videosu (kimlik, saniye); aranıyorsa ya da yoksa None.
    videos: HashMap<String, Option<(String, i64)>>,
    /// Videonun penceredeki yeri.
    pub stage: Rc<Cell<Bounds<Pixels>>>,
    /// Büyük kapak: sayfanın açılışı, şarkı ve değiştiği an.
    art: (usize, String, Option<Instant>),
    waiting: Option<Instant>,
    /// Sıradaki şarkılar; sıra ya da kitaplık değişince yenilenir.
    songs: Option<(u64, Arc<Vec<String>>, Rc<Vec<Song>>)>,
}

/// Çalan şarkının sözleri.
struct LyricsOf {
    id: String,
    got: Got,
    /// Okunan satır.
    line: Option<usize>,
    /// Kullanıcı kendi kaydırdı.
    held: Option<Instant>,
}

enum Got {
    Busy(Instant),
    Lines(Rc<crate::yt::Lyrics>),
    Nothing,
    /// İnternet yoktu; gelince yeniden sorulur.
    Failed,
    Error,
}

/// `pos` anında okunan satır.
fn line_at(lines: &[(Option<i64>, String)], pos: i64) -> Option<usize> {
    lines.iter().rposition(|l| l.0.is_some_and(|at| at <= pos))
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
    /// Sekmeyi aç; zaten açıksa paneli kapat.
    pub fn toggle_dock(&mut self, d: Dock, cx: &mut Context<Self>) {
        self.set_dock(if self.dock == Some(d) { None } else { Some(d) }, cx);
    }

    fn set_dock(&mut self, d: Option<Dock>, cx: &mut Context<Self>) {
        self.dock = d;
        self.now.lent &= d.is_some();
        // Alınamayan sözler sekme yeniden açılınca tekrar istenir.
        self.now.lyrics.take_if(|l| matches!(l.got, Got::Error));
        // Ödünç panelde sekme değiştirmek kalıcı tercih değil.
        if !self.now.lent {
            PREFS.set("dock", match d {
                None => "false",
                Some(Dock::Queue) => "true",
                Some(Dock::Lyrics) => "lyrics",
            });
        }
        self.watch_lyrics(cx);
        cx.notify();
    }

    /// Çalan şarkının büyük sayfasını aç / kapat.
    pub fn open_player(&mut self, cx: &mut Context<Self>) {
        if self.is(Over::Player) {
            return self.hide(Over::Player, cx);
        }
        self.show(Over::Player, cx);
        if self.dock.is_none() {
            self.dock = Some(Dock::Queue);
            self.now.lent = true;
        }
        self.watch_track(cx);
    }

    /// Büyük kapak; sırayla sözler yanındaki panelde.
    pub fn cover_page(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(s) = self.snap.current().and_then(|i| song(i)) else { return div().into_any_element() };
        // Üst çubuk ve çalar çubuğu düşünce kalan yükseklik.
        let h = window.viewport_size().height / window.rem_size() - 3.4 - 5.2 - 4.;
        let w = self.width(window) - 4.;
        let on = self.snap.video.is_some();
        let has = on || matches!(self.now.videos.get(&s.id), Some(Some(_)));
        let pick = |id: &'static str, label: &'static str, video: bool| {
            let me = on == video;
            tappable(id, label)
                .w(rems(5.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .fs(0.76, 1.)
                .bold()
                .fg(if me { 0 } else { TEXT3 })
                .when(!me, |d| d.hover(|s| s.bg(rgba(HOVER))))
                .child(label)
                .on_click(cx.listener(move |u, _, _, cx| u.set_video(video, cx)))
        };
        // Yeri hep ayrılır: video sonradan bulununca kapak oynamasın.
        let picks = div()
            .h(rems(2.))
            .flex_none()
            .when(has, |d| d.child(div().relative().flex().h_full().border_1().border_color(rgb(LINE2)).child(anim::thumb("as", on as usize, 2)).child(pick("as-song", "ŞARKI", false)).child(pick("as-video", "VİDEO", true))));
        let side = w.min(h - 3.).clamp(10., 36.);
        let wide = w.min((h - 3.) * 16. / 9.).clamp(10., 80.);
        let art = match covers::wide(&s.thumb, 720, 720, cx) {
            Some(p) => p.into_any_element(),
            None => div().size_full().flex().items_center().justify_center().fs(5., 1.).fg(LINE2).child("♪").into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(rems(1.))
            .on_mouse_down(MouseButton::Right, cx.listener(|u, e: &MouseDownEvent, _, cx| u.current_menu(Some(e.position), cx)))
            .child(picks)
            .child(if on {
                // Görüntüyü film.rs buraya, alttan çizer.
                let stage = self.now.stage.clone();
                let place = canvas(
                    move |b, window, _| {
                        if stage.replace(b) != b {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                );
                div().w(rems(wide)).h(rems(wide * 9. / 16.)).flex_none().child(place.size_full())
            } else {
                let art = div().bg(rgb(PANEL)).border_1().border_color(rgb(LINE)).child(art);
                // Sayfayla birlikte gelirken değil, şarkı değişince büyüyerek belirir.
                let (seq, now) = (self.layer(Over::Player).seq, cx.background_executor().now());
                if self.now.art.0 != seq || self.now.art.1 != s.id {
                    self.now.art = (seq, s.id.clone(), (self.now.art.0 == seq).then_some(now));
                }
                let t = anim::ran(self.now.art.2, "over", now);
                if t < 1. {
                    window.request_animation_frame();
                }
                let t = anim::bezier(GLIDE, t);
                let art = art.size(relative(0.92 + 0.08 * t)).opacity(t);
                div().size(rems(side)).flex_none().flex().items_center().justify_center().child(art)
            })
            .into_any_element()
    }

    /// Çalma sayfası açıkken şarkının videosunu bir kez ara.
    pub fn watch_video(&mut self, cx: &mut Context<Self>) {
        if !self.is(Over::Player) || !self.online {
            return;
        }
        let Some(s) = self.snap.current().filter(|i| i.starts_with("yt:") && !self.now.videos.contains_key(*i)).and_then(|i| song(i)) else { return };
        let id = s.id.clone();
        self.now.videos.insert(id.clone(), None);
        self.job(move || crate::yt::video_of(&s), move |u, v, _| drop(u.now.videos.insert(id, v)), cx);
    }

    /// Çalan şarkının videosuna ya da şarkıya geç; kaldığı yerden sürer.
    pub fn set_video(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(s) = self.snap.current().and_then(|i| song(i)) else { return };
        if on == self.snap.video.is_some() || on && self.offline(cx) {
            return;
        }
        let (video, secs) = match self.now.videos.get(&s.id) {
            Some(Some((v, secs))) if on => (Some(v.clone()), *secs),
            _ if on => return,
            _ => (None, s.secs),
        };
        // İkisinin süresi farklı olabilir: sonunu aşıyorsa baştan.
        let pos = self.snap.clock();
        let at = if secs > 0 && pos > secs * 1000 - 3000 { 0 } else { pos };
        self.snap.video.clone_from(&video);
        post(move |p| p.set_video(video, at));
        cx.notify();
    }

    // --- şarkı sözleri --------------------------------------------------------------------------------------------

    /// Sözler görünürken: şarkı değiştiyse getir, okunan satırı izle. Ekran değiştiyse true.
    pub fn watch_lyrics(&mut self, cx: &mut Context<Self>) -> bool {
        if self.dock != Some(Dock::Lyrics) {
            return false;
        }
        let Some(s) = self.snap.current().and_then(|i| song(i)) else { return false };
        // İnternet gelince yeniden dene.
        if self.now.lyrics.as_ref().is_none_or(|l| l.id != s.id || self.online && matches!(l.got, Got::Failed)) {
            let id = s.id.clone();
            self.now.lyrics = Some(LyricsOf { id: id.clone(), got: if self.online { Got::Busy(Instant::now()) } else { Got::Failed }, line: None, held: None });
            self.scroll("lyrics").set_offset(point(px(0.), px(0.)));
            if self.online {
                self.job(
                    move || match s.video_id() {
                        Some(v) => crate::yt::lyrics(v),
                        // SoundCloud ve yerel şarkı: YouTube'daki aynısının sözleri.
                        None => match crate::sc::same_on_youtube(&s)?.filter(|b| b.0 >= 1.3) {
                            Some((_, v)) => crate::yt::lyrics(&v),
                            None => Ok(None),
                        },
                    },
                    move |u, r, _| {
                        let Some(l) = u.now.lyrics.as_mut().filter(|l| l.id == id) else { return };
                        l.got = match r {
                            Ok(Some(x)) => Got::Lines(Rc::new(x)),
                            Ok(None) => Got::Nothing,
                            Err(e) => {
                                log("ERR", format!("sözler alınamadı: {e}"));
                                Got::Error
                            }
                        };
                    },
                    cx,
                );
            }
            return true;
        }
        let pos = self.snap.pos;
        let scroll = self.scroll("lyrics");
        let Some(l) = &mut self.now.lyrics else { return false };
        let Got::Lines(x) = &l.got else { return false };
        // Videonun zamanı şarkınınkini tutmaz.
        let line = line_at(&x.lines, pos).filter(|_| self.snap.video.is_none());
        if line == l.line {
            return false;
        }
        l.line = line;
        // Kullanıcı kendisi kaydırdıysa birkaç saniye elleme.
        let held = l.held.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
        if let Some(b) = line.filter(|_| !held).and_then(|k| scroll.bounds_for_item(k)) {
            let to = scroll.bounds().center().y - b.center().y;
            self.glide_to(&scroll, point(px(0.), to), cx);
        }
        true
    }

    fn lyrics_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(l) = &self.now.lyrics else { return empty_box("çalan şarkı yok").into_any_element() };
        let (x, now) = match &l.got {
            Got::Busy(t) => return anim::spinner(*t),
            Got::Nothing => return empty_box("bu şarkının sözü yok").into_any_element(),
            Got::Failed => return empty_box("internet yok").into_any_element(),
            Got::Error => return empty_box("sözler alınamadı").into_any_element(),
            Got::Lines(x) => (x.clone(), l.line),
        };
        let timed = self.snap.video.is_none() && x.lines.iter().any(|l| l.0.is_some());
        let rows = x.lines.iter().enumerate().map(|(k, (at, t))| {
            let d = div().id(("lyric", k)).flex_none().px(rems(1.)).py(rems(0.4)).min_h(rems(1.6)).fs(1.05, 1.45).fg(TEXT2).child(t.clone());
            if !timed {
                return d.into_any_element();
            }
            let d = match *at {
                Some(at) => d.cursor_pointer().hover(|s| s.text_color(rgb(TEXT))).on_click(cx.listener(move |u, _, _, _| {
                    if let Some(l) = &mut u.now.lyrics {
                        l.held = None;
                    }
                    post(move |p| p.seek(at));
                })),
                None => d,
            };
            // Okunan satır aydınlanır; hepsi kalın ki satırlar yeniden bölünmesin.
            anim::follow(d.bold(), ("lyric-on", k), if now == Some(k) { 1. } else { 0. }, |d, v| d.fg(anim::mix(TEXT3, TEXT, v)))
        });
        let rows: Vec<_> = rows.collect();
        self.page("lyrics")
            .pt(rems(0.8))
            .pb(rems(12.))
            .flex()
            .flex_col()
            .on_scroll(cx.listener(|u, _, _, _| {
                u.glide = None;
                if let Some(l) = &mut u.now.lyrics {
                    l.held = Some(Instant::now());
                }
            }))
            .children(rows)
            .child(div().flex_none().px(rems(1.)).pt(rems(1.2)).fs(0.7, 1.3).fg(TEXT3).child(x.source.clone()))
            .into_any_element()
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
        let list = self.windowed("queue", n, ROW * self.slide.zoom(), &scroll, window, cx, |u, k, cx| {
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
        let busy = self.now.waiting.is_some();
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
        out.child(anim::arrive(div().children(rows), "sugg-in", busy)).into_any_element()
    }

    /// Sağdaki panel. Listelerden buraya bırakılan şarkılar sıraya eklenir.
    pub fn dock_panel(&mut self, tab: Dock, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tabs = [("dock-queue", "SIRADAKİ", Dock::Queue), ("dock-lyrics", "ŞARKI SÖZLERİ", Dock::Lyrics)];
        let tabs = tabs.map(|(id, t, d)| sound::big_tab(id, t, tab == d, 0.76).on_click(cx.listener(move |u, _, _, cx| u.set_dock(Some(d), cx))));
        let body = match tab {
            Dock::Lyrics => self.lyrics_panel(cx),
            Dock::Queue => {
                // Alçak pencerede sıraya yer kalsın; çalma sayfasında kapak zaten ortada.
                let tall = window.viewport_size().height / window.rem_size() > 50.;
                let show = if self.is(Over::Player) { 0. } else { 1. };
                let side = self.slide.inner / self.slide.zoom() - 2.;
                let cover = self.snap.current().filter(|_| tall).and_then(|i| song(i)).map(|s| {
                    let art = match covers::picture(&s.thumb, 16., cx) {
                        Some(p) => p.into_any_element(),
                        None => div().size_full().flex().items_center().justify_center().fs(3.5, 1.).fg(LINE2).child("♪").into_any_element(),
                    };
                    let art = div().size(rems(side)).bg(rgb(PANEL)).border_1().border_color(rgb(LINE)).child(art);
                    // Çalma sayfası açılınca kapak yukarı toplanır; altındaki boşluk da onunla gider.
                    anim::follow(div().flex_none().overflow_hidden().px(rems(0.6)).child(art), "dock-cover", show, move |d, v| {
                        d.h(rems(side * v.max(0.))).mb(rems(-1.2 * (1. - v)))
                    })
                });
                let queue = self.queue_panel(window, cx);
                let sugg = self.suggest_panel(cx);
                self.page("now").px(rems(0.4)).pt(rems(0.9)).pb(rems(2.)).flex().flex_col().gap(rems(1.2)).children(cover).child(queue).child(sugg).into_any_element()
            }
        };
        let target = self.drag.as_ref().is_some_and(|d| d.over == Some(Target::Queue) && d.sort.as_ref().is_none_or(|s| s.key != "queue"));
        let (w, zoom) = (self.slide.inner, self.slide.zoom());
        // Sekme değişince içerik belirir.
        let body = play(div().relative().size_full().child(body), ("dock-body", tab as usize), "tab", OUT, |d, t| d.opacity(t).top(px(10. * (1. - t))));
        // Şarkı yokken alt çubuktaki düğmeler de yok: panel buradan da kapanır.
        let close = glyph_btn("dock-close", "✕", "paneli kapat", 1.8, TEXT2)
            .ml_auto()
            .mb(rems(0.4))
            .hover(|s| s.bg(rgba(HOVER)))
            .on_click(cx.listener(|u, _, _, cx| u.set_dock(None, cx)));
        let panel = div()
            .id("dock")
            .w(window.rem_size() * w)
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(if target { 0x1a0b0d } else { 0x0a0a0a }))
            .border_l_1()
            .border_color(if target { rgba(RED_LINE) } else { rgb(LINE) })
            .on_mouse_move(cx.listener(|u, _, _, cx| u.drag_over(Target::Queue, cx)))
            .child(div().flex().flex_none().items_end().gap(rems(1.4)).h(rems(3.4 / zoom)).px(rems(1.)).border_b_1().border_color(rgb(LINE)).children(tabs).child(close))
            .child(div().flex_1().min_h_0().child(body));
        let mut panel = anim::scaled(panel);
        panel.by = zoom;
        panel.into_any_element()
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
    fn lyric_line_follows_position() {
        let l = [(Some(0), "a".to_owned()), (Some(500), "b".into()), (Some(900), "c".into())];
        let at = |p| super::line_at(&l, p);
        assert_eq!((at(0), at(499), at(500), at(5000)), (Some(0), Some(0), Some(1), Some(2)));
        assert_eq!(super::line_at(&[(None, "a".into())], 10), None);
    }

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
