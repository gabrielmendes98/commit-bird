use super::tools::{Assistant, Job};
use super::*;
use commit_bird_core::{history::Meeting, review::Review};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Thoughts,
    Transcript,
    Summary,
}
#[derive(Clone, Copy, PartialEq)]
enum Menu {
    File,
    Share,
    More,
    Language,
    Search,
}
#[derive(Clone, Copy)]
enum Cmd {
    Tab(Tab),
    Menu(Menu),
    Copy(CopyKind),
    History,
    Full,
    Settings(Section),
    Compact,
    End,
    Ask(&'static str),
    Translate(&'static str),
    Retry,
    Save,
    ClearAnswer,
    Discard,
}
#[derive(Clone, Copy)]
enum CopyKind {
    Transcript,
    Summary,
    Reference,
    Markdown,
    Diagnostic,
}
pub(super) struct Desk {
    store: Entity<Store>,
    root: PathBuf,
    pub(super) id: String,
    started: i64,
    saved: Option<Meeting>,
    tab: Tab,
    menu: Option<Menu>,
    title: Entity<InputState>,
    folder: Entity<InputState>,
    thoughts: Entity<TextareaState>,
    prior: Review,
    dirty: bool,
    confirm_discard: bool,
    pending_save: Option<Task<()>>,
    search: Entity<InputState>,
    question: Entity<InputState>,
    scroll: ScrollHandle,
    assistant: Assistant,
    message: String,
    error: String,
    tail: usize,
}
impl Desk {
    pub(super) fn new(
        store: Entity<Store>,
        prior: Review,
        saved: Option<Meeting>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let service = store.read(cx).services.as_ref().unwrap();
        let root = service.data_dir.clone();
        let started = saved
            .as_ref()
            .map(|m| m.started_at)
            .or(service.session_started_ms)
            .unwrap_or_default();
        let id = prior.meeting.clone();
        let title = fields::new_input(
            &prior.draft_title,
            "Auto-title after the meeting",
            false,
            w,
            cx,
        );
        let folder = fields::new_input(&prior.folder, "Add to folder", false, w, cx);
        let thoughts = fields::new_textarea(&prior.private_notes, "Add a private thought…", w, cx);
        let search = fields::new_input("", "Search transcript", false, w, cx);
        let question = fields::new_input("", "Ask about this meeting or type /", false, w, cx);
        for e in [&title, &folder] {
            cx.subscribe(e, |v, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    v.edited(cx)
                }
            })
            .detach();
        }
        cx.subscribe(&thoughts, |v, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                v.edited(cx)
            }
        })
        .detach();
        for e in [&question, &search] {
            cx.subscribe(e, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify()
                }
            })
            .detach();
        }
        fields::on_enter(&question, w, cx, |v, w, cx| v.act(Cmd::Ask(""), w, cx)).detach();
        // The recorder has its own Metal display link. A page change in the
        // workspace can leave that link paused even after this view is dirty.
        // Wake the recorder for state changes, including async save and
        // translation replies, without repainting it continuously while idle.
        #[cfg(target_os = "macos")]
        cx.observe_in(&cx.entity(), w, |_, _, window, _| {
            if win::hwnd_of(window).is_some_and(win::visible) {
                window.refresh();
                win::request_display(window);
            }
        })
        .detach();
        cx.observe(&store, |v, _, cx| {
            v.refresh(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(&store, |v, _, event: &StoreEvent, cx| {
            if matches!(
                event,
                StoreEvent::HistoryChanged | StoreEvent::MeetingArchived(_)
            ) {
                v.refresh(cx);
                if v.saved.is_some() && v.valid(v.store.read(cx)) {
                    v.saved = v
                        .store
                        .read(cx)
                        .services
                        .as_ref()
                        .and_then(|svc| svc.history.get(&v.id).ok());
                    if v.saved.is_none() {
                        cx.defer(sync);
                    }
                    cx.notify();
                }
            }
        })
        .detach();
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if weak
                    .update(cx, |v, cx| {
                        if v.saved.is_none() {
                            v.tick(cx);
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
            store,
            id,
            root,
            started,
            prior,
            title,
            folder,
            thoughts,
            search,
            question,
            tab: if saved.is_some() {
                Tab::Summary
            } else {
                Tab::Transcript
            },
            menu: None,
            saved,
            dirty: false,
            confirm_discard: false,
            pending_save: None,
            scroll: ScrollHandle::new(),
            assistant: Assistant::default(),
            message: String::new(),
            error: String::new(),
            tail: 0,
        }
    }
    fn live(&self, s: &Store) -> bool {
        s.checkpoint.as_ref().is_some_and(|c| c.id == self.id)
    }
    pub(super) fn valid(&self, s: &Store) -> bool {
        allowed(s)
            && s.services
                .as_ref()
                .is_some_and(|svc| svc.data_dir == self.root)
            && (self.live(s)
                || self.saved.is_some()
                || matches!(&s.state.listening_status.save,crate::listening::Save::Saved(id) if id==&self.id))
    }
    fn source<'a>(&'a self, s: &'a Store) -> &'a str {
        self.saved
            .as_ref()
            .map_or_else(|| s.state.transcript.as_ref(), |m| m.transcript.as_str())
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        if !self.valid(s) {
            self.assistant = Default::default();
            return;
        }
        if !self.live(s) && self.saved.is_none() {
            self.saved = s
                .services
                .as_ref()
                .and_then(|svc| svc.history.get(&self.id).ok());
            self.menu = None;
            self.tab = Tab::Summary;
            self.assistant = Default::default();
            self.scroll.set_offset(point(px(0.), px(0.)));
            if self.dirty {
                self.flush(cx);
            }
        }
    }
    fn edited(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        self.confirm_discard = false;
        self.pending_save = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let _ = weak.update(cx, |v, cx| v.flush(cx));
        }));
        cx.notify();
    }
    pub(super) fn flush(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.dirty {
            return true;
        }
        if !self.valid(self.store.read(cx)) {
            return false;
        }
        let note = fields::textarea_value(&self.thoughts, cx);
        let title = fields::input_value(&self.title, cx);
        let folder = fields::input_value(&self.folder, cx);
        let result = self.store.update(cx, |s, cx| -> Result<Review, String> {
            let prior = s.review_record(&self.id)?;
            if prior.private_notes == note
                && prior.folder == folder.trim()
                && (prior.draft_title == title.trim()
                    || !self.live(s) && title.trim() == self.prior.draft_title)
            {
                return Ok(prior);
            }
            if prior.private_notes != self.prior.private_notes || prior.folder != self.prior.folder
            {
                return Err("Notes changed in Review. Copy your draft before reopening.".into());
            }
            let live = self.live(s);
            let next = s.change_review(
                &self.id,
                &prior,
                |r| {
                    r.file_note(if live { &title } else { "" }, &folder)?;
                    r.private(&note)
                },
                cx,
            )?;
            // An external stop (tray or shortcut) can win the debounce race.
            if !live && !title.trim().is_empty() && title.trim() != self.prior.draft_title {
                let h = &s.services.as_ref().unwrap().history;
                let m = h.get(&self.id)?;
                if m.has_timestamp_title() || m.title == self.prior.draft_title {
                    h.edit(&self.id, &title, &m.notes)?;
                }
            }
            Ok(next)
        });
        let success = result.is_ok();
        match result {
            Ok(next) => {
                self.dirty = false;
                self.error.clear();
                self.prior = next;
            }
            Err(e) => self.error = e,
        }
        cx.notify();
        success
    }
    fn tick(&mut self, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        if !self.valid(s) || !self.live(s) || s.state.busy {
            return;
        }
        if let Some(job) = self.assistant.next(self.source(s)) {
            self.submit(job, cx);
        }
    }
    fn submit(&mut self, job: Job, cx: &mut Context<Self>) {
        let task = self
            .store
            .update(cx, |s, _| self.assistant.start(job.clone(), s));
        if let Some((token, task)) = task {
            cx.spawn(async move |weak, cx| {
                let result = task.await.ok().and_then(Result::ok);
                let _ = weak.update(cx, |v, cx| {
                    let s = v.store.read(cx);
                    if !token.is_cancelled() && v.valid(s) {
                        let speech = v.source(s).to_owned();
                        v.assistant.finish(job, &speech, result);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }
    fn click(
        cx: &Context<Self>,
        cmd: Cmd,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static + use<> {
        let weak = cx.weak_entity();
        move |_, w, cx| {
            let _ = weak.update(cx, |v, cx| v.act(cmd, w, cx));
        }
    }
    /// The recorder and dock stop the same capture. Preserve the checkpoint
    /// when a private edit needs attention, even if Stop came from the dock.
    pub(super) fn end(&mut self, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        if !self.valid(s) || !self.live(s) || s.state.busy {
            return;
        }
        if self.flush(cx) {
            Store::dispatch(&self.store, Action::EndSession, cx);
        } else {
            if self.store.read(cx).state.listening {
                Store::dispatch(&self.store, Action::Pause, cx);
            }
            cx.defer(expand);
        }
    }

    fn act(&mut self, cmd: Cmd, w: &mut Window, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        if !self.valid(s) {
            return;
        }
        let live = self.live(s);
        self.message.clear();
        if !matches!(cmd, Cmd::Discard) {
            self.confirm_discard = false;
        }
        match cmd {
            Cmd::Tab(tab) => {
                self.tab = tab;
                self.menu = None;
                self.tail = 0;
                self.scroll.set_offset(point(px(0.), px(0.)));
                if tab == Tab::Transcript {
                    self.scroll.scroll_to_bottom();
                }
                if tab == Tab::Thoughts {
                    w.focus(&self.thoughts.focus_handle(cx), cx);
                }
            }
            Cmd::Menu(menu) => {
                self.menu = (self.menu != Some(menu)).then_some(menu);
                if menu == Menu::Search {
                    if self.menu.is_some() {
                        w.focus(&self.search.focus_handle(cx), cx);
                    } else {
                        self.scroll.scroll_to_bottom();
                    }
                }
            }
            Cmd::Discard if self.confirm_discard => {
                if let Ok(latest) = s.review_record(&self.id) {
                    self.pending_save = None;
                    self.title
                        .update(cx, |i, cx| i.set_value(latest.draft_title.clone(), w, cx));
                    self.folder
                        .update(cx, |i, cx| i.set_value(latest.folder.clone(), w, cx));
                    self.thoughts
                        .update(cx, |i, cx| i.set_value(latest.private_notes.clone(), w, cx));
                    self.prior = latest;
                    self.dirty = false;
                    self.confirm_discard = false;
                    self.error.clear();
                }
            }
            Cmd::Discard => self.confirm_discard = true,
            Cmd::Save => {
                if self.flush(cx) {
                    self.menu = None;
                }
            }
            Cmd::End => self.end(cx),
            Cmd::Compact if live => {
                if self.flush(cx) {
                    cx.defer(compact);
                }
            }
            Cmd::Settings(section) => {
                self.menu = None;
                settings(section, cx);
            }
            Cmd::History | Cmd::Full => {
                if !self.flush(cx) {
                    return;
                }
                windows::open_workspace(cx);
                let target = if matches!(cmd, Cmd::History) || !live {
                    Page::History
                } else {
                    Page::Meeting
                };
                if let Some((_, view, _)) = cx.global::<AppWindows>().workspace.clone() {
                    if view.read(cx).has_unsaved_edits(Some(target), cx) {
                        self.message = "Save unfinished edits in the workspace first.".into();
                    } else if !live && matches!(cmd, Cmd::Full) {
                        view.update(cx, |v, cx| v.open_meeting(&self.id, cx));
                    } else {
                        Store::dispatch(&self.store, Action::OpenPage(target), cx);
                    }
                }
            }
            Cmd::Retry if !live => {
                Store::dispatch(&self.store, Action::GenerateNotes(self.id.clone()), cx)
            }
            Cmd::Translate(lang) if live => {
                self.assistant.language(lang);
                self.menu = None;
                self.tick(cx);
            }
            Cmd::Ask(preset) => {
                let input = fields::input_value(&self.question, cx);
                let question = if preset.is_empty() {
                    input.trim()
                } else {
                    preset
                };
                if !s.state.busy
                    && !self.assistant.asking
                    && let Some(job) = Job::ask(question, self.source(s))
                {
                    self.submit(job, cx);
                    if self.assistant.asking && (preset.is_empty() || input.starts_with('/')) {
                        self.question.update(cx, |q, cx| q.set_value("", w, cx));
                    }
                }
            }
            Cmd::ClearAnswer => self.assistant.answer.clear(),
            Cmd::Copy(kind) => {
                let text = match kind {
                    CopyKind::Transcript => Some(self.source(s).to_owned()),
                    CopyKind::Summary => self.saved.as_ref().map(|m| m.notes.clone()),
                    CopyKind::Markdown if live => {
                        Some(format!("# {}\n\n{}", self.heading(), self.source(s)))
                    }
                    CopyKind::Markdown => s
                        .services
                        .as_ref()
                        .and_then(|svc| svc.history.markdown(&self.id).ok()),
                    CopyKind::Reference => self
                        .saved
                        .as_ref()
                        .map(|m| format!("commitbird:meeting/{}", m.id)),
                    CopyKind::Diagnostic => Some(format!(
                        "Commit Bird {} · {} · recorder · live={} · listening={} · input={} · speech={} · summary={}",
                        env!("CARGO_PKG_VERSION"),
                        std::env::consts::OS,
                        live,
                        s.state.listening,
                        home::audio_label(s.state.audio_source()),
                        !self.source(s).is_empty(),
                        self.saved.as_ref().is_some_and(|m| !m.notes.is_empty())
                    )),
                };
                if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
                    crate::clipboard::copy(text, cx);
                    self.message = if matches!(kind, CopyKind::Reference) {
                        "Copied. Paste into Saved meetings on this profile."
                    } else {
                        "Copied to clipboard"
                    }
                    .into();
                } else {
                    self.message = "Nothing to copy yet.".into();
                }
                self.menu = None;
            }
            _ => {}
        }
        cx.notify();
    }
    fn heading(&self) -> String {
        if let Some(m) = &self.saved {
            return m.title.clone();
        }
        if !self.prior.draft_title.is_empty() {
            return self.prior.draft_title.clone();
        }
        "New meeting".into()
    }
}
mod view;

impl Desk {
    pub(super) fn replay_field(
        &mut self,
        key: &str,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            "recPrivate" => {
                self.thoughts
                    .update(cx, |t, cx| t.set_value(text.to_owned(), w, cx));
                self.edited(cx);
            }
            "recQuery" => self
                .search
                .update(cx, |t, cx| t.set_value(text.to_owned(), w, cx)),
            "recQuestion" => self
                .question
                .update(cx, |t, cx| t.set_value(text.to_owned(), w, cx)),
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn snapshot(&self, cx: &App) -> serde_json::Value {
        let s = self.store.read(cx);
        let query = fields::input_value(&self.search, cx).to_lowercase();
        serde_json::json!({
            "tab":match self.tab{Tab::Transcript=>"transcript",Tab::Thoughts=>"thoughts",Tab::Summary=>"summary"},
            "languageMenu":self.menu==Some(Menu::Language),
            "saved":self.saved.is_some(),"dirty":self.dirty,"error":!self.error.is_empty(),
            "answered":!self.assistant.answer.is_empty(),"translated":!self.assistant.translated.is_empty(),
            "fixtureAnswer":commit_bird_platform::audio::synthetic_inputs().then_some(&self.assistant.answer),
            "fixtureTranslation":commit_bird_platform::audio::synthetic_inputs().then_some(&self.assistant.translated),
            "assistantFailed":!self.assistant.problem.is_empty(),
            "matches":self.source(s).lines().filter(|l|l.to_lowercase().contains(&query)).count(),
            "copied":self.message.starts_with("Copied"),"ready":self.saved.as_ref().is_some_and(|m|!m.notes.trim().is_empty())
        })
    }
}
