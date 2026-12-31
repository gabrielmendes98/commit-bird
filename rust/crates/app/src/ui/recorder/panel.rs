use super::*;

struct Panel {
    store: Entity<Store>,
    prompt: Prompt,
}

pub(super) fn open(prompt: Prompt, store: Entity<Store>, cx: &mut App) {
    let (x, y) = win::cursor_position();
    let area = win::work_area_at(x, y);
    let dims = size(px(364.), px(180.));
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
                prompt,
            }
        })
    });
    if let Ok((handle, _)) = opened
        && let Some(hwnd) = place(handle, true, area, &store, cx)
    {
        cx.global_mut::<Windows>().card = Some((handle, hwnd, prompt));
        win::show_no_activate(hwnd, true);
        return;
    }
    cx.global_mut::<Windows>().failed = Some(prompt);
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
        let prompt = self.prompt;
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
                        kit::icon_button("rec-settings", icons::SETTINGS, "Meeting settings")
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
                                Store::dispatch(&store, Action::DismissDetected(prompt), cx);
                                settings(Section::Transcription, cx)
                            }
                        }),
                    ),
            )
    }
}
