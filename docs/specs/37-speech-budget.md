# 37 · Transcription provisioning and cost protection

[Launch plan](README.md) · [billing](04-billing.md) · [meetings](06-meetings.md)

Keep the free beta within a funded allowance even when many accounts use speech at once. No automatic change to a personal provider.

## Acceptance

- [ ] **BUDGET-01** Enforce the existing per-user limits plus one shared UTC monthly dispatch limit across replicas. Charge at least ten seconds per attempt. A zero limit pauses included uploads. A missing hosted limit blocks startup. Reject duplicates and over-budget requests before provider contact.
- [ ] **BUDGET-02** Retain conservative dispatch accounting through failures, restarts and account deletion. Release personal reservations after provider failure. Distinguish a service pause from exhausted personal minutes. Expose aggregate usage for alerts without user data.

## Verification and release decision

Use the [speech runbook](../../service/README.md#included-transcription-per-plan). Record measured usage, provider limits, reset time and approved funding. Rehearse with synthetic audio before any authorized live sample.

Track development checks and external sign-off separately in [beta verification](beta-evidence.md).
