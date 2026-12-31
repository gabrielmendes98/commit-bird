//! Save the display and a relative vertical position, never a window's raw size.
//! Windows reports physical pixels here, AppKit reports logical points.
use super::*;

type Rect = (i32, i32, i32, i32);

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(super) struct Anchor {
    display: (i32, i32),
    left: bool,
    permille: i32,
}

impl Anchor {
    pub(super) fn load(path: &std::path::Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| {
                let (x, y) = win::cursor_position();
                let (x, y, w, h) = win::work_area_at(x, y);
                Self {
                    display: (x + w / 2, y + h / 2),
                    left: false,
                    permille: 500,
                }
            })
    }

    pub(super) fn release(hwnd: isize, path: &std::path::Path) -> Self {
        let (x, y, w, h) = win::client_rect(hwnd);
        let center = (x + w / 2, y + h / 2);
        let anchor = Self::snap(win::work_area_at(center.0, center.1), center);
        if let Ok(bytes) = serde_json::to_vec(&anchor)
            && let Err(e) = commit_bird_core::paths::write_file_atomic(path, &bytes)
        {
            eprintln!("Could not save voice dock position: {e}");
        }
        anchor
    }

    fn snap((x, y, w, h): Rect, (mx, my): (i32, i32)) -> Self {
        Self {
            display: (x + w / 2, y + h / 2),
            left: mx < x + w / 2,
            permille: ((my - y).clamp(0, h.max(1)) * 1000 / h.max(1)),
        }
    }
    pub(super) fn bounds(self, scale: f32, expanded: bool, active: bool) -> Rect {
        let area = win::work_area_at(self.display.0, self.display.1);
        self.fit(area, scale, expanded, active)
    }
    pub(super) fn dimensions(expanded: bool, active: bool) -> (f32, f32) {
        if expanded {
            (304., 216.)
        } else if active {
            (56., 166.)
        } else {
            (48., 62.)
        }
    }
    fn fit(self, (x, y, w, h): Rect, scale: f32, expanded: bool, active: bool) -> Rect {
        let units = |n: f32| (scale * n).round() as i32;
        let margin = units(8.).min(w.min(h).max(0) / 4);
        let (width, height) = Self::dimensions(expanded, active);
        let width = units(width).min(w - 2 * margin).max(1);
        let height = units(height).min(h - 2 * margin).max(1);
        let top = h * self.permille.clamp(0, 1000) / 1000 - height / 2;
        (
            x + if self.left {
                margin
            } else {
                (w - margin - width).max(0)
            },
            y + top.clamp(margin, (h - margin - height).max(margin)),
            width,
            height,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Anchor;
    #[test]
    fn expands_inwards_and_recovers_when_a_monitor_is_removed() {
        let area = (-1600, -200, 1600, 860);
        let a = Anchor::snap(area, (-1598, -200));
        assert_eq!(a.fit(area, 1., false, false), (-1592, -192, 48, 62));
        assert_eq!(a.fit(area, 1.5, true, true), (-1588, -188, 456, 324));
        let b = Anchor::snap(area, (-8, 681));
        assert_eq!(b.fit(area, 1., false, true), (-64, 486, 56, 166));
        assert_eq!(
            b.fit((0, 0, 1920, 1040), 1., true, false),
            (1608, 816, 304, 216)
        );
    }
    #[test]
    fn handles_bad_saved_positions_and_tiny_work_areas() {
        for n in [i32::MIN, 500, i32::MAX] {
            let a = Anchor {
                display: (0, 0),
                left: false,
                permille: n,
            };
            assert_eq!(a.fit((0, 0, 64, 90), 2., true, false), (16, 16, 32, 58));
            assert_eq!(a.fit((0, 0, 0, 0), 1., true, false), (0, 0, 1, 1));
        }
    }
}
