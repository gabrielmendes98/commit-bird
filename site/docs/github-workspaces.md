# GitHub workspaces on the landing page

**Approved design · Switcher with gold wings · Windows app**

The [interactive example](../src/components/WorkspaceSwitcher.tsx) replaces the single-account storyboard below. Amber and Tide start on the rail so visitors can switch between two existing boards immediately. The wings beside the Kite lift on first view and when a visitor clicks or taps to change workspaces. Keyboard controls and reduced motion show the result immediately.

| Fictional account | Existing workspaces                                        | Available to add |
| ----------------- | ---------------------------------------------------------- | ---------------- |
| `mira-kite-demo`  | `amber-demo` with Checkout and `tide-demo` with Storefront | `fern-demo`      |
| `leo-kite-demo`   | None                                                       | `coast-demo`     |

Use **Add workspace** or **+** to open the inline picker. It shows the organizations for the selected account. New workspaces start empty. **Done** or Escape restores the prior view. Replay restores the initial rail and Amber board. The [fixture](../src/content/workspaces.ts) supplies every identity at build time. The [browser script](../src/workspaces.ts) changes only local page state.

## Original proposal

Show how someone who works with two teams can add a second GitHub organization, see its own board, then switch back to the first team without losing their place. Use one fictional account for both organizations. Keep Personal visible throughout so the visitor can tell it apart from the GitHub workspaces.

## Placement and copy

Place one compact, interactive example at `#workspaces` after [Decision trail](../src/components/DecisionTrail.tsx) and before setup. A visitor has just seen Leo agree to set up checkout alerts. Show where that task belongs when the same person works across two teams. Keep the hero about meetings.

> **A workspace for _each team._**
>
> Add your GitHub organizations to Meeting Copilot. Switch between their boards and projects from the sidebar.
>
> Windows app · Fictional GitHub account · Try the example

Use **Try the example** as a local control that opens the same example as the rail’s **+**. Keep the example label visible while the dialog is open. No sign-in, link to a profile or request for credentials belongs in the demo.

## Storyboard

| Moment             | What the visitor sees                                                                                                                                                                                    | What they can do                                                                                     |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| 1. Checkout review | The Kite Home tile, Personal, the active amber team tile and **+**. The board header reads `amber-demo`. A single existing ticket reads “Set up checkout error alerts”.                                  | Choose **+ Add workspace**.                                                                          |
| 2. Add workspace   | A dark dialog shows the example account, then **Personal**, **Organizations** and **Shared with you**. Under Organizations, `amber-demo` shows **Owner · Added** and `tide-demo` shows **Member · Add**. | Choose **Add** beside `tide-demo`. **Done** or Escape dismisses the dialog without a change.         |
| 3. Second team     | The dialog closes. A teal tile joins the rail and becomes active. The board header changes to `tide-demo` and the board reads **No tickets yet**.                                                        | Select the amber tile to return to the checkout ticket. Switch to Personal or back to the teal tile. |
| 4. See the result  | The selected tile, workspace name and board always agree. Opening **+** again shows **Added** beside both organizations.                                                                                 | **Replay example** restores the initial demo. Reload also resets it.                                 |

Start on Board so the result matches the native app. One successful Add closes the dialog. To add another organization, reopen it. The example must never suggest that adding a workspace creates an organization, imports all its repositories, moves tickets, publishes issues or uploads the meeting. The existing ticket is sample data, not an automatic consequence of the recap.

## Fictional data only

| Example value    | Role in the scene                                                                                                                                                                    |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `mira-kite-demo` | The only GitHub account. Show the account as a text line. The native account selector appears only when the app has multiple signed-in accounts.                                     |
| Personal         | Local workspace with a P tile and a separate empty board. The Personal group inside the dialog represents the GitHub account’s own repositories, distinct from this local workspace. |
| `amber-demo`     | Existing organization, Owner, amber A tile. Owns the checkout ticket.                                                                                                                |
| `tide-demo`      | Available organization, Member, teal T tile. Starts with an empty board.                                                                                                             |
| Shared with you  | Use the app’s empty message. No additional owner or repository is needed.                                                                                                            |

These strings are invented display values. Never resolve them against GitHub, make them clickable or assume they identify unused handles. Use locally drawn monograms with the app’s initials treatment. No photographs, third-party marks, downloaded avatars or cached organization logos.

