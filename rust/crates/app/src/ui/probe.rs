//! Where some elements were drawn, for the off-screen checks (`COMMIT_BIRD_AUTOMATION`): a hidden
//! desktop has no screen to look at, so the checks click the middle of what was measured.
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::*;

type Places = Mutex<BTreeMap<String, [f32; 4]>>;

/// The main window, measured again with every frame.
static PROBES: Places = Mutex::new(BTreeMap::new());
/// The overlay, which draws on its own time.
static OVERLAY: Places = Mutex::new(BTreeMap::new());
static DOCK: Places = Mutex::new(BTreeMap::new());
pub fn clear_dock() {
    if let Ok(mut p) = DOCK.lock() { p.clear(); }
}
pub fn dock() -> BTreeMap<String, [f32; 4]> {
    DOCK.lock().map(|p| p.clone()).unwrap_or_default()
}
static CARD: Places = Mutex::new(BTreeMap::new());
static RECORDER: Places = Mutex::new(BTreeMap::new());
pub fn clear_recorder(card: bool) {
    if let Ok(mut p) = (if card { &CARD } else { &RECORDER }).lock() { p.clear(); }
}
pub fn recorder(card: bool) -> BTreeMap<String, [f32; 4]> {
    (if card { &CARD } else { &RECORDER }).lock().map(|p|p.clone()).unwrap_or_default()
}
static COMPANION: Places = Mutex::new(BTreeMap::new());

pub fn companion(name: &'static str) -> impl IntoElement {
    measure(&COMPANION, name.into(), || {})
}

pub fn clear_companion() {
    if let Ok(mut places) = COMPANION.lock() { places.clear(); }
}

pub fn all_companion() -> BTreeMap<String, [f32; 4]> {
    COMPANION.lock().map(|p| p.clone()).unwrap_or_default()
}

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

pub fn clear_overlay() {
    if let Ok(mut probes) = OVERLAY.lock() {
        probes.clear();
    }
}

/// The same for the overlay, in its own window.
pub fn all_overlay() -> BTreeMap<String, [f32; 4]> {
    OVERLAY.lock().map(|probes| probes.clone()).unwrap_or_default()
}

/// An invisible element that fills its (relatively positioned) parent and notes where it is.
pub fn probe(name: impl Into<String>) -> impl IntoElement {
    let name=name.into();
    let (places,key)=if let Some(key)=name.strip_prefix("desk:"){(&RECORDER,key)}
        else if let Some(key)=name.strip_prefix("dock:"){(&DOCK,key)}
        else if let Some(key)=name.strip_prefix("card:"){(&CARD,key)}
        else{(&PROBES,name.as_str())};
    measure(places, key.into(), || {})
}

/// The same for an element of the overlay.
pub fn overlay_probe(name: &'static str) -> impl IntoElement {
    measure(&OVERLAY, name.into(), crate::timing::overlay_painted)
}

fn measure(places: &'static Places, name: String, painted: fn()) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            if let Ok(mut probes) = places.lock() {
                probes.insert(name.clone(), [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height].map(f32::from));
            }
        },
        move |_, _, _, _| painted(),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// What the window is made of, for the count of how often each part was built.
#[derive(Clone, Copy)]
pub enum Part {
    Workspace,
    Shell,
    Terminal,
}

static RENDERS: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];

/// Counts one more build of this part.
pub fn rendered(part: Part) {
    RENDERS[part as usize].fetch_add(1, Ordering::Relaxed);
}

/// How often each part was built since the app started.
pub fn renders() -> serde_json::Value {
    let count = |part: Part| RENDERS[part as usize].load(Ordering::Relaxed);
    let [messages, answers] = [&MESSAGES, &ANSWERS].map(|count| count.load(Ordering::Relaxed));
    serde_json::json!({ "workspace": count(Part::Workspace), "shell": count(Part::Shell), "terminal": count(Part::Terminal), "message": messages, "answer": answers })
}

/// The messages of a conversation, and the one that still grows.
static MESSAGES: AtomicUsize = AtomicUsize::new(0);
static ANSWERS: AtomicUsize = AtomicUsize::new(0);

/// Counts one more build of a message.
pub fn message_built(growing: bool) {
    if growing { &ANSWERS } else { &MESSAGES }.fetch_add(1, Ordering::Relaxed);
}
