# OPS · Continuous integration and release operations

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L102-L117)

## Starting point

GitHub Actions already runs Rust validation and builds a macOS preview. Full Windows desktop regression, Intel Mac selection and Windows installer validation have manual controls. A green default job does not cover the release matrix.

Begin with OPS-01 and OPS-08. Exercise the delivery pipeline in staging before production. D5 defines release roles and update channels. D7 records thresholds, incident owners and the release decision.

## Acceptance criteria

- [ ] **OPS-01 · CI triggers** — Cover Rust, native helpers, root tests, packaging scripts, site, service, lockfiles and workflows in pull request checks. Verify a change limited to each path runs the relevant jobs. Pin release tools, use locked installs and keep production credentials out of untrusted jobs.
- [ ] **OPS-02 · Service and site tests** — Run site build, type, formatting, fact and download tests. Add migrations, API compatibility, cross-account denial, login expiry and Stripe lifecycle cases as the service lands. Record required checks for main.
- [ ] **OPS-03 · Desktop regressions** — Before tagging, run Rust workspace, root Node, native helper, hidden desktop, Mac desktop, packaging and selected architecture checks on one source commit. Report skipped or blocked suites individually. Include the new navigation, migration, sidebar, appearance and permission checks alongside MEET and WORK. Record native permission and appearance results separately from simulations.
- [ ] **OPS-04 · Staging deployment** — Deploy migrations, API and site in a documented compatible order. Test public endpoints, browser callbacks and Stripe test events using older and current desktop clients. Rehearse rollback with a populated staging database.
- [ ] **OPS-05 · Protected release** — Build from a protected version tag on restricted runners. Sign Windows and notarize macOS. Run clean-install checks against the exact artifacts. Block publication if a required job fails or any checksum changes.
- [ ] **OPS-06 · Release evidence** — For every platform retain commit, version, architecture, checksums, signature and notarization results, reports and release notes. Promote the tested bytes. Verify anonymous download access on both platforms before updating site metadata.
- [ ] **OPS-07 · Release channels** — Separate preview from stable downloads and updater metadata. Simulate a failed signing step, partial upload and failed site deploy. The previous stable version remains reachable throughout recovery.
- [ ] **OPS-08 · Monitoring and support** — Monitor downloads, sign-in, checkout, event lag, paid access activation, crash rate and hosted usage costs where applicable. Assign thresholds and an alert recipient. Exercise a failed payment-to-access update with redacted identifiers.
- [ ] **OPS-09 · Recovery drill** — Restore a backup into an isolated environment, reconcile Stripe state, rotate test credentials and withdraw a test release. Verify the previous supported client can reconnect. Record recovery times, lost data if any and follow-up work.
- [ ] **OPS-10 · Beta and release decision** — First-time Windows and Mac testers install, complete permission onboarding, sign in, activate a test plan, save and reopen a meeting recorded with consent, manage billing and cancel. Returning users upgrade a populated profile and reopen their projects and meetings. Repeat affected paths after fixes. Record blockers, the release owner’s decision and who will monitor the first purchases and renewals.

## How to verify

Follow the [test guide](../../rust/TESTING.md) from a clean checkout. Run `npm test` at repository root. Use a new output directory for each Windows run from `rust/`.

```powershell
cargo build --workspace --locked
cargo test --workspace --locked --no-fail-fast
python e2e/run_regression.py target/debug target/regression-01
```

Use the [macOS test steps](../../rust/TESTING.md#macos) on each supported architecture. Keep synthetic, native desktop, hardware and installed-package results separate. If a test helper is quarantined, record the block and use an approved clean runner. Do not suppress endpoint protection.

For release review link the exact reports, staging rehearsal, consented beta results, rollback target, known limitations and owner decision. Verify the live configuration, transactional email, public downloads, support and payout readiness before enabling sales.

After launch, record the first separately authorized live purchase, activation and billing management result. Monitor the first renewals and assign follow-up for failures in the [launch checklist](../../TODO.md).

## Implementation references

[Rust validation](../../.github/workflows/rust-validation.yml) · [Installer workflow](../../.github/workflows/windows-installer.yml) · [Regression runner](../../rust/e2e/run_regression.py) · [Readiness baseline](../rust-app-readiness.md)

## Pull request checks

| Changes | Expected checks |
| --- | --- |
| Desktop Rust workspace, native helpers, packaging scripts or root dependencies | Rust desktop validation on Windows and macOS, plus a Mac preview |
| Windows installer scripts, packaging dependencies, shared native inputs or installer workflow | Build an unsigned preview and install it on a clean runner. Pull request runs cannot select the signed release path. |
| Service, migrations, authentication pages or their locked dependencies | Service tests, PostgreSQL upgrade and recovery, and headless browser sign-in and reset |
| Site, app facts, guide links, scripts, root tests or workflow files | Root tests, site formatting, download fixtures, fact checks, build, type checking and built-page browser checks |

The [checkout check](../../scripts/check-build.cjs) records the revision and tool versions in each job log. It fails the job if tracked files changed or if the checkout differs from the workflow revision. For a local check from a clean checkout, run `node scripts/check-build.cjs desktop` from the repository root. The other targets are `api`, `website`, `windows-package`, `windows-install` and `mac-package`.

The [workflow coverage test](../../tests/workflow-coverage.test.cjs) exercises each positive filter with a single path and verifies action pins, read-only permissions, checkout credential removal and the installer preview gate. Run `npm test` at the root. Actual repository protection rules and one-change pull request evidence remain separate checks. A release still needs the signed candidate and device evidence above.

## Evidence

**OPS-04 · Partial.** The [deployment order](../../service/README.md#deployment-order) separates offline configuration checks, migration, read-only verification and API startup. The [contract test](../../service/tests/contract.py) exercises wrong environments, incomplete restores, changed migration history and startup without migrations. The [recovery drill](../../service/tests/restore.py) runs the API against a populated local restore. Public staging, compatible desktop versions, site rollout, Stripe test events and a hosted rollback still need evidence.

**OPS-08 · Partial.** The [aggregate monitor](../../service/README.md#read-only-operations-check) reports usage, in-flight reservations, stalled uploads, session counts and deletion backlog. The [PostgreSQL drill](../../service/tests/restore.py) verifies thresholds, UTC month boundaries, the output allowlist and unavailable state using restored synthetic data. Live routing, crash reports, downloads, provider costs and payment monitoring still require connected environments and agreed policies.

[Free beta accounts and transcription](account-evidence.md) records local verification, data handling and remaining hosted checks.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
