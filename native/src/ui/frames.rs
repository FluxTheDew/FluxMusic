//! Penceresiz çizim denemesi: geçişler biter mi, bitince çizim durur mu, bir kare ne kadar sürer.
//! Kareleri görmek için: FLUX_SHOTS=klasör cargo test --release frames_ -- --ignored --nocapture

use super::*;
use gpui::{AnyWindowHandle, HeadlessAppContext};
use std::sync::Arc;

struct Stage {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    ui: Entity<Ui>,
    shots: Option<std::path::PathBuf>,
}

impl Stage {
    fn new() -> Self {
        let songs: Vec<Song> = (0..300)
            .map(|i| Song {
                id: format!("local:/{i}"),
                title: format!("Uzunca bir şarkı adı {i}"),
                artist: format!("Sanatçı {}", i % 17),
                secs: 200,
                file: Some("/dev/null".into()),
                thumb: cover(i % 24),
                plays: 300 - i as i64,
                played_at: 1 + i as i64,
                ..Default::default()
            })
            .collect();
        upsert(&songs);
        let ids: Vec<String> = songs.iter().map(|s| s.id.clone()).collect();
        for k in 0..12 {
            crate::remote::create(&format!("Liste {k}"), ids[k * 20..k * 20 + 60].to_vec());
        }
        // Son iki ay: akşamları yoğun, bazı günler boş.
        let now = store::now_ms();
        let plays: Vec<_> = (0..400i64).filter(|i| i / 7 % 5 != 3).map(|i| (ids[(i * i % 40) as usize].clone(), now - i * 3_600_000 * (3 + i % 3), 60_000 + i % 9 * 20_000)).collect();
        crate::stats::pretend(&plays);
        player::pretend(Snapshot { ids: Arc::new(ids), index: 2, dur: 200_000, pos: 50_000, want: true, playing: true, volume: 100, ..Default::default() });
        let text = Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new(MONO));
        let shots = std::env::var_os("FLUX_SHOTS").map(Into::into);
        let gpu = shots.is_some();
        let mut cx = HeadlessAppContext::with_platform(text, Arc::new(Assets), move || if gpu { gpui_platform::current_headless_renderer() } else { Ok(None) });
        cx.allow_parking();
        cx.update(|cx| {
            gpui_component::init(cx);
            theme::init(cx);
            covers::init(cx);
        });
        let mut ui = None;
        let window = cx
            .open_window(size(px(1360.), px(840.)), |window, cx| {
                let shell = cx.new(|cx| Shell::new(window, cx));
                ui = Some(shell.read(cx).ui.clone());
                cx.new(|cx| Root::new(shell, window, cx))
            })
            .unwrap()
            .into();
        let mut s = Stage { cx, window, ui: ui.unwrap(), shots };
        s.settle();
        std::thread::sleep(Duration::from_millis(600)); // kapaklar
        s.settle();
        s
    }

    /// Bir kare ilerlet: (çizildi mi, ms).
    fn frame(&mut self) -> (bool, f32) {
        self.cx.advance_clock(Duration::from_millis(16));
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window, |_, w, cx| {
                let asked = w.simulate_next_frame(cx) > 0;
                let at = cpu_ms();
                w.draw(cx).clear(cx);
                (asked, cpu_ms() - at)
            })
            .unwrap()
    }

    fn settle(&mut self) {
        for _ in 0..200 {
            self.frame();
        }
    }

    /// `f`'yi yap, `n` kare çiz; kare sürelerini yaz.
    fn run(&mut self, name: &str, n: usize, f: impl FnOnce(&mut Ui, &mut Window, &mut Context<Ui>)) {
        let ui = self.ui.clone();
        self.cx.update_window(self.window, |_, w, cx| ui.update(cx, |u, cx| f(u, w, cx))).unwrap();
        let mut ms = vec![];
        for k in 0..n {
            let (asked, t) = self.frame();
            if asked || k == 0 {
                ms.push(t);
            }
            if let Some(d) = self.shots.clone().filter(|_| k % 3 == 1 && k < 20) {
                self.cx.capture_screenshot(self.window).unwrap().save(d.join(format!("{name}-{k:02}.png"))).unwrap();
            }
        }
        ms.sort_by(f32::total_cmp);
        println!("{name:<16} {:>3} kare  orta {:.2} ms  en çok {:.2} ms", ms.len(), ms[ms.len() / 2], ms[ms.len() - 1]);
    }
}

/// Bu iş parçacığının harcadığı işlemci süresi: başka programlar ölçümü bozmasın.
fn cpu_ms() -> f32 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
    (t.tv_sec as f64 * 1e3 + t.tv_nsec as f64 / 1e6) as f32
}

/// Renkli bir deneme kapağı.
fn cover(i: usize) -> String {
    let p = store::dir().join(format!("k{i}.png"));
    if !p.exists() {
        image::RgbaImage::from_fn(226, 226, |x, y| image::Rgba([(i * 10) as u8, x as u8, y as u8, 255])).save(&p).unwrap();
    }
    p.to_string_lossy().into_owned()
}

