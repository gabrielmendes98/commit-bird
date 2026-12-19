//! "Meeting and overlay": how the reply panel looks, the shortcut of Meeting focus, and the
//! folders that are searched for repositories.
use gpui_kit::*;

use super::shortcuts;
use crate::theme::{self as t, TypeStyles as _};
use crate::ui::kit::{self, icons};
use crate::ui::workspace::WorkspaceView;
use crate::workbench::FOCUS_HOTKEY;

pub(super) fn section(view: &WorkspaceView, cx: &Context<WorkspaceView>) -> Div {
    let f = &view.settings;
    let entity = cx.entity();
    let folders = f.workbench.folders.iter().enumerate().map(|(index, folder)| {
        let e = entity.clone();
        div()
            .h(t::INPUT)
            .pl(px(12.))
            .pr(px(4.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(t::RADIUS_8)
            .bg(t::input())
            .border_1()
            .border_color(t::border())
            .child(kit::icon(icons::PROJECTS, 16.).flex_none().text_color(t::muted()))
            .child(div().flex_1().min_w_0().cut().type_label().text_color(t::text()).child(folder.display().to_string()))
            .child(kit::icon_button(SharedString::from(format!("remove-folder-{index}")), icons::CLOSE, "Remove").on_click(move |_, _, cx| {
                e.update(cx, |v, cx| {
                    if index < v.settings.workbench.folders.len() {
                        v.settings.workbench.folders.remove(index);
                    }
                    cx.notify();
                })
            }))
    });
    div()
        .child(
            kit::settings_row("Opacity of the reply panel", "From 30 to 100 percent. Shortcuts change it until the next start.")
                .control(kit::text_field(&f.opacity).probe("overlayOpacity"))
                .width(super::CONTROL),
        )
        .child(
            kit::listed(div().py(px(16.)).flex().flex_col().gap(px(4.)))
                .children(shortcuts::field(view, FOCUS_HOTKEY, None, cx))
                .child(kit::help("Hides your workspaces and holds their messages. It is always on while you listen.")),
        )
        .child(
            super::part("Repository folders")
                .child(kit::help("Find repositories on the Projects page searches these.").mb(px(16.)))
                .child(div().flex().flex_col().gap(px(8.)).children(folders).child(
                    div().flex().child(kit::button("settings-add-folder", "Add folder").raised().icon(icons::ADD).on_click(move |_, _, cx| choose_folders(&entity, cx))),
                )),
        )
}

/// Folders chosen here are saved with the page.
fn choose_folders(entity: &Entity<WorkspaceView>, cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Search this folder".into()) });
    let view = entity.downgrade();
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(chosen))) = rx.await {
            let _ = view.update(cx, |v, cx| {
                let folders = &mut v.settings.workbench.folders;
                for folder in chosen {
                    if !folders.contains(&folder) {
                        folders.push(folder);
                    }
                }
                cx.notify();
            });
        }
    })
    .detach();
}
