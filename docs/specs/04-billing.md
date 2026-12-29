# PAY · Subscription and billing integration

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L45-L54)

## Starting point

See the [Stripe Connect specification](stripe-connect.md) for seller onboarding, direct charges, platform fees, payouts and sandbox acceptance tests. Track seller payment status separately from subscription access.

## Plans

**Free beta.** Offer Commit Bird’s built-in app features and meeting transcription free for now, without requiring a paid Commit Bird plan or a coding subscription. Decide transcription limits and funding before publishing an allowance. Other hosted AI usage remains outside the free offer.

**Code changes require a personal subscription on every plan.** Before an agent generates or applies a patch, edits files, commits changes or creates a code-changing pull request, require the user’s own active Claude subscription through Claude Code or eligible ChatGPT subscription through Codex. Run the task through that subscription. A standalone API key, an installed CLI or a paid Commit Bird plan alone is insufficient. Apply the same rule to delegated and background tasks.

If access is missing, expired or cannot be verified, stop before execution and offer connection or renewal. Never fall back to Commit Bird-funded coding. Keep transcription and built-in features available. Decide separately how to fund read-only AI questions, reviews and summaries.

### Earlier paid plan proposal

The three paid tiers from [the original proposal](https://github.com/gabrielmendes98/meeting-copilot/blob/0fad757/docs/specs/04-billing.md#plans) remain options for future pricing. Any included AI allowance excludes code changes.

## Pricing and usage limits for future paid plans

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
| Code change with either eligible personal subscription | Only the selected personal provider executes the task. No Commit Bird AI allowance is consumed. |
| Missing, expired or unverifiable subscription, including API-key-only and paid Commit Bird users | Direct and delegated code changes stop before execution. No files change and no hosted fallback runs. |
| Proposed free launch on clean Windows and macOS installs | Built-in features and transcription work without payment or coding credentials. |
| Included allowance exhausted | Stop further billable work at the limit, preserve saved work and show the reset date and available plan options. Never silently charge a personal key or add an overage. |
| Upgrade or downgrade during a billing period | Both devices apply the agreed effective date and remaining allowance. Repeated events cannot grant the same allowance twice. |
| Checkout abandoned or extra card verification unfinished | No new paid access from the redirect |
| Confirmed purchase delivered twice | One customer association and one access change |
| New cancellation followed by an older renewal | Stale delivery cannot reactivate canceled access |
| Paid but still locked | Support can reconcile from account and event IDs without asking for meeting content |

## Implementation references

[Account contract](02-backend.md) · [Desktop identity](03-accounts.md) · [Settings](../../rust/crates/app/src/ui/settings/) · [Stripe webhook guidance](https://docs.stripe.com/billing/subscriptions/webhooks) · [Customer portal](https://docs.stripe.com/customer-management)

## Evidence

**PAY-05 · Included speech, verified locally.** Two sessions on one account competed for the final second in the [contract test](../../service/tests/contract.py). Closing the first connection during processing left the reservation visible to the other session. A successful upload counted once, a failed one released the second and a late failure could not erase the retry. A reset during two running uploads preserved duplicate protection and both upload slots. The [service guide](../../service/README.md#interrupted-transcription-and-retries) covers retry timing. Each plan has [its own limit](../../service/README.md#included-transcription-per-plan). With a simulated Stripe API, a used-up Free account got the full Plus allowance on purchase, usage carried on across the first of the month, a renewal reset it once despite repeated events and a change between Plus and Pro kept what was used. An overdue payment started no new allowance until it was paid. Three deliberately broken builds failed these checks. Paid plans in a Stripe sandbox, actual provider charges and hosted limits still need work.

**PAY-05 · Included AI answers, built and off by default, tried once with OpenAI.** The [contract test](../../service/tests/contract.py) let two devices compete for the last answer of one account, and only one got it. A failed provider released its answer, and a finished one counted once even when the device had signed out or the account was turned off meanwhile. Free, an oversized question and a wrong picture never reached the provider, and a fourth request at the same time was refused. Used answers still counted after a change from Plus to Pro, and a new period started with the full number. The test set both in its database. Stripe events move the same period, which the transcription checks cover. The service fixes the model, the length and the reasoning, and stores token counts but no text. Five deliberately broken builds failed these checks. In the [hidden desktop check](../../rust/e2e/hidden_desktop_answers.py) questions, a screenshot, notes and tickets used the included assistant while no other provider was asked. Notes that needed more answers than were left did not start, and a cut-off list created no tickets. The [service guide](../../service/README.md#ai-answers) covers setup and limits. On 2026-12-29 the [quality test](../../service/tests/quality.py) sent 107 requests with made-up meetings to OpenAI through a local service. They confirmed the reply fields and token counts, and showed that long ticket lists need more than the earlier limit of 1,500 tokens. The default is now 4,000. The [service guide](../../service/README.md#ai-answers) lists the results. That test also lost tasks where a long transcript is split, and one list of ticket drafts came back empty. [Sections now share a few minutes](../../rust/crates/ai/src/notes.rs) and an [empty list is asked for once more](../../rust/crates/ai/src/tickets.rs). Tests with simulated answers cover both. Still open: a run with OpenAI that confirms these two changes, the choice of AI provider for customers, quality with real meetings, data retention, final limits (D4) and a hosted run.

**PAY-01 · Hosted Checkout, local checks only.** The [contract test](../../service/tests/contract.py) runs the service against a simulated Stripe API on PostgreSQL 17. Eight simultaneous clicks on two devices created one customer and one payment page. A price, customer or return address sent by the client was ignored. Switching plans closed the earlier page. After a payment whose event had not arrived, both devices were refused a second purchase and then showed the paid plan. Lost replies, a closed browser, a lock left by a stopped server and a first payment still waiting for the bank led back to the same page. Opening the return page changed nothing. Account deletion during an open, running or just completed purchase never removed an account with a payable page or a subscription. The simulation lists a subscription as soon as its page is paid. Stripe does not document that timing, so it needs a sandbox check. Removing the lock, the live subscription check, its order, the owner check, the closing of leftover pages, the second look after closing one, the page kept for an unfinished payment, the deletion check, its proof that the lock is still held or the refusal of accounts being deleted each made the test fail. The return page passed the headless Chrome check at phone width. The [account page](../../service/README.md#account-page) opens checkout for the website and **Settings → Transcription** opens it from the desktop. The restricted key's permissions also need a Stripe sandbox.

**PAY-02 · Billing portal, local checks only.** In the same test only the billing owner received a Manage billing link, a new one each time and always for the account's own customer. Another account could not obtain it by sending the customer or account ID. Card updates, invoices, plan changes and cancellation happen on Stripe's pages and need a sandbox. The [service guide](../../service/README.md#checkout-and-manage-billing) covers setup, order of steps and deletion.

**PAY-03 · Billing events, local checks only.** The [contract test](../../service/tests/contract.py) signs synthetic events and answers from a simulated Stripe API on PostgreSQL 17. Unsigned, altered, expired, oversized and wrong-mode requests left no writes and caused no Stripe request. Eight simultaneous deliveries of one purchase produced one event record and one access change on both devices. A renewal delivered after a cancellation did not restore access. A paid reply held on one server lost to a cancellation handled by another. Failed checks kept the plan, waited longer each time and recovered through a new event or a support retry followed by a restart. A due daily check repaired a cancellation whose event never arrived. A customer whose row was locked when the worker woke was checked right after the lock ended. Before that fix the check started about 46 seconds late in two runs. Removing the version, reschedule, seller or mode check each made the test fail. The [service guide](../../service/README.md#billing-events) covers setup, states and support. No request reached Stripe. A test-mode endpoint, real event IDs, delivery timing and the restricted key's permission still need verification, so PAY-03 stays open.

**PAY-08 · Desktop billing state, partial and local checks only.** **Settings → Transcription** shows the account, plan, renewal or end date, payer, remaining transcription and reset date. With AI answers configured it also shows how many are left and who answers, as does **Settings → AI agent**. It offers the plans on sale with what they include per month, Manage billing and the next step after a failed or unfinished payment. A used-up allowance, a failed payment and a problem with the user's own provider each have their own message. The [hidden desktop check](../../rust/e2e/hidden_desktop_plan.py) opened a purchase against a fake account service without starting a browser, came back before the payment was reported and saw the paid plan appear without another click. It also covered a refused purchase, an unreachable service and a session that stayed signed in. A failed check after returning never withdraws included transcription. After a cancellation in the portal the last day replaced the renewal date without another click. The [contract test](../../service/tests/contract.py) moved the date with a renewal, turned it into an end date for both ways Stripe schedules a cancellation, kept it through a failed check and hid it once it had passed and from anyone but the billing owner. The [account page](../../service/README.md#account-page) shows the same dates. The [client tests](../../rust/crates/app/src/account/client/tests.rs) reject every link that is not plain HTTPS, and the opt-in session test bought through the real service and a simulated Stripe API. Still open: purchases, renewals and cancellations in a Stripe sandbox, including the date fields its real replies use, scheduled plan changes, final plans (D4) and macOS.

[Free beta accounts and transcription](account-evidence.md) records local verification, data handling and remaining hosted checks.

[Desktop implementation and verification](delivery-evidence.md) separates automated results from outstanding device and service checks.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
