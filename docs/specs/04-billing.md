# PAY · Subscription and billing integration

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/meeting-copilot/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L45-L54)

## Starting point

The desktop currently uses user-configured providers. The proposed paid service needs one authoritative plan and access state shared by the site, desktop and backend. Product access and availability of an external AI provider are separate conditions.

Mock the state transitions first. Integrate through API-05 and AUTH-02. D4 defines billing ownership, plan identifiers, included usage, trial, offline access and end-of-plan behavior. Use Stripe test mode for all development scenarios.

## Acceptance criteria

- [ ] **PAY-01 · Hosted Checkout** — Only the authenticated backend resolves the permitted customer and price. The site and desktop open the same hosted flow. Double-clicks, retries and interrupted returns reuse one purchase. A browser success page alone grants no access.
- [ ] **PAY-02 · Billing portal** — Only the verified billing owner can launch Manage billing. Confirm card updates, invoices, plan changes and cancellation return to the correct account. Another user cannot reuse the portal launch request.
- [ ] **PAY-03 · Billing events** — Verify webhook signatures before accepting events. Store accepted event IDs durably, tolerate duplicates and out-of-order delivery, reconcile discrepancies with Stripe and provide a retry path for failed processing.
- [ ] **PAY-04 · Cross-device access** — When device A pays or cancels, device B refreshes to the same verified state within the approved interval. Signing into a different account never reuses the previous account’s access.
- [ ] **PAY-05 · Feature limits** — Enforce hosted permissions and usage limits on the server. Test two requests at the last available unit. If hosted provider usage is included, meter it once per operation and enforce the configured spending cap.
- [ ] **PAY-06 · Offline access** — Cache only the agreed local access until its expiry. Test before expiry, after expiry, restart without network and reconnection. Show the reason for any restriction and preserve existing local files.
- [ ] **PAY-07 · Subscription lifecycle** — Exercise trials, upgrade, downgrade, renewal, decline, payment recovery, refund and cancellation. Each produces the agreed access, timing, invoice and email. Reconciliation repairs a missed event without duplicate charges.
- [ ] **PAY-08 · Desktop billing state** — Show plan, remaining limits, renewal or end date, pending payments and the relevant recovery action in Settings. Return from checkout refreshes the server state. A provider key error must not appear as a subscription failure.

## How to verify

Record the expected transition, test event ID, observed access and time to converge on each client. Keep payment data out of the report.

| Scenario | Expected invariant |
| --- | --- |
| Checkout abandoned or extra card verification unfinished | No new paid access from the redirect |
| Confirmed purchase delivered twice | One customer association and one access change |
| New cancellation followed by an older renewal | Stale delivery cannot reactivate canceled access |
| Paid but still locked | Support can reconcile from account and event IDs without asking for meeting content |

## Implementation references

[Account contract](02-backend.md) · [Desktop identity](03-accounts.md) · [Settings](../../rust/crates/app/src/ui/settings/) · [Stripe webhook guidance](https://docs.stripe.com/billing/subscriptions/webhooks) · [Customer portal](https://docs.stripe.com/customer-management)

## Evidence

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
