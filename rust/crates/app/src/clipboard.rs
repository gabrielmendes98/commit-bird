//! The one place that writes to the clipboard.
use gpui_kit::{App, ClipboardItem};

/// Puts text on the clipboard. An automated run (`COPILOT_AUTOMATION`) shares the clipboard with
/// the person at this PC, so it never writes there.
pub fn copy(text: String, cx: &mut App) {
    if std::env::var_os("COPILOT_AUTOMATION").is_none() {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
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
