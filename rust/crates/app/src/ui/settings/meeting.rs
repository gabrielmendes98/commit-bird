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
    let layout = view.store.read(cx).state.workbench.settings.overlay_layout;
    let picker = kit::button("settings-overlay-layout", crate::ui::overlay::layout_name(layout))
        .icon(icons::WIDGET).probe("settingsOverlayLayout")
        .menu({
            let store = view.store.clone();
            move |_, _| crate::ui::overlay::LAYOUTS.into_iter().map(|(choice, label, id)| {
                let store = store.clone();
                kit::menu_row(label).checked(choice == layout).probe(id).on_pick(move |_, cx| {
                    crate::controller::Store::dispatch(&store, crate::controller::Action::SetOverlayLayout(choice), cx)
                }).into()
            }).collect()
        });
    div()
        .child(kit::settings_row("Meeting setup", "Review your assistant, transcription service and audio source.")
            .control(crate::ui::onboarding::resume(cx).disabled(view.settings_changed(&view.store.read(cx).state, cx)
                || view.store.read(cx).state.session_open() || !view.store.read(cx).state.conversation.is_empty()))
            .width(super::CONTROL))
        .child(if commit_bird_platform::meeting::supported() {
            let detail = if cfg!(target_os = "macos") {
                "Ask before listening. Browser calls need active audio, a recognized leave button and macOS Accessibility access. You can always start manually."
            } else {
                "Ask before listening. Browser calls need active audio and a recognized leave button. You can always start manually."
            };
            kit::settings_row("Detect meetings", detail)
                .control(kit::switch("meeting-detection", f.meeting_detection).probe("meetingDetection")
                    .on_change(view.edit(|f, on| f.meeting_detection = on))).width(super::CONTROL)
        } else {
            kit::settings_row("Detect meetings", "Available on Windows and macOS 14.2 or later. You can still start listening manually.")
                .width(super::CONTROL)
        })
        .children((commit_bird_platform::meeting::supported() && f.meeting_detection)
            .then(|| detection_controls(view, cx)))
        .child(kit::settings_row("Audio checks", "Test levels or choose input and output devices before listening.")
            .control(crate::ui::audio::launchers(view, cx)).width(super::CONTROL))
        .child(kit::settings_row("Floating overlay", "Choose a layout for the floating window. Changes apply immediately.")
            .control(picker).width(super::CONTROL))
        .child(
            kit::settings_row("Opacity of the reply panel", "From 30 to 100 percent. Shortcuts change it until the next start.")
                .control(kit::text_field(&f.opacity).probe("overlayOpacity"))
                .width(super::CONTROL),
        )
        .children(shortcuts::field(view, FOCUS_HOTKEY, cx).map(|keys| {
            kit::settings_row("Meeting focus", "Hides your workspaces and holds their messages. Always on while you listen.").control(keys).width(super::CONTROL).last()
        }))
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
    let Some(access) = entity.read(cx).store.read(cx).device_action() else { return };
    let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: true, prompt: Some("Search this folder".into()) });
    let view = entity.downgrade();
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(chosen))) = rx.await {
            let _ = view.update(cx, |v, cx| {
                if access.is_cancelled() { return; }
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

fn detection_controls(view: &WorkspaceView, cx: &Context<WorkspaceView>) -> Div {
    use commit_bird_platform::meeting::Client;
    let state = &view.store.read(cx).state;
    let snoozed = state.snoozed();
    let store = view.store.clone();
    let entity = cx.entity();
    let mask = view.settings.meeting_exclusions;
    let excluded = Client::ALL.into_iter().filter(|c| mask & c.bit() != 0)
        .map(Client::label).collect::<Vec<_>>();
    let summary = if excluded.is_empty() {
        "Choose apps to ignore. A browser selection covers every site in that browser.".to_owned()
    } else {
        format!("Ignoring {}. Browser exclusions cover every site.", excluded.join(", "))
    };
    let picker = kit::button("detection-exclude", "Choose apps").probe("detectionExclude")
        .menu(move |_, _| Client::ALL.into_iter().map(|client| {
            let view = entity.clone();
            kit::menu_row(client.label()).checked(mask & client.bit() != 0)
                .probe(format!("exclude{client:?}")).on_pick(move |_, cx| {
                    view.update(cx, |v,cx| {
                        v.settings.meeting_exclusions ^= client.bit();
                        cx.notify();
                    })
                }).into()
        }).collect());
    div().child(kit::settings_row("Suggestions",state.detection_status())
        .control(kit::button("detection-snooze", if snoozed {"Resume now"} else {"Snooze 1 hour"})
            .disabled(!state.workbench.settings.meeting_detection.unwrap_or(true))
            .probe("detectionSnooze").on_click(move |_,_,cx| {
                store.update(cx, |s,cx| s.snooze_detection(!snoozed,cx))
            })).width(super::CONTROL))
        .child(kit::settings_row("Excluded apps",summary).control(picker).width(super::CONTROL))
}
