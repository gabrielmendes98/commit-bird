//! Port of `tests/overlay-layout.test.cjs`.

use commit_bird_core::Rect;
use commit_bird_core::layout::constrain_overlay;

fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn panel_remains_reachable_on_small_displays_and_displays_with_negative_origins() {
    assert_eq!(
        constrain_overlay(rect(2000, 1000, 840, 300), rect(0, 25, 1440, 875)),
        rect(600, 600, 840, 300)
    );
    assert_eq!(
        constrain_overlay(rect(-2000, -1200, 840, 140), rect(-1920, -1080, 1920, 1080)),
        rect(-1920, -1080, 840, 140)
    );
    assert_eq!(
        constrain_overlay(rect(100, 52, 840, 400), rect(0, 0, 640, 300)),
        rect(0, 0, 640, 300)
    );
}

#[test]
fn panel_inside_the_work_area_is_unchanged() {
    assert_eq!(
        constrain_overlay(rect(10, 40, 200, 100), rect(0, 25, 1440, 875)),
        rect(10, 40, 200, 100)
    );
}
