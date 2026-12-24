# GitHub workspaces on the landing page

**Approved design · Switcher with gold wings · Windows app**

The [interactive example](../src/components/WorkspaceSwitcher.tsx) runs entirely in the browser. Amber and Tide start on the rail so visitors can switch between two existing boards immediately. The wings beside the Commit Bird lift on first view and when a visitor clicks or taps to change workspaces. Keyboard controls and reduced motion show the result immediately.

| Fictional account | Existing workspaces                                        | Available to add |
| ----------------- | ---------------------------------------------------------- | ---------------- |
| `mira-commit-bird-demo`  | `amber-demo` with Checkout and `tide-demo` with Storefront | `fern-demo`      |
| `leo-commit-bird-demo`   | None                                                       | `coast-demo`     |

Use **Add workspace** or **+** to open the inline picker. It shows the organizations for the selected account. New workspaces start empty. **Done** or Escape restores the prior view. Replay restores the initial rail and Amber board. The [fixture](../src/content/workspaces.ts) supplies every identity at build time. The [browser script](../src/workspaces.ts) changes only local page state.

## Privacy and scope

Use only the fictional fixture above. The demo never queries GitHub, reads the installed app or uses a local account, token or avatar cache. Keep account selection, workspace membership and board contents in memory. The installed app uses GitHub CLI sign-in for optional GitHub workspaces. Adding a workspace and publishing a ticket are separate actions.

## Acceptance checks

- Adding Fern or Coast selects its tile and opens an empty board. The checkout ticket stays in Amber. Switching back restores it. Dismiss, reopen, repeated Add attempts and replay never duplicate a tile.
- In an offline browser with the local site available, the entire example works. Inspect network requests on load, Add, switch and replay. There are no account lookups, avatar requests, sign-in redirects, storage writes or external calls.
- Audit rendered copy, image pixels, metadata, alt text, tooltips, filenames and shipped fixture data against the invented values above. Reject any unexplained identity or path. Do not query real accounts to create a comparison list.
- Test keyboard-only use, focus restoration, reduced motion, disabled JavaScript, 200% zoom and widths of 320, 390, 768, 1024 and 1440 px. Verify the cinematic examples and existing product controls still work.

## Native references

Read these paths on the `rust-app` branch. They document behavior and visual structure only.

| Source under `rust/crates/`                                   | What it establishes                                                                                                       |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `app/src/ui/shell/rail.rs` and `app/src/ui/shell/places.rs`   | Home, workspace tiles, initials, active marker, Add workspace and navigation to Board.                                    |
| `app/src/ui/github.rs`                                        | Account line or selector, candidate groups, organization roles and Add versus Added.                                      |
| `app/src/workbench.rs` and `core/src/workbench/workspaces.rs` | The selected workspace, successful dismissal and the distinction between account, organization, owner and local Personal. |
| `app/src/shots.rs`, case `S29`                                | Synthetic two-account chooser for comparison with the desktop UI.                                                         |
