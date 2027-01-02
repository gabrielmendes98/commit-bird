# 43 · Release candidate verification

[Launch plan](README.md) · [desktop](01-desktop.md) · [workspaces](07-workspaces.md)

Test one immutable candidate across the advertised support matrix.

## Acceptance

- [ ] **RC-01** Freeze the commit, package hashes, catalog and migration set. Run clean installs, upgrades, rollback, first-run permissions, audio recovery, browser detection, sharing and real provider checks.
- [ ] **RC-02** Exercise GitHub, Codex and Claude Code on disposable projects with and without tickets, including isolated parallel work. Track regressions by build, impact and owner. Retest repaired areas after every rebuild.

## Sign-off matrix

Use one row per installer and architecture. Record the commit, digest, OS build, language, device models, account type and test time. Link the [signed installations](38-trusted-installers.md), [upgrade results](39-update-discovery.md), [public journey](40-public-downloads.md), [privacy review](41-consent-retention.md) and [recovery drill](42-operations.md).

Distinguish simulated fixtures, hosted tests and physical hardware. A skipped test remains open. Hold an affected build for data loss, account crossover, capture without confirmation or failure to verify the package.

## Verification and release decision

Use the [desktop guide](../../rust/TESTING.md). Record passes, skips, known limits and explicit release or hold decision per architecture.

Pending. Record the owner, candidate, environment, test outcome and any exception before sign-off.
