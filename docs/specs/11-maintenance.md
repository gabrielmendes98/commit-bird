# DOC · Repository maintenance and documentation

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L97-L100)

## Starting point

An earlier [cleanup](https://github.com/gabrielmendes98/commit-bird/commit/4fde18c129f386258cecd3f4d2e9b6c59e3c700e) removed old Electron tooling, design experiments and unused desktop state. Recheck remaining candidates against actual consumers and a clean build.

Start the repository audit now. Update customer instructions as features ship. Keep earlier measurements dated and link new evidence from the corresponding spec.

## Acceptance criteria

- [x] **DOC-01 · Dependency audit** — Trace dependencies and tools through Rust features, OS-specific modules, Node scripts, native helpers, tests, packaging and CI. For each proposed removal record its consumers or evidence of no use, then run affected builds.
- [x] **DOC-02 · Assets and legacy references** — Check duplicate screenshots, generated brand exports, stale migration comments and old branch instructions. Preserve fixtures, vendored assets and installer tooling with live consumers. Confirm fresh builds contain all linked assets and no generated output needs committing.
- [x] **DOC-03 · Documentation index** — Make the root guide point to supported installation, first meeting, accounts, billing, troubleshooting, contributor setup, tests and release operations as each becomes available. Keep a single maintained procedure for each task and validate links.
- [x] **DOC-04 · Fresh checkout** — From empty Windows and Mac workspaces follow the documented commands with locked dependencies. Build the app, site and packages without relying on an old output folder or personal profile. Record exact tool versions, failures and unexpected tracked changes.
- [ ] **DOC-05 · Troubleshooting** — Document recovery for denied permissions, silent audio, provider errors, failed checkout, paid-but-locked access and installer warnings. Have another tester follow each path and locate the build version and redacted diagnostic export.

## How to verify

Compare a fresh checkout against the supported platform matrix. Record commands, exit codes, broken links and a list of reviewed removal candidates. A locally generated directory is not evidence that its contents belong in source control.

## Implementation references

[Root guide](../../README.md) · [Desktop architecture](../../rust/docs/ARCHITECTURE.md) · [Regression fixtures](../../rust/parity/README.md) · [Site build](../../site/README.md) · [Release checks](10-release.md)

## Evidence

### DOC-01 · Direct dependencies reviewed on 25 December 2026

Reviewed the seven Rust workspace members, the separate room helper, the service and the three npm manifests. The scan included target-specific, development and build dependencies. It compared hyphens in crate names with underscores in Rust imports, then checked candidates against examples, tests, macros, helper scripts and package jobs. There were 340 tracked Rust files in scope. The revised manifests have 108 direct dependency names counted once per Rust package and 17 across the npm packages counted the same way.

| Decision | Evidence |
| --- | --- |
| Remove the core crate's direct `thiserror` entry | All 31 tracked Rust files under [core](../../rust/crates/core/Cargo.toml) lacked a reference. Cargo removed only this edge. The [AI crate](../../rust/crates/ai/src/meeting_agent.rs) still derives `thiserror::Error` for `AgentError`. The resolved version stays in the lockfile. |
| Drop only the unused shared `anyhow` declaration | No manifest inherited it. The app directly declares it for [window creation](../../rust/crates/app/src/windows.rs). The app's dependency and its resolved version remain. |
| Keep platform and example dependencies | The [GPUI example](../../rust/crates/app/examples/spike.rs) imports `global-hotkey`. The [platform crate](../../rust/crates/platform/Cargo.toml) uses it for shortcut parsing. It also uses Windows capture and tray libraries and the Mac keychain. Its [build script](../../rust/crates/platform/build.rs) needs `cc` for two Objective-C sources on macOS. The [Mac build](../../scripts/build-rust-mac-helpers.sh) compiles and signs Swift audio and speech helpers. |
| Keep the room, agent and test tools | The [room protocol](../../rust/crates/rooms/Cargo.toml) is used by both app and mock. The optional [voice helper](../../rust/room-helper/src/call.rs) alone links LiveKit and WebRTC. The [agent feature](../../rust/crates/app/src/agents.rs) gates sending. The [mock binaries](../../rust/crates/mock/Cargo.toml) and [terminal probe](../../rust/crates/term/src/probe.rs) are test inputs. |
| Keep both root npm dependencies | The [bridge](../../scripts/cursor-bridge.cjs) loads the Cursor SDK and [staging](../../scripts/stage-cursor-helper.cjs) includes the matching native package. The [Windows packager](../../scripts/package-windows.cjs) still uses `app-builder-lib` to locate NSIS. |
| Keep site and service tools separate | The site uses React and Vite to [render at build time](../../site/scripts/prerender.mjs), TypeScript and its type packages for checking, [Tailwind and local fonts](../../site/src/index.css), [PostCSS](../../site/scripts/overlay-css.mjs) and Prettier. Each [site](../../site/scripts/test-browser.mjs) and [account](../../service/tests/browser.cjs) browser suite installs Playwright independently. The [service job](../../.github/workflows/service-site.yml) also runs PostgreSQL and Python with psycopg for isolation and restore tests. |

On Windows x64 the locked core build and 225 tests passed, including the parity fixtures. Nothing was skipped. From `rust/` run `cargo build --offline --locked -p commit-bird-core` and `cargo test --offline --locked -p commit-bird-core --no-fail-fast` with cached dependencies. The app's all-feature dependency tree still resolves with `anyhow` 1.0.105. Compare lockfile package records after sorting by name and version. Only the core dependency list changed. The [Linux site and service checks](https://github.com/gabrielmendes98/commit-bird/actions/runs/51825499569) and separate desktop rehearsal on `7182bb9` precede this manifest cleanup.

### DOC-02 · Asset audit on 25 December 2026

The three matching screenshot pairs have separate consumers. The [workspace guide](../commit-bird-workspace.md) uses `transcript.png`, `modes.png` and `saved-meetings.png`. The deployed site uses `shots/window-transcript.png`, `shots/window-modes.png` and `shots/window-history.png` in its public directory. Keep both sets until the guide and website use a shared delivery path. The site also ships copies of the small tile, full tile and light signature. The [asset tests](../../tests/brand-assets.test.cjs) check the copies and the offline guide's local downloads.

The rename left the full tile identical to the standalone bird. Restored the square master from the pre-rename artwork with the current name. The [desktop](../../rust/crates/app/src/assets.rs) and [site overlay](../../site/src/components/OverlayDemo.tsx) still use the untiled symbol. The [exporter](../../brand/commit-bird/export.cjs) rejects a missing background before writing images. The Windows and Mac packagers use the icon sets. Keep the two older monochrome file names for existing links. Their SVG paths match the current silhouettes and their titles differ.

- Starting with just the three masters and exporter, Node 24.11.1 and sharp 0.35.6 reproduced all 77 outputs in a temporary Windows directory, including the updated 1,200 by 630 social preview. The [read-only check](../../brand/commit-bird/README.md#exports) also passed. A symbol substituted for the master and a corrupt ICO both failed the checks in isolated copies.
- An isolated locked website build verified 14 local asset paths, passed type and download checks and exercised four headless layouts in Chrome 159.0.8154.113. The [output check](../../site/scripts/check-assets.mjs) verifies exact case and nonempty files. The [Linux checkout](https://github.com/gabrielmendes98/commit-bird/actions/runs/51825499569/job/160222025760) also verified all 14 paths and left tracked files unchanged. No generated build directory is required in Git.
- The [installer instructions](../windows-release.md) and [site settings](../../site/.env.example) now use `main`. References to the former branches remain in historical comparisons, filenames and regression checks. The older settings and owner references still describe [profile recovery](../../rust/crates/app/src/profile.rs), [shortcut migration](../../rust/crates/core/src/settings.rs) and [saved projects](../../rust/crates/core/src/workbench/settings.rs). Keep those compatibility paths and fixtures.

**DOC-04 · Build reports.** Each CI job runs the [checkout check](../../scripts/check-build.cjs) after its tests or packaging steps. The JSON line records the source commit, platform, architecture, OS release and tool versions. Git must report no staged or unstaged changes to tracked files. Untracked outputs stay untouched. The browser and database tests report their own runtime versions. Check the surrounding job log for the exact commands and exit status, including any failure before the report. The [fixture tests](../../tests/check-build.test.cjs) cover edits, deletions and untracked files. Use the [full rehearsal](../../rust/TESTING.md#windows-regression-suite) to build the site in both desktop jobs as well.

### Fresh checkouts on 25 December 2026

All seven reports on `67dbf49` matched the checkout commit and recorded **zero tracked changes**, including the failed test job. The job links contain the individual commands. The two desktop jobs used Rust and Cargo 1.101.0. The installer and Linux service used 1.100.1.

| Fresh runner | Versions | Result |
| --- | --- | --- |
| [Windows x64 tests](https://github.com/gabrielmendes98/commit-bird/actions/runs/51821422009/job/160209032679) | Windows 10.0.26100, Git 2.56.1.windows.2, Node 22.24.0, npm 10.9.9, Python 3.12.10 | Check and Clippy passed. One console resize comparison failed. |
| [Windows x64 package and install](https://github.com/gabrielmendes98/commit-bird/actions/runs/51821161434) | Same Windows, Git and Node, npm 10.9.9 for packaging, PowerShell 7.6.11 for installation | Unsigned package, installation, shortcuts, onboarding and removal passed. |
| [Mac arm64 tests and bundle](https://github.com/gabrielmendes98/commit-bird/actions/runs/51821422009) | macOS 26.7.3, Git 2.56.1, Xcode 26.6, Swift 6.3.3, Python 3.15.3. Tests used Node 24.24.0 and npm 11.21.3. Packaging used Node 22.24.0 and npm 10.9.9. | 1,014 Rust tests and 19 root tests passed. Two opt-in tests skipped. All 15 package launch checks passed. Local speech reported unsupported. |
| [Linux x64 API and site](https://github.com/gabrielmendes98/commit-bird/actions/runs/51821129235) | Kernel 7.0.0-1020-azure, Git 2.56.1, Node 22.23.5, npm 10.9.9, Chrome 158.0.8127.88, Python 3.12.3 and PostgreSQL 17.12 for the API | Both jobs passed. |

See the [desktop follow-up](desktop-evidence.md#windows-rendering-and-resize-checks) for the failure and local checks. The [site job on `62bc741`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51824284938/job/160218152792) caught the missing `--locked` flag in the site's copy of the launch commands. The desktop and installer rehearsals were cancelled to restart on a common corrected revision. The root tests now run the same facts check. The [corrected build on `0c07100`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51824890230) passed both Linux jobs. On `7182bb9`, the [Windows package and clean installation](https://github.com/gabrielmendes98/commit-bird/actions/runs/51825523323) passed with the same tool versions and zero tracked changes in either job. The [Mac jobs](https://github.com/gabrielmendes98/commit-bird/actions/runs/51825515883) were cancelled before execution because runners were unavailable. The [Windows desktop job](https://github.com/gabrielmendes98/commit-bird/actions/runs/51825515883/job/160222085430) passed on the versions recorded above. It built the site with locked dependencies, completed 29 desktop scenarios and reported zero tracked changes.

On `cbc5b2e`, the [Intel Mac desktop](https://github.com/gabrielmendes98/commit-bird/actions/runs/51829691926/job/160235394403) and [Windows desktop](https://github.com/gabrielmendes98/commit-bird/actions/runs/51829691926/job/160235394758) built the app and site from locked dependencies. Mac used the versions in the package report below with Node 24.20.0 and npm 11.19.0. Windows used the versions in the table above. Mac passed 1,029 Rust tests and Windows passed 1,031. Each skipped two opt-in checks. The [Windows package and install](https://github.com/gabrielmendes98/commit-bird/actions/runs/51829699781) used Rust and Cargo 1.100.1 and the other Windows tools above. The [Linux API and site](https://github.com/gabrielmendes98/commit-bird/actions/runs/51829677210) passed. All seven checkout reports recorded zero tracked changes. This completes the fresh build check. The Windows regression job exited with a failure at [44.32 fps](desktop-evidence.md#windows-rendering-and-resize-checks), below its 50 fps target. The performance check remains open.

The [Intel Mac package on `cbc5b2e`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51829691926/job/160235394720) passed all 15 launch checks with zero tracked changes. It ran macOS 26.7.3 x64, Git 2.55.0, Node 22.24.0, npm 10.9.9, Python 3.14.7, Rust and Cargo 1.101.0, Swift 6.3.3 and Xcode 26.6. The SDK inventory flagged one license entry among 133 packages. The machine reported local speech as unsupported. This job predates the Mac marker scan.

The [guide index](../../README.md#find-a-guide) links installation, meetings, accounts, billing, support, contributor tests and release checks. The [guide link test](../../tests/guide-links.test.cjs) checks local paths against Git and looks up Markdown headings, including links in the desktop and website guides. The [troubleshooting guide](../troubleshooting.md) documents recovery and local report export. DOC-05 still needs an independent walkthrough of actual installations and live services.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
