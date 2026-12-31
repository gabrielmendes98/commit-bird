//! Platform-independent GPUI input for the disposable recorder rehearsals.
//! Release packages may navigate and copy fixture data locally. The commands
//! that start audio or send a question require debug-only synthetic capture.
use super::*;
use crate::ui::probe;

pub(crate) fn replay(arg: &str, cx: &mut App) {
    if std::env::var_os("COMMIT_BIRD_DATA_DIR").is_none()
        || std::env::var_os("COMMIT_BIRD_AUTOMATION").is_none()
    {
        return;
    }
    let Some(windows) = cx.try_global::<Windows>() else {
        return;
    };
    let hover = arg.starts_with("hover ");
    let arg = arg.strip_prefix("hover ").unwrap_or(arg);
    let (key, text) = arg.split_once(' ').unwrap_or((arg, ""));
    let simulated = commit_bird_platform::audio::synthetic_inputs();
    let local = matches!(
        key,
        "recThoughts"
            | "recTranscript"
            | "recSummary"
            | "recFind"
            | "recQuery"
            | "recClear"
            | "recCopy"
            | "recShare"
            | "recMarkdown"
            | "recRef"
            | "recCopySummary"
            | "recPrivate"
    );
    let (handle, hwnd, bounds) = match key {
        "mic" | "collapse" => {
            let Some((handle, hwnd, _)) = &windows.dock else {
                return;
            };
            (*handle, *hwnd, probe::dock().get(key).copied())
        }
        "recStart" if simulated => {
            let Some((handle, hwnd, _)) = windows.card else {
                return;
            };
            (handle, hwnd, probe::recorder(true).get(key).copied())
        }
        _ if local
            || (simulated
                && matches!(
                    key,
                    "recLang"
                        | "English"
                        | "recOff"
                        | "recQuestion"
                        | "recAsk"
                        | "recCatch"
                        | "recActions"
                        | "recEnd"
                )) =>
        {
            let Some((handle, hwnd, desk)) = &windows.desk else {
                return;
            };
            let bounds = probe::recorder(false).get(key).copied();
            if !hover && matches!(key, "recQuery" | "recPrivate" | "recQuestion") {
                // Never edit a user's note. The packaged run uses the fixed
                // synthetic history IDs seeded by meeting_archive.py.
                if bounds.is_none()
                    || !win::visible(*hwnd)
                    || (!simulated && !desk.read(cx).id.ends_with("-1111-4111-8111-111111111111"))
                {
                    return;
                }
                let desk = desk.clone();
                let _ = handle.update(cx, |_, w, cx| {
                    desk.update(cx, |v, cx| v.replay_field(key, text, w, cx))
                });
                return;
            }
            (*handle, *hwnd, bounds)
        }
        _ => return,
    };
    let Some([x, y, width, height]) = bounds else {
        return;
    };
    if !win::visible(hwnd) {
        return;
    }
    let _ = handle.update(cx, |_, window, cx| {
        let position = point(px(x + width / 2.), px(y + height / 2.));
        let button = MouseButton::Left;
        window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
            cx,
        );
        if hover {
            return;
        }
        window.dispatch_event(
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        window.dispatch_event(
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
    });
}
