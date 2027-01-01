//! Pencere, gezinme, klavye ve eylemler.

mod account;
mod anim;
mod bar;
mod covers;
mod film;
mod frame;
#[cfg(all(test, target_os = "linux"))]
mod frames;
mod gesture;
mod home;
mod library;
mod menu;
mod now;
mod parts;
mod sc_artist;
mod search;
mod settings;
mod sheet;
mod sound;
mod stats;
mod theme;
mod track;

use crate::player::{self, Add, Repeat, Snapshot, post};
use crate::store::{self, ACCOUNT, PREFS, Playlist, Res, Song, lib, lock, log, pref, pref_on, song, upsert};
use crate::update::{self, Phase};
use crate::yt::{self, Item};
use crate::{downloads, login, sc};
pub use account::SYNC;
use anim::{GLIDE, IN, OUT, play};
use gesture::{Drag, Picks, Press, Target};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    NavigationDirection, Pixels, Point, ScrollHandle, SharedString, StyleRefinement, Window, WindowBounds, WindowOptions, canvas, div, point, px,
    relative, rems, rgb, rgba, size,
};
use gpui_component::Root;
use gpui_component::input::{Input, InputEvent, InputState};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use theme::*;

/// Güncelleme kuruldu: pencere kapanınca main yeni sürümü başlatır.
pub static RESTART: AtomicBool = AtomicBool::new(false);
/// Vulkan'la açılamadı: OpenGL'li yeniden başla.
pub static WANT_GL: AtomicBool = AtomicBool::new(false);
/// Pencere açılamadıysa nedeni; kapanınca kullanıcıya gösterilir.
pub static FAILED: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Yt,
    Sc,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Home,
    Feed,
    Search,
    Lib,
    Stats,
}

/// Sekmenin yerine açılan sayfalar; sonraki öncekini örter.
#[derive(Clone, Copy, PartialEq)]
pub enum Over {
    Sheet,
    Settings,
    /// Çalan şarkının büyük sayfası.
    Player,
}

/// Sağ panelin sekmesi.
#[derive(Clone, Copy, PartialEq)]
pub enum Dock {
    Queue,
    Lyrics,
}

impl Over {
    pub const ALL: [Over; 3] = [Over::Sheet, Over::Settings, Over::Player];
}

#[derive(Clone, Copy)]
struct Layer {
    open: bool,
    /// Her açılışta değişir: geçiş yeniden oynar.
    seq: usize,
    since: Instant,
}

/// Satır `from`'dan `to`'ya taşındı.
pub type Moved = Rc<dyn Fn(&mut Ui, usize, usize, &mut Context<Ui>)>;

pub type Act = Rc<dyn Fn(&mut Ui, &mut Window, &mut Context<Ui>)>;

pub fn act(f: impl Fn(&mut Ui, &mut Window, &mut Context<Ui>) + 'static) -> Act {
    Rc::new(f)
}

/// Şarkının bulunduğu yer: çalınca ve menüde ne olacağını belirler.
#[derive(Clone)]
pub struct Ctx {
    pub at: At,
    pub k: usize,
    pub list: Rc<Vec<Song>>,
}

#[derive(Clone, PartialEq)]
pub enum At {
    Home,
    Search,
    Lib,
    /// Açık yerel liste.
    Local(String),
    /// YouTube listesi, sanatçı, öneri…
    Other,
    /// Çalan şarkı.
    Now,
    /// Sıradaki satır.
    Queue,
}

#[derive(Clone, Copy, PartialEq)]
pub enum How {
    Now,
    Next,
    End,
    Replace(usize),
    Shuffle,
}

struct Toast {
    text: SharedString,
    bad: bool,
    seq: usize,
    out: bool,
}

