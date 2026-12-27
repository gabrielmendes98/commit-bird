use crate::account::{
    Command, Status,
    client::{Access, Billing},
};
use crate::controller::{Action, Store};
use crate::model::AppState;
use crate::ui::{kit, probe::probe, workspace::WorkspaceView};
use gpui_kit::*;

/// Check current drafts at activation, including when returning from browser sign-in.
pub(super) fn manage(view: &WorkspaceView, cmd: Command, cx: &mut App) -> Result<(), String> {
    let state = &view.store.read(cx).state;
    if state.work_locked() {
        return Ok(());
    }
    if cmd.changes_profile() {
        if view.settings_changed(state, cx) {
            return Err("Save or reset your settings before changing profiles.".into());
        }
        if view.has_unsaved_edits(None, cx) {
            return Err("Save or discard your edits before changing profiles.".into());
        }
        if let Some(reason) = view.store.read(cx).profile_blocker() {
            return Err(reason.into());
        }
    }
    Store::dispatch(&view.store, Action::Account(cmd), cx);
    Ok(())
}

/// The account in Settings, with the plans.
pub(super) fn section(view: &WorkspaceView, state: &AppState) -> Div {
    panel(&state.account, true, |cmd| {
        let weak = view.view.clone();
        Box::new(move |_, _, cx| {
            let _ = weak.update(cx, |view, cx| {
                if let Err(reason) = manage(view, cmd, cx) {
                    view.store.update(cx, |s, cx| s.notify_user(reason, true, cx));
                }
            });
        })
    })
}

