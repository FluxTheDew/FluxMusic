//! Pencerenin çerçevesi: sol menü, üst çubuk, sayfa ve sağdaki sıra paneli.

use super::*;

/// Sol menünün ve sağdaki sıra panelinin eni (rem).
const SIDE: f32 = 15.;
pub const DOCK: f32 = 21.;

impl Ui {
    /// Sayfanın eni (rem).
    pub fn width(&self, window: &Window) -> f32 {
        window.viewport_size().width / window.rem_size() - SIDE - if self.dock.is_some() { self.dock_size(window).0 } else { 0. }
    }

    /// Sağ panelin eni (rem) ve içeriğinin büyütmesi: büyük kapaklı sayfada geniş ve iri.
    pub fn dock_size(&self, window: &Window) -> (f32, f32) {
        if !self.is(Over::Player) || self.track_open() {
            return (DOCK, 1.);
        }
        let w = ((window.viewport_size().width / window.rem_size() - SIDE) * 0.4).clamp(DOCK, 40.);
        (w, (w / DOCK).min(1.2))
    }

    fn topbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let active = self.jobs.iter().filter(|(_, s)| matches!(s, downloads::Status::Wait | downloads::Status::Run(_))).count();
        let nav = |id, ic, label| icon_btn(id, ic, label, 2.1, 1.1, TEXT2).hover(|s| s.bg(rgba(HOVER)));
        let photo = ACCOUNT.get("photo").filter(|p| !p.is_empty()).or_else(|| store::SOUND.get("photo")).unwrap_or_default();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(rems(0.6))
            .h(rems(3.4))
            .px(rems(1.))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(nav("nav-back", "back", "geri (Alt+←)").on_click(cx.listener(|u, _, _, cx| u.nav_back(cx))))
            .child(nav("nav-fwd", "fwd", "ileri (Alt+→)").on_click(cx.listener(|u, _, _, cx| u.nav_fwd(cx))))
            .child(
                div().flex_1().min_w_0().flex().child(
                    div()
                        .w_full()
                        .max_w(rems(34.))
                        .h(rems(2.1))
                        .flex()
                        .items_center()
                        .pl(rems(0.7))
                        .border_1()
                        .border_color(rgb(LINE2))
                        .bg(rgb(0))
                        .child(div().fg(RED).child(">"))
                        .child(div().flex_1().min_w_0().child(Input::new(&self.search_box).appearance(false)))
                        .child(div().px(rems(0.7)).fs(0.68, 1.).fg(TEXT3).child("Ctrl+F")),
                ),
            )
            .when(active > 0, |d| {
                let b = badge(format!("↓ {active}"), false);
                d.child(tappable("top-dl", "indirmeler").child(b).on_click(cx.listener(|u, _, _, cx| u.open_settings(Some("dl"), cx))))
            })
            .when(!self.online, |d| d.child(badge("ÇEVRİMDIŞI", true)))
            .child(
                tappable("me", "hesaplar")
                    .size(rems(2.1))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(LINE2))
                    .hover(|s| s.border_color(rgba(ACCENT_LINE)))
                    .fg(TEXT2)
                    .map(|d| match covers::picture(&photo, 3., cx) {
                        Some(p) => d.child(p),
                        None => d.child("◉"),
                    })
                    .on_click(cx.listener(|u, _, w, cx| u.account_menu(w, cx))),
            )
            .into_any_element()
    }

    fn sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (tab, dl, set) = (self.tab, self.lib.downloads, self.is(Over::Settings));
        let lone = !Over::ALL.iter().any(|o| self.is(*o));
        let item = |id: &'static str, glyph: &'static str, label: &'static str, on: bool| {
            tappable(id, label)
                .flex()
                .flex_none()
                .items_center()
                .gap(rems(0.7))
                .h(rems(2.1))
                .px(rems(0.7))
                .border_l_2()
                .border_color(rgba(if on { 0xff2a3dff } else { 0 }))
                .when(on, |d| d.bg(rgba(ACCENT_SOFT)))
                .hover(|s| s.bg(rgba(HOVER)))
                .fs(0.82, 1.)
                .fg(if on { TEXT } else { TEXT2 })
                .child(div().w(rems(1.2)).flex().justify_center().fg(if on { RED } else { TEXT3 }).child(glyph))
                .child(div().flex_1().child(label))
        };
        let open = self.sheets.last().filter(|_| self.is(Over::Sheet)).and_then(|s| s.pid()).unwrap_or("").to_owned();
        let lists = self.lists.clone();
        let (sound, own): (Vec<&Playlist>, Vec<&Playlist>) = lists.iter().partition(|p| p.is_sc());
        let mut rows: Vec<AnyElement> = own.into_iter().chain(sound).map(|p| self.side_list(p, p.id == open, cx)).collect();
        if rows.is_empty() {
            rows.push(div().px(rems(0.85)).py(rems(0.4)).fs(0.72, 1.3).fg(TEXT3).child("henüz liste yok").into_any_element());
        }
        let to = |tab: Tab, dl: bool| {
            cx.listener(move |u: &mut Self, _: &gpui::ClickEvent, _, cx| {
                u.lib.downloads = dl;
                u.go_top(tab, cx);
            })
        };
        let sw = |id: &'static str, ic, label: &'static str, mode: Mode| {
            let on = self.mode == mode;
            tappable(id, label)
                .flex_1()
                .h(rems(2.))
                .flex()
                .items_center()
                .justify_center()
                .gap(rems(0.4))
                .fs(0.68, 1.)
                .bold()
                .fg(if on { 0 } else { TEXT3 })
                .map(|d| if on { d.bg(rgb(0xffffff)) } else { d.hover(|s| s.bg(rgba(HOVER))) })
                .child(icon(ic, 1.1, if on { 0 } else { TEXT3 }))
                .child(label)
                .on_click(cx.listener(move |u, _, w, cx| u.set_mode(mode, w, cx)))
        };
        let fresh = matches!(update::now().phase, Phase::Available | Phase::Ready);
        div()
            .id("side")
            .w(rems(SIDE))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap(rems(0.1))
            .border_r_1()
            .border_color(rgb(LINE))
            .bg(rgb(0x0a0a0a))
            .on_mouse_down(MouseButton::Right, cx.listener(|u, e: &MouseDownEvent, _, cx| u.side_menu(e.position, cx)))
            .child(div().h(rems(3.4)).px(rems(0.9)).flex().flex_none().items_center().fs(1., 1.).bold().child("FLUX").child(div().fg(RED).child("::")).child("MUSIC"))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .mx(rems(0.7))
                    .mb(rems(0.7))
                    .border_1()
                    .border_color(rgb(LINE2))
                    .child(sw("mode-yt", "yt", "YT MUSIC", Mode::Yt))
                    .child(sw("mode-sc", "sc", "SOUNDCLOUD", Mode::Sc)),
            )
            .child(item("nav-home", "⌂", "Ana Sayfa", lone && tab == Tab::Home).on_click(to(Tab::Home, false)))
            .when(self.mode == Mode::Sc, |d| d.child(item("nav-feed", "≈", "Akış", lone && tab == Tab::Feed).on_click(to(Tab::Feed, false))))
            .child(item("nav-lib", "≡", "Kitaplık", lone && tab == Tab::Lib && !dl).on_click(to(Tab::Lib, false)))
            .child(item("nav-dl", "↓", "İndirilenler", lone && tab == Tab::Lib && dl).on_click(to(Tab::Lib, true)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .mt(rems(0.7))
                    .pt(rems(0.6))
                    .pb(rems(0.3))
                    .pl(rems(0.9))
                    .pr(rems(0.5))
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(div().flex_1().fs(0.68, 1.).fg(TEXT3).child(format!("LİSTELER · {}", lists.len())))
                    .child(glyph_btn("side-new", "＋", "yeni liste", 1.7, TEXT2).hover(|s| s.bg(rgba(HOVER))).on_click(cx.listener(|u, _, window, cx| u.ask_new_list(window, cx)))),
            )
            .child(div().id("side-lists").flex_1().min_h_0().flex().flex_col().overflow_y_scroll().children(rows))
            .child(
                div().flex_none().py(rems(0.3)).border_t_1().border_color(rgb(LINE)).child(
                    item("gear", "⚙", "Ayarlar", set)
                        .when(fresh, |d| d.child(div().size(px(6.)).bg(rgb(RED))))
                        .on_click(cx.listener(|u, _, _, cx| u.open_settings(None, cx))),
                ),
            )
            .into_any_element()
    }

    /// Sol menüdeki liste; üstüne şarkı bırakılabilir.
    fn side_list(&self, p: &Playlist, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let (id, menu_id, drop_id) = (p.id.clone(), p.id.clone(), p.id.clone());
        let target = self.drag.as_ref().is_some_and(|d| d.over == Some(Target::List(p.id.clone())));
        let src = if p.src.is_none() { "" } else if p.is_sc() { "SC · " } else { "YT · " };
        tappable(SharedString::from(format!("side-{}", p.id)), p.name.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(rems(0.6))
            .h(rems(2.6))
            .px(rems(0.9))
            .when(on, |d| d.bg(rgba(ACCENT_SOFT)))
            .hover(|s| s.bg(rgba(HOVER)))
            .when(target, |d| d.bg(rgba(RED_SOFT)))
            .child(covers::cover(&covers::playlist_cover(p), 1.9, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().fs(0.8, 1.3).fg(if on || target { RED } else { TEXT }).child(p.name.clone()))
                    .child(div().truncate().fs(0.66, 1.3).fg(TEXT3).child(format!("{src}{} şarkı", p.songs.len()))),
            )
            .on_mouse_move(cx.listener(move |u, _, _, cx| u.drag_over(Target::List(drop_id.clone()), cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |u, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    u.list_menu(&menu_id, Some(e.position), true, cx);
                }),
            )
            .on_click(cx.listener(move |u, _, _, cx| {
                if u.just_dropped() {
                    return;
                }
                u.hide(Over::Player, cx);
                u.hide(Over::Settings, cx);
                u.open_playlist(&id, cx);
            }))
            .into_any_element()
    }
}

