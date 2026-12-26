//! A place to try the stage that only an automated run can open (`trial open` in the commands of
//! `COMMIT_BIRD_AUTOMATION`): a stand-in for a terminal that draws itself with every frame, next to
//! controls of the kit. `e2e/hidden_desktop_stage.py` uses it.
pub(crate) mod compositor;
pub(crate) mod frames;

use std::time::Instant;
use gpui_kit::component::input::InputState;
use gpui_kit::*;

use super::bench;
use crate::controller::Store;
use crate::theme as t;
use crate::ui::fields::{self, Opt, SelectBox};
use crate::ui::kit::{self, icons, menu_row};
use crate::ui::probe::{self, Part, probe};
use crate::windows::AppWindows;

struct Trial {
    stub: Entity<Stub>,
    select: SelectBox,
    input: Entity<InputState>,
    in_dialog: Entity<InputState>,
}

impl Global for Trial {}

/// Draws a moving square, and counts what reaches it.
struct Stub {
    focus: FocusHandle,
    /// It has the keyboard, as it was told.
    focused: bool,
    _told: [Subscription; 2],
    running: bool,
    window_active: bool,
    drawn: usize,
    sample: Option<frames::Frames>,
    clicks: usize,
    keys: usize,
}

impl Render for Stub {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        probe::rendered(Part::Terminal);
        self.drawn += 1;
        self.window_active = window.is_window_active();
        if let Some(sample) = &mut self.sample {
            sample.observe(None, Instant::now(), self.window_active);
        }
        if self.running {
            window.request_animation_frame();
        }
        div()
            .id("stub")
            .relative()
            .size_full()
            .bg(t::chrome())
            .track_focus(&self.focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.clicks += 1;
                    window.focus(&this.focus, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    let ask = menu_row("Ask").icon(icons::EDIT).probe("trialAsk").on_pick(ask);
                    super::open_menu_at(cx.entity_id(), event.position, vec![ask.into()], window, cx);
                }),
            )
            .on_key_down(cx.listener(|this, _, _, cx| {
                this.keys += 1;
                cx.stop_propagation();
            }))
            .child(div().absolute().top(px(8.)).left(px((self.drawn % 200) as f32)).size(px(24.)).bg(t::brand()))
    }
}

fn ask(window: &mut Window, cx: &mut App) {
    kit::open_dialog("trial", window, cx, |_, cx| {
        let input = cx.global::<Trial>().in_dialog.clone();
        kit::dialog("A dialog over a terminal").body(kit::text_field(&input).probe("trialDialogField"))
    });
}

/// What the Code page shows during a trial.
pub fn body(window: &Window, cx: &mut App) -> Option<Div> {
    let room = window.viewport_size().height - t::TITLE_BAR - t::HEADER - px(48.);
    if let Some(terminals) = bench::body(room, cx) {
        return Some(terminals);
    }
    let Trial { stub, select, input, .. } = cx.try_global::<Trial>()?;
    let (stub, select, input) = (stub.clone(), select.clone(), input.clone());
    let controls = div().flex_none().w(px(220.)).flex().flex_col().gap(px(16.)).child(kit::select(&select).probe("trialSelect")).child(kit::text_field(&input).probe("trialField"));
    Some(div().h(room).flex().gap(px(16.)).child(controls).child(div().relative().flex_1().h_full().child(super::slot(stub.into(), cx)).child(probe("trialSlot"))))
}

/// `trial open|run|pause|select|refresh`, and what [`bench::command`] takes.
pub fn command(what: &str, store: &Entity<Store>, cx: &mut App) {
    let Some((handle, ..)) = cx.global::<AppWindows>().workspace.clone() else { return };
    let store = store.clone();
    let _ = handle.update(cx, |_, window, cx| match what {
        "open" => {
            let stub = cx.new(|cx: &mut Context<Stub>| {
                let focus = cx.focus_handle();
                let told = [cx.on_focus(&focus, window, |this, _, _| this.focused = true), cx.on_blur(&focus, window, |this, _, _| this.focused = false)];
                Stub { focus, focused: false, _told: told, running: false, window_active: false, sample: None, drawn: 0, clicks: 0, keys: 0 }
            });
            let options = ["one", "two"].map(|name| Opt::new(name, name)).to_vec();
            let select = fields::new_select(options, "one", window, cx);
            let input = fields::new_input("", "On the page", false, window, cx);
            let in_dialog = fields::new_input("", "In the dialog", false, window, cx);
            cx.set_global(Trial { stub, select, input, in_dialog });
            store.update(cx, |_, cx| cx.notify());
        }
        "run" | "pause" => cx.global::<Trial>().stub.clone().update(cx, |stub, cx| {
            stub.running = what == "run";
            cx.notify();
        }),
        // Only the entity changes, and nobody else is told.
        "select" => {
            let select = cx.global::<Trial>().select.clone();
            let other = if fields::select_value(&select, cx) == "one" { "two" } else { "one" };
            fields::set_select(&select, None, other, window, cx);
        }
        // Everything is built anew: what the window showed before must have been the same.
        "refresh" => window.refresh(),
        _ => {
            let (what, arg) = what.split_once(' ').unwrap_or((what, ""));
            bench::command(what, arg, &store, window, cx);
        }
    });
}

// Count frame opportunities on the same window with the terminal paused.
// GPUI runs these callbacks even when nothing is dirty. Never notify the
// view, change the window's focus, or request a redraw for this measurement.
fn next_tick(window: &Window, start: Instant) {
    window.on_next_frame(move |window, cx| {
        let Some(trial) = cx.try_global::<Trial>() else { return };
        let more = trial.stub.clone().update(cx, |stub, _| {
            stub.sample.as_mut().is_some_and(|sample| {
                sample.observe(Some(start), Instant::now(), window.is_window_active())
            })
        });
        if more { next_tick(window, start); }
    });
}

pub(crate) fn begin_sample(source: frames::Source, cx: &mut App) -> Option<Instant> {
    let stub = cx.try_global::<Trial>()?.stub.clone();
    let start = Instant::now();
    if source == frames::Source::Clock {
        if stub.read(cx).running { return None; }
        let (handle, ..) = cx.global::<AppWindows>().workspace.clone()?;
        handle.update(cx, |_, window, _| next_tick(window, start)).ok()?;
    }
    stub.update(cx, |stub, _| stub.sample = Some(frames::Frames::new(start, source)));
    Some(start)
}

pub(crate) fn end_sample(cx: &mut App) -> Option<serde_json::Value> {
    let stub = cx.try_global::<Trial>()?.stub.clone();
    stub.update(cx, |stub, _| {
        let mut sample = stub.sample.take()?;
        sample.elapsed_until(Instant::now());
        Some(serde_json::json!({
            "observations": sample.observations,
            "inactive": sample.inactive,
            "gaps": sample.gaps,
            "maxGapMs": sample.longest.as_secs_f64() * 1000.,
        }))
    })
}

pub fn state(cx: &App) -> serde_json::Value {
    if let Some(terminals) = bench::state(cx) {
        return terminals;
    }
    let Some(trial) = cx.try_global::<Trial>() else { return serde_json::Value::Null };
    let stub = trial.stub.read(cx);
    serde_json::json!({
        "focused": stub.focused,
        "windowActive": stub.window_active,
        "shown": super::is_shown(trial.stub.entity_id(), cx),
        "clicks": stub.clicks,
        "keys": stub.keys,
        "field": fields::input_value(&trial.input, cx),
        "dialogField": fields::input_value(&trial.in_dialog, cx),
        "dialog": kit::dialog_is_open(cx),
    })
}
