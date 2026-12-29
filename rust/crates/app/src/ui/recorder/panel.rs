use super::*;
use commit_bird_core::{AudioSource, CaptureDevice};

struct Panel {
    store: Entity<Store>,
    kind: Card,
    mic: Entity<home::Waveform>,
    system: Entity<home::Waveform>,
}

pub(super) fn open(kind: Card, store: Entity<Store>, cx: &mut App) {
    let (x, y) = win::cursor_position();
    let area = win::work_area_at(x, y);
    let dims = if kind == Card::Edge {
        size(px(68.), px(202.))
    } else {
        size(px(364.), px(180.))
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(x as f32), px(y as f32)),
            dims,
        ))),
        titlebar: None,
        kind: WindowKind::PopUp,
        focus: false,
        show: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let opened = gpui_kit::open_window(options, cx, |_, cx| {
        cx.new(|cx: &mut Context<Panel>| {
            cx.observe(&store, |_, _, cx| cx.notify()).detach();
            Panel {
                store: store.clone(),
                kind,
                mic: cx.new(|_| home::Waveform::input(store.clone(), CaptureDevice::Microphone)),
                system: cx.new(|_| home::Waveform::input(store.clone(), CaptureDevice::System)),
            }
        })
    });
    if let Ok((handle, _)) = opened {
        if let Some(hwnd) = place(handle, Some(kind), area, &store, cx) {
            cx.global_mut::<Windows>().card = Some((handle, hwnd, kind));
            win::show_no_activate(hwnd, true);
            return;
        }
    }
    match kind {
        Card::Invite(p) => cx.global_mut::<Windows>().failed = Some(p),
        Card::Edge => expand(cx),
    }
}
impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::probe::clear_recorder(true);
        let store = self.store.read(cx);
        let s = &store.state;
        if !allowed(store) {
            return surface();
        }
        let audio = s.audio_source();
        match self.kind {
            Card::Edge => {
                let id = store.checkpoint.as_ref().map(|c| c.id.clone());
                let store = self.store.clone();
                surface()
                    .items_center()
                    .justify_center()
                    .child(
                        kit::icon_button("expand-desk", icons::WINDOW_RESTORE, "Expand recorder")
                            .probe("card:recExpand")
                            .on_click(|_, _, cx| cx.defer(expand)),
                    )
                    .child(mark())
                    .when(audio != AudioSource::System, |el| {
                        el.child(div().w(px(42.)).h(px(18.)).child(self.mic.clone()))
                    })
                    .when(audio != AudioSource::Microphone, |el| {
                        el.child(div().w(px(42.)).h(px(18.)).child(self.system.clone()))
                    })
                    .child(
                        kit::small(if s.listening { "Live" } else { "Paused" })
                            .text_color(t::brand()),
                    )
                    .child(
                        kit::icon_button("edge-stop", icons::STOP, "Stop listening")
                            .probe("card:recEdgeStop")
                            .disabled(s.busy)
                            .on_click(move |_, _, cx| {
                                if store
                                    .read(cx)
                                    .checkpoint
                                    .as_ref()
                                    .is_some_and(|c| Some(&c.id) == id.as_ref())
                                {
                                    Store::dispatch(&store, Action::EndSession, cx)
                                }
                            }),
                    )
            }
            Card::Invite(prompt) => {
                if s.call_prompt() != Some(prompt) {
                    return surface();
                }
                let store = self.store.clone();
                let ready = s.transcription_ready();
                let testing = cx
                    .global::<AppWindows>()
                    .workspace
                    .as_ref()
                    .is_some_and(|(_, v, _)| v.read(cx).audio.testing());
                surface()
                    .p(px(16.))
                    .justify_center()
                    .child(
                        row()
                            .child(mark())
                            .child(
                                div()
                                    .flex_1()
                                    .type_heading()
                                    .child(format!("Possible call in {}", prompt.client.label())),
                            )
                            .child(
                                kit::icon_button(
                                    "rec-settings",
                                    icons::SETTINGS,
                                    "Meeting settings",
                                )
                                .on_click(|_, _, cx| settings(Section::Meeting, cx)),
                            ),
                    )
                    .child(
                        kit::small(format!(
                            "{}  ·  {}",
                            home::audio_label(audio),
                            s.workbench.listening_destination().name
                        ))
                        .cut(),
                    )
                    .child(kit::help(if testing {
                        "Finish your sound check first."
                    } else if ready {
                        "Let everyone know before you start."
                    } else {
                        "Choose a transcription service to get started."
                    }))
                    .child(
                        row()
                            .justify_end()
                            .child(
                                kit::button("rec-no", "Not now")
                                    .quiet()
                                    .probe("card:recDismiss")
                                    .on_click(dispatch(&store, Action::DismissDetected(prompt))),
                            )
                            .child(
                                kit::button(
                                    "rec-yes",
                                    if ready {
                                        "Start listening"
                                    } else {
                                        "Set up transcription"
                                    },
                                )
                                .primary()
                                .icon(icons::AUDIO)
                                .disabled(testing)
                                .probe("card:recStart")
                                .on_click(move |_, _, cx| {
                                    if ready {
                                        Store::dispatch(&store, Action::StartDetected(prompt), cx)
                                    } else if store.read(cx).state.call_prompt() == Some(prompt) {
                                        Store::dispatch(
                                            &store,
                                            Action::DismissDetected(prompt),
                                            cx,
                                        );
                                        settings(Section::Transcription, cx)
                                    }
                                }),
                            ),
                    )
            }
        }
    }
}