impl Render for Ui {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sharp = window.scale_factor() > 1.1;
        if cx.global::<covers::Covers>().sharp != sharp {
            cx.global_mut::<covers::Covers>().sharp = sharp;
        }
        if std::mem::take(&mut self.clear_comment) {
            self.comment_box.update(cx, |c, cx| c.set_value("", window, cx));
        }
        // En üstteki sayfa; altındakiler çizilmez.
        let (page, seq) = match Over::ALL.into_iter().rev().find(|o| self.is(*o)) {
            Some(Over::Player) => {
                let page = if self.track_open() { self.track_page(window, cx) } else { self.cover_page(window, cx) };
                (page, self.layer(Over::Player).seq)
            }
            Some(Over::Settings) => (self.settings_page(cx), self.layer(Over::Settings).seq),
            Some(Over::Sheet) => self.sheet_page(window, cx),
            None => {
                let page = match self.tab {
                    Tab::Home => self.home_page(window, cx),
                    Tab::Feed => self.feed_page(window, cx),
                    Tab::Search => self.search_page(window, cx),
                    Tab::Lib => self.lib_page(window, cx),
                };
                (page, self.tab_seq)
            }
        };
        let page = play(div().absolute().size_full().child(page), ("page", seq), "tab", OUT, |d, t| d.opacity(t));
        let toast = self.toast.as_ref().map(|t| {
            let el = div()
                .px(rems(0.9))
                .py(rems(0.55))
                .bg(rgb(PANEL))
                .border_1()
                .border_color(rgba(if t.bad { RED_LINE } else { ACCENT_LINE }))
                .fs(0.82, 1.3)
                .fg(if t.bad { RED } else { TEXT })
                .flex()
                .child(div().fg(RED).flex_none().child("> "))
                .child(div().min_w_0().child(t.text.clone()));
            let rise = |d: gpui::Div, off: f32| d.opacity(1. - off).mt(rems(off)).mb(rems(-off));
            let id = ("toast", t.seq * 2 + t.out as usize);
            let el = if t.out { play(el, id, "toast", IN, rise) } else { play(el, id, "toast", OUT, move |d, t| rise(d, 1. - t)) };
            div().absolute().right(rems(1.)).bottom(rems(0.9)).max_w(rems(26.)).child(el)
        });
        let dock = self.dock.map(|d| self.dock_panel(d, window, cx));
        div()
            .size_full()
            .relative()
            .flex()
            .child(self.sidebar(cx))
            .child(div().flex_1().min_w_0().h_full().flex().flex_col().child(self.topbar(cx)).child(div().flex_1().min_h_0().relative().overflow_hidden().child(page)))
            .children(dock)
            .children(toast)
            .children(self.drag_tag())
            .child(self.gestures(window, cx))
    }
}
