# API · Backend and infrastructure

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/meeting-copilot/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L34-L37)

## Starting point

Profiles, meeting history and provider choices are local today. Account identity, billing and access checks need no meeting content. For Plus and Pro, the backend also handles the AI and transcription requests described in the [billing spec](04-billing.md#plans).

Start with the account and access contract. Hosting, database, identity provider and region remain open in D2. AUTH and PAY can use test doubles while that decision is pending.

## Acceptance criteria

- [ ] **API-01 · Service and database** — Provide a documented local start, health and readiness checks, and a schema for stable account IDs, billing owners, unique Stripe customer and subscription references, access state and processed event IDs. A database outage makes readiness fail without exposing internals.
- [ ] **API-02 · Environment isolation** — Staging and production use separate stores, provider credentials, callback addresses and email settings. A staging token or billing event cannot alter production data.
- [ ] **API-03 · Migrations and restore** — Bootstrap an empty database, upgrade a populated copy, simulate migration failure and restore a backup to an isolated environment. Compare accounts, access and billing event counts and record recovery time.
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

These are proposed response requirements. Select route names, transport details and libraries during API design.

## Implementation references

[Current architecture](../../rust/docs/ARCHITECTURE.md) · [Local history](../../rust/crates/core/src/history.rs) · [Accounts](03-accounts.md) · [Billing](04-billing.md)

## Evidence

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
