//! Liste, albüm ve sanatçı sayfaları.

use super::parts::Look;
use super::*;
use crate::suggest;

#[derive(Clone, PartialEq)]
enum Kind {
    /// Kitaplıktaki liste.
    Local(String),
    Liked,
    /// YouTube ya da SoundCloud listesi.
    List,
    Artist,
}

#[derive(Clone)]
pub struct Sheet {
    kind: Kind,
    /// Sayfanın kimliği: gelen yanıt hâlâ bu sayfanın mı, kaydırma yeri nerede.
    pub key: usize,
    /// Her girişte değişir: geçiş yeniden oynar.
    seen: usize,
    pub name: String,
    thumb: String,
    sub: String,
    busy: Option<Instant>,
    songs: Rc<Vec<Song>>,
    page: Option<Rc<yt::Page>>,
    pub sound: Option<Rc<sc::Artist>>,
    /// Listenin altındaki öneriler; istenmediyse None.
    sugg: Option<Rc<Vec<Song>>>,
    sugg_busy: bool,
    /// SoundCloud sanatçısında seçili sekme (0: hepsi), benzerlerin kaçıncısı, takip durumları.
    pub tab: usize,
    pub related: usize,
    pub follows: HashMap<String, bool>,
    pub more_busy: bool,
}

impl Sheet {
    fn new(kind: Kind, name: &str, thumb: &str) -> Self {
        Sheet {
            kind,
            key: 0,
            seen: 0,
            name: name.into(),
            thumb: thumb.into(),
            sub: String::new(),
            busy: None,
            songs: Rc::default(),
            page: None,
            sound: None,
            sugg: None,
            sugg_busy: false,
            tab: 0,
            related: 0,
            follows: HashMap::new(),
            more_busy: false,
        }
    }

    pub fn pid(&self) -> Option<&str> {
        if let Kind::Local(p) = &self.kind { Some(p) } else { None }
    }
}

impl Ui {
    // --- açma, geri, kapama -------------------------------------------------------------------------------

    pub fn push_sheet(&mut self, mut s: Sheet, from_fwd: bool, cx: &mut Context<Self>) {
        if !from_fwd {
            self.fwd.clear();
        }
        if !self.is(Over::Sheet) {
            self.sheets.clear();
        }
        s.seen = self.next_seq();
        if s.key == 0 {
            s.key = s.seen;
        }
        self.sheets.push(s);
        if !self.is(Over::Sheet) {
            self.show(Over::Sheet, cx);
        }
        self.sheet_ready(cx);
        cx.notify();
    }

    /// Önceki sayfaya dön, yoksa kapat.
    pub fn sheet_back(&mut self, cx: &mut Context<Self>) {
        let Some(top) = self.sheets.pop() else { return self.hide(Over::Sheet, cx) };
        self.fwd.push(top);
        let seen = self.next_seq();
        match self.sheets.last_mut() {
            Some(s) => s.seen = seen,
            None => self.hide(Over::Sheet, cx),
        }
        cx.notify();
    }

    pub fn close_sheets(&mut self, cx: &mut Context<Self>) {
        self.sheets.clear();
        self.hide(Over::Sheet, cx);
    }

    pub fn sheet_mut(&mut self, key: usize) -> Option<&mut Sheet> {
        self.sheets.iter_mut().chain(&mut self.fwd).find(|s| s.key == key)
    }

    pub fn open_playlist(&mut self, pid: &str, cx: &mut Context<Self>) {
        let Some(p) = self.lists.iter().find(|p| p.id == pid).cloned() else { return self.warn("liste bulunamadı", cx) };
        if self.is(Over::Sheet) && self.sheets.last().is_some_and(|s| s.pid() == Some(pid)) {
            return;
        }
        let mut s = Sheet::new(Kind::Local(p.id.clone()), "", "");
        self.fill_local(&mut s, &p);
        self.push_sheet(s, false, cx);
    }