fn title_case(plan: &str) -> String {
    let mut letters = plan.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// A length of time in whole minutes, or in seconds when less than one is left.
fn length(seconds: u64) -> String {
    match (seconds / 3600, seconds % 3600 / 60) {
        (0, 0) => format!("{seconds} s"),
        (0, minutes) => format!("{minutes} min"),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// "1,500 AI answers".
fn answers(count: u64) -> String {
    let digits = count.to_string();
    let mut grouped = String::new();
    for (n, digit) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("{grouped} AI answer{}", if count == 1 { "" } else { "s" })
}

/// What the plans on sale include, in the words of the account page. An older
/// service doesn't say, and one without AI answers names only transcription.
fn included(billing: &Billing) -> Option<String> {
    let with_answers = !billing.answers.is_empty();
    let each = billing.plans.iter().map(|plan| {
        let time = format!("{} {}", title_case(plan), length(*billing.included.get(plan)?));
        if !with_answers {
            return Some(time);
        }
        Some(format!("{time} of transcription and {}", answers(*billing.answers.get(plan)?)))
    });
    let each = each.collect::<Option<Vec<_>>>()?.join(", ");
    let what = if with_answers { "Per month" } else { "Transcription per month" };
    Some(format!("{what}: {each}."))
}

/// What the account has now, until when, and who pays for it.
fn facts(access: &Access, billing: &Billing) -> Vec<(&'static str, String)> {
    let status = billing.status.as_deref();
    let plan = title_case(&access.plan);
    let plan = match status {
        Some("trialing") => format!("{plan}, trial"),
        Some("past_due") => format!("{plan}, payment failed"),
        Some("unpaid") => format!("{plan}, stopped after a failed payment"),
        Some("incomplete") => format!("{plan}, payment not finished"),
        Some("paused") => format!("{plan}, subscription paused"),
        _ => plan,
    };
    let mut rows = vec![("Signed in as", access.email.clone()), ("Plan", plan)];
    let day = |at: chrono::DateTime<chrono::Utc>| at.format("%b %-d, %Y (UTC)").to_string();
    if let Some(at) = billing.ends {
        rows.push(("Ends on", format!("{}, then Free", day(at))));
    } else if let Some(at) = billing.renews {
        let trial = status == Some("trialing");
        rows.push((if trial { "Trial ends on" } else { "Renews on" }, day(at)));
    }
    if !access.billing_owner {
        rows.push(("Paid by", "Another account".into()));
    } else if status.is_some() {
        rows.push(("Paid by", "You".into()));
    }
    rows.push((
        "Included transcription",
        format!(
            "{} left of {}. Resets on {}.",
            length(access.remaining_seconds),
            length(access.included_seconds),
            access.resets()
        ),
    ));
    rows.push(("Transcribed by", access.speech_provider.clone()));
    if let Some(all) = access.included_answers {
        let left = access.remaining_answers.unwrap_or(0);
        rows.push(("Included AI answers", match all {
            0 => "None on this plan".into(),
            _ => format!("{left} left of {all}. Resets on {}.", access.resets()),
        }));
        if let Some(provider) = access.answer_provider.clone().filter(|_| all > 0) {
            rows.push(("Answered by", provider));
        }
    }
    rows
}

/// A payment that needs the user, and where to fix it.
fn payment_problem(status: Option<&str>) -> Option<&'static str> {
    match status? {
        "past_due" => {
            Some("The last payment for your plan failed. Update your card in Manage billing.")
        }
        "unpaid" => {
            Some("Your plan stopped because a payment failed. Check it in Manage billing.")
        }
        "incomplete" => {
            Some("Your payment isn't finished. Choose the same plan to finish it.")
        }
        "paused" => Some("Your subscription is paused. Check it in Manage billing."),
        _ => None,
    }
}

/// `plans` adds the plan and billing buttons. First-run setup leaves them out.
pub(super) fn panel(state: &Status, plans: bool, act: impl Fn(Command) -> kit::Click) -> Div {
    use Command::*;
    let mut row = div().flex().flex_wrap().gap(px(8.));
    let button = |id: &'static str, label: &'static str, cmd| {
        kit::button(id, label).raised().probe(id).on_click(act(cmd))
    };
    let mut panel = div().flex().flex_col().gap(px(8.)).mb(px(24.));
    let mut buy = div().flex().flex_wrap().gap(px(8.));
    let mut offer: Option<SharedString> = None;
    let title;
    let message;
    if state.busy {
        title = "Commit Bird account";
        message = if state.signing {
            "Finish signing in in your browser, then come back here."
        } else if state.paying {
            "Opening Stripe in your browser…"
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
        message = if state.access.as_ref().is_some_and(|a| a.included_answers.is_some()) {
            "Included transcription sends meeting audio to Commit Bird and its speech provider. Included AI answers send your question and the meeting text it needs to Commit Bird and its AI provider. On every plan, code changes need your own Claude Code or Codex subscription. Sign out to switch profiles. Save edits before restarting."
        } else {
            "Included transcription sends meeting audio to Commit Bird and its speech provider. On every plan, code changes need your own Claude Code or Codex subscription. Sign out to switch profiles. Save edits before restarting."
        };
        if let Some(billing) = state.billing.as_ref().filter(|_| plans) {
            for (n, plan) in billing.plans.iter().enumerate() {
                let id = SharedString::from(format!("accountBuy:{plan}"));
                buy = buy.child(
                    kit::button(id.clone(), format!("Get {}", title_case(plan)))
                        .primary()
                        .probe(id)
                        .on_click(act(Buy(n))),
                );
            }
            if billing.manage {
                buy = buy.child(button("accountBilling", "Manage billing", ManageBilling));
            }
            offer = if !billing.plans.is_empty() {
                let price = "Plans open in your browser. Stripe shows the price before you pay.";
                Some(match included(billing) {
                    Some(included) => format!("{included} {price}").into(),
                    None => price.into(),
                })
            } else if billing.manage {
                Some("Change or cancel your plan, update your card and find invoices in Manage billing.".into())
            } else if state.access.as_ref().is_some_and(|a| a.billing_owner) {
                Some("Plans aren't available yet.".into())
            } else {
                None
            };
        } else if plans && state.access.is_some() {
            offer = Some("Plans could not be loaded. Choose Refresh usage to try again.".into());
        }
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
    if let Some(access) = state.access.as_ref().filter(|_| !state.confirming) {
        let billing = state.billing.clone().unwrap_or_default();
        let status = billing.status.as_deref();
        let rows = facts(access, &billing).into_iter().map(|(name, value)| {
            div()
                .relative()
                .flex()
                .gap(px(12.))
                .child(probe(format!("accountFact:{name}")))
                .child(kit::help(name).flex_none().w(px(170.)))
                .child(kit::help(value).flex_1().text_color(crate::theme::strong()))
        });
        panel = panel.child(div().flex().flex_col().gap(px(4.)).children(rows));
        let problems = payment_problem(status).map(str::to_owned);
        for problem in problems.into_iter().chain(access.blocked()) {
            panel = panel.child(kit::banner(kit::Tone::Warn, problem));
        }
    }
    if !state.label.is_empty() {
        panel = panel.child(kit::help(state.label.clone()));
    }
    if let Some(offer) = offer {
        panel = panel.child(buy).child(kit::help(offer));
    }
    panel.child(kit::help(message)).child(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_plan_names_its_payer_and_what_to_do_about_a_payment() {
        let mut access: Access = serde_json::from_value(serde_json::json!({
            "id":uuid::Uuid::nil(), "email":"alice@example.test", "plan":"plus", "state":"active",
            "remainingSeconds":1625, "includedSeconds":1800, "speechProvider":"Example",
            "resetsAt":"2027-01-01T00:00:00Z", "billingOwner":true
        }))
        .unwrap();
        let row = |access: &Access, billing: &Billing, name| {
            let mut rows = facts(access, billing).into_iter();
            rows.find(|r| r.0 == name).map(|r| r.1)
        };
        let find = |access: &Access, status: Option<&str>, name| {
            let status = status.map(str::to_owned);
            row(access, &Billing { status, ..Billing::default() }, name)
        };
        assert_eq!(find(&access, Some("active"), "Plan").unwrap(), "Plus");
        assert_eq!(find(&access, Some("active"), "Paid by").unwrap(), "You");
        assert_eq!(find(&access, None, "Paid by"), None);
        assert_eq!(
            find(&access, None, "Included transcription").unwrap(),
            "27 min left of 30 min. Resets on Jan 1 (UTC)."
        );
        for (seconds, text) in [
            (0, "0 s"),
            (59, "59 s"),
            (60, "1 min"),
            (3_599, "59 min"),
            (3_600, "1 h"),
            (107_999, "29 h 59 min"),
            (360_000, "100 h"),
        ] {
            assert_eq!(length(seconds), text);
        }
        // The hours per plan are left out when the service doesn't send them all.
        let sale = |seconds: serde_json::Value| -> Billing {
            serde_json::from_value(serde_json::json!({"plans":["plus","pro"], "includedSeconds":seconds})).unwrap()
        };
        assert_eq!(
            included(&sale(serde_json::json!({"plus":108_000, "pro":360_000}))).as_deref(),
            Some("Transcription per month: Plus 30 h, Pro 100 h.")
        );
        assert_eq!(included(&sale(serde_json::json!({"plus":108_000}))), None);
        assert_eq!(included(&serde_json::from_str(r#"{"plans":["plus"]}"#).unwrap()), None);
        let mut both = sale(serde_json::json!({"plus":108_000, "pro":360_000}));
        both.answers = [("plus".into(), 1), ("pro".into(), 1_500)].into();
        assert_eq!(
            included(&both).as_deref(),
            Some("Per month: Plus 30 h of transcription and 1 AI answer, Pro 100 h of transcription and 1,500 AI answers.")
        );
        both.answers.remove("pro");
        assert_eq!(included(&both), None);
        assert_eq!((answers(999), answers(1_234_567)), ("999 AI answers".into(), "1,234,567 AI answers".into()));
        // Nothing about AI answers where the service has none.
        const ANSWERS: &str = "Included AI answers";
        assert_eq!(find(&access, None, ANSWERS), None);
        access.included_answers = Some(500);
        access.remaining_answers = Some(12);
        access.answer_provider = Some("Example".into());
        assert_eq!(find(&access, None, ANSWERS).unwrap(), "12 left of 500. Resets on Jan 1 (UTC).");
        assert_eq!(find(&access, None, "Answered by").unwrap(), "Example");
        access.included_answers = Some(0);
        assert_eq!(find(&access, None, ANSWERS).unwrap(), "None on this plan");
        assert_eq!(find(&access, None, "Answered by"), None);
        access.included_answers = None;
        // The dates as the service sends them. An odd one is left out.
        let dated = |status: &str, renews: &str, ends: &str| -> Billing {
            serde_json::from_value(serde_json::json!({
                "plans":["pro"], "manage":true, "status":status, "renewsAt":renews, "endsAt":ends
            }))
            .unwrap()
        };
        const DAY: &str = "2027-02-03T23:59:00Z";
        for (billing, name, value) in [
            (dated("active", DAY, ""), "Renews on", "Feb 3, 2027 (UTC)"),
            (dated("trialing", DAY, ""), "Trial ends on", "Feb 3, 2027 (UTC)"),
            (dated("active", "", DAY), "Ends on", "Feb 3, 2027 (UTC), then Free"),
        ] {
            assert_eq!(row(&access, &billing, name).as_deref(), Some(value));
            assert!(billing.manage && billing.plans == ["pro"]);
            let names = ["Renews on", "Trial ends on", "Ends on"];
            assert_eq!(names.iter().filter(|n| row(&access, &billing, n).is_some()).count(), 1);
        }
        assert_eq!(facts(&access, &dated("active", "soon", "")).len(), 5);
        for status in ["past_due", "unpaid", "paused", "incomplete"] {
            assert_ne!(find(&access, Some(status), "Plan").unwrap(), "Plus");
            assert!(payment_problem(Some(status)).is_some(), "{status}");
        }
        for status in [None, Some("active"), Some("trialing"), Some("new_status")] {
            assert_eq!(payment_problem(status), None);
        }
        access.billing_owner = false;
        assert_eq!(find(&access, None, "Paid by").unwrap(), "Another account");
    }
}
