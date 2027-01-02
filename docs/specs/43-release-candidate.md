# 43 · Release candidate verification

[Launch plan](README.md) · [desktop](01-desktop.md) · [workspaces](07-workspaces.md)

Test one immutable candidate across the advertised support matrix.

## Acceptance

- [ ] **RC-01** Freeze the commit, package hashes, catalog and migration set. Run clean installs, upgrades, rollback, first-run permissions, audio recovery, browser detection, sharing and real provider checks.
- [ ] **RC-02** Exercise GitHub, Codex and Claude Code on disposable projects with and without tickets, including isolated parallel work. Track regressions by build, impact and owner. Retest repaired areas after every rebuild.

## Verification and release decision

Use the [desktop guide](../../rust/TESTING.md). Record passes, skips, known limits and explicit release or hold decision per architecture.

Pending. Record the owner, candidate, environment, test outcome and any exception before sign-off.
