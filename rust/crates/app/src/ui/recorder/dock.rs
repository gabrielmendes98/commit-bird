//! The dock controls the existing meeting. It owns no audio device or recorder.
mod position;
mod view;

use super::*;
use crate::ui::probe;
use commit_bird_core::{AudioSource, CaptureDevice};
use position::Anchor;

pub(super) struct Dock {
    store: Entity<Store>,
    mic: Entity<home::Waveform>,
    system: Entity<home::Waveform>,
    focus: FocusHandle,
    position_file: PathBuf,
    anchor: Anchor,
    drag: Option<Point<Pixels>>,
    pub(super) expanded: bool,
}

pub(super) fn sync(store: Entity<Store>, cx: &mut App) {
    let s = store.read(cx);
    let path = s
        .services
        .as_ref()
        .filter(|_| allowed(s))
        .map(|v| v.data_dir.join("voice-dock.json"));
    if let Some((handle, _, dock)) = &cx.global::<Windows>().dock {
        if Some(&dock.read(cx).position_file) == path.as_ref() {
            return;
        }
        let handle = *handle;
        cx.global_mut::<Windows>().dock = None;
        let _ = handle.update(cx, |_, w, _| w.remove_window());
    }
    let Some(path) = path else { return };
    let anchor = Anchor::load(&path);
    let (x, y, width, height) = anchor.bounds(1., false, false);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(x as f32), px(y as f32)),
            size(px(width as f32), px(height as f32)),
        ))),
        titlebar: None,
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        show: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let Ok((handle, view)) = gpui_kit::open_window(options, cx, |w, cx| {
        cx.new(|cx| Dock::new(store.clone(), path, anchor, w, cx))
    }) else {
        return;
    };
    let prepared = handle.update(cx, |_, w, cx| {
        let hwnd = win::hwnd_of(w)?;
        if store.read(cx).state.screen_share_protection {
            commit_bird_platform::window::set_exclude_from_capture(hwnd, true).ok()?;
        }
        win::make_popup(hwnd);
        let _ = commit_bird_platform::window::set_tool_window(hwnd, true);
        gpui_kit::base::Root::update(w, cx, |root, _, cx| {
            root.style().background = Some(transparent_black().into());
            cx.notify();
        });
        Some((hwnd, win::desktop_scale(w)))
    });
    if let Ok(Some((hwnd, scale))) = prepared {
        let (x, y, width, height) =
            anchor.bounds(scale, false, store.read(cx).state.session_open());
        win::set_client_bounds(hwnd, x, y, width, height, true);
        let _ = handle.update(cx, |_, w, cx| w.bounds_changed(cx));
        cx.global_mut::<Windows>().dock = Some((handle, hwnd, view));
        win::show_no_activate(hwnd, true);
    } else {
        let _ = handle.update(cx, |_, w, _| w.remove_window());
    }
}

impl Dock {
    fn new(
        store: Entity<Store>,
        position_file: PathBuf,
        anchor: Anchor,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(&store, w, |this, _, w, cx| {
            this.layout(w, cx);
            cx.notify();
        })
        .detach();
        cx.observe_window_activation(w, |this, w, cx| {
            if !w.is_window_active() {
                this.release(w, cx);
                this.set_expanded(false, w, cx);
            }
        })
        .detach();
        // Re-evaluate the nearest display on wake/unplug, even on an idle desktop.
        cx.spawn_in(w, async move |weak, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if weak
                    .update_in(cx, |this, w, cx| {
                        this.layout(w, cx);
                        if this.expanded && this.store.read(cx).state.session_open() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            anchor,
            position_file,
            expanded: false,
            drag: None,
            focus: cx.focus_handle(),
            mic: cx.new(|_| home::Waveform::input(store.clone(), CaptureDevice::Microphone)),
            system: cx.new(|_| home::Waveform::input(store.clone(), CaptureDevice::System)),
            store,
        }
    }

    fn layout(&self, w: &mut Window, cx: &mut App) {
        let Some(hwnd) = win::hwnd_of(w) else { return };
        if self.drag.is_some() {
            return;
        }
        let target = self.anchor.bounds(
            win::desktop_scale(w),
            self.expanded,
            self.store.read(cx).state.session_open(),
        );
        if target != win::client_rect(hwnd) {
            let (x, y, width, height) = target;
            // SetWindowPos delivers WM_SIZE synchronously while GPUI is still
            // updating this window. Refresh both viewport and hit targets here.
            win::set_client_bounds(hwnd, x, y, width, height, true);
            w.bounds_changed(cx);
            #[cfg(target_os = "macos")]
            win::request_display(w);
        }
    }

    fn set_expanded(&mut self, expanded: bool, w: &mut Window, cx: &mut Context<Self>) {
        if expanded == self.expanded {
            return;
        }
        self.expanded = expanded;
        self.layout(w, cx);
        if expanded {
            w.focus(&self.focus, cx);
            // GPUI activation on Windows restores the original placement,
            // undoing the expansion. Only foreground an explicit menu click.
            if let Some(hwnd) = win::hwnd_of(w)
                && win::foreground() != hwnd
            {
                win::show_and_focus(hwnd);
            }
        }
        cx.notify();
    }

    fn release(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.drag.take().is_some()
            && let Some(hwnd) = win::hwnd_of(w)
        {
            self.anchor = Anchor::release(hwnd, &self.position_file);
            self.layout(w, cx);
        }
    }

    // A fast drag can leave the grip before the window catches up. Watch the
    // whole window and cancel on a lost button or activation change.
    fn drag_listeners(view: Entity<Self>) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                let moved = view.clone();
                w.on_mouse_event(move |event: &MouseMoveEvent, phase, w, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let Some(grab) = moved.read(cx).drag else {
                        return;
                    };
                    if event.pressed_button != Some(MouseButton::Left) {
                        moved.update(cx, |this, cx| this.release(w, cx));
                        return;
                    }
                    let Some(hwnd) = win::hwnd_of(w) else { return };
                    let (x, y, _, _) = win::client_rect(hwnd);
                    let scale = win::desktop_scale(w);
                    win::move_client(
                        hwnd,
                        x + (f32::from(event.position.x - grab.x) * scale).round() as i32,
                        y + (f32::from(event.position.y - grab.y) * scale).round() as i32,
                    );
                });
                w.on_mouse_event(move |event: &MouseUpEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture
                        && event.button == MouseButton::Left
                        && view.read(cx).drag.is_some()
                    {
                        view.update(cx, |this, cx| this.release(w, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}
