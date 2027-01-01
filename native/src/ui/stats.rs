//! İstatistikler sayfası: ne kadar, neyi, ne zaman dinledin. Sayımı crate::stats yapar.

use super::*;
use crate::sync;
use crate::stats::{self, DAYS, Range, SHORT_DAYS, Stats, Top};
use gpui::Div;
use gpui_component::tooltip::Tooltip;

#[derive(Default)]
pub struct Page {
    range: Range,
    shown: Option<Rc<Stats>>,
    /// Eşitleme bölümü.
    sync: sync::View,
    busy: bool,
}

const RANGES: [(Range, &str, &str, &str); 4] = [
    (Range::Week, "7 GÜN", "son 7 günde", "önceki 7 güne göre"),
    (Range::Month, "30 GÜN", "son 30 günde", "önceki 30 güne göre"),
    (Range::Year, "12 AY", "son 12 ayda", "önceki 12 aya göre"),
    (Range::All, "TÜMÜ", "", ""),
];

/// Günün dört parçası: (adı, saatleri, orada en çok dinleyene ne denir).
const PARTS: [(&str, std::ops::Range<usize>, &str); 4] =
    [("Gece", 0..6, "Gece kuşu"), ("Sabah", 6..12, "Erkenci"), ("Öğleden sonra", 12..18, "Gündüz dinleyicisi"), ("Akşam", 18..24, "Akşam dinleyicisi")];

/// 5_400_000 → "1 sa 30 dk"
pub fn span(ms: i64) -> String {
    let m = ms / 60_000;
    match (m / 60, m % 60) {
        (0, 0) if ms > 0 => "1 dk'dan az".into(),
        (0, m) => format!("{m} dk"),
        (h, 0) => format!("{h} sa"),
        (h, _) if h >= 100 => format!("{h} sa"),
        (h, m) => format!("{h} sa {m} dk"),
    }
}

fn percent(part: i64, all: i64) -> i64 {
    if all > 0 { (part as f64 * 100. / all as f64).round() as i64 } else { 0 }
}

fn tip<E: gpui::StatefulInteractiveElement>(el: E, text: String) -> E {
    let text = SharedString::from(text);
    el.tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx))
}

/// Sayı kutusu.
fn tile(label: &'static str, value: String, hint: String) -> Div {
    panel().flex_1().min_w(rems(11.)).child(div().fs(0.68, 1.2).fg(TEXT3).child(label)).child(div().mt(rems(0.5)).fs(1.7, 1.1).bold().child(value)).child(div().mt(rems(0.35)).h(rems(1.)).fs(0.7, 1.3).fg(TEXT3).truncate().child(hint))
}

fn fact(label: &'static str, value: String) -> Div {
    div().child(div().fs(0.68, 1.3).fg(TEXT3).child(label)).child(div().fs(0.88, 1.4).bold().child(value))
}

impl Ui {
    /// Yeni dinleme yazıldıysa ya da aralık değiştiyse arka planda yeniden say.
    pub fn load_stats(&mut self, cx: &mut Context<Self>) {
        let range = self.stats.range;
        let known = self.stats.shown.as_ref().filter(|s| s.range == range).map(|s| s.rev);
        self.poll(
            move || stats::load(range, known),
            move |u, r, cx| {
                match r {
                    Ok(Some(s)) if u.stats.range == range => u.stats.shown = Some(Rc::new(s)),
                    Ok(_) => return false,
                    Err(e) => u.warn(format!("istatistikler okunamadı: {e}"), cx),
                }
                true
            },
            cx,
        );
        sync::ensure();
        self.watch_sync(cx);
    }

