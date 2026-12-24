# Desktop UX verification · Windows x64

Local development builds, 24 December 2026. No installer was published. Results cover the merged Windows build based on Gabriel’s branding commit `4ac81d4`. The desktop harness uses a hidden desktop, disposable profiles, synthetic audio and mock services.

## What changed

- The [main window](../../rust/docs/UI.md) has one sidebar. Saved meetings are available through search and the full list. Projects select their repository owner directly. Existing owner associations remain on disk to preserve account boundaries. Board, pull requests and Code still use that owner context.
- Back and Forward keep a bounded list of destinations in memory. Navigation checks for edits and restores existing Code tabs without launching a command.
- First launch and permission changes use a device access screen. Appearance offers Light, Dark and Auto.
- Meeting follow-up exposes the target folder and personal coding tool before starting work. This UX does not verify a paid Claude or Codex subscription.

## Local evidence

Run the Rust commands from `rust/`. For the desktop harness, pass a new output directory to `python -B e2e/run_regression.py target/debug target/new-run` and append the case names. Run time-sensitive cases serially to avoid competing for Windows shortcuts.

| Check | Result |
| --- | --- |
| Locked Windows debug build | Passed |
| `cargo test --workspace --locked --no-fail-fast` | 1,002 passed. The optional GitHub avatar test passed separately. |
| All-target workspace check and Clippy | Passed with lint warnings |
| Windows desktop regression | 1,875 checks across 29 suites, including the Code rerun and 25 simulated update checks |
| Debug upgrade and rollback from each legacy executable name | 9/9 each |
| Site production build, download checks and local desktop release test | Passed |

The first full desktop run passed 28 suites and reported one Code shutdown failure. A Git process that started before the test had a parent ID Windows had reused. The harness now compares creation times while retaining processes whose times cannot be queried. The isolated Code rerun passed 191/191 on the same app binary.

## Still required before release

- Confirm the launch name, domain control and renewal, and staffed support address with the owner. Cloudflare MX records resolved during the local check. The apex website and www did not resolve to a working site. Verify production links, downloads and a live support exchange.
- Run signed Windows installer upgrades and rollback with installed credentials. This host had no eligible Windows signing certificate. Repeat with notarized builds on Intel and Apple silicon Macs. Verify native permission denial, revocation, recovery, system appearance, keyboard access and fullscreen layouts on both platforms.
- Check existing multi-account profiles against real repository roles, account changes, removed destinations and draft recovery. Verify provider sign-in and billing separately from mock CLI behavior. Refresh affected screenshots against the release build.
- Keep the [brand checklist](18-brand.md) and the individual UX acceptance criteria open until packaged evidence is recorded.
