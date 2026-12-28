//! Çalma sayfasındaki video. İçeriğin altına çizilir: her karede yalnız burası yenilenir, menüler üstte kalır.

use super::*;
use crate::video::{self, Frame, Msg, Video};
use gpui::{ObjectFit, RenderImage, Task, img};
use std::sync::Arc;

pub struct Film {
    ui: Entity<Ui>,
    /// Gösterilen video.
    id: Option<String>,
    since: Instant,
    run: Option<(Video, Task<()>)>,
    next: Option<Frame>,
    shown: Option<Arc<RenderImage>>,
}

impl Film {
    pub fn new(ui: Entity<Ui>, cx: &mut Context<Self>) -> Self {
        cx.observe(&ui, |f, _, cx| f.sync(cx)).detach();
        Film { ui, id: None, since: Instant::now(), run: None, next: None, shown: None }
    }

    /// Sayfa açık ve video seçiliyse aç, değilse kapat.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let u = self.ui.read(cx);
        let want = u.snap.video.clone().filter(|_| u.is(Over::Player));
        if want == self.id {
            return;
        }
        self.since = Instant::now();
        self.next = None;
        self.run = want.clone().map(|id| {
            let (v, mut rx) = video::open(id);
            let task = cx.spawn(async move |this, cx| {
                while let Some(m) = futures::StreamExt::next(&mut rx).await {
                    let r = this.update(cx, |f, cx| match m {
                        Msg::Frame(x) => {
                            f.next = Some(x);
                            cx.notify();
                        }
                        Msg::Failed(e) => f.ui.update(cx, |u, cx| {
                            u.warn(format!("video açılamadı: {e}"), cx);
                            u.set_video(false, cx);
                        }),
                    });
                    if r.is_err() {
                        return;
                    }
                }
            });
            (v, task)
        });
        self.id = want;
        cx.notify();
    }
}

impl Render for Film {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let new = self.next.take().and_then(|f| image::RgbaImage::from_raw(f.size.0, f.size.1, f.data));
        // Eski kare ekran kartında birikmesin.
        if (new.is_some() || self.id.is_none())
            && let Some(old) = self.shown.take()
        {
            let _ = window.drop_image(old);
        }
        if let Some(i) = new {
            self.shown = Some(Arc::new(RenderImage::new(vec![image::Frame::new(i)])));
        }
        let at = self.ui.read(cx).now.stage.get();
        let base = div().absolute();
        if self.id.is_none() {
            return base;
        }
        base.left(at.origin.x).top(at.origin.y).w(at.size.width).h(at.size.height).flex().items_center().bg(rgb(0)).child(match &self.shown {
            Some(i) => img(i.clone()).size_full().object_fit(ObjectFit::Contain).into_any_element(),
            None => anim::spinner(self.since),
        })
    }
}
