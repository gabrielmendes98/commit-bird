//! Where some elements were drawn, for the off-screen checks (`COPILOT_AUTOMATION`): a hidden
//! desktop has no screen to look at, so the checks click the middle of what was measured.
use std::collections::BTreeMap;
use std::sync::Mutex;

use gpui_kit::*;

type Places = Mutex<BTreeMap<String, [f32; 4]>>;

/// The main window, measured again with every frame.
static PROBES: Places = Mutex::new(BTreeMap::new());
/// The overlay, which draws on its own time.
static OVERLAY: Places = Mutex::new(BTreeMap::new());

/// Forgets every measurement; the next frame measures again.
pub fn clear() {
    if let Ok(mut probes) = PROBES.lock() {
        probes.clear();
    }
}

/// `x, y, width, height` of what the last frame drew, by name.
pub fn all() -> BTreeMap<String, [f32; 4]> {
    PROBES.lock().map(|probes| probes.clone()).unwrap_or_default()
}

/// Where the last frame drew this one.
pub fn get(name: &str) -> Option<[f32; 4]> {
    PROBES.lock().ok()?.get(name).copied()
}

/// The same for the overlay, in its own window.
pub fn all_overlay() -> BTreeMap<String, [f32; 4]> {
    OVERLAY.lock().map(|probes| probes.clone()).unwrap_or_default()
}

/// An invisible element that fills its (relatively positioned) parent and notes where it is.
pub fn probe(name: impl Into<String>) -> impl IntoElement {
    measure(&PROBES, name.into())
}

/// The same for an element of the overlay.
pub fn overlay_probe(name: &'static str) -> impl IntoElement {
    measure(&OVERLAY, name.into())
}

fn measure(places: &'static Places, name: String) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            if let Ok(mut probes) = places.lock() {
                probes.insert(name.clone(), [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height].map(f32::from));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
