# 37 · Transcription provisioning and cost protection

[Launch plan](README.md) · [billing](04-billing.md) · [meetings](06-meetings.md)

Keep the free beta within a funded allowance even when many accounts use speech at once. No automatic change to a personal provider.

## Acceptance

- [x] **BUDGET-01** Enforce the existing per-user limits plus one shared UTC monthly dispatch limit across replicas. Reserve at least ten seconds per provider attempt against the shared cap. A zero limit pauses included uploads. A missing hosted limit blocks startup. Reject duplicates and over-budget requests before provider contact.
- [x] **BUDGET-02** Retain conservative dispatch accounting through failures, restarts and account deletion. Release personal reservations after provider failure. Distinguish a service pause from exhausted personal minutes. Expose aggregate usage for alerts without user data.
- [ ] **BUDGET-03** Activate only after the funding owner approves a provider and limits. Verify a real test upload, alert delivery and usage totals in the approved environment.

## Operating procedure

1. Select the provider independently for staging and production. Record the funded maximum with the owner. Keep `BIRD_SPEECH_BUDGET_SECONDS=0` until approval. Never infer a production allowance from example values.
2. Use a synthetic clip. A one-second upload uses five personal seconds and ten dispatch seconds. A provider failure returns the five personal seconds. The dispatch debit remains because the upstream request may have incurred a charge.
3. With one dispatch remaining, race two accounts on separate replicas. Exactly one reaches the provider. Confirm rejection leaves no account reservation. Recheck after restart, after deleting the account and across the UTC month boundary.
4. Alert before exhaustion and compare totals with the provider dashboard. The local cap counts attempted audio duration. Provider-side spending controls remain necessary. Pause all replicas before reconciling a restored snapshot. Repeat the funded smoke test only after confirming the restored balance.

## Verification and release decision

Use the [speech runbook](../../service/README.md#included-transcription-per-plan). Record measured usage, provider limits, reset time and approved funding. Rehearse with synthetic audio before any authorized live sample.

Track development checks and external sign-off separately in [beta verification](beta-evidence.md).