    /// Başka cihaz eşleşmek istiyorsa haber ver; sayfa açıkken bölümü güncelle.
    pub fn watch_sync(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.stats.busy, true) {
            return;
        }
        self.poll(
            sync::view,
            |u, r, cx| {
                u.stats.busy = false;
                let Some(v) = r.ok().filter(|v| *v != u.stats.sync) else { return false };
                let code = |v: &sync::View| v.pair.as_ref().is_some_and(|p| p.state == "code");
                if code(&v) && !code(&u.stats.sync) && u.tab != Tab::Stats {
                    u.go_top(Tab::Stats, cx);
                }
                u.stats.sync = v;
                true
            },
            cx,
        );
    }

    fn sync_done(&mut self, r: Res<()>, cx: &mut Context<Self>) {
        if let Err(e) = r {
            self.warn(e, cx);
        }
        self.watch_sync(cx);
    }

    fn sync_panel(&self, cx: &mut Context<Self>) -> Div {
        let v = &self.stats.sync;
        let note = |t: String| div().fs(0.8, 1.5).fg(TEXT2).child(t);
        let row = |name: String, hint: String| {
            div().flex().items_center().gap(rems(1.)).mt(rems(0.7)).child(
                div().flex_1().min_w_0().child(div().truncate().fs(0.86, 1.3).child(name)).child(div().truncate().fs(0.7, 1.4).fg(TEXT3).child(hint)),
            )
        };
        let out = panel().child(panel_head("Cihazlar"));
        if !v.signed {
            return out.child(note("YouTube hesabına giriş yap: aynı hesaptaki ve aynı ağdaki cihazlarının istatistikleri birleşsin.".into()));
        }
        if let Some(p) = &v.pair {
            return match p.state.as_str() {
                "ask" | "wait" | "yes" => out.child(note(if p.state == "yes" { format!("{} cihazının onayı bekleniyor…", p.name) } else { format!("{} cihazına bağlanılıyor…", p.name) })),
                "code" => out
                    .child(note(format!("{} ile eşleşiyor. İki cihazda da bu kod mu yazıyor?", p.name)))
                    .child(div().my(rems(0.8)).fs(2.2, 1.1).bold().child(format!("{} {}", p.code.get(..3).unwrap_or(""), p.code.get(3..).unwrap_or(""))))
                    .child(
                        div()
                            .flex()
                            .gap(rems(0.6))
                            .child(btn("sync-yes", "AYNI, EŞLEŞTİR", Btn::Solid).on_click(cx.listener(|u, _, _, cx| u.sync_done(sync::answer(true), cx))))
                            .child(btn("sync-no", "FARKLI", Btn::Plain).on_click(cx.listener(|u, _, _, cx| u.sync_done(sync::answer(false), cx)))),
                    ),
                s => out
                    .child(note(if s == "done" { format!("✓ {} eşleşti. Bundan sonra uygulama kapalıyken de eşitlenir.", p.name) } else { format!("{} eşleşmedi: {s}", p.name) }))
                    .child(div().flex().mt(rems(0.8)).child(btn("sync-ok", "TAMAM", Btn::Plain).on_click(cx.listener(|u, _, _, cx| u.sync_done(sync::answer(false), cx))))),
            };
        }
        let peers = v.peers.iter().enumerate().map(|(k, p)| {
            let hint = match p {
                _ if !p.status.is_empty() => p.status.clone(),
                _ if p.live => "◉ bağlı, anında eşitleniyor".into(),
                _ if p.at == 0 => "henüz bağlanmadı".into(),
                _ => format!("şu an ağda değil · son: {}", ago(p.at)),
            };
            let (id, name) = (p.id.clone(), p.name.clone());
            row(p.name.clone(), hint).child(btn(("sync-forget", k), "KALDIR", Btn::Ghost).on_click(cx.listener(move |u, _, _, cx| {
                let id = id.clone();
                let run = act(move |u, _, cx| u.sync_done(sync::forget(&id), cx));
                u.confirm(format!("{name} ile eşitleme dursun mu? Şimdiye kadar birleşen istatistikler iki cihazda da kalır."), run, cx);
            })))
        });
        let near = v.near.iter().enumerate().map(|(k, (id, name))| {
            let id = id.clone();
            row(name.clone(), "aynı ağda, aynı hesapta".into())
                .child(btn(("sync-ask", k), "EŞLEŞTİR", Btn::Solid).on_click(cx.listener(move |u, _, _, cx| u.sync_done(sync::ask(&id), cx))))
        });
        let hint = match (v.peers.is_empty(), v.near.is_empty()) {
            (true, true) => "Öteki cihazında da Flux Music'i aç: aynı ağda ve aynı YouTube hesabındaysa burada görünür.",
            (true, false) => "Bir kez eşleştir; istatistikler iki cihazda da aynı olur.",
            _ => "İstatistikler bu cihazlarla aynı tutulur, uygulama kapalıyken de. Başka yere gönderilmez.",
        };
        out.child(note(hint.into())).children(peers.collect::<Vec<_>>()).children(near.collect::<Vec<_>>())
    }

    pub fn stats_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let range = self.stats.range;
        let tabs = RANGES.map(|(r, name, ..)| {
            let on = r == range;
            tappable(name, name)
                .px(rems(0.8))
                .py(rems(0.55))
                .fs(0.7, 1.)
                .bold()
                .fg(if on { 0 } else { TEXT3 })
                .when(on, |d| d.bg(rgb(0xffffff)))
                .when(!on, |d| d.hover(|s| s.bg(rgba(HOVER))))
                .child(name)
                .on_click(cx.listener(move |u, _, _, cx| {
                    u.stats.range = r;
                    u.load_stats(cx);
                    cx.notify();
                }))
        });
        let top = div().flex().flex_wrap().items_center().justify_between().gap(rems(0.8)).child(slashed("İstatistikler", 1.5, 1.2).flex_none()).child(div().flex().flex_none().border_1().border_color(rgb(LINE2)).children(tabs));
        let wide = self.width(window) > 62.;
        let body = match self.stats.shown.clone() {
            None => vec![],
            Some(s) if s.empty => vec![empty_box("birkaç şarkı çal: neyi, ne zaman, ne kadar dinlediğin burada birikir").into_any_element(), self.sync_panel(cx).into_any_element()],
            Some(s) => self.stats_body(&s, wide, cx),
        };
        self.page("stats").px(rems(2.)).pt(rems(1.4)).pb(rems(3.)).flex().flex_col().gap(rems(1.)).child(top).children(body).into_any_element()
    }

    fn stats_body(&self, s: &Rc<Stats>, wide: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (_, _, when, than) = RANGES[s.range as usize];
        let when = if s.range == Range::All { format!("{} gününden beri", s.since) } else { when.into() };
        let change = s.before.map_or_else(String::new, |b| {
            let p = percent(s.ms - b, b);
            format!("{}%{} {than}", if p < 0 { "↓ " } else { "↑ " }, p.abs())
        });
        let hero = panel()
            .flex()
            .items_end()
            .child(div().flex_1().min_w_0().child(div().fs(2.6, 1.1).bold().child(span(s.ms))).child(div().mt(rems(0.3)).fs(0.82, 1.4).fg(TEXT2).child(format!("dinledin · {when}"))))
            .child(div().flex_none().fs(0.78, 1.4).fg(if change.starts_with('↑') { RED } else { TEXT3 }).child(change));
        let tiles = div()
            .flex()
            .flex_wrap()
            .gap(rems(1.))
            .child(tile("DİNLEME", s.plays.to_string(), "en az 30 sn duyulan".into()))
            .child(tile("ŞARKI", s.songs.to_string(), format!("{} yeni", s.fresh)))
            .child(tile("SANATÇI", s.artists.to_string(), String::new()))
            .child(tile("GÜN SERİSİ", s.streak.0.to_string(), format!("en uzun: {}", s.streak.1)));
        let mut out = vec![hero.into_any_element(), tiles.into_any_element()];
        // Eşleştirilecek bir şey varken üstte, sonra altta.
        let first = self.stats.sync.pair.is_some() || self.stats.sync.peers.is_empty() && !self.stats.sync.near.is_empty();
        if first {
            out.insert(0, self.sync_panel(cx).into_any_element());
        }
        if s.ms == 0 {
            out.push(empty_box("bu dönemde bir şey çalınmadı").into_any_element());
        } else {
            let half = |d: Div| if wide { d.flex_1().min_w_0() } else { d };
            let pair = |a: Div, b: Div| div().flex().map(|d| if wide { d.items_start() } else { d.flex_col() }).gap(rems(1.)).child(half(a)).child(half(b)).into_any_element();
            out.push(activity(s).into_any_element());
            out.push(pair(self.top_songs(s, cx), self.top_artists(s, cx)));
            out.push(pair(dayparts(s), heatmap(s)));
        }
        if !first {
            out.push(self.sync_panel(cx).into_any_element());
        }
        let foot = div()
            .flex()
            .items_center()
            .gap(rems(1.))
            .child(div().flex_1().min_w_0().fs(0.72, 1.5).fg(TEXT3).child("Flux Music'te çaldıklarından sayılır; yalnız eşleştirdiğin cihazlara gider."))
            .child(btn("stats-clear", "GEÇMİŞİ SİL", Btn::Danger).on_click(cx.listener(|u, _, _, cx| {
                let run = act(|u, _, cx| match stats::clear() {
                    Ok(()) => {
                        u.load_stats(cx);
                        u.say("dinleme geçmişi silindi", cx);
                    }
                    Err(e) => u.warn(format!("silinemedi: {e}"), cx),
                });
                u.confirm("Bütün dinleme geçmişi bu bilgisayardan ve eşleşen cihazlardan silinecek, istatistikler sıfırdan başlayacak. Kitaplığın ve listelerin değişmez.", run, cx);
            })));
        out.push(foot.into_any_element());
        out
    }

    fn top_songs(&self, s: &Stats, cx: &mut Context<Self>) -> Div {
        let songs = s.top_songs.iter().map(|t| song(&t.song).unwrap_or_else(|| from_afar(t)));
        let list: Rc<Vec<Song>> = Rc::new(songs.collect());
        let rows = s.top_songs.iter().enumerate().map(|(k, t)| {
            let row = self.song_row(&list[k], &Ctx { at: At::Other, k, list: list.clone() }, parts::Look { id: format!("stats-song-{k}"), ..Default::default() }, cx);
            ranked(k, t, row)
        });
        panel().child(panel_head("En çok dinlenen şarkılar")).children(rows.collect::<Vec<_>>())
    }

    fn top_artists(&self, s: &Stats, cx: &mut Context<Self>) -> Div {
        let rows = s.top_artists.iter().enumerate().map(|(k, t)| {
            let name = t.title.clone();
            let share = percent(t.ms, s.ms);
            let row = tappable(("stats-artist", k), name.clone())
                .size_full()
                .flex()
                .items_center()
                .gap(rems(0.7))
                .px(rems(0.6))
                .hover(|s| s.bg(rgba(HOVER)))
                .child(covers::cover(&song(&t.song).unwrap_or_else(|| from_afar(t)).thumb, 2.4, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().fs(0.86, 1.3).child(name.clone()))
                        .child(div().mt(rems(0.4)).h(px(3.)).w_full().bg(rgb(LINE)).child(div().h_full().w(relative(share as f32 / 100.)).bg(rgb(RED)))),
                )
                .on_click(cx.listener(move |u, _, window, cx| {
                    u.search_box.update(cx, |b, cx| b.set_value(name.clone(), window, cx));
                    u.do_search(false, Some(window), cx);
                }));
            ranked(k, t, div().h(rems(parts::ROW)).child(row).into_any_element())
        });
        panel().child(panel_head("En çok dinlenen sanatçılar")).children(rows.collect::<Vec<_>>())
    }
}

