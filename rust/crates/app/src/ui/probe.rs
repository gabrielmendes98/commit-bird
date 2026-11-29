//! Where some elements were drawn, for the off-screen checks (`COPILOT_AUTOMATION`): a hidden
//! desktop has no screen to look at, so the checks click the middle of what was measured.
use std::collections::BTreeMap;
use std::sync::Mutex;

use gpui_kit::*;

static PROBES: Mutex<BTreeMap<String, [f32; 4]>> = Mutex::new(BTreeMap::new());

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

/// An invisible element that fills its (relatively positioned) parent and notes where it is.
pub fn probe(name: impl Into<String>) -> impl IntoElement {
    let name = name.into();
    canvas(
        move |bounds, _, _| {
            if let Ok(mut probes) = PROBES.lock() {
                probes.insert(name.clone(), [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height].map(f32::from));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full()
}