    fn fill_local(&self, s: &mut Sheet, p: &Playlist) {
        s.name = p.name.clone();
        s.thumb = covers::playlist_cover(p);
        s.sub = if p.src.is_none() { "liste" } else if p.is_sc() { "SoundCloud" } else { "YouTube" }.into();
        s.songs = Rc::new(self.songs_in(p));
    }

    pub fn open_liked(&mut self, songs: Vec<Song>, cx: &mut Context<Self>) {
        let mut s = Sheet::new(Kind::Liked, "Beğenilenler", "");
        s.sub = "beğenilenler".into();
        s.songs = Rc::new(songs);
        self.push_sheet(s, false, cx);
    }

    /// Bekleyen sayfa aç, `work` bitince doldur.
    fn fetch<T: Send + 'static>(
        &mut self,
        mut s: Sheet,
        what: &'static str,
        work: impl FnOnce() -> Res<T> + Send + 'static,
        fill: impl FnOnce(&mut Sheet, T) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.offline(cx) {
            return;
        }
        let key = self.next_seq();
        s.key = key;
        s.busy = Some(Instant::now());
        self.push_sheet(s, false, cx);
        self.job(
            work,
            move |u, r, cx| {
                if let Err(e) = &r {
                    u.warn(format!("{what} açılamadı: {e}"), cx);
                }
                let Some(s) = u.sheet_mut(key) else { return };
                s.busy = None;
                if let Ok(v) = r {
                    fill(s, v);
                }
            },
            cx,
        );
    }

    pub fn open_list(&mut self, id: String, name: &str, thumb: &str, cx: &mut Context<Self>) {
        let mut s = Sheet::new(Kind::List, name, thumb);
        if id.starts_with("sc:") {
            s.sub = "SoundCloud".into();
            return self.fetch(
                s,
                "liste",
                move || sc::list(&id),
                |s, (l, tracks)| {
                    if s.name.is_empty() {
                        s.name = l.title;
                    }
                    s.songs = Rc::new(tracks.into_iter().map(|t| t.song).collect());
                },
                cx,
            );
        }
        s.sub = "YouTube".into();
        self.fetch(
            s,
            "liste",
            move || yt::list(&id),
            |s, p| {
                if s.name.is_empty() {
                    s.name = p.title;
                }
                if s.thumb.is_empty() {
                    s.thumb = if p.thumb.is_empty() { p.songs.first().map(|x| x.thumb.clone()).unwrap_or_default() } else { p.thumb };
                }
                s.songs = Rc::new(p.songs);
            },
            cx,
        );
    }

    pub fn open_artist(&mut self, id: String, name: &str, thumb: &str, cx: &mut Context<Self>) {
        let mut s = Sheet::new(Kind::Artist, name, thumb);
        s.sub = "sanatçı".into();
        if id.starts_with("sc:") {
            return self.fetch(s, "sanatçı", move || sc::artist(&id), |s, a| s.sound = Some(Rc::new(a)), cx);
        }
        self.fetch(
            s,
            "sanatçı",
            move || yt::artist(&id),
            |s, p| {
                if !p.title.is_empty() {
                    s.name.clone_from(&p.title);
                }
                s.songs = Rc::new(p.songs.clone());
                s.page = Some(Rc::new(p));
            },
            cx,
        );
    }

    /// Ada göre sanatçı sayfası: arayıp ilk eşleşeni aç.
    pub fn open_artist_by_name(&mut self, name: &str, is_sc: bool, cx: &mut Context<Self>) {
        let lower = name.to_lowercase();
        let cut = [",", " & ", " ve ", " x ", " feat", " ft"].iter().filter_map(|s| lower.find(s)).min().unwrap_or(name.len());
        // Küçük harfe çevirince uzunluk değişebilir: sınır tutmazsa adın tamamı.
        let first = name.get(..cut).unwrap_or(name).trim().to_owned();
        if first.is_empty() || first == "—" || self.offline(cx) {
            return;
        }
        self.say(format!("⌕ {first}"), cx);
        let q = first.clone();
        self.job(
            move || -> Res<Vec<(String, String, String)>> {
                if is_sc {
                    let users = sc::search(&q, "artists")?.0.into_iter();
                    return Ok(users.filter_map(|e| if let sc::Entry::User(u) = e { Some((u.id, u.name, u.avatar)) } else { None }).collect());
                }
                let items = yt::search_kind(&q, "artists")?.shelves.into_iter().flat_map(|s| s.items);
                Ok(items.filter_map(|i| if let Item::Artist(c) = i { Some((c.id, c.title, c.thumb)) } else { None }).collect())
            },
            move |u, r, cx| match r {
                Ok(v) if v.is_empty() => u.warn("sanatçı bulunamadı", cx),
                Ok(v) => {
                    let want = parts::fold(&first);
                    let (id, name, thumb) = v.iter().find(|a| parts::fold(&a.1) == want).unwrap_or(&v[0]).clone();
                    u.hide(Over::Player, cx);
                    u.open_artist(id, &name, &thumb, cx);
                }
                Err(e) => u.warn(format!("sanatçı açılamadı: {e}"), cx),
            },
            cx,
        );
    }

    /// YouTube linki: liste ise sayfası, şarkı ise kendisi ve radyosu.
    pub fn import_link(&mut self, url: &str, cx: &mut Context<Self>) {
        match yt::parse_link(url.trim()) {
            Some(Ok(id)) => self.open_list(id, "", "", cx),
            Some(Err(video)) => {
                let s = Sheet::new(Kind::List, "", "");
                let work = move || {
                    let first = yt::radio(&video, None)?.0.into_iter().next().ok_or("şarkı bulunamadı")?;
                    Ok(first)
                };
                let fill = |s: &mut Sheet, x: Song| {
                    s.name.clone_from(&x.title);
                    s.thumb.clone_from(&x.thumb);
                    s.sub.clone_from(&x.artist);
                    s.songs = Rc::new(vec![x]);
                };
                self.fetch(s, "link", work, fill, cx);
            }
            None => self.warn("bu bir YouTube linki değil", cx),
        }
    }

    pub fn save_sheet(&mut self, download: bool, cx: &mut Context<Self>) {
        let Some(s) = self.sheets.last().filter(|s| !s.songs.is_empty()) else { return };
        let (name, songs) = (if s.name.is_empty() { "liste".into() } else { s.name.clone() }, s.songs.clone());
        upsert(&songs);
        let pid = crate::remote::create(&name, songs.iter().map(|s| s.id.clone()).collect());
        if download {
            downloads::enqueue(&songs.iter().map(|s| s.id.clone()).collect::<Vec<_>>());
        }
        self.say(if download { "≡ kaydedildi · indiriliyor" } else { "≡ kaydedildi" }, cx);
        self.lists = Rc::new(lib().lists.values().cloned().collect());
        self.open_playlist(&pid, cx);
    }

    /// Kitaplık değişti: açık yerel listeler tazelensin, silinenler kapansın.
    pub fn refresh_sheets(&mut self, cx: &mut Context<Self>) {
        let lists = self.lists.clone();
        let mut all = std::mem::take(&mut self.sheets);
        let was = all.len();
        all.retain_mut(|s| {
            let Some(pid) = s.pid() else { return true };
            let Some(p) = lists.iter().find(|p| p.id == pid) else { return false };
            self.fill_local(s, p);
            true
        });
        let gone = was > 0 && all.is_empty();
        self.sheets = all;
        if gone && self.is(Over::Sheet) {
            self.hide(Over::Sheet, cx);
        }
    }

    /// Açılan yerel listenin önerilerini iste.
    fn sheet_ready(&mut self, cx: &mut Context<Self>) {
        if !self.online {
            return;
        }
        let Some(s) = self.sheets.last_mut().filter(|s| s.pid().is_some() && s.sugg.is_none() && !s.sugg_busy) else { return };
        s.sugg_busy = true;
        let (key, songs) = (s.key, s.songs.clone());
        let songs = songs.to_vec();
        self.job(
            move || suggest::similar(&songs),
            move |u, v, _| {
                if let Some(s) = u.sheet_mut(key) {
                    s.sugg_busy = false;
                    s.sugg = Some(Rc::new(v));
                }
            },
            cx,
        );
    }

    // --- çizim --------------------------------------------------------------------------------------------------

    /// Sayfa ve geçişin sıra numarası.
    pub fn sheet_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, usize) {
        let Some(s) = self.sheets.last().cloned() else { return (div().into_any_element(), 0) };
        let body = if let Some(a) = s.sound.clone() {
            self.sound_artist(&s, a, window, cx)
        } else if let Some(p) = s.page.clone().filter(|_| s.busy.is_none()) {
            self.yt_artist(&s, p, window, cx)
        } else {
            self.list_page(&s, window, cx)
        };
        (body, s.seen)
    }

    fn sheet_menu(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let Some(s) = self.sheets.last() else { return };
        match s.pid().map(str::to_owned) {
            Some(p) => self.list_menu(&p, at, false, cx),
            None => {
                let name = s.name.clone();
                self.page_menu(&name, at, cx);
            }
        }
    }

    fn list_page(&mut self, s: &Sheet, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("sheet-{}", s.key);
        let scroll = self.scroll(&key);
        let songs = s.songs.clone();
        let off = {
            let l = lib();
            songs.iter().filter(|x| l.songs.get(&x.id).is_some_and(Song::offline)).count()
        };
        let act_btn = |id: &'static str, label: &'static str, kind, f: fn(&mut Ui, &Rc<Vec<Song>>, &mut Context<Ui>), cx: &mut Context<Self>| {
            let v = songs.clone();
            btn(id, label, kind).on_click(cx.listener(move |u, _, _, cx| f(u, &v, cx)))
        };
        let pid = s.pid().map(str::to_owned);
        let own = pid.clone();
        let bar = div()
            .flex()
            .flex_wrap()
            .gap(rems(0.45))
            .mt(rems(1.))
            .child(act_btn("sh-play", "▶ ÇAL", Btn::Solid, |u, v, cx| u.enqueue(v, How::Replace(0), cx), cx).px(rems(1.6)))
            .child(act_btn("sh-shuf", "⤮ KARIŞIK", Btn::Plain, |u, v, cx| u.enqueue(v, How::Shuffle, cx), cx))
            .child(act_btn("sh-add", "＋ SIRAYA", Btn::Ghost, |u, v, cx| u.enqueue(v, How::End, cx), cx))
            .child(act_btn("sh-dl", "↓ İNDİR", Btn::Ghost, |u, v, cx| u.download(v, cx), cx))
            .child(btn("sheet-more", "⋯", Btn::Ghost).on_click(cx.listener(|u, _, _, cx| u.sheet_menu(None, cx))));
        let kind = if s.kind == Kind::Artist { "SANATÇI" } else { "LİSTE" };
        let count = if s.busy.is_some() { s.sub.clone() } else { format!("{} · {} şarkı · {off} indirili", s.sub, songs.len()) };
        let hero = div()
            .flex()
            .items_end()
            .gap(rems(1.4))
            .px(rems(2.))
            .pt(rems(1.6))
            .pb(rems(1.4))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|u, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    u.sheet_menu(Some(e.position), cx);
                }),
            )
            .child(div().id("sh-cover").child(covers::cover(&s.thumb, 11., cx)).when(own.is_some(), |d| {
                d.cursor_pointer().tooltip(|w, cx| gpui_component::tooltip::Tooltip::new("kapağı değiştir").build(w, cx)).on_click(cx.listener(move |u, _, _, cx| {
                    if let Some(p) = &own {
                        u.cover_menu(p, cx);
                    }
                }))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().fs(0.7, 1.3).fg(TEXT3).child(kind))
                    .child(div().mt(rems(0.2)).fs(2., 1.2).bold().line_clamp(2).text_ellipsis().child(s.name.clone()))
                    .child(div().mt(rems(0.3)).fs(0.78, 1.4).fg(TEXT3).child(count))
                    .when(s.busy.is_none(), |d| d.child(bar)),
            );
        let mut body = div().px(rems(2.)).pb(rems(3.));
        if let Some(t) = s.busy {
            body = body.pt(rems(1.)).child(anim::spinner(t));
        } else if songs.is_empty() {
            body = body.child(empty_box(if s.pid().is_some() { "liste boş" } else { "şarkı bulunamadı" }));
        } else {
            let list_key = SharedString::from(format!("{key}-songs"));
            let at = s.pid().map_or(At::Other, |p| At::Local(p.to_owned()));
            let sort = pid.map(|pid| {
                let songs = songs.clone();
                let done: Moved = Rc::new(move |_, from, to, _| {
                    let (a, b) = (songs[from].id.clone(), songs[to].id.clone());
                    store::edit(|l| {
                        let Some(p) = l.lists.get_mut(&pid) else { return };
                        let at = |v: &Vec<String>, i: &String| v.iter().position(|x| x == i);
                        if let (Some(f), Some(t)) = (at(&p.songs, &a), at(&p.songs, &b)) {
                            let x = p.songs.remove(f);
                            p.songs.insert(t, x);
                        }
                    });
                });
                done
            });
            body = body.child(self.song_list(&list_key, &songs, at, sort, &scroll, window, cx));
        }
        if s.pid().is_some() && self.online && s.busy.is_none() {
            body = body.child(self.suggestions(s, cx));
        }
        self.page(&key).when(!s.name.is_empty(), |d| d.child(hero)).child(body).into_any_element()
    }

    fn suggestions(&self, s: &Sheet, cx: &mut Context<Self>) -> AnyElement {
        let key = s.key;
        let head = div().flex().items_center().gap(rems(0.5)).pt(rems(1.4)).pb(rems(0.4)).child(sec("≈", "ÖNERİLEN").flex_1()).child(
            icon_btn("sugg-more", "refresh", "yeni öneriler", 2.2, 1.05, TEXT2).border_1().border_color(rgb(LINE2)).on_click(cx.listener(move |u, _, _, cx| {
                if u.offline(cx) {
                    return;
                }
                if let Some(s) = u.sheet_mut(key) {
                    s.sugg = None;
                }
                u.sheet_ready(cx);
                cx.notify();
            })),
        );
        let out = div().child(head);
        let Some(v) = s.sugg.clone().filter(|_| !s.sugg_busy) else { return out.into_any_element() };
        if v.is_empty() {
            return out.child(empty_box("öneri yok")).into_any_element();
        }
        let pid = s.pid().unwrap_or("").to_owned();
        let rows: Vec<AnyElement> = v
            .iter()
            .enumerate()
            .map(|(k, x)| {
                let (song, pid) = (x.clone(), pid.clone());
                let add = act(move |u, _, cx| {
                    upsert(std::slice::from_ref(&song));
                    crate::remote::add(&pid, &song.id);
                    if let Some(s) = u.sheet_mut(key) {
                        s.sugg = s.sugg.take().map(|v| Rc::new(v.iter().filter(|x| x.id != song.id).cloned().collect()));
                    }
                    u.say("≡ listeye eklendi", cx);
                });
                let look = Look { add: Some(add), table: true, ..Self::plain(format!("sg-{k}")) };
                self.song_row(x, &Ctx { at: At::Other, k, list: v.clone() }, look, cx)
            })
            .collect();
        out.children(rows).into_any_element()
    }

    /// YouTube sanatçısı: tam genişlik kapak, en çok dinlenenler tablosu ve raflar.
    fn yt_artist(&mut self, s: &Sheet, p: Rc<yt::Page>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("sheet-{}", s.key);
        let width = self.width(window);
        // Geniş kapağı yoksa resmi 24×9 pikselden büyütülür: bulanık zemin olur.
        let bg = if p.banner.is_empty() { covers::wide(&p.thumb, 24, 9, cx) } else { covers::wide(&p.banner, 1440, 560, cx) };
        let songs = s.songs.clone();
        let mix = |b: gpui::Stateful<gpui::Div>, id: &str, shuffle: bool, cx: &mut Context<Self>| {
            let (id, songs) = (id.to_owned(), songs.clone());
            b.on_click(cx.listener(move |u, _, _, cx| if id.is_empty() { u.enqueue(&songs, How::Shuffle, cx) } else { u.play_list(id.clone(), shuffle, cx) }))
        };
        let hero = div()
            .relative()
            .w_full()
            .h(rems(19.))
            .overflow_hidden()
            .children(bg)
            .when(p.banner.is_empty(), |d| d.child(div().absolute().inset_0().bg(rgba(0x00000073))))
            .child(div().absolute().inset_0().bg(gpui::linear_gradient(180., gpui::linear_color_stop(rgba(0x0000001a), 0.3), gpui::linear_color_stop(rgb(BG), 1.))))
            .child(
                div()
                    .absolute()
                    .left(rems(2.4))
                    .right(rems(2.4))
                    .bottom(rems(1.6))
                    .child(div().fs(3., 1.1).bold().fg(0xffffff).child(s.name.clone()))
                    .when(!p.sub.is_empty(), |d| d.child(div().mt(rems(0.4)).fs(0.85, 1.4).fg(0xdddddd).child(p.sub.clone())))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rems(0.55))
                            .mt(rems(1.1))
                            .when(!p.shuffle.is_empty() || !songs.is_empty(), |d| d.child(mix(btn("art-shuffle", "⤮ KARIŞTIR", Btn::Solid), &p.shuffle, true, cx)))
                            .when(!p.radio.is_empty(), |d| d.child(mix(btn("art-radio", "◉ MIX", Btn::Plain).bg(rgba(0x0000008c)), &p.radio, false, cx)))
                            .when(!p.subs.is_empty(), |d| {
                                d.child(div().px(rems(0.9)).py(rems(0.62)).border_1().border_color(rgba(RED_LINE)).fs(0.78, 1.).child(format!("{} abone", p.subs)))
                            }),
                    ),
            );
        let mut body = div().flex().flex_col().gap(rems(2.4)).pt(rems(1.2)).pb(rems(3.));
        if !songs.is_empty() {
            let all = (!p.all.is_empty()).then(|| {
                let (id, name) = (p.all.clone(), format!("{} · tüm şarkılar", s.name));
                btn("art-all", "Tümünü göster", Btn::Ghost).fg(TEXT).on_click(cx.listener(move |u, _, _, cx| u.open_list(id.clone(), &name, "", cx)))
            });
            let rows: Vec<AnyElement> = (0..songs.len())
                .map(|k| {
                    let look = Look { table: true, meta: Some(p.meta.get(k).cloned().unwrap_or_default()), ..Self::plain(format!("{key}-top-{k}")) };
                    self.song_row(&songs[k], &Ctx { at: At::Other, k, list: songs.clone() }, look, cx)
                })
                .collect();
            let head = div().flex().items_center().mb(rems(0.6)).child(div().flex_1().fs(1.55, 1.2).bold().child("En çok dinlenen şarkılar")).children(all);
            body = body.child(div().px(rems(2.4)).child(head).child(Self::table_head(true)).children(rows));
        }
        let shelves: Vec<AnyElement> = p
            .shelves
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let sec = home::section(&key, i, x, At::Other);
                self.shelf(&sec, 2.4, width - 4.8, cx)
            })
            .collect();
        if songs.is_empty() && shelves.is_empty() {
            body = body.child(empty_box("şarkı bulunamadı"));
        }
        self.page(&key).child(hero).child(body.children(shelves)).into_any_element()
    }
}