/// Başka cihazda dinlenmiş, bu kitaplıkta olmayan şarkı.
fn from_afar(t: &Top) -> Song {
    let thumb = t.song.strip_prefix("yt:").map(crate::yt::video_thumb).unwrap_or_default();
    Song { id: t.song.clone(), title: t.title.clone(), artist: t.artist.clone(), thumb, ..Default::default() }
}

/// "5 dk önce"
fn ago(at: i64) -> String {
    match (crate::store::now_ms() - at) / 60_000 {
        ..1 => "az önce".into(),
        m @ 1..60 => format!("{m} dk önce"),
        m @ 60..1440 => format!("{} sa önce", m / 60),
        m => format!("{} gün önce", m / 1440),
    }
}

/// Sırası solda, sayısı ve süresi sağda.
fn ranked(k: usize, t: &Top, row: AnyElement) -> Div {
    div()
        .flex()
        .items_center()
        .child(div().w(rems(1.6)).flex_none().fs(0.8, 1.).bold().fg(if k == 0 { RED } else { TEXT3 }).child((k + 1).to_string()))
        .child(div().flex_1().min_w_0().child(row))
        .child(div().w(rems(6.2)).flex_none().flex().flex_col().items_end().child(div().fs(0.8, 1.3).child(format!("{} kez", t.plays))).child(div().fs(0.7, 1.3).fg(TEXT3).child(span(t.ms))))
}