pub struct Ui {
    mode: Mode,
    tab: Tab,
    tab_seq: usize,
    layers: [Layer; 3],
    /// Yaptırılan işlerin, animasyonların ve sayfaların sıra numarası.
    seq: usize,
    snap: Snapshot,
    rev: u64,
    online: bool,
    ticks: usize,
    jobs: Vec<(String, downloads::Status)>,
    lists: Rc<Vec<Playlist>>,
    scrolls: HashMap<String, ScrollHandle>,
    slots: RefCell<HashMap<String, Rc<Cell<f32>>>>,
    /// Fare hangi kartların üstünde.
    hovers: RefCell<HashMap<SharedString, Entity<bool>>>,
    /// "Diğer" ile açılmış raflar, açık indirme grupları ve parça listeleri.
    open: HashSet<String>,
    /// Süren yumuşak kaydırma: (alan, nereden, nereye, ne zaman).
    glide: Option<(ScrollHandle, Point<Pixels>, Point<Pixels>, Instant)>,
    /// Sağdaki sıra paneli açık.
    dock: Option<Dock>,
    /// Panelin eni ve sayfa geçişi (frame.rs).
    slide: frame::Slide,
    picks: Option<Picks>,
    press: Option<Press>,
    drag: Option<Drag>,
    dropped: Option<Instant>,
    /// İmlecin son yeri: düğmeyle açılan menüler orada çıkar.
    mouse: Point<Pixels>,
    toast: Option<Toast>,
    menu: Option<menu::Menu>,
    /// Kapanırken solan menü.
    menu_out: Option<menu::Menu>,
    modal: Option<menu::Pop<menu::Modal>>,
    ask: Entity<InputState>,
    search_box: Entity<InputState>,
    lib_box: Entity<InputState>,
    comment_box: Entity<InputState>,
    app_id: Entity<InputState>,
    clear_comment: bool,
    focus: FocusHandle,
    home: home::Home,
    lib: library::Library,
    find: search::Search,
    sheets: Vec<sheet::Sheet>,
    fwd: Vec<sheet::Sheet>,
    sound: sound::Sound,
    now: now::Now,
    set: settings::Settings,
    stats: stats::Page,
    asked_update: bool,
}