#[test]
#[ignore = "süre ölçer"]
fn frames_speed() {
    let mut s = Stage::new();
    s.run("ana-sayfa", 30, |u, _, cx| u.go(Tab::Lib, cx));
    s.run("liste", 30, |u, _, cx| {
        let id = u.lists[0].id.clone();
        u.open_playlist(&id, cx)
    });
    s.run("geri", 30, |u, _, cx| u.nav_back(cx));
    s.run("ayarlar", 30, |u, _, cx| u.open_settings(None, cx));
    s.run("ana-sayfa-2", 30, |u, _, cx| u.go_top(Tab::Home, cx));
    s.run("istatistik", 30, |u, _, cx| u.go_top(Tab::Stats, cx));
    s.run("istatistik-alt", 30, |u, _, cx| {
        u.toggle_dock(Dock::Queue, cx);
        u.scroll("stats").set_offset(point(px(0.), px(-9000.)));
    });
    // Eşitleme bölümü: önce kod sorulur, sonra eşleşen ve yakındaki cihazlar.
    std::fs::write(store::dir().join("account.json"), r#"{"cookie": "SAPISID=x", "handle": "@deneme"}"#).unwrap();
    let sql = |q: &str| crate::stats::with(|c| c.execute_batch(q)).unwrap();
    sql("INSERT INTO pair VALUES (1, 'a', 'Salondaki bilgisayar', '231104', 'code')");
    s.run("esle-kod", 30, |u, _, cx| {
        u.scroll("stats").set_offset(point(px(0.), px(0.)));
        u.watch_sync(cx);
    });
    sql("DELETE FROM pair; INSERT INTO peers(id, name, key, addr, live) VALUES ('a', 'Salondaki bilgisayar', x'00', '', 1), ('b', 'Telefon', x'00', '', 0);");
    s.run("esle-liste", 30, |u, _, cx| {
        u.scroll("stats").set_offset(point(px(0.), px(-9000.)));
        u.watch_sync(cx);
    });
    s.run("panel-geri", 30, |u, _, cx| u.toggle_dock(Dock::Queue, cx));
    s.run("cal-sayfasi", 30, |u, _, cx| u.open_player(cx));
    s.run("cal-kapan", 30, |u, _, cx| u.open_player(cx));
    s.run("panel-kapan", 30, |u, _, cx| u.toggle_dock(Dock::Queue, cx));
    s.run("panel-ac", 30, |u, _, cx| u.toggle_dock(Dock::Lyrics, cx));
    s.run("menu", 30, |u, _, cx| u.current_menu(Some(point(px(500.), px(300.))), cx));
    s.run("menu-kapan", 30, |u, _, cx| u.close_menu(cx));
    s.run("liste-2", 30, |u, _, cx| {
        let id = u.lists[1].id.clone();
        u.open_playlist(&id, cx)
    });
    let at = |s: &mut Stage| s.ui.clone().read_with(&s.cx, |u, _| f32::from(u.scrolls[&format!("sheet-{}", u.sheets[0].key)].offset().y));
    let from = at(&mut s);
    s.run("tekerlek", 30, |_, w, cx| {
        let e = gpui::ScrollEvent { position: point(px(600.), px(500.)), delta: gpui::ScrollDelta::Lines(point(0., -3.)), ..Default::default() };
        cx.defer_in(w, move |_, w, cx| { let _ = w.dispatch_event(gpui::PlatformInput::Scroll(e), cx); });
    });
    println!("tekerlek yolu: {} px", at(&mut s) - from);
}

/// Geçiş bitince çizim durmalı: yoksa boşta işlemci harcar.
#[test]
fn frames_stop_after_transitions() {
    let mut s = Stage::new();
    let steps: [fn(&mut Ui, &mut Context<Ui>); 9] = [
        |u, cx| u.go(Tab::Lib, cx),
        |u, cx| {
            let id = u.lists[0].id.clone();
            u.open_playlist(&id, cx)
        },
        |u, cx| u.open_player(cx),
        |u, cx| u.toggle_dock(Dock::Queue, cx),
        |u, cx| u.current_menu(None, cx),
        |u, cx| u.close_menu(cx),
        |u, cx| u.open_player(cx),
        |u, cx| u.nav_back(cx),
        |u, cx| u.go(Tab::Home, cx),
    ];
    for (k, f) in steps.into_iter().enumerate() {
        let ui = s.ui.clone();
        s.cx.update_window(s.window, |_, _, cx| ui.update(cx, f)).unwrap();
        let moving = (0..60).filter(|_| s.frame().0).count();
        assert!(moving > 3 || k == 3, "{k}. adımda geçiş yok");
        let idle = (0..30).filter(|_| s.frame().0).count();
        assert_eq!(idle, 0, "{k}. adımdan sonra çizim durmadı");
    }
}
