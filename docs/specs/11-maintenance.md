# DOC · Repository maintenance and documentation

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L97-L100)

## Starting point

An earlier [cleanup](https://github.com/gabrielmendes98/commit-bird/commit/4fde18c129f386258cecd3f4d2e9b6c59e3c700e) removed old Electron tooling, design experiments and unused desktop state. Recheck remaining candidates against actual consumers and a clean build.

Start the repository audit now. Update customer instructions as features ship. Keep earlier measurements dated and link new evidence from the corresponding spec.

## Acceptance criteria

- [ ] **DOC-01 · Dependency audit** — Trace dependencies and tools through Rust features, OS-specific modules, Node scripts, native helpers, tests, packaging and CI. For each proposed removal record its consumers or evidence of no use, then run affected builds.
- [ ] **DOC-02 · Assets and legacy references** — Check duplicate screenshots, generated brand exports, stale migration comments and old branch instructions. Preserve fixtures, vendored assets and installer tooling with live consumers. Confirm fresh builds contain all linked assets and no generated output needs committing.
- [x] **DOC-03 · Documentation index** — Make the root guide point to supported installation, first meeting, accounts, billing, troubleshooting, contributor setup, tests and release operations as each becomes available. Keep a single maintained procedure for each task and validate links.
- [ ] **DOC-04 · Fresh checkout** — From empty Windows and Mac workspaces follow the documented commands with locked dependencies. Build the app, site and packages without relying on an old output folder or personal profile. Record exact tool versions, failures and unexpected tracked changes.
- [ ] **DOC-05 · Troubleshooting** — Document recovery for denied permissions, silent audio, provider errors, failed checkout, paid-but-locked access and installer warnings. Have another tester follow each path and locate the build version and redacted diagnostic export.

## How to verify

Compare a fresh checkout against the supported platform matrix. Record commands, exit codes, broken links and a list of reviewed removal candidates. A locally generated directory is not evidence that its contents belong in source control.

## Implementation references

[Root guide](../../README.md) · [Desktop architecture](../../rust/docs/ARCHITECTURE.md) · [Regression fixtures](../../rust/parity/README.md) · [Site build](../../site/README.md) · [Release checks](10-release.md)

## Evidence

**DOC-04 · Build reports.** Each CI job runs the [checkout check](../../scripts/check-build.cjs) after its tests or packaging steps. The JSON line records the source commit, platform, architecture, OS release and tool versions. Git must report no staged or unstaged changes to tracked files. Untracked outputs stay untouched. The browser and database tests report their own runtime versions. Check the surrounding job log for the exact commands and exit status, including any failure before the report. The [fixture tests](../../tests/check-build.test.cjs) cover edits, deletions and untracked files. Use the [full rehearsal](../../rust/TESTING.md#windows-regression-suite) to build the site in both desktop jobs as well.

### Fresh checkouts on 25 December 2026

All seven reports on `67dbf49` matched the checkout commit and recorded **zero tracked changes**, including the failed test job. The job links contain the individual commands. The two desktop jobs used Rust and Cargo 1.101.0. The installer and Linux service used 1.100.1.

| Fresh runner | Versions | Result |
| --- | --- | --- |
| [Windows x64 tests](https://github.com/gabrielmendes98/commit-bird/actions/runs/51821422009/job/160209032679) | Windows 10.0.26100, Git 2.56.1.windows.2, Node 22.24.0, npm 10.9.9, Python 3.12.10 | Check and Clippy passed. One console resize comparison failed. |
| [Windows x64 package and install](https://github.com/gabrielmendes98/commit-bird/actions/runs/51821161434) | Same Windows, Git and Node, npm 10.9.9 for packaging, PowerShell 7.6.11 for installation | Unsigned package, installation, shortcuts, onboarding and removal passed. |
| [Mac arm64 tests and bundle](https://github.com/gabrielmendes98/commit-bird/actions/runs/51821422009) | macOS 26.7.3, Git 2.56.1, Xcode 26.6, Swift 6.3.3, Python 3.15.3. Tests used Node 24.24.0 and npm 11.21.3. Packaging used Node 22.24.0 and npm 10.9.9. | 1,014 Rust tests and 19 root tests passed. Two opt-in tests skipped. All 15 package launch checks passed. Local speech reported unsupported. |
| [Linux x64 API and site](https://github.com/gabrielmendes98/commit-bird/actions/runs/51821129235) | Kernel 7.0.0-1020-azure, Git 2.56.1, Node 22.23.5, npm 10.9.9, Chrome 158.0.8127.88, Python 3.12.3 and PostgreSQL 17.12 for the API | Both jobs passed. |

See the [desktop follow-up](desktop-evidence.md#windows-rendering-and-resize-checks) for the failure and local checks. The [site job on `62bc741`](https://github.com/gabrielmendes98/commit-bird/actions/runs/51824284938/job/160218152792) caught the missing `--locked` flag in the site's copy of the launch commands. The desktop and installer rehearsals were cancelled to restart on a common corrected revision. The root tests now run the same facts check before packaging. Site builds on both desktop platforms remain to be verified.

The [guide index](../../README.md#find-a-guide) links installation, meetings, accounts, billing, support, contributor tests and release checks. The [guide link test](../../tests/guide-links.test.cjs) checks local paths against Git and looks up Markdown headings, including links in the desktop and website guides. The [troubleshooting guide](../troubleshooting.md) documents recovery and local report export. DOC-05 still needs an independent walkthrough of actual installations and live services.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
