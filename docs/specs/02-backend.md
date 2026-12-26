# API · Backend and infrastructure

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L34-L37)

## Starting point

Profiles, meeting history and provider choices are local today. Account identity, billing and access checks need no meeting content. Follow the [billing spec](04-billing.md#plans) for transcription eligibility. Never use shared backend credentials for code changes.

The [service](../../service/README.md) implements the account and access contract with Axum, PostgreSQL and Supabase Auth. Railway deployment configuration is included. Environment owners and regions remain open in D2.

## Acceptance criteria

- [x] **API-01 · Service and database** — Provide a documented local start, health and readiness checks, and a schema for stable account IDs, billing owners, unique Stripe customer and subscription references, access state and processed event IDs. A database outage makes readiness fail without exposing internals.
- [ ] **API-02 · Environment isolation** — Staging and production use separate stores, provider credentials, callback addresses and email settings. A staging token or billing event cannot alter production data.
- [x] **API-03 · Migrations and restore** — Bootstrap an empty database, upgrade a populated copy, simulate migration failure and restore a backup to an isolated environment. Compare accounts, access and billing event counts and record recovery time.
- [ ] **API-04 · Transport and configuration** — Serve the API over HTTPS. Load secrets outside source control and fail safely on missing configuration. Exercise verification and recovery email delivery, expiry, retry and redaction.
- [ ] **API-05 · Account boundaries** — Specify authenticated session, plan, checkout and billing portal operations. Derive account and billing rights from the verified session. Requests without a valid session or for another owner return no protected data and cause no writes.
- [ ] **API-06 · Resource limits** — Bound costly operations per account and unauthenticated entry point. Test a burst, a useful retry response and normal requests from a second account. Repeating a purchase request creates at most one purchase.
- [ ] **API-07 · Client compatibility** — Publish versioned request, response and error examples. Test the current and oldest supported client against staging before and after migration. Unknown optional fields are tolerated and an unsupported client receives a recovery path.

## How to verify

Use two accounts with distinct billing owners and synthetic local meetings. Exercise all operations against both identities. Inspect the request payloads and exported logs for any transcript, audio or provider secret.

| Operation | Minimum result to agree with clients |
| --- | --- |
| Session | Stable account ID, expiry and a sign-out path |
| Access | Plan, provider access mode, remaining included usage, reset date, access state, validity window and next refresh |
| Checkout | Allowed plan, repeatable request identifier and hosted redirect |
| Billing management | Short-lived redirect restricted to the billing owner |

The [versioned contract](../../service/README.md) defines the free beta endpoints. Checkout and billing management return a disabled response until paid plans launch.

## Implementation references

[Current architecture](../../rust/docs/ARCHITECTURE.md) · [Local history](../../rust/crates/core/src/history.rs) · [Accounts](03-accounts.md) · [Billing](04-billing.md)

## Evidence

**API-01 · Verified locally.** The [service guide](../../service/README.md#local-run) covers startup. The [contract](../../service/tests/contract.py) checks owner isolation, stable identity and access. The [recovery drill](../../service/tests/restore.py) verifies unique customer, subscription and event IDs. After disconnecting the restored API from PostgreSQL, health returned 204 and readiness and session checks returned 503 with only `temporarily_unavailable`. Readiness returned to 204 in the same process when connections resumed.

**API-03 · Verified locally on PostgreSQL 17.** The [restore test](../../service/tests/restore.py) bootstrapped the schema, populated the first migration, rolled back a deliberately failed upgrade and applied the remaining migrations. Two existing logins received distinct session IDs and neither login was restored. Restoring the logical sample into a second database took 0.328 seconds. Account, access, event and usage counts and the billing owner matched. This synthetic timing does not estimate a hosted recovery objective. The production rehearsal is tracked by OPS-09.

**API-05 · Free beta checks.** The [contract test](../../service/tests/contract.py) rejects missing and invalid credentials on session, access, checkout, portal and speech routes. Denials leave rate counters unchanged and send no audio upstream. A non-owner cannot open checkout or billing management using another account’s ID. Without Stripe settings checkout and Manage billing return `billing_not_enabled` for the owner. [PAY-01 and PAY-02](04-billing.md#evidence) cover them with a simulated Stripe API.

**API-06 and API-07 · Local v1 checks.** The [contract harness](../../service/tests/contract.py) exercised email, source IP and account limits, a second account, retry after expiry and oversized provider responses. Explicit and implicit v1 returned matching access. Unsupported versions, malformed requests and wrong methods returned the [documented error codes](../../service/README.md#errors-and-limits) without input details. Hosted client compatibility and repeated purchase checks remain open.

[Free beta accounts and transcription](account-evidence.md) records local verification, data handling and remaining hosted checks.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
