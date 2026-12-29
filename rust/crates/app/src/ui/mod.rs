mod account;
pub mod audio;
pub mod companion;
pub mod board;
pub mod code;
pub mod desktop;
pub mod fields;
pub mod github;
pub mod home;
pub mod kit;
pub mod markdown;
pub mod onboarding;
pub mod overlay;
pub mod overlay_kit;
pub mod overlay_markdown;
pub mod people;
pub mod probe;
pub mod projects;
pub mod recorder;
pub mod pulls;
#[cfg(not(target_os = "macos"))]
pub mod region;
pub mod repositories;
pub mod settings;
pub mod shared;
pub mod shell;
pub mod workspace;

pub use home as pages;

#[cfg(test)]
mod tests {
    /// Colours, sizes and weights of the main window have one home, `theme.rs`. The overlay keeps
    /// its own look, and the files that draw it are the only ones with values of their own.
    #[test]
    fn pages_take_colours_and_weights_from_the_theme() {
        let ui = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let mut folders = vec![ui];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_string_lossy().to_string();
                if path.is_dir() {
                    folders.push(path);
                } else if !["overlay.rs", "overlay_kit.rs", "overlay_markdown.rs", "region.rs", "mod.rs"].contains(&name.as_str()) {
                    let source = std::fs::read_to_string(&path).unwrap();
                    for raw in ["FontWeight::", "rgb(0x", "rgba(0x"] {
                        assert!(!source.contains(raw), "{} has a raw {raw}", path.display());
                    }
                }
            }
        }
    }
}
