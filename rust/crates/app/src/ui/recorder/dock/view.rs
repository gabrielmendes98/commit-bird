use super::*;
use crate::model::AppState;

#[derive(Clone, Copy, PartialEq)]
enum Command {
    Source(AudioSource),
    Start,
    Setup,
    Pause,
    Resume,
    Stop,
    Recorder,
    History,
    Meeting,
    Settings,
}

// Use a start-only intent and bind every live control to the session it came
// from. Dispatching an unconditional toggle here could stop a new session.
fn blocked(s: &AppState, cx: &App) -> Option<&'static str> {
    if s.busy {
        Some("Please wait…")
    } else if s.workbench.room.active().is_some()
        || s.workbench.agent.active().is_some()
        || s.workbench.agent.sending
    {
        Some("Another meeting is active.")
    } else if cx
        .global::<AppWindows>()
        .workspace
        .as_ref()
        .is_some_and(|(_, v, _)| v.read(cx).audio.testing())
    {
        Some("Finish your sound check first.")
    } else {
        None
    }
}

impl Dock {
    fn click(
        &self,
        cmd: Command,
        cx: &Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<> {
        let weak = cx.weak_entity();
        let started = self.store.read(cx).state.session_started_at;
        move |_, w, cx| {
            let _ =
                weak.update(cx, |this, cx| {
                    let store = this.store.clone();
                    let s = store.read(cx);
                    let state = &s.state;
                    if !allowed(s) || state.session_started_at != started || this.drag.is_some() {
                        return;
                    }
                    let active = state.session_open();
                    let ready = state.transcription_ready();
                    let available = blocked(state, cx).is_none() && !s.listening();
                    match cmd {
                        Command::Source(source) if !active && available => {
                            Store::dispatch(&store, Action::SetMeetingAudio(source), cx);
                            return;
                        }
                        Command::Start if !active && ready && available => {
                            Store::dispatch(&store, Action::Capture, cx);
                            if !store.read(cx).state.busy && !store.read(cx).state.listening {
                                return;
                            }
                            after_start(cx);
                        }
                        Command::Setup if !active && !ready => settings(Section::Transcription, cx),
                        Command::Pause if state.listening && !state.busy => {
                            Store::dispatch(&store, Action::Pause, cx)
                        }
                        Command::Resume if active && !state.listening && available => {
                            if let Some(started) = started {
                                Store::dispatch(&store, Action::RetryListening(started), cx);
                            }
                        }
                        Command::Stop if active && !state.busy => {
                            if let Some((_, _, desk)) = cx.global::<Windows>().desk.clone()
                                && s.checkpoint
                                    .as_ref()
                                    .is_some_and(|c| c.id == desk.read(cx).id)
                            {
                                desk.update(cx, Desk::end);
                            } else {
                                Store::dispatch(&store, Action::EndSession, cx)
                            }
                        }
                        Command::Recorder if active => cx.defer(open_live),
                        Command::History | Command::Meeting => {
                            let page = if cmd == Command::History {
                                Page::History
                            } else {
                                Page::Meeting
                            };
                            windows::open_workspace(cx);
                            if !cx.global::<AppWindows>().workspace.as_ref().is_some_and(
                                |(_, v, _)| v.read(cx).has_unsaved_edits(Some(page), cx),
                            ) {
                                Store::dispatch(&store, Action::OpenPage(page), cx);
                            }
                        }
                        Command::Settings => settings(Section::Meeting, cx),
                        _ => return,
                    }
                    this.set_expanded(false, w, cx);
                });
        }
    }

    fn grip(&self, s: &AppState, cx: &Context<Self>) -> impl IntoElement {
        div()
            .id("voice-drag")
            .relative()
            .w_full()
            .h(px(14.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .cursor_move()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| this.drag = Some(event.position)),
            )
            .child(div().rounded_full().h(px(3.)).w(px(22.)).bg(if s.session_open() { s.capture_health().color() } else { t::border() }))
            .child(probe::probe("dock:grip"))
    }

    fn wave(entity: &Entity<home::Waveform>, name: &'static str) -> Div {
        div()
            .relative()
            .w(px(40.))
            .h(px(14.))
            .child(entity.clone())
            .child(probe::probe(name))
    }

    fn strip(&self, s: &AppState, cx: &Context<Self>) -> Div {
        let active = s.session_open();
        let audio = s.audio_source();
        let mut strip = column()
            .size_full()
            .items_center()
            .gap(px(3.))
            .child(self.grip(s, cx))
            .child(
                kit::icon_button("voice-menu", icons::MIC, if active { s.capture_label() } else { "Transcription controls" })
                    .size(36., 20.)
                    .on(true)
                    .probe("dock:mic")
                    .on_click(cx.listener(|this, _, w, cx| this.set_expanded(true, w, cx))),
            );
        if !active {
            return strip;
        }
        strip = strip.child(
            column()
                .gap(px(1.))
                .h(px(30.))
                .justify_center()
                .items_center()
                .when(s.listening && audio != AudioSource::System, |d| {
                    d.child(Self::wave(&self.mic, "dock:micWave"))
                })
                .when(s.listening && audio != AudioSource::Microphone, |d| {
                    d.child(Self::wave(&self.system, "dock:systemWave"))
                })
                .when(!s.listening, |d| {
                    d.child(
                        kit::small(s.capture_label()).text_color(s.capture_health().color()).cut(),
                    )
                }),
        );
        strip
            .child(
                kit::icon_button("voice-open", icons::WINDOW_RESTORE, "Open recorder")
                    .probe("dock:recExpand")
                    .on_click(self.click(Command::Recorder, cx)),
            )
            .child(
                kit::icon_button("voice-stop", icons::STOP, s.capture_health().end_label())
                    .danger()
                    .filled()
                    .disabled(s.busy)
                    .probe("dock:recEdgeStop")
                    .on_click(self.click(Command::Stop, cx)),
            )
    }

    fn menu(&self, s: &AppState, cx: &Context<Self>) -> Div {
        let active = s.session_open();
        let unavailable = blocked(s, cx);
        let ready = s.transcription_ready();
        let source = s.audio_source();
        let header = row()
            .child(mark())
            .child(
                div()
                    .flex_1()
                    .type_label()
                    .text_color(if active { s.capture_health().color() } else { t::strong() })
                    .cut()
                    .child(if active {
                        s.capture_label()
                    } else if !s.listen_problem.is_empty() {
                        "Check transcription"
                    } else {
                        "Transcription"
                    }),
            )
            .children(s.clock().map(kit::small))
            .child(
                kit::icon_button("voice-settings", icons::SETTINGS, "Meeting settings")
                    .size(28., 16.)
                    .probe("dock:settings")
                    .on_click(self.click(Command::Settings, cx)),
            )
            .child(
                kit::icon_button("voice-close", icons::CLOSE, "Collapse controls")
                    .size(28., 16.)
                    .probe("dock:collapse")
                    .on_click(cx.listener(|this, _, w, cx| this.set_expanded(false, w, cx))),
            );
        let mut body = column()
            .size_full()
            .px(px(14.))
            .pb(px(12.))
            .gap(px(8.))
            .child(self.grip(s, cx))
            .child(header)
            .child(
                kit::small(format!(
                    "{}  ·  {}",
                    s.workbench.listening_destination().name,
                    home::audio_label(source)
                ))
                .text_color(t::help())
                .cut(),
            );
        if active {
            let (label, icon, cmd) = if s.listening {
                ("Pause", icons::PAUSE, Command::Pause)
            } else {
                ("Resume", icons::PLAY, Command::Resume)
            };
            body = body
                .child(
                    row()
                        .justify_center()
                        .gap(px(24.))
                        .h(px(26.))
                        .when(s.listening && source != AudioSource::System, |d| {
                            d.child(
                                row()
                                    .child(kit::small("Mic"))
                                    .child(Self::wave(&self.mic, "dock:micWave")),
                            )
                        })
                        .when(s.listening && source != AudioSource::Microphone, |d| {
                            d.child(
                                row()
                                    .child(kit::small("System"))
                                    .child(Self::wave(&self.system, "dock:systemWave")),
                            )
                        })
                        .when(!s.listening, |d| {
                            d.child(kit::small(s.capture_health().notice().unwrap_or(s.capture_label())).text_color(s.capture_health().color()).cut())
                        }),
                )
                .child(
                    kit::button("voice-recorder", "Open recorder")
                        .icon(icons::WINDOW_RESTORE)
                        .full()
                        .primary()
                        .probe("dock:open")
                        .on_click(self.click(Command::Recorder, cx)),
                )
                .child(
                    row()
                        .justify_between()
                        .child(
                            kit::button("voice-pause", label)
                                .icon(icon)
                                .disabled(s.busy || (!s.listening && unavailable.is_some()))
                                .probe(if s.listening {
                                    "dock:pause"
                                } else {
                                    "dock:resume"
                                })
                                .on_click(self.click(cmd, cx)),
                        )
                        .child(
                            kit::button("voice-end", s.capture_health().end_label())
                                .quiet_danger()
                                .icon(icons::STOP)
                                .disabled(s.busy)
                                .probe("dock:stop")
                                .on_click(self.click(Command::Stop, cx)),
                        ),
                );
        } else {
            let mut inputs = row().justify_between().gap(px(3.));
            for (audio, label, id) in [
                (AudioSource::Microphone, "Mic", "microphone"),
                (AudioSource::System, "System", "system"),
                (AudioSource::Both, "Both", "both"),
            ] {
                inputs = inputs.child(
                    div().flex_1().child(
                        kit::button(id, label)
                            .quiet()
                            .on(audio == source)
                            .full()
                            .disabled(
                                unavailable.is_some()
                                    || (audio != AudioSource::System
                                        && !crate::readiness::mic_supported()),
                            )
                            .probe(format!("dock:{id}"))
                            .on_click(self.click(Command::Source(audio), cx)),
                    ),
                );
            }
            let (label, cmd) = if ready {
                ("Start listening", Command::Start)
            } else {
                ("Set up transcription", Command::Setup)
            };
            let issue = !s.listen_problem.is_empty() && unavailable.is_none();
            body = body
                .child(inputs)
                .child(
                    kit::button("voice-start", label)
                        .primary()
                        .full()
                        .icon(icons::AUDIO)
                        .disabled(unavailable.is_some())
                        .probe(if ready { "dock:start" } else { "dock:setup" })
                        .on_click(self.click(cmd, cx)),
                )
                .child(
                    row()
                        .justify_between()
                        .gap(px(3.))
                        .child(
                            kit::small(unavailable.unwrap_or(if issue {
                                "Start failed"
                            } else {
                                "Tell everyone first."
                            }))
                            .text_color(t::help())
                            .cut(),
                        )
                        .child(
                            kit::button(
                                "voice-history",
                                if issue {
                                    "View problem"
                                } else {
                                    "Saved meetings"
                                },
                            )
                            .quiet()
                            .probe("dock:history")
                            .on_click(self.click(
                                if issue {
                                    Command::Meeting
                                } else {
                                    Command::History
                                },
                                cx,
                            )),
                        ),
                );
        }
        body
    }
}

impl Render for Dock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        probe::clear_dock();
        let store = self.store.read(cx);
        let s = &store.state;
        // Native resize notifications can lag one frame behind the input.
        // Draw at the requested size even during the first frame of a transition.
        let (width, height) = Anchor::dimensions(self.expanded, s.session_open());
        div()
            .id("voice-dock")
            .flex_none()
            .w(px(width))
            .h(px(height))
            .track_focus(&self.focus)
            .when(allowed(store), |d| {
                d.font_family(t::FONT)
                    .type_body()
                    .text_color(t::text())
                    .rounded(px(if self.expanded { 16. } else { 22. }))
                    .bg(t::card())
                    .border_1()
                    .border_color(if s.session_open() { s.capture_health().color() } else { t::border() })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, w, cx| this.set_expanded(true, w, cx)),
                    )
                    .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                        if e.keystroke.key == "escape" {
                            this.set_expanded(false, w, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(if self.expanded {
                        self.menu(s, cx)
                    } else {
                        self.strip(s, cx)
                    })
                    .child(Self::drag_listeners(cx.entity()))
            })
    }
}
