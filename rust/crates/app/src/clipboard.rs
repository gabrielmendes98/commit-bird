//! The one place that writes to the clipboard.
use std::sync::Mutex;

use gpui_kit::{App, ClipboardItem};

/// What an automated run has instead of the clipboard.
static OWN: Mutex<Option<String>> = Mutex::new(None);

fn automated() -> bool {
    commit_bird_core::config::env_os("COMMIT_BIRD_AUTOMATION").is_some()
}

/// Puts text on the clipboard. An automated run (`COMMIT_BIRD_AUTOMATION`) shares the clipboard with
/// the person at this PC, so it never writes there and keeps the text to itself.
pub fn copy(text: String, cx: &mut App) {
    if automated() {
        *OWN.lock().unwrap() = Some(text);
    } else {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
}

/// The text to paste. An automated run gets what it copied itself, never what the person has there.
pub fn text(cx: &App) -> Option<String> {
    if automated() { OWN.lock().unwrap().clone() } else { cx.read_from_clipboard().and_then(|item| item.text()) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_else_writes_to_the_clipboard() {
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut writers = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if std::fs::read_to_string(&path).is_ok_and(|source| source.contains(".write_to_clipboard(")) {
                    writers.push(path.file_name().unwrap().to_string_lossy().to_string());
                }
            }
        }
        assert_eq!(writers, ["clipboard.rs"]);
    }
}