pub fn run() {
    gpui_platform::application().with_assets(Assets).run(|cx: &mut App| {
        gpui_component::init(cx);
        theme::init(cx);
        covers::init(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let options = WindowOptions {
            window_bounds: Some(last_bounds(cx)),
            window_min_size: Some(size(px(960.), px(560.))),
            app_id: Some("flux-music".into()),
            titlebar: Some(gpui::TitlebarOptions { title: Some("Flux Music".into()), ..Default::default() }),
            ..Default::default()
        };
        let window = cx.open_window(options, |window, cx| {
            crate::os::set_window(window);
            let shell = cx.new(|cx| Shell::new(window, cx));
            cx.new(|cx| Root::new(shell, window, cx))
        });
        cx.spawn(async move |cx| {
            let failed = match window.await {
                Ok(w) => w.update(cx, |_, w, _| w.gpu_specs().is_some_and(|g| g.is_software_emulated)).unwrap_or(false).then(|| "ekran kartı kullanılamıyor".to_owned()),
                Err(e) => Some(e.to_string()),
            };
            let Some(e) = failed else { return };
            if cfg!(target_os = "linux") && std::env::var_os("FLUX_GL").is_none() {
                log("SYS", format!("Vulkan'la açılamadı ({e}), OpenGL deneniyor"));
                WANT_GL.store(true, Relaxed);
                RESTART.store(true, Relaxed);
                cx.update(|cx| cx.quit());
            } else if e != "ekran kartı kullanılamıyor" {
                let e = format!("pencere açılamadı: {e}");
                log("ERR", &e);
                let _ = FAILED.set(e);
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}

/// Pencere son kapandığı boyda açılır.
fn last_bounds(cx: &App) -> WindowBounds {
    let saved = PREFS.get("window").unwrap_or_default();
    let v: Vec<f32> = saved.split(' ').filter_map(|n| n.parse().ok()).collect();
    let (w, h) = if let [w, h, ..] = v[..] { (w.max(960.), h.max(560.)) } else { (1360., 840.) };
    // Küçük ya da ölçeklenmiş ekranda taşmasın: başlık çubuğu yukarıda kalırsa pencere tutulamaz, kapatılamaz.
    let b = match cx.primary_display().map(|d| d.visible_bounds()) {
        Some(v) if v.size.width > px(0.) => {
            let s = size(px(w).min(v.size.width), px(h).min(v.size.height - px(if cfg!(windows) { 40. } else { 0. })));
            Bounds::centered_at(v.center(), s)
        }
        _ => Bounds::centered(None, size(px(w), px(h)), cx),
    };
    if v.get(2) == Some(&1.) { WindowBounds::Maximized(b) } else { WindowBounds::Windowed(b) }
}

/// Kök: parçalar önbellekli çizilir; saniyede birkaç kez ilerleyen çubuk onları yeniden çizdirmez.
struct Shell {
    ui: Entity<Ui>,
    frame: Entity<frame::Frame>,
    film: Entity<film::Film>,
    bar: Entity<bar::Bar>,
}

impl Shell {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ui = cx.new(|cx| Ui::new(window, cx));
        let bar = cx.new(|cx| bar::Bar::new(ui.clone(), cx));
        let frame = cx.new(|cx| frame::Frame::new(ui.clone(), cx));
        // Menüleri ve pencereleri kök çizer.
        cx.observe(&ui, |_, _, cx| cx.notify()).detach();
        let film = cx.new(|cx| film::Film::new(ui.clone(), cx));
        ui.read(cx).focus.clone().focus(window, cx);
        cx.observe_window_bounds(window, |_, window, _| {
            let (b, max) = match window.window_bounds() {
                WindowBounds::Windowed(b) => (b, 0),
                WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, 1),
            };
            PREFS.set("window", &format!("{} {} {max}", f32::from(b.size.width).round(), f32::from(b.size.height).round()));
        })
        .detach();
        Shell { ui, frame, film, bar }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let over = self.ui.update(cx, |u, cx| u.popups(window, cx));
        let focus = self.ui.read(cx).focus.clone();
        let ui = self.ui.clone();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .fg(TEXT)
            .font_family(MONO)
            .fs(0.88, 1.3)
            .track_focus(&focus)
            .on_key_down(move |e, window, cx| ui.update(cx, |u, cx| u.key(e, window, cx)))
            .child(self.film.clone())
            .child(gpui::AnyView::from(self.frame.clone()).cached(StyleRefinement::default().w_full().flex_1().min_h_0()))
            .child(self.bar.clone())
            .children(over)
            .child(gesture::smooth_wheel())
    }
}

// --- kurulum ve saat --------------------------------------------------------------------------------------

impl Ui {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |hint: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let search_box = input("Şarkı, albüm, sanatçı ara ya da link yapıştır", window, cx);
        let lib_box = input("listelerde ara", window, cx);
        let comment_box = input("0:00'da yorum yap", window, cx);
        let ask = input("isim", window, cx);
        let app_id = input("ör. 1234567890123456789", window, cx);
        app_id.update(cx, |i, cx| i.set_value(pref("discordAppId"), window, cx));
        cx.subscribe_in(&search_box, window, |u, _, e, window, cx| match e {
            InputEvent::PressEnter { .. } => u.do_search(false, Some(window), cx),
            InputEvent::Change => u.typed_search(cx),
            InputEvent::Focus if u.tab != Tab::Search && !u.query(cx).is_empty() => u.go(Tab::Search, cx),
            _ => {}
        })
        .detach();
        cx.subscribe(&lib_box, |_, _, e, cx| {
            if let InputEvent::Change = e {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&ask, window, |u, _, e, window, cx| {
            if let InputEvent::PressEnter { .. } = e {
                u.submit_ask(window, cx);
            }
        })
        .detach();
        cx.subscribe(&comment_box, |u, _, e, cx| {
            if let InputEvent::PressEnter { .. } = e {
                u.send_comment(cx);
            }
        })
        .detach();
        cx.subscribe_in(&app_id, window, |_, i, e, window, cx| {
            if let InputEvent::Blur | InputEvent::PressEnter { .. } = e {
                let v: String = i.read(cx).value().chars().filter(char::is_ascii_digit).collect();
                PREFS.set("discordAppId", &v);
                i.update(cx, |i, cx| i.set_value(v, window, cx));
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                if this.update(cx, Self::tick).is_err() {
                    return;
                }
            }
        })
        .detach();
        let start = match pref("startMode").as_str() {
            m @ ("yt" | "sc") => m.to_owned(),
            _ => pref("mode"),
        };
        PREFS.set("mode", if start == "sc" { "sc" } else { "yt" });
        let layer = Layer { open: false, seq: 0, since: Instant::now() };
        let mut ui = Ui {
            mode: if start == "sc" { Mode::Sc } else { Mode::Yt },
            tab: Tab::Home,
            tab_seq: 0,
            layers: [layer; 3],
            seq: 1,
            snap: Snapshot::default(),
            rev: u64::MAX,
            online: store::online(),
            ticks: 0,
            jobs: vec![],
            lists: Rc::default(),
            scrolls: HashMap::new(),
            slots: RefCell::default(),
            hovers: RefCell::default(),
            open: HashSet::new(),
            glide: None,
            dock: match PREFS.get("dock").as_deref() {
                Some("false") => None,
                Some("lyrics") => Some(Dock::Lyrics),
                _ => Some(Dock::Queue),
            },
            slide: frame::Slide::default(),
            picks: None,
            press: None,
            drag: None,
            dropped: None,
            mouse: Point::default(),
            toast: None,
            menu: None,
            menu_out: None,
            modal: None,
            ask,
            search_box,
            lib_box,
            comment_box,
            app_id,
            clear_comment: false,
            focus: cx.focus_handle(),
            home: home::Home::load(),
            lib: library::Library::load(),
            find: search::Search::default(),
            sheets: vec![],
            fwd: vec![],
            sound: sound::Sound::default(),
            now: now::Now::default(),
            set: settings::Settings::default(),
            stats: stats::Page::default(),
            asked_update: false,
        };
        ui.hint_search(window, cx);
        ui.load_home(false, cx);
        ui
    }

    /// Arka plandaki değişiklikleri yakala; yalnız görünen bir şey değiştiyse çiz.
    fn tick(&mut self, cx: &mut Context<Self>) {
        self.ticks += 1;
        let snap = player::snapshot();
        let jobs: Vec<_> = downloads::jobs().into_iter().map(|j| (j.id, j.status)).collect();
        let (a, b) = (&self.snap, &snap);
        let same = a.current() == b.current()
            && a.video == b.video
            && (a.want, a.playing, a.state, a.index, a.repeat) == (b.want, b.playing, b.state, b.index, b.repeat)
            && std::sync::Arc::ptr_eq(&a.ids, &b.ids)
            && std::sync::Arc::ptr_eq(&a.suggest, &b.suggest);
        if let Some(e) = snap.error.clone().filter(|e| self.snap.error.as_ref() != Some(e)) {
            self.warn(e, cx);
        }
        let mut dirty = !same || jobs != self.jobs;
        self.snap = snap;
        self.jobs = jobs;
        if self.is(Over::Player) && self.snap.current().is_none() {
            self.hide(Over::Player, cx);
        }
        // Dalga formu gösteren sayfalar saniyede üç kez ilerler.
        let waves = self.mode == Mode::Sc || self.sheets.last().is_some_and(|s| s.sound.is_some());
        dirty |= self.ticks % 3 == 0 && self.snap.playing && (self.is(Over::Player) && self.track_open() || waves);
        dirty |= self.ticks % 10 == 0 && self.is(Over::Settings);
        dirty |= SYNC.iter().any(|s| lock(s).is_some()) && self.ticks % 5 == 0;
        if store::rev() != self.rev {
            self.rev = store::rev();
            self.lists = Rc::new(lib().lists.values().cloned().collect());
            self.refresh_sheets(cx);
            dirty = true;
        }
        let online = store::online();
        if online != self.online {
            self.online = online;
            if online {
                self.say("internet geldi", cx);
                self.load_home(false, cx);
            } else {
                self.say("çevrimdışı — indirilenler çalmaya devam eder", cx);
            }
        }
        if self.ticks % 100 == 0 {
            self.load_home(false, cx);
        }
        if self.ticks % 10 == 0 {
            if self.tab == Tab::Stats {
                self.load_stats(cx);
            } else {
                self.watch_sync(cx);
            }
            self.ask_update(cx);
        }
        self.watch_track(cx);
        dirty |= self.watch_lyrics(cx);
        self.watch_video(cx);
        if dirty {
            cx.notify();
        }
    }

    /// Yeni sürümü sor; otomatik güncelleme açıksa kendi kurar, bitince yeniden başlatmayı sorar.
    fn ask_update(&mut self, cx: &mut Context<Self>) {
        let u = update::now();
        if matches!(self.modal.as_ref().map(|m| &m.what), Some(menu::Modal::Update)) {
            return cx.notify();
        }
        let ask = match u.phase {
            Phase::Available => !pref_on("autoUpdate"),
            Phase::Ready => true,
            _ => false,
        };
        if ask && !self.asked_update && self.modal.is_none() {
            self.asked_update = true;
            self.open_modal(menu::Modal::Update, cx);
        }
    }

    /// Engelleyici işi ayrı iş parçacığında yap, sonucu arayüzde işle.
    pub fn job<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.poll(
            work,
            |u, r, cx| {
                done(u, r, cx);
                true
            },
            cx,
        );
    }

    /// [`Self::job`] gibi; `done` bir şey değiştirmediyse (false) boşuna çizilmez.
    pub fn poll<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) -> bool + 'static,
        cx: &mut Context<Self>,
    ) {
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        cx.spawn(async move |this, cx| {
            if let Ok(r) = rx.await {
                let _ = this.update(cx, |u, cx| {
                    if done(u, r, cx) {
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// `ms` sonra çalıştır.
    fn later(&self, ms: u64, f: impl FnOnce(&mut Self, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(ms)).await;
            let _ = this.update(cx, |u, cx| {
                f(u, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn next_seq(&mut self) -> usize {
        self.seq += 1;
        self.seq
    }

    // --- bildirim --------------------------------------------------------------------------------------------

    pub fn say(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notify_user(text.into(), false, cx);
    }

    /// Kırmızı bildirim.
    pub fn warn(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notify_user(text.into(), true, cx);
    }

    fn notify_user(&mut self, text: SharedString, bad: bool, cx: &mut Context<Self>) {
        let seq = self.next_seq();
        self.toast = Some(Toast { text, bad, seq, out: false });
        self.later(
            1900,
            move |u, cx| {
                if let Some(t) = u.toast.as_mut().filter(|t| t.seq == seq) {
                    t.out = true;
                    u.later(anim::ms("toast"), move |u, _| u.toast = u.toast.take().filter(|t| t.seq != seq), cx);
                }
            },
            cx,
        );
        cx.notify();
    }

    /// İnternet yoksa söyle.
    pub fn offline(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.online {
            self.warn("internet yok", cx);
        }
        !self.online
    }

    // --- gezinme ----------------------------------------------------------------------------------------------

    fn layer(&self, o: Over) -> &Layer {
        &self.layers[o as usize]
    }

    pub fn is(&self, o: Over) -> bool {
        self.layer(o).open
    }

    fn show(&mut self, o: Over, cx: &mut Context<Self>) {
        self.layers[o as usize] = Layer { open: true, seq: self.next_seq(), since: Instant::now() };
        cx.notify();
    }

    fn hide(&mut self, o: Over, cx: &mut Context<Self>) {
        self.layers[o as usize].open = false;
        // Sayfa için açılmış panel onunla kapanır.
        if o == Over::Player && std::mem::take(&mut self.now.lent) {
            self.dock = None;
        }
        cx.notify();
    }

    pub fn go(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            self.tab_seq = self.next_seq();
            if tab == Tab::Search {
                self.scroll("search").set_offset(point(px(0.), px(0.)));
            }
        }
        match tab {
            Tab::Home => self.load_home(false, cx),
            Tab::Feed => self.load_feed(false, cx),
            Tab::Stats => self.load_stats(cx),
            _ => {}
        }
        cx.notify();
    }

    /// Menüden sekmeye: açık sayfaları kapatarak.
    pub fn go_top(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.close_menu(cx);
        self.close_all(cx);
        self.go(tab, cx);
    }

    pub fn close_all(&mut self, cx: &mut Context<Self>) {
        self.hide(Over::Player, cx);
        self.hide(Over::Settings, cx);
        self.close_sheets(cx);
    }

    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        PREFS.set("mode", if mode == Mode::Sc { "sc" } else { "yt" });
        self.close_all(cx);
        self.tab_seq = self.next_seq();
        if mode == Mode::Yt && self.tab == Tab::Feed {
            self.go(Tab::Home, cx);
        }
        self.find.reset();
        self.hint_search(window, cx);
        if self.tab == Tab::Search && !self.query(cx).is_empty() {
            self.do_search(true, None, cx);
        }
        self.load_home(false, cx);
        self.say(if mode == Mode::Sc { "SoundCloud modu" } else { "YouTube Music modu" }, cx);
    }

    fn hint_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hint = if self.mode == Mode::Sc { "SoundCloud'da ara" } else { "Şarkı, albüm, sanatçı ara ya da link yapıştır" };
        self.search_box.update(cx, |s, cx| s.set_placeholder(hint, window, cx));
    }

    /// Esc: önce açık pencere, sonra ana sekme.
    fn escape(&mut self, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            self.close_modal(cx);
        } else if self.menu.is_some() {
            self.close_menu(cx);
        } else if self.picks.is_some() {
            self.picks = None;
            cx.notify();
        } else if self.is(Over::Sheet) && !self.is(Over::Player) && !self.is(Over::Settings) {
            self.sheet_back(cx);
        } else if self.is(Over::Player) {
            self.hide(Over::Player, cx);
        } else if self.is(Over::Settings) {
            self.hide(Over::Settings, cx);
        } else if self.tab != Tab::Home {
            self.go(Tab::Home, cx);
        }
    }

    fn nav_back(&mut self, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            self.close_menu(cx);
        } else if self.is(Over::Player) {
            self.hide(Over::Player, cx);
        } else if self.is(Over::Settings) {
            self.hide(Over::Settings, cx);
        } else if self.is(Over::Sheet) {
            self.sheet_back(cx);
        } else if self.tab != Tab::Home {
            self.go(Tab::Home, cx);
        }
    }

    fn nav_fwd(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = self.fwd.pop() {
            self.push_sheet(s, true, cx);
        }
    }

    /// Kısayollar. Yazı alanındayken yalnız Ctrl'lüler ve Esc; liste Ayarlar → Nasıl çalışır'da.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let m = &k.modifiers;
        let typing = !self.focus.is_focused(window);
        if self.modal.is_some() && k.key != "escape" {
            return;
        }
        let seek = |by: i64| {
            post(move |p| {
                let s = player::snapshot();
                if s.dur > 0 {
                    p.seek((s.pos + by).clamp(0, s.dur));
                }
            })
        };
        let volume = |by: i64| post(move |p| p.set_volume((player::snapshot().volume + by).clamp(0, 130)));
        match k.key.as_str() {
            "left" if m.alt => self.nav_back(cx),
            "right" if m.alt => self.nav_fwd(cx),
            "f" | "l" if m.control => self.search_box.update(cx, |b, cx| {
                b.focus(window, cx);
                b.select_all(window, cx);
            }),
            "j" if m.control => self.toggle_dock(Dock::Queue, cx),
            "," if m.control => self.open_settings(None, cx),
            "escape" if typing && self.modal.is_none() => self.focus.focus(window, cx),
            "escape" => self.escape(cx),
            _ if typing || m.alt || m.platform => return,
            "right" if m.control => post(|p| p.next()),
            "left" if m.control => post(|p| p.prev()),
            "up" if m.control => volume(5),
            "down" if m.control => volume(-5),
            "a" if m.control => self.pick_all(cx),
            _ if m.control => return,
            "space" => post(|p| p.toggle()),
            "right" => seek(5000),
            "left" => seek(-5000),
            "m" => bar::toggle_mute(),
            "l" => self.toggle_dock(Dock::Lyrics, cx),
            "up" => self.pick_step(-1, m.shift, window, cx),
            "down" => self.pick_step(1, m.shift, window, cx),
            "enter" => self.play_picked(cx),
            "delete" => self.drop_picked(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // --- eylemler -------------------------------------------------------------------------------------------

    pub fn enqueue(&mut self, songs: &[Song], how: How, cx: &mut Context<Self>) {
        if songs.is_empty() {
            return;
        }
        upsert(songs);
        let mut ids: Vec<String> = songs.iter().map(|s| s.id.clone()).collect();
        let n = ids.len();
        let many = |t: &str| if n > 1 { format!("{n} şarkı {t}") } else { t.to_owned() };
        let note = match how {
            How::Now => "▶ çalıyor".into(),
            How::Next => many("↳ sıradaki"),
            How::End => many("＋ sıraya eklendi"),
            How::Replace(_) => "▶ sıra yenilendi".into(),
            How::Shuffle => "⤮ karışık çalıyor".into(),
        };
        if matches!(how, How::Now | How::Next | How::End) {
            crate::remote::auto_download(&ids);
        }
        post(move |p| match how {
            How::Now => p.enqueue(ids, Add::Now),
            How::Next => p.enqueue(ids, Add::Next),
            How::End => p.enqueue(ids, Add::End),
            How::Replace(at) => p.replace(ids, at),
            How::Shuffle => {
                player::shuffle(&mut ids);
                p.replace(ids, 0);
            }
        });
        self.say(note, cx);
    }

    /// Şarkıya çift tıklanınca: ana sayfa ve aramada sıra o şarkı olur. Sıra zaten bu listeyse o şarkıya
    /// geçilir; değilse "Çift tıklayınca" ayarı geçerli.
    pub fn tap(&mut self, s: &Song, ctx: &Ctx, cx: &mut Context<Self>) {
        let one = std::slice::from_ref(s);
        if ctx.at == At::Queue {
            let (k, cur) = (ctx.k, ctx.k == self.snap.index);
            return post(move |p| if cur { p.toggle() } else { p.jump(k) });
        }
        if matches!(ctx.at, At::Home | At::Search) {
            return self.enqueue(one, How::Replace(0), cx);
        }
        if ctx.list.get(ctx.k).is_some_and(|x| x.id == s.id) && self.snap.ids.iter().eq(ctx.list.iter().map(|x| &x.id)) {
            let k = ctx.k;
            return post(move |p| p.jump(k));
        }
        let how = match pref("tap").as_str() {
            "next" => How::Next,
            "end" => How::End,
            _ => How::Now,
        };
        self.enqueue(one, how, cx);
    }

    /// YouTube listesini (ya da radyoyu) sayfasını açmadan çal.
    pub fn play_list(&mut self, id: String, shuffle: bool, cx: &mut Context<Self>) {
        self.say(if shuffle { "⤮ karıştırılıyor…" } else { "◉ mix hazırlanıyor…" }, cx);
        self.job(
            move || yt::list(&id),
            move |u, r, cx| match r {
                Ok(p) if p.songs.is_empty() => u.warn("boş", cx),
                Ok(p) => u.enqueue(&p.songs, if shuffle { How::Shuffle } else { How::Replace(0) }, cx),
                Err(e) => u.warn(format!("açılamadı: {e}"), cx),
            },
            cx,
        );
    }

    pub fn download(&mut self, songs: &[Song], cx: &mut Context<Self>) {
        upsert(songs);
        let n = downloads::enqueue(&songs.iter().map(|s| s.id.clone()).collect::<Vec<_>>());
        let note = match (songs.len(), n) {
            (1, 0) => "zaten indiriliyor".into(),
            (1, _) => "↓ indiriliyor".into(),
            (_, 0) => "hepsi zaten indirili".into(),
            _ => format!("↓ {n} şarkı indiriliyor"),
        };
        self.say(note, cx);
    }

    pub fn open_item(&mut self, it: &Item, ctx: &Ctx, cx: &mut Context<Self>) {
        match it {
            Item::Song(s) => self.tap(s, ctx, cx),
            Item::List(c) => match c.id.strip_prefix("pl:") {
                Some(pid) => self.open_playlist(pid, cx),
                None => self.open_list(c.id.clone(), &c.title, &c.thumb, cx),
            },
            Item::Artist(c) => self.open_artist(c.id.clone(), &c.title, &c.thumb, cx),
        }
    }

    pub fn like_current(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.snap.current().cloned() else { return };
        let want = !self.liked(&id);
        if !id.starts_with("sc:") || !sc::logged_in() {
            return crate::remote::like(&id, want);
        }
        let i = id.clone();
        self.job(
            move || sc::like(&i, want),
            move |u, r, cx| match r {
                Ok(()) => {
                    sc::set_local_like(&id, want);
                    if let Some(t) = u.now.track.as_mut().filter(|t| t.id == id) {
                        t.like(want);
                    }
                    u.say(if want { "♥ SoundCloud'da beğenildi" } else { "beğeni kaldırıldı" }, cx);
                }
                Err(e) => u.warn(e, cx),
            },
            cx,
        );
    }

    pub fn liked(&self, id: &str) -> bool {
        match self.now.track.as_ref().filter(|t| t.id == id && t.data.is_some()) {
            Some(t) => t.liked,
            None => song(id).is_some_and(|s| s.liked),
        }
    }

    pub fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.say(
            match self.snap.repeat {
                Repeat::Off => "tekrar: tüm sıra",
                Repeat::All => "tekrar: tek şarkı",
                Repeat::One => "tekrar: kapalı",
            },
            cx,
        );
        post(|p| p.cycle_repeat());
    }

    pub fn shuffle_next(&mut self, cx: &mut Context<Self>) {
        if self.snap.ids.len() < self.snap.index + 3 {
            return self.say("karıştıracak kadar şarkı yok", cx);
        }
        post(|p| p.shuffle_upcoming());
        self.say("⤮ sıradakiler karıştırıldı", cx);
    }
}

pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
