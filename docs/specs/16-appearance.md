# THEME · Light, Dark and Auto

[Technical launch plan](README.md) · [Launch checklist](../../TODO.md#simplify-desktop-navigation-and-first-launch)

## Starting point

In **Settings → Appearance → Theme**, **Light** uses White and **Dark** uses the original plum and gold palette. **Auto** follows the operating system’s app appearance and selects between those two palettes. The app saves one selection in `workbench-settings.json` and defaults to Dark. Existing Dark profiles switch from Graphite to the original palette automatically.

Keep the saved preference separate from the palette in use. A system change while Auto is selected should repaint the app without changing the saved choice or creating an unsaved edit.

## Acceptance criteria

- [ ] **THEME-01 · Selection** — Show exactly Light, Dark and Auto with previews and a visible selected state. Explain that Auto follows the system and show which palette it currently uses. Test mouse and keyboard selection, Settings search, Save settings and Reset. Previewing or discarding an edit leaves the running theme unchanged.
- [ ] **THEME-02 · Existing profiles** — Read legacy preferences before applying a default. Verify each mapping below on first launch, after an unrelated settings change and after restart. Preserve other preferences and coordinate any file conversion with [profile migration](13-workspace-removal.md). A failed save keeps the previous choice active and offers a retry.
- [ ] **THEME-03 · System changes** — In Auto, resolve the system appearance before the first window draws. Follow changes in both directions while the app is open, hidden in the tray or returning from sleep. Recheck when the app returns to the foreground. If the system value is unavailable, use the last known palette or Dark on a cold start and retry when the setting becomes available.
- [ ] **THEME-04 · Explicit choices** — With an opposing system preference, save Light or Dark and restart. Toggle the system appearance twice and verify the explicit choice stays active. Switch back to Auto and confirm it immediately uses the current system setting. An OS change during an unsaved edit must preserve the draft and respect the last saved choice.
- [ ] **THEME-05 · All surfaces** — Apply the resolved palette to the main window, title bar, [header](12-navigation.md), [sidebar](14-sidebar.md), [permission onboarding](17-permission-onboarding.md), Settings, menus, dialogs, companion and all overlay layouts. Refresh app-controlled window and tray icons, including active and paused indicators. Verify that open and newly created windows agree and that changing themes preserves focus, drafts, capture and overlay opacity.
- [ ] **THEME-06 · Terminals and images** — Switch themes while a terminal prints colored text and a reply streams. Refresh cached terminal rows, the caret, selection, code blocks and theme-specific images. Verify that scrollback, selection and the running shell survive. Switch back and check for stale colors or icons.
- [ ] **THEME-07 · Accessibility and help** — Check both palettes for 4.5:1 contrast on normal text and 3:1 on essential control edges and focus indicators. Verify that selection and status are readable without color alone. Test the overlay against light and dark backgrounds at the default opacity. Update the desktop guide, Settings screenshots and screenshot fixtures to use the new labels.

## How to verify

Use these mappings when testing new and existing profiles. Both `original` and `dark` select the same plum palette.

| Stored preference | Expected selection |
| --- | --- |
| `white` or `light` | Light |
| `original` or `dark` | Dark |
| `auto` | Auto, resolved from the current OS setting |
| Missing or unrecognized | Dark |

Run the Rust settings round-trip, palette contrast and terminal redraw tests. Exercise each selection on the [supported desktop configurations](01-desktop.md#how-to-verify) with fresh and upgraded profiles. On Windows vary the app color mode independently of the taskbar. On macOS test both manual changes and a system-scheduled switch. Record the saved choice, system appearance and observed palette before and after each transition. Repeat with the Settings dialog open and during a meeting.

## Implementation references

[Stored preferences](../../rust/crates/core/src/workbench/settings.rs) · [Desktop settings](../../rust/crates/app/src/ui/settings/desktop.rs) · [Theme application](../../rust/crates/app/src/main.rs) · [Palette and contrast tests](../../rust/crates/app/src/theme.rs) · [Image cache](../../rust/crates/app/src/assets.rs) · [Tray](../../rust/crates/app/src/tray.rs) · [Terminal grid](../../rust/crates/app/src/ui/code/grid.rs) · [UI guide](../../rust/docs/UI.md)

## Evidence

**THEME-01 through THEME-05 · 25 December 2026.** [App initialization and refresh](../../rust/crates/app/src/main.rs) keep the last known OS palette separate from saved and draft preferences. The [platform check](../../rust/crates/platform/src/appearance.rs) uses the Windows app setting and the [Mac appearance bridge](../../rust/crates/platform/src/macos/services.m). The app checks before opening windows, on activation and appearance events, on save, and every five seconds even in the tray. A failed read keeps the previous palette or starts in Dark. A failed preference write keeps the active theme and restores the theme draft for retry.

On Windows, 241 core tests passed including all seven preference inputs across an unrelated save and restart. The isolated resolver test passed both transitions, failed reads and explicit selections. Locked desktop test targets compiled and both Python scripts passed syntax checks. The [Mac package job on `81c4e0b`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51837415992/job/160260067764) was cancelled before any launch checks ran.

**THEME-01, THEME-02, THEME-04 and THEME-07 · 26 December 2026.** On Windows, the local build based on `9e17cf6` passed all 18 [desktop appearance checks](../../rust/e2e/hidden_desktop_appearance.py). Preview and Reset preserved the active palette. A blocked save kept Dark active until retry. Light, Dark and Auto each applied and survived a restart. Reviewed the [theme selector](../../brand/commit-bird/screens/theme-settings.png) and the same sample conversation in [Light](../../brand/commit-bird/screens/white.png) and [Dark](../../brand/commit-bird/screens/original.png). Live OS changes, tray and sleep behavior, keyboard checks, live terminal activity, overlay review and [Mac startup checks](../../rust/e2e/macos_desktop.py) remain open.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
