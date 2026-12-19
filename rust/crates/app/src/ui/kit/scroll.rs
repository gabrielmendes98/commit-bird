//! A part that scrolls, with the thin scrollbar.
use gpui_kit::base::ScrollbarHandle;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
use gpui_kit::*;

use crate::theme as t;

/// Fills what it lies in and scrolls `content` up and down. The bar is 8 wide at the right edge
/// and shows while the pointer is in the area.
///
/// `kit::scroll_area("people", &self.people_scroll, list)`
pub fn scroll_area(id: impl Into<ElementId>, handle: &ScrollHandle, content: impl IntoElement) -> Div {
    let id = id.into();
    div()
        .relative()
        .size_full()
        .min_h_0()
        .child(div().id(id.clone()).size_full().overflow_y_scroll().track_scroll(handle).child(content))
        .child(scrollbar(id, handle))
}

/// Only the bar, for something that scrolls itself. Both lie in the same `relative()` parent.
pub fn scrollbar(id: ElementId, handle: &(impl ScrollbarHandle + Clone)) -> Div {
    bar(Scrollbar::vertical(handle), id)
}

/// The same at the lower edge, for columns that do not fit.
pub fn scrollbar_sideways(id: ElementId, handle: &ScrollHandle) -> Div {
    bar(Scrollbar::horizontal(handle), id)
}

fn bar(bar: Scrollbar, id: ElementId) -> Div {
    // Quiet until it is wanted: the same step from the page as in the reference.
    let (rest, wanted) = (t::toast(), t::scroll_thumb());
    div().absolute().top_0().left_0().right_0().bottom_0().child(
        bar
            .id(ElementId::from((id, "bar")))
            // A still has no pointer, and should show that there is more.
            .mode(if crate::shots::active() { ScrollbarMode::Always } else { ScrollbarMode::Hover })
            .viewport_from_layout()
            .styles(|s| {
                let track = |track: gpui_kit::base::ScrollbarTrackStyle| track.bg(t::transparent().into()).border_color(t::transparent().into()).width(px(12.));
                s.track(track)
                    .track_hover(track)
                    .track_active(track)
                    .thumb(|bar| bar.bg(rest).width(px(8.)).inset(px(2.)).radius(px(4.)).min_length(px(40.)))
                    .thumb_hover(|bar| bar.bg(wanted).width(px(8.)).inset(px(2.)).radius(px(4.)))
                    .thumb_active(|bar| bar.bg(wanted).width(px(8.)).inset(px(2.)).radius(px(4.)))
            }),
    )
}
