//! Real terminals for the checks, the stills and the measurements. Only an automated run
//! (`trial grids <file>`) or a still (`--shot TERM` or `S41` with `COMMIT_BIRD_TRIAL`) can open them.
//!
//! The file is a JSON list, one object for each terminal, all fields optional: `shell` (an id),
//! `cwd`, `env`, `run` (lines that are typed), `letters` and `row` (the type size), `width` and
//! `height` in pixels, `select` ([row, column, row, column]), `compose` (text of an input
//! method that is not finished), `awake` (drawn as with the keyboard), `tab` (the tab of the
//! sample session it belongs to: the page shows it as the terminal of that tab).
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use commit_bird_term::{CellPoint, Event, service::Client as Session, Start};
use gpui_kit::*;
use serde_json::{Value, json};

use super::terminal::{TerminalEvent, TerminalView, answer_paste};
use crate::clipboard;
use crate::controller::Store;
use crate::ui::probe::probe;

#[derive(Default)]
struct Bench {
    grids: Vec<Opened>,
    /// The terminals of the sample tabs of a still.
    tabs: BTreeMap<String, Entity<TerminalView>>,
    /// What the views asked the page for.
    events: Vec<String>,
    meter: Option<Vec<Painted>>,
}

impl Global for Bench {}

struct Opened {
    view: Entity<TerminalView>,
    size: Option<(f32, f32)>,
    shown: bool,
    /// Started here, not a tab of the store.
    ours: bool,
}

struct Painted {
    view: EntityId,
    /// Microseconds since 1970, when the painting was done.
    at: u128,
    /// Time of the view alone: the picture, the layout of its rows and the painting.
    own: Duration,
    /// From the begin of its render to the end of its painting, with all the window did between.
    whole: Duration,
    /// The row with the cursor.
    line: String,
}

/// The view was drawn. Costs nothing without a measurement.
pub(super) fn painted(view: &TerminalView, own: Duration, began: Instant, id: EntityId, cx: &mut App) {
    if !cx.has_global::<Bench>() {
        return;
    }
    let whole = began.elapsed();
    if let Some(log) = &mut cx.global_mut::<Bench>().meter {
        let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_micros();
        let shot = view.shot();
        let line = shot.rows.get(usize::from(shot.cursor.row)).map(|row| row.text()).unwrap_or_default();
        log.push(Painted { view: id, at, own, whole, line });
    }
}

pub(super) fn body(room: Pixels, cx: &mut App) -> Option<Div> {
    let bench = cx.try_global::<Bench>()?;
    if !bench.tabs.is_empty() {
        return None;
    }
    let grids = &bench.grids;
    let grids: Vec<_> = grids.iter().enumerate().filter(|(_, g)| g.shown).map(|(n, g)| (n, g.view.clone(), g.size)).collect();
    let slots = grids.into_iter().map(|(n, view, size)| {
        let place = div().relative().child(super::slot(view.into(), cx)).child(probe(format!("trialGrid{n}")));
        match size {
            Some((w, h)) => place.flex_none().w(px(w)).h(px(h)),
            None => place.flex_1().min_h_0().w_full(),
        }
    });
    Some(div().h(room).flex().flex_col().gap(px(8.)).children(slots.collect::<Vec<_>>()))
}

/// The terminal of a sample tab. Only a still has any: the tabs of the store have their own.
pub(super) fn sample(tab: &str, cx: &App) -> Option<Entity<TerminalView>> {
    cx.try_global::<Bench>()?.tabs.get(tab).cloned()
}

fn keep(view: Entity<TerminalView>, size: Option<(f32, f32)>, ours: bool, cx: &mut App) {
    cx.subscribe(&view, |_, event: &TerminalEvent, cx| {
        let event = match event {
            TerminalEvent::Cursor(inside) => format!("cursor {inside}"),
            TerminalEvent::AskPaste { lines, .. } => format!("paste {lines}"),
            TerminalEvent::SuggestedName(_) => "session title".into(),
            TerminalEvent::Tab(key) => format!("{key:?}"),
        };
        cx.global_mut::<Bench>().events.push(event);
    })
    .detach();
    cx.global_mut::<Bench>().grids.push(Opened { view, size, shown: true, ours });
}

