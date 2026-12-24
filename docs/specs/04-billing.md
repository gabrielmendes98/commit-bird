# PAY · Subscription and billing integration

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/meeting-copilot/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L45-L54)

## Starting point

The desktop currently uses customer-configured providers. Launch with three paid plans. All three require a product account and cover the same supported features. The difference is who pays for AI and transcription and how much usage the subscription includes.

## Plans

| Plan | Provider access | Price and usage |
| --- | --- | --- |
| **Bring your own access** (working name) | Customers use their own signed-in CLI, eligible ChatGPT or Claude subscription, or API keys. They cover any provider charges. | Substantially cheaper than Plus. The subscription pays for the app. Provider limits apply and the app funds no API usage. |
| **Plus** | The app supplies AI and transcription through its backend and pays the provider bills. | The more affordable option with included usage. Set a lower allowance for occasional meetings and coding work. |
| **Pro** | The app supplies and pays for the same services as Plus. | Higher price and a meaningfully larger allowance for frequent use. |

For **Bring your own access**, support eligible ChatGPT subscriptions through Codex CLI and eligible Claude subscriptions through Claude Code. Show which features each connection supports and what else is needed for transcription. Explain any separate API charges before setup. [Codex authentication](https://developers.openai.com/codex/auth) · [Claude Code authentication](https://code.claude.com/docs/en/authentication)

For **Plus and Pro**, enable every supported AI workflow as soon as the backend verifies payment. A customer with a fresh install must be able to transcribe a meeting, ask questions about it or a screenshot, generate notes and tickets, and use AI coding and review features without a provider account, API key or installed AI CLI. Supply a built-in path wherever a feature currently depends on a personal CLI. Ask for GitHub access only when the user chooses a GitHub operation.

## Pricing and usage limits

- Use ChatGPT and Claude subscriptions as benchmarks for the price and usage gap between Plus and Pro. Set the actual prices and allowances from the cost of serving each plan. Keep the entry price low for customers who cover their own provider costs.
- For Plus and Pro, model a full billing period at the maximum allowed usage. Include OpenAI and Anthropic input and output tokens, transcription, tool calls, retries, infrastructure and payment fees. Set limits that leave a positive margin even at full usage. Recheck the calculation when provider rates or models change. [OpenAI API pricing](https://developers.openai.com/api/docs/pricing) · [Claude API pricing](https://platform.claude.com/docs/en/about-claude/pricing)
- Publish the allowance, what counts against it, when it resets and what happens at the limit. Use the same plan definitions in the site, Stripe Checkout, backend and desktop. D4 still needs final prices, billing intervals, usage units, limits, billing ownership, trial rules, offline access and end-of-plan behavior.

Mock the state transitions first. Integrate through API-05 and AUTH-02. Use Stripe test mode for all development scenarios.

## Acceptance criteria

- [ ] **PAY-01 · Hosted Checkout** — Only the authenticated backend resolves the permitted customer and price. The site and desktop open the same hosted flow. Double-clicks, retries and interrupted returns reuse one purchase. A browser success page alone grants no access.
- [ ] **PAY-02 · Billing portal** — Only the verified billing owner can launch Manage billing. Confirm card updates, invoices, plan changes and cancellation return to the correct account. Another user cannot reuse the portal launch request.
- [ ] **PAY-03 · Billing events** — Verify webhook signatures before accepting events. Store accepted event IDs durably, tolerate duplicates and out-of-order delivery, reconcile discrepancies with Stripe and provide a retry path for failed processing.
- [ ] **PAY-04 · Cross-device access** — When device A pays or cancels, device B refreshes to the same verified state within the approved interval. Signing into a different account never reuses the previous account’s access.
- [ ] **PAY-05 · Feature limits** — Authorize each hosted request against the account’s plan. Keep app-owned provider keys on the server. Reserve enough budget before starting a request, cap long or streaming jobs and reconcile actual usage once per operation. Test concurrent requests from two devices at the last available unit, cancellation and retry. Enforce the spending cap across devices.
- [ ] **PAY-06 · Offline access** — Cache only the agreed local access until its expiry. Test before expiry, after expiry, restart without network and reconnection. Show the reason for any restriction and preserve existing local files.
- [ ] **PAY-07 · Subscription lifecycle** — Exercise trials, upgrade, downgrade, renewal, decline, payment recovery, refund and cancellation. Each produces the agreed access, timing, invoice and email. Reconciliation repairs a missed event without duplicate charges.
- [ ] **PAY-08 · Desktop billing state** — Show the plan, who pays for usage, remaining included allowance, reset date, renewal or end date, pending payments and the relevant recovery action in Settings. Refresh server state on return from checkout. Distinguish a personal provider error from a subscription failure or an exhausted allowance.

## How to verify

Record the expected transition, test event ID, observed access and time to converge on each client. Keep payment data out of the report.

| Scenario | Expected invariant |
| --- | --- |
| Bring your own access with a signed-in CLI or personal API key | The selected provider handles the request. Missing credentials prompt setup and never trigger app-funded usage. |
| Plus and Pro on clean Windows and macOS installs | Each plan unlocks the full AI workflow after verified payment without external AI credentials. The same workload that exhausts Plus fits within Pro. |
| Included allowance exhausted | Stop further billable work at the limit, preserve saved work and show the reset date and available plan options. Never silently charge a personal key or add an overage. |
| Upgrade or downgrade during a billing period | Both devices apply the agreed effective date and remaining allowance. Repeated events cannot grant the same allowance twice. |
| Checkout abandoned or extra card verification unfinished | No new paid access from the redirect |
| Confirmed purchase delivered twice | One customer association and one access change |
| New cancellation followed by an older renewal | Stale delivery cannot reactivate canceled access |
| Paid but still locked | Support can reconcile from account and event IDs without asking for meeting content |

## Implementation references

[Account contract](02-backend.md) · [Desktop identity](03-accounts.md) · [Settings](../../rust/crates/app/src/ui/settings/) · [Stripe webhook guidance](https://docs.stripe.com/billing/subscriptions/webhooks) · [Customer portal](https://docs.stripe.com/customer-management)

## Evidence

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