Build the example from a small, explicit fixture in the site source. Use the same fixture for all states, accessible text, mobile layouts and review images. Do not open the signed-in desktop app to capture this sequence, even for a blurred background. Do not inspect the machine’s GitHub sessions, environment credentials, Git remotes, workspaces, local files, paths or avatar cache to populate it. Render all review images from the isolated mock. If the fixture is unavailable, fail the build instead of falling back to local discovery.

## Visual direction

- **Desktop** — Use the plum and champagne palette from [Close-up](../src/components/ProductTour.tsx). Lead with a short headline on the left. On the right, frame a tight crop of the native Dark rail, workspace name and board. Let the add dialog replace the board area while the rail stays legible. Keep the active rail marker and the **Added** checkmark visible alongside color.
- **Phone** — Stack the headline and example. Retain the vertical rail. Reflow the organization rows and keep **Add** visible at 320 px. Show one board item at a time. Avoid shrinking a full desktop screenshot to fit.
- **Motion** — On Add, reveal the new tile and move the active marker to it over about 200 ms. Change the board name and contents together. No autoplay, looping tour or second Kite flight. Reduced motion shows the completed state immediately.
- **Controls** — Make the rail buttons and dialog controls keyboard accessible. Give each monogram its workspace name, announce the newly selected workspace and return focus to the selected tile on Add or the opener on dismiss. Keep other window chrome illustrative and out of the tab order.

## Implementation after design approval

1. **Review samples first.** Show the starting board, open dialog and two-team result at 1440 px and 390 px using only the fixture. Confirm that the account, organization and local workspace read as three different concepts.
2. **Build the static example.** Add a component to [LandingPage](../src/LandingPage.tsx), store mock data in `site/src/content/`, and put all visible and accessible copy in [the catalog](../src/lib/i18n.ts). Render the complete two-team example at build time with a legible caption for visitors without JavaScript. Show interactive controls only when they work.
3. **Add local interaction.** Keep the added organizations, active workspace and dialog state in memory. Use native controls and minimal script following the [site conventions](../README.md). Keep the existing JavaScript budget, no React runtime, no storage, no external requests and no GitHub integration on the page. Omit unrelated actions from the cropped example.
4. **Reconcile existing promises.** Clarify “No account” as “No Meeting Copilot account required”. Scope the AI provider statement in **What goes where** to meeting processing. Explain separately that the Windows app uses a GitHub CLI sign-in for optional GitHub workspaces. Adding a workspace reads available choices and saves a local selection. Publishing a ticket is a separate action. Keep the page demo distinct from the installed app.
5. **Verify and review.** Run the production build, formatting, copy scan and the checks below. Share the local preview before release.

## Acceptance checks

- Adding the second team changes the active rail tile and board. The checkout ticket never appears in Personal or the second team. Switching back restores it. Dismiss, reopen, repeated Add attempts and replay never duplicate a tile.
- In an offline browser with the local site available, the entire example works. Inspect network requests on load, Add, switch and replay. There are no account lookups, avatar requests, sign-in redirects, storage writes or external calls.
- Audit rendered copy, image pixels, metadata, alt text, tooltips, filenames and shipped fixture data against the invented values above. Reject any unexplained identity or path. Do not query real accounts to create a comparison list.
- Test keyboard-only use, focus restoration, reduced motion, disabled JavaScript, 200% zoom and widths of 320, 390, 768, 1024 and 1440 px. Verify the cinematic examples and existing product controls still work.

## Native references

Read these paths on the `rust-app` branch. They document behavior and visual structure only.

| Source under `rust/crates/`                                   | What it establishes                                                                                                                       |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `app/src/ui/shell/rail.rs` and `app/src/ui/shell/places.rs`   | Home, workspace tiles, initials, active marker, Add workspace and navigation to Board.                                                    |
| `app/src/ui/github.rs`                                        | Account line or selector, candidate groups, organization roles and Add versus Added.                                                      |
| `app/src/workbench.rs` and `core/src/workbench/workspaces.rs` | The selected workspace, successful dismissal and the distinction between account, organization, owner and local Personal.                 |
| `app/src/shots.rs`, case `S29`                                | Existing synthetic example of the chooser. Use it to check structure. Its two-account fixture differs from the single-account story here. |