/// Gün (ya da ay) başına çubuk; en yoğunu kırmızı.
fn activity(s: &Stats) -> Div {
    let most = s.bars.iter().map(|b| b.ms).max().unwrap_or(0).max(1);
    let busy = s.bars.iter().find(|b| b.ms == most);
    let days = matches!(s.range, Range::Week | Range::Month) || busy.is_some_and(|b| b.label.parse::<u32>().is_ok_and(|n| n < 32));
    let years = busy.is_some_and(|b| b.label.len() == 4 && b.label.parse::<u32>().is_ok());
    let (avg, top) = if days { ("GÜNLÜK ORTALAMA", "EN YOĞUN GÜN") } else if years { ("YILLIK ORTALAMA", "EN YOĞUN YIL") } else { ("AYLIK ORTALAMA", "EN YOĞUN AY") };
    let facts = div()
        .flex()
        .flex_wrap()
        .gap(rems(2.))
        .mb(rems(1.))
        .child(fact(avg, span(s.ms / s.bars.len().max(1) as i64)))
        .children(busy.map(|b| fact(top, format!("{} · {}", b.full, span(b.ms)))));
    let gap = if s.bars.len() > 16 { 0.25 } else { 0.6 };
    let bars = s.bars.iter().enumerate().map(|(i, b)| {
        let bar = div().w_full().h(relative(b.ms as f32 / most as f32)).min_h(px(2.)).bg(rgb(if b.ms == most { RED } else if b.ms > 0 { TEXT2 } else { LINE }));
        let col = div().id(("stats-bar", i)).flex_1().min_w_0().h_full().flex().flex_col().justify_end().hover(|s| s.bg(rgba(HOVER))).child(bar);
        tip(col, format!("{}: {}", b.full, span(b.ms)))
    });
    // 30 günde her sayı sığmaz.
    let step = if s.bars.len() > 16 { 5 } else { 1 };
    let labels = s.bars.iter().enumerate().map(|(i, b)| {
        let show = (s.bars.len() - 1 - i).is_multiple_of(step);
        div().flex_1().min_w_0().flex().justify_center().whitespace_nowrap().fs(0.66, 1.2).fg(TEXT3).when(show, |d| d.child(b.label.clone()))
    });
    panel()
        .child(panel_head("Dinleme hareketi"))
        .child(facts)
        .child(div().flex().items_end().gap(rems(gap)).h(rems(10.)).children(bars.collect::<Vec<_>>()))
        .child(div().flex().gap(rems(gap)).mt(rems(0.5)).children(labels.collect::<Vec<_>>()))
}

