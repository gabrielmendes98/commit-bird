//! Region selector: replaces `screencapture -i` (`captureRegion` in `src/screenshot.ts`).
//! Shows a frozen screenshot full screen; drag to select, Esc cancels.
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub struct Screenshot {
    pub width: u32,
    pub height: u32,
    /// RGBA pixels.
    pub rgba: Arc<Vec<u8>>,
}

impl Screenshot {
    pub fn render_image(&self) -> Arc<RenderImage> {
        let mut bgra = self.rgba.as_ref().clone();
        for px in bgra.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let buffer = image::RgbaImage::from_raw(self.width, self.height, bgra).expect("screenshot buffer");
        Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(buffer), 1)))
    }

    /// PNG of a sub-rectangle (or the whole image), in screenshot pixels.
    pub fn crop_png(&self, x: u32, y: u32, w: u32, h: u32) -> Result<Vec<u8>, String> {
        let full = image::RgbaImage::from_raw(self.width, self.height, self.rgba.as_ref().clone()).ok_or("bad screenshot buffer")?;
        let x = x.min(self.width.saturating_sub(1));
        let y = y.min(self.height.saturating_sub(1));
        let w = w.min(self.width - x).max(1);
        let h = h.min(self.height - y).max(1);
        let cropped = image::imageops::crop_imm(&full, x, y, w, h).to_image();
        encode_png(&cropped)
    }
}

pub fn encode_png(img: &image::RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img.clone())
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

pub type RegionResult = Option<Vec<u8>>;

pub struct RegionSelector {
    shot: Screenshot,
    image: Arc<RenderImage>,
    start: Option<Point<Pixels>>,
    current: Option<Point<Pixels>>,
    focus: FocusHandle,
    done: Option<async_channel::Sender<RegionResult>>,
}

impl RegionSelector {
    pub fn new(shot: Screenshot, done: async_channel::Sender<RegionResult>, cx: &mut Context<Self>) -> Self {
        let image = shot.render_image();
        Self { shot, image, start: None, current: None, focus: cx.focus_handle(), done: Some(done) }
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    fn finish(&mut self, result: RegionResult, window: &mut Window) {
        if let Some(done) = self.done.take() {
            let _ = done.try_send(result);
        }
        window.remove_window();
    }

    fn selection(&self) -> Option<Bounds<Pixels>> {
        let (a, b) = (self.start?, self.current?);
        let origin = point(a.x.min(b.x), a.y.min(b.y));
        let size = size((a.x - b.x).abs(), (a.y - b.y).abs());
        Some(Bounds { origin, size })
    }
}

impl Render for RegionSelector {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let shade = rgba(0x0000005c);
        let sel = self.selection();
        let mut layer = div().absolute().inset_0();
        match sel {
            Some(b) => {
                let (x, y, w, h) = (b.origin.x, b.origin.y, b.size.width, b.size.height);
                layer = layer
                    .child(div().absolute().left_0().top_0().w(viewport.width).h(y).bg(shade))
                    .child(div().absolute().left_0().top(y + h).w(viewport.width).bottom_0().bg(shade))
                    .child(div().absolute().left_0().top(y).w(x).h(h).bg(shade))
                    .child(div().absolute().left(x + w).top(y).right_0().h(h).bg(shade))
                    .child(div().absolute().left(x).top(y).w(w).h(h).border_1().border_color(white()))
                    .child(
                        div()
                            .absolute()
                            .left(x)
                            .top((y - px(22.)).max(px(0.)))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(rgba(0x000000b0))
                            .text_size(px(11.))
                            .text_color(white())
                            .child(format!("{} × {}", f32::from(w).round(), f32::from(h).round())),
                    );
            }
            None => {
                layer = layer.bg(shade).child(
                    div().absolute().top(px(24.)).left_0().right_0().flex().justify_center().child(
                        div()
                            .px(px(14.))
                            .py(px(8.))
                            .rounded(px(8.))
                            .bg(rgba(0x000000b0))
                            .text_size(px(12.))
                            .text_color(white())
                            .child("Drag to select the question · Esc cancels"),
                    ),
                );
            }
        }
        div()
            .id("region-selector")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .cursor(CursorStyle::Crosshair)
            .font_family(crate::theme::FONT)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, _| {
                if event.keystroke.key == "escape" {
                    this.finish(None, window);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.start = Some(event.position);
                    this.current = Some(event.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.start.is_some() && event.pressed_button == Some(MouseButton::Left) {
                    this.current = Some(event.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, _| {
                    this.current = Some(event.position);
                    let Some(b) = this.selection() else { return };
                    let scale = window.scale_factor();
                    let (x, y) = ((f32::from(b.origin.x) * scale) as u32, (f32::from(b.origin.y) * scale) as u32);
                    let (w, h) = ((f32::from(b.size.width) * scale) as u32, (f32::from(b.size.height) * scale) as u32);
                    if w < 4 || h < 4 {
                        this.start = None;
                        this.current = None;
                        return;
                    }
                    let png = this.shot.crop_png(x, y, w, h).ok();
                    this.finish(png, window);
                }),
            )
            .child(img(ImageSource::Render(self.image.clone())).absolute().inset_0().size_full())
            .child(layer)
            .when(false, |d| d)
    }
}

/// Opens the selector over the whole primary display and resolves with the PNG of the
/// selected region, or `None` when cancelled.
pub fn open(shot: Screenshot, cancel: tokio_util::sync::CancellationToken, cx: &mut App) -> async_channel::Receiver<RegionResult> {
    let (tx, rx) = async_channel::bounded(1);
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(shot.width as f32), px(shot.height as f32)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let result = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| RegionSelector::new(shot, tx.clone(), cx));
        let focus = view.read(cx).focus_handle();
        window.focus(&focus, cx);
        view
    });
    if let Ok(handle) = result {
        cx.spawn(async move |cx| {
            cancel.cancelled().await;
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }).detach();
    } else {
        let _ = tx.try_send(None);
    }
    rx
}