/// Opens the terminals of a file. They start on a worker.
pub fn open(file: &Path, store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let Some(Value::Array(wanted)) = std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()) else { return };
    // The task below holds its session for as long as the programs in it print.
    for before in cx.try_global::<Bench>().iter().flat_map(|bench| &bench.grids).filter(|grid| grid.ours) {
        before.view.read(cx).session().kill();
    }
    cx.set_global(Bench::default());
    // The slots of the terminals before are given up with the next picture of the page.
    store.update(cx, |_, cx| cx.notify());
    for spec in wanted {
        let text = |name: &str| spec[name].as_str().map(str::to_string);
        let number = |name: &str| spec[name].as_f64().map(|n| n as f32);
        let shells = commit_bird_term::shells();
        let Some(shell) = shells.iter().find(|s| text("shell").is_none_or(|id| id == s.id)).cloned() else { continue };
        let mut start = Start::new(shell, text("cwd").map(Into::into).unwrap_or_else(std::env::temp_dir));
        start.clean = true;
        let shell = start.shell.name.clone();
        let env: BTreeMap<String, String> = serde_json::from_value(spec["env"].clone()).unwrap_or_default();
        start.env = env.into_iter().map(|(name, value)| (name.into(), value.into())).collect();
        let (sender, events) = async_channel::unbounded();
        let starting = cx.background_executor().spawn(async move {
            Session::start(start, move |event| {
                let _ = sender.try_send(event);
            })
        });
        let (letters, row) = (number("letters"), number("row"));
        let size = number("width").zip(number("height"));
        let lines: Vec<String> = serde_json::from_value(spec["run"].clone()).unwrap_or_default();
        let select: Option<[u16; 4]> = serde_json::from_value(spec["select"].clone()).ok();
        let awake = spec["awake"] == true;
        let (compose, tab) = (text("compose"), text("tab"));
        // A sample tab has its own name, as the tabs of the store do.
        let starts = tab.as_ref().and_then(|id| Some(store.read(cx).state.workbench.code.tab(id)?.name.clone())).unwrap_or(shell);
        let store = store.clone();
        window
            .spawn(cx, async move |cx| {
                let Ok(session) = starting.await.map(Arc::new) else { return };
                let view = cx.update(|window, cx| {
                    let view = cx.new(|cx| TerminalView::new(session.clone(), window, cx));
                    view.update(cx, |view, cx| {
                        view.starts(starts);
                        if let Some((letters, row)) = letters.zip(row) {
                            view.set_type(letters, row, window, cx);
                        }
                        if awake {
                            view.pretend_awake();
                        }
                        if let Some(text) = compose {
                            view.replace_and_mark_text_in_range(None, &text, None, window, cx);
                        }
                    });
                    answer_paste(&view, window, cx);
                    match tab {
                        Some(tab) => drop(cx.global_mut::<Bench>().tabs.insert(tab, view.clone())),
                        None => keep(view.clone(), size, true, cx),
                    }
                    store.update(cx, |_, cx| cx.notify());
                    view
                });
                let Ok(view) = view else { return };
                let mut lines = Some(lines);
                let mut select = select;
                while let Ok(event) = events.recv().await {
                    if event != Event::Changed {
                        continue;
                    }
                    // The shell shows its prompt: now it takes lines.
                    if !session.snapshot().text().trim().is_empty() {
                        for line in lines.take().unwrap_or_default() {
                            session.write(format!("{line}\r").as_bytes());
                        }
                    }
                    if select.is_some_and(|[.., row, _]| session.snapshot().rows.get(usize::from(row)).is_some_and(|r| !r.text().trim().is_empty())) {
                        let [from_row, from, to_row, to] = select.take().unwrap_or_default();
                        session.select_start(CellPoint { row: from_row, column: from, right_half: false });
                        session.select_extend(CellPoint { row: to_row, column: to, right_half: true });
                    }
                    let _ = cx.update(|_, cx| view.update(cx, |view, cx| view.output(cx)));
                }
            })
            .detach();
    }
}