/// Günün dört parçasının payı.
fn dayparts(s: &Stats) -> Div {
    let sums = PARTS.map(|(_, h, _)| (0..7).map(|d| s.hours[d * 24 + h.start..d * 24 + h.end].iter().sum::<i64>()).sum::<i64>());
    let best = (0..4).max_by_key(|i| sums[*i]).unwrap_or(0);
    let (_, h, persona) = &PARTS[best];
    let rows = PARTS.iter().enumerate().map(|(i, (name, h, _))| {
        let p = percent(sums[i], s.ms);
        div()
            .mt(rems(0.8))
            .child(
                div()
                    .flex()
                    .fs(0.78, 1.4)
                    .child(div().flex_1().child(*name).fg(if i == best { TEXT } else { TEXT2 }))
                    .child(div().fg(TEXT3).child(format!("{:02}–{:02} · %{p}", h.start, h.end))),
            )
            .child(div().mt(rems(0.3)).h(rems(0.5)).w_full().bg(rgb(LINE)).child(div().h_full().w(relative(p as f32 / 100.)).bg(rgb(if i == best { RED } else { TEXT2 }))))
    });
    panel()
        .child(panel_head("Günün hangi vakti"))
        .child(div().fs(1.3, 1.2).bold().child(*persona))
        .child(div().mt(rems(0.2)).fs(0.76, 1.4).fg(TEXT3).child(format!("En çok {:02}.00 ile {:02}.00 arasında dinliyorsun.", h.start, h.end)))
        .children(rows.collect::<Vec<_>>())
}

