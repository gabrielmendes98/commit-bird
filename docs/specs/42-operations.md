# 42 · Monitoring, crash reporting and incident recovery

[Launch plan](README.md) · [release](10-release.md) · [privacy](08-privacy.md)

Detect outages and control cost without collecting meeting content.

## Acceptance

- [ ] **OPSREADY-01** Monitor aggregate availability, authentication, speech dispatch, stuck jobs and backup freshness. Set thresholds, owners, escalation and an opt-in path for redacted crash reports.
- [ ] **OPSREADY-02** Rehearse database restore, provider outage, key rotation, lost deployment and withdrawal. Verify alerts arrive, no private content appears and recovery meets the declared targets.

## Incident exercises

Use staging and synthetic data. Trigger the [aggregate monitor](../../service/ops/status.py), disconnect the database, interrupt a job and restore from a backup. Compare dispatch counters with the provider before enabling speech. Confirm the assigned operator receives and acknowledges each alert. Record elapsed time from the first symptom to recovery.

Test a crash report containing a fake transcript marker and a fake credential. Confirm opt-out sends nothing and opt-in removes both values. Rehearse withdrawal using [spec 39](39-update-discovery.md).

## Verification and release decision

Record drill timelines, thresholds, acknowledged alerts, restore measurements and follow-up owners.

Pending. Record the owner, candidate, environment, test outcome and any exception before sign-off.