/// `trial grids <file>`, `trial tab` (the open terminal of the store), `trial show|hide <n>`,
/// `trial focus <n>`, `trial clip <JSON text>`, `trial meter on|off`, `trial log <file>`
pub(super) fn command(what: &str, arg: &str, store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let view = |cx: &App| arg.parse::<usize>().ok().and_then(|n| Some(cx.try_global::<Bench>()?.grids.get(n)?.view.clone()));
    match what {
        "grids" => open(Path::new(arg), store, window, cx),
        "tab" => {
            let tab = store.read(cx).state.workbench.code.active.clone();
            if let Some(view) = tab.and_then(|tab| TerminalView::open(store, &tab, window, cx)) {
                cx.set_global(Bench::default());
                keep(view, None, false, cx);
                store.update(cx, |_, cx| cx.notify());
            }
        }
        "show" | "hide" => {
            if let Ok(n) = arg.parse::<usize>()
                && let Some(grid) = cx.global_mut::<Bench>().grids.get_mut(n)
            {
                grid.shown = what == "show";
                store.update(cx, |_, cx| cx.notify());
            }
        }
        "focus" => {
            if let Some(view) = view(cx) {
                let focus = view.read(cx).focus_handle();
                window.focus(&focus, cx);
            }
        }
        "clip" => clipboard::copy(serde_json::from_str(arg).unwrap_or_default(), cx),
        "meter" => cx.global_mut::<Bench>().meter = (arg == "on").then(Vec::new),
        "log" => {
            let bench = cx.global::<Bench>();
            let of = |id: EntityId| bench.grids.iter().position(|g| g.view.entity_id() == id);
            let line = |p: &Painted| json!({ "grid": of(p.view), "at": p.at as u64, "own": p.own.as_secs_f64() * 1e3, "whole": p.whole.as_secs_f64() * 1e3, "line": p.line });
            let log: Vec<_> = bench.meter.iter().flatten().map(line).collect();
            // Another name first, so that nobody reads half a file.
            let part = format!("{arg}.part");
            if std::fs::write(&part, Value::from(log).to_string()).is_ok() {
                let _ = std::fs::rename(part, arg);
            }
        }
        _ => {}
    }
}

pub(super) fn state(cx: &App) -> Option<Value> {
    let bench = cx.try_global::<Bench>()?;
    let grids = bench.grids.iter().map(|grid| {
        let view = grid.view.read(cx);
        let (shot, session) = (view.shot(), view.session());
        let cell = view.cell(0, 0);
        let place = [cell.origin.x, cell.origin.y, cell.size.width, cell.size.height].map(f32::from);
        json!({
            "rows": shot.rows.iter().map(|row| row.text()).collect::<Vec<_>>(),
            "columns": shot.columns,
            "runs": shot.rows.iter().map(|row| row.runs.len()).sum::<usize>(),
            "cursor": [shot.cursor.row, shot.cursor.column],
            "offset": shot.scroll.offset,
            "history": shot.scroll.history,
            "alternate": shot.modes.alternate_screen,
            "generation": session.generation(),
            "drawn": shot.generation,
            "selected": session.selected_text(),
            "composing": view.composing(),
            "cell": place,
            "awake": view.is_awake(),
            "waits": view.waits(),
            "shown": super::is_shown(grid.view.entity_id(), cx),
            "shape": format!("{:?}", shot.cursor.shape),
            "blinking": shot.cursor.blinking,
        })
    });
    Some(json!({ "grids": grids.collect::<Vec<_>>(), "events": bench.events, "clip": clipboard::text(cx) }))
}

/// For a still: the file comes from `COMMIT_BIRD_TRIAL`.
pub fn open_for_still(store: &Entity<Store>, cx: &mut App) {
    let Some(file) = std::env::var_os("COMMIT_BIRD_TRIAL") else { return };
    if let Some(window) = cx.windows().into_iter().next() {
        let _ = window.update(cx, |_, window, cx| open(Path::new(&file), store, window, cx));
    }
}