/// Haftanın saatleri: koyudan kırmızıya.
fn heatmap(s: &Stats) -> Div {
    let most = s.hours.iter().copied().max().unwrap_or(0).max(1);
    let day = (0..7).max_by_key(|d| s.hours[d * 24..d * 24 + 24].iter().sum::<i64>()).unwrap_or(0);
    let hour = (0..24).max_by_key(|h| (0..7).map(|d| s.hours[d * 24 + h]).sum::<i64>()).unwrap_or(0);
    let name = || div().w(rems(2.4)).flex_none().fs(0.68, 1.).fg(TEXT3);
    let rows = (0..7).map(|d| {
        let cells = (0..24).map(|h| {
            let ms = s.hours[d * 24 + h];
            let shade = if ms == 0 { rgb(0x181818) } else { alpha(RED, 0.2 + 0.8 * ms as f32 / most as f32) };
            tip(div().id(("stats-hour", d * 24 + h)).flex_1().h(rems(1.25)).bg(shade), format!("{} {h:02}.00: {}", DAYS[d], span(ms)))
        });
        div().flex().items_center().gap(px(2.)).mb(px(2.)).child(name().child(SHORT_DAYS[d])).children(cells.collect::<Vec<_>>())
    });
    let hours = (0..24).map(|h| div().flex_1().min_w_0().whitespace_nowrap().fs(0.62, 1.2).fg(TEXT3).when(h % 6 == 0, |d| d.child(format!("{h:02}"))));
    panel()
        .child(panel_head("Haftanın saatleri"))
        .child(div().flex().gap(rems(2.)).mb(rems(0.9)).child(fact("EN YOĞUN GÜN", DAYS[day].into())).child(fact("EN YOĞUN SAAT", format!("{hour:02}.00"))))
        .children(rows.collect::<Vec<_>>())
        .child(div().flex().gap(px(2.)).mt(rems(0.2)).child(name()).children(hours.collect::<Vec<_>>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_and_percents() {
        assert_eq!([0, 20_000, 60_000, 5_400_000, 7_200_000, 500_000_000].map(span), ["0 dk", "1 dk'dan az", "1 dk", "1 sa 30 dk", "2 sa", "138 sa"]);
        assert_eq!((percent(1, 3), percent(-50, 100), percent(5, 0)), (33, -50, 0));
    }
}
