use super::super::tools::{CATCH_UP, LANGUAGES};
use super::*;
use crate::ui::{markdown, probe};

fn action(cx: &Context<Desk>, id: &'static str, label: &str, cmd: Cmd) -> kit::Button {
    kit::button(id, label.to_owned())
        .quiet()
        .probe(format!("desk:{id}"))
        .on_click(Desk::click(cx, cmd))
}
fn frame() -> Div {
    column().bg(t::card()).rounded(t::RADIUS_8).p(px(10.))
}
fn empty(title: &str, detail: &str) -> Div {
    column()
        .items_center()
        .text_center()
        .py(px(25.))
        .child(mark())
        .child(kit::section_title(title.to_owned()))
        .child(kit::help(detail.to_owned()))
}
fn formatted(text: &str, key: &str) -> Div {
    markdown::render_at(text, 14., t::text().into(), key, &|s| {
        Box::new(move |_, _, cx| crate::clipboard::copy(s.clone(), cx))
    })
}
impl Desk {
    fn bar(&self, cx: &Context<Self>) -> Div {
        let live = self.saved.is_none();
        row()
            .child(mark())
            .child(action(cx, "recHistory", "All notes", Cmd::History).icon(icons::BACK))
            .child(div().flex_1())
            .child(
                kit::icon_button("rec-more", icons::MORE, "More actions")
                    .probe("desk:recMore")
                    .on_click(Self::click(cx, Cmd::Menu(Menu::More))),
            )
            .child(
                action(cx, "recShare", "Share", Cmd::Menu(Menu::Share))
                    .on(self.menu == Some(Menu::Share)),
            )
            .when(live, |r| {
                r.child(
                    kit::icon_button("rec-compact", icons::WINDOW_MIN, "Compact controls")
                        .probe("desk:recCompact")
                        .on_click(Self::click(cx, Cmd::Compact)),
                )
            })
    }
    fn menu_view(&self, menu: Menu, cx: &Context<Self>) -> Div {
        let live = self.saved.is_none();
        let empty = self.source(self.store.read(cx)).trim().is_empty();
        match menu {
            Menu::File => frame()
                .when(live, |el| {
                    el.child(
                        kit::text_field(&self.title)
                            .probe("desk:recTitle")
                            .label("Meeting title"),
                    )
                })
                .child(
                    kit::text_field(&self.folder)
                        .probe("desk:recFolder")
                        .label("Local folder"),
                )
                .child(
                    row()
                        .child(kit::help("Search Saved meetings for folder:Name.").flex_1())
                        .child(action(cx, "recFileDone", "Done", Cmd::Save).primary()),
                ),
            Menu::More => frame()
                .child(
                    row()
                        .child(action(
                            cx,
                            "recAudio",
                            "Audio settings",
                            Cmd::Settings(Section::Meeting),
                        ))
                        .child(action(
                            cx,
                            "recAI",
                            "Assistant settings",
                            Cmd::Settings(Section::Agent),
                        )),
                )
                .child(
                    row()
                        .child(action(
                            cx,
                            "recManage",
                            if live {
                                "Open full meeting"
                            } else {
                                "Manage saved meeting"
                            },
                            Cmd::Full,
                        ))
                        .child(action(
                            cx,
                            "recReport",
                            "Copy diagnostics",
                            Cmd::Copy(CopyKind::Diagnostic),
                        )),
                )
                .child(kit::help(if live {
                    "Diagnostics include app version, platform and capture status."
                } else {
                    "Rename or delete in the full meeting. Diagnostics omit content."
                })),
            Menu::Share => frame()
                .child(
                    row()
                        .child(
                            action(
                                cx,
                                "recCopySummary",
                                "Copy summary",
                                Cmd::Copy(CopyKind::Summary),
                            )
                            .disabled(
                                self.saved
                                    .as_ref()
                                    .is_none_or(|m| m.notes.trim().is_empty()),
                            ),
                        )
                        .child(
                            action(
                                cx,
                                "recMarkdown",
                                "Copy Markdown",
                                Cmd::Copy(CopyKind::Markdown),
                            )
                            .disabled(empty && live),
                        ),
                )
                .child(
                    row()
                        .child(
                            action(
                                cx,
                                "recRef",
                                "Copy local link",
                                Cmd::Copy(CopyKind::Reference),
                            )
                            .disabled(live),
                        )
                        .child(kit::help("Paste in Saved meetings on this profile.").flex_1()),
                )
                .child(kit::help(
                    "Markdown includes the transcript. My thoughts stay private.",
                )),
            Menu::Language => {
                // On a short display only the top of the language list fits.
                // Stopping the send must never require scrolling past it.
                let mut p = frame()
                    .when(!self.assistant.lang.is_empty(), |menu| {
                        menu.child(action(cx, "recOff", "Turn translation off", Cmd::Translate("")))
                    })
                    .child(kit::help(
                        "Send confirmed speech to your assistant for live translation. The original stays unchanged.",
                    ));
                for group in LANGUAGES.chunks(3) {
                    let mut r = row();
                    for &lang in group {
                        r = r.child(
                            action(cx, lang, lang, Cmd::Translate(lang))
                                .on(self.assistant.lang == lang),
                        );
                    }
                    p = p.child(r);
                }
                p
            }
            Menu::Search => row()
                .child(
                    div()
                        .flex_1()
                        .child(kit::search_field(&self.search).probe("desk:recQuery")),
                )
                .child(action(
                    cx,
                    "recClear",
                    "Back to live",
                    Cmd::Menu(Menu::Search),
                )),
        }
    }
    fn tabs(&self, cx: &Context<Self>) -> Div {
        let mut bar = row();
        for (tab, id, label) in [
            (Tab::Thoughts, "recThoughts", "My thoughts"),
            (Tab::Transcript, "recTranscript", "Transcript"),
            (Tab::Summary, "recSummary", "Summary"),
        ] {
            bar = bar.child(action(cx, id, label, Cmd::Tab(tab)).on(self.tab == tab));
        }
        bar
    }
    fn transcript(&mut self, cx: &Context<Self>) -> Div {
        let s = self.store.read(cx);
        let source = self.source(s);
        let search = self.menu == Some(Menu::Search);
        let query = if search {
            fields::input_value(&self.search, cx).trim().to_lowercase()
        } else {
            String::new()
        };
        let a = &self.assistant;
        let tail = source.len() + a.translated.len();
        let empty_source = source.trim().is_empty();
        let mut list = column().pr(px(10.)).pb(px(8.));
        if empty_source {
            list = list.child(empty(
                if self.saved.is_none() {
                    "Waiting for speech"
                } else {
                    "No speech saved"
                },
                "Confirmed words appear here as they arrive.",
            ));
        } else if !query.is_empty() {
            let hits = source
                .lines()
                .filter(|l| l.to_lowercase().contains(&query))
                .collect::<Vec<_>>();
            list = list.child(kit::help(format!("{} matching passages", hits.len())));
            for hit in hits {
                list = list.child(frame().child(hit.to_owned()));
            }
        } else {
            let turns = s
                .checkpoint
                .as_ref()
                .filter(|c| c.id == self.id)
                .map(|c| &c.review.turns);
            if let Some(turns) = turns.filter(|t| !t.is_empty()) {
                for t in turns {
                    list = list.child(
                        row()
                            .items_start()
                            .child(kit::small(t.timestamp()).text_color(t::help()))
                            .child(div().flex_1().min_w_0().child(t.text.clone())),
                    );
                }
            } else {
                list = list.child(source.to_owned());
            }
            if !a.lang.is_empty() {
                list = list.child(
                    frame()
                        .child(
                            kit::small(format!(
                                "{}  ·  {}",
                                a.lang,
                                if a.translating {
                                    "Translating…"
                                } else {
                                    "Translation"
                                }
                            ))
                            .text_color(t::brand()),
                        )
                        .child(a.translated.clone()),
                );
            }
        }
        if !search
            && self.tail != tail
            && (self.tail == 0
                || f32::from(self.scroll.max_offset().y + self.scroll.offset().y) < 36.)
        {
            self.scroll.scroll_to_bottom();
        }
        self.tail = tail;
        div()
            .flex_1()
            .min_h_0()
            .child(kit::scroll_area("rec-speech", &self.scroll, list))
    }
    fn summary(&self, cx: &Context<Self>) -> Div {
        let s = self.store.read(cx);
        let body = if let Some(m) = &self.saved {
            if !m.notes.trim().is_empty() {
                column()
                    .child(formatted(&m.notes, "rec-summary"))
                    .child(action(cx, "recReview", "Open full recap", Cmd::Full))
            } else if s.pending_auto_notes.contains(&self.id) {
                empty(
                    "Writing your summary…",
                    "Your transcript is saved on this device.",
                )
            } else if m.transcript.trim().is_empty() {
                empty(
                    "No speech to summarize",
                    "Your private notes are saved on this device.",
                )
            } else {
                empty(
                    if s.failed_notes.contains(&self.id) {
                        "Summary unavailable"
                    } else {
                        "No summary yet"
                    },
                    "Your transcript is saved. Check the assistant in Settings if needed.",
                )
                .child(
                    action(cx, "recRetry", "Generate summary", Cmd::Retry)
                        .disabled(s.state.busy)
                        .primary(),
                )
            }
        } else {
            empty(
                "No summary yet",
                "After you stop, your assistant will summarize the transcript. My thoughts stay private.",
            )
        };
        div()
            .flex_1()
            .min_h_0()
            .child(kit::scroll_area("rec-recap", &self.scroll, body))
    }
    fn footer(&self, cx: &Context<Self>) -> Div {
        let s = self.store.read(cx);
        let live = self.saved.is_none();
        let mut bar = column().flex_none().child(kit::divider());
        if live {
            bar = bar.child(
                row()
                    .child(
                        kit::help(if !s.state.listening && !self.error.is_empty() {
                            "Resolve the unsaved edit to finish."
                        } else {
                            s.state.capture_health().notice().unwrap_or("Let everyone know you’re listening.")
                        })
                        .flex_1(),
                    )
                    .child(
                        action(
                            cx,
                            "recEnd",
                            if s.state.listening_status.save == crate::listening::Save::Failed {
                                "Retry save"
                            } else {
                                "Stop listening"
                            },
                            Cmd::End,
                        )
                        .icon(icons::STOP)
                        .disabled(s.state.busy)
                        .danger(),
                    ),
            );
        }
        let typed = fields::input_value(&self.question, cx);
        let disabled = self.source(s).trim().is_empty() || s.state.busy || self.assistant.asking;
        if !self.assistant.problem.is_empty() && self.menu.is_none() {
            bar =
                bar.child(kit::small(self.assistant.problem.clone()).text_color(t::yellow_text()));
        }
        if !self.assistant.answer.is_empty() && self.menu.is_none() {
            bar = bar.child(
                frame()
                    .max_h(px(142.))
                    .child(
                        row().child(kit::section_title("Assistant").flex_1()).child(
                            kit::icon_button("rec-clear-answer", icons::CLOSE, "Dismiss answer")
                                .on_click(Self::click(cx, Cmd::ClearAnswer)),
                        ),
                    )
                    .child(
                        div()
                            .id("rec-answer")
                            .overflow_y_scroll()
                            .min_h_0()
                            .child(formatted(&self.assistant.answer, "rec-answer-text")),
                    ),
            );
        }
        bar.child(
            row()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(kit::text_field(&self.question).probe("desk:recQuestion")),
                )
                .child(
                    kit::icon_button("rec-ask", icons::SEND, "Ask your assistant")
                        .probe("desk:recAsk")
                        .working(self.assistant.asking)
                        .disabled(disabled || typed.trim().is_empty())
                        .on_click(Self::click(cx, Cmd::Ask(""))),
                ),
        )
        .child(
            row()
                .child(action(cx, "recCatch", CATCH_UP, Cmd::Ask(CATCH_UP)).disabled(disabled))
                .when(typed.starts_with('/'), |r| {
                    r.child(
                        action(cx, "recActions", "/actions", Cmd::Ask("/actions"))
                            .disabled(disabled),
                    )
                    .child(
                        action(cx, "recDecisions", "/decisions", Cmd::Ask("/decisions"))
                            .disabled(disabled),
                    )
                }),
        )
    }
}
impl Render for Desk {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        probe::clear_recorder(false);
        let s = self.store.read(cx);
        if !self.valid(s) {
            return surface();
        }
        let live = self.saved.is_none();
        let health = if live { s.state.capture_health() } else { crate::listening::Health::Saved };
        let status = health.label();
        let clock = s.state.clock().filter(|_| live).unwrap_or_default();
        let heading = self.heading();
        let folder = if self.prior.folder.is_empty() {
            "Add to folder"
        } else {
            &self.prior.folder
        };
        let date = commit_bird_core::history::medium_date_time(self.started);
        let tight = f32::from(w.viewport_size().height) < 680.;
        let mut page = surface()
            .p(px(if tight { 10. } else { 16. }))
            .gap(px(if tight { 4. } else { 8. }))
            .child(self.bar(cx))
            .child(
                row()
                    .child(
                        div()
                            .type_heading()
                            .flex_1()
                            .min_w_0()
                            .text_color(t::strong())
                            .cut()
                            .child(heading),
                    )
                    .when(live, |r| {
                        r.child(action(cx, "recRename", "Edit", Cmd::Menu(Menu::File)))
                    }),
            )
            .child(
                row()
                    .child(kit::small(date).text_color(t::help()).flex_1().cut())
                    .when(live && self.tab != Tab::Transcript, |r| {
                        r.child(kit::small(format!("{status}  {clock}")).text_color(health.color()))
                    })
                    .child(action(
                        cx,
                        "recFile",
                        &folder.chars().take(20).collect::<String>(),
                        Cmd::Menu(Menu::File),
                    )),
            )
            .child(self.tabs(cx));
        if self.tab == Tab::Transcript {
            let empty = self.source(s).trim().is_empty();
            page = page.child(
                row()
                    .bg(t::card())
                    .rounded(t::RADIUS_8)
                    .px(px(8.))
                    .child(
                        kit::small(format!("{status}  {clock}"))
                            .text_color(health.color())
                            .flex_1(),
                    )
                    .child(
                        kit::icon_button("rec-find", icons::SEARCH, "Search transcript")
                            .probe("desk:recFind")
                            .disabled(empty)
                            .on_click(Self::click(cx, Cmd::Menu(Menu::Search))),
                    )
                    .when(live, |r| {
                        r.child(action(
                            cx,
                            "recLang",
                            if self.assistant.lang.is_empty() {
                                "Translate"
                            } else {
                                self.assistant.lang
                            },
                            Cmd::Menu(Menu::Language),
                        ))
                    })
                    .child(
                        kit::icon_button("rec-copy", icons::COPY, "Copy original transcript")
                            .probe("desk:recCopy")
                            .disabled(empty)
                            .on_click(Self::click(cx, Cmd::Copy(CopyKind::Transcript))),
                    ),
            );
        }
        if let Some(menu) = self.menu {
            page = page.child(
                div()
                    .id(if menu == Menu::Language { "rec-languages" } else { "rec-menu" })
                    .max_h(px(if tight { 150. } else { 220. }))
                    .overflow_y_scroll()
                    .child(self.menu_view(menu, cx)),
            );
        }
        if !self.message.is_empty() && self.menu.is_none() {
            page = page.child(kit::small(self.message.clone()).text_color(t::green_text()));
        }
        if !self.error.is_empty() {
            page = page.child(
                row()
                    .child(kit::help(self.error.clone()).flex_1())
                    .child(action(
                        cx,
                        "recDiscard",
                        if self.confirm_discard {
                            "Discard draft?"
                        } else {
                            "Discard"
                        },
                        Cmd::Discard,
                    ))
                    .child(action(cx, "recSave", "Retry save", Cmd::Save)),
            );
        }
        if live && !s.state.listen_problem.is_empty() {
            page = page.child(
                row()
                    .child(kit::help(s.state.listen_problem.clone()).flex_1())
                    .when(s.state.listening_status.openai_quota(&s.state), |r| {
                        r.child(crate::listening::billing_button())
                    })
                    .when(!s.state.listening_status.openai_quota(&s.state), |r| {
                        r.child(action(cx, "recFix", "Open meeting", Cmd::Full))
                    }),
            );
        }
        let body = match self.tab {
            Tab::Transcript => self.transcript(cx),
            Tab::Thoughts => column()
                .flex_1()
                .child(
                    div()
                        .id("rec-private-body")
                        .flex_1()
                        .overflow_y_scroll()
                        .child(
                            kit::text_area(
                                &self.thoughts,
                                (f32::from(w.viewport_size().height) - 420.).max(110.),
                            )
                            .probe("desk:recPrivate"),
                        ),
                )
                .child(kit::small(if !self.error.is_empty() {
                    "Not saved"
                } else if self.dirty {
                    "Saving…"
                } else {
                    "Private · Saved on this device"
                })),
            Tab::Summary => self.summary(cx),
        };
        page.child(body).child(self.footer(cx))
    }
}
