use crate::account::{Command, Status};
use crate::ui::kit;
use gpui_kit::*;

pub(super) fn panel(state: &Status, act: impl Fn(Command) -> kit::Click) -> Div {
    use Command::*;
    let mut row = div().flex().flex_wrap().gap(px(8.));
    let button = |id: &'static str, label: &'static str, cmd| {
        kit::button(id, label).raised().probe(id).on_click(act(cmd))
    };
    let mut panel = div().flex().flex_col().gap(px(8.)).mb(px(12.));
    let title;
    let message;
    if state.busy {
        title = "Commit Bird account";
        message = if state.signing {
            "Finish signing in in your browser, then come back here."
        } else {
            "Checking your account…"
        };
        if state.signing {
            row = row.child(button("accountCancel", "Cancel", Cancel));
        }
    } else if state.choosing {
        title = "Choose your profile";
        message = if state.can_link {
            "Open a separate profile or link the current local history, settings and projects to this account. Linking keeps them on this computer. Save your edits first. Commit Bird will restart."
        } else {
            "Open this account’s profile on this computer. Save your edits first. Commit Bird will restart."
        };
        row = row.child(
            button(
                "accountOpen",
                if state.can_link {
                    "Keep separate"
                } else {
                    "Open profile"
                },
                Open(false),
            )
            .primary(),
        );
        if state.can_link {
            row = row.child(button("accountLink", "Link this profile", Open(true)));
        }
        row = row.child(button("accountCancel", "Cancel", Cancel));
    } else if state.confirming {
        title = "Delete your Commit Bird account?";
        message = "This permanently deletes your hosted account and usage records and revokes sessions on every device. Local files remain on disk. The account profile will no longer open through sign-in. Export anything you need first. Manage active subscriptions and transfer shared billing first. A confirmed deletion may finish after you sign out. Commit Bird will restart.";
        row = row
            .child(button("accountCancel", "Cancel", Cancel))
            .child(button("accountDeleteConfirm", "Delete permanently", Delete));
    } else if state.signed_in {
        title = "Commit Bird account";
        message = "Included transcription sends meeting audio to Commit Bird and its speech provider. Sign out to switch profiles. Save edits before restarting.";
        row = row
            .child(button("accountRefresh", "Refresh usage", Refresh))
            .child(button("accountSignOut", "Sign out and restart", SignOut))
            .child(button("accountDelete", "Delete account…", ConfirmDelete).quiet());
    } else {
        title = "Commit Bird account";
        message = "Sign in for included transcription. No payment, AI subscription or personal API key is needed for this option. Local projects and your GitHub login stay separate.";
        row = row.child(button("accountSignIn", "Sign in or create account", SignIn).primary());
    }
    panel = panel.child(div().font_weight(crate::theme::WEIGHT_NAME).child(title));
    if !state.label.is_empty() {
        panel = panel.child(kit::help(state.label.clone()));
    }
    panel.child(kit::help(message)).child(row)
}
