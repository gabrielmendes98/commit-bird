# Commit Bird API

[Axum](src/main.rs) serves browser authentication, the account page and the desktop API. PostgreSQL stores account access, billing state and usage. Supabase Auth handles identity. Each deployment selects one speech provider. [Included AI answers](#ai-answers) and [billing](#billing-events) are optional. Coding sessions run through the desktop’s own CLIs.

For development, start with [local setup](#local-run) and [contract tests](#verification-and-recovery). Operators should follow [deployment order](#deployment-order), [read-only monitoring](#read-only-operations-check) and [access recovery](#paid-but-still-locked).

## Local run

1. Use a loopback PostgreSQL database dedicated to development and a separate Supabase development project. Create a role with ownership of this database and no privileges on other databases. Use an empty database on first run.
2. Set the [example environment variables](.env.example) in the API process. The service reads process variables. A file alone has no effect. Never put server configuration in a desktop or site environment file. Use Supabase's publishable and secret keys, a server speech key and the canonical public origin without a trailing slash. For local HTTP use `http://127.0.0.1:8787`.
3. Enable email confirmation in Supabase Auth. Configure the confirmation and recovery templates to send the one-time code using [the Token template variable](https://supabase.com/docs/guides/auth/auth-email-templates). Configure a separate sender, expiry, allowed origins and mail limits for each environment. The browser accepts codes up to 12 digits. Recovery changes the password and invalidates existing Commit Bird sessions.
4. In `service/` run `cargo run --locked`. Check `GET /health` and `GET /ready`. Each returns 204 on success. Readiness also queries the bound database. Database failures return 503. Run one migration job at a time and use the direct or session-mode database endpoint for migrations.
5. For a local desktop development build, set `COMMIT_BIRD_DATA_DIR` to a temporary profile and `COMMIT_BIRD_TEST_API` to the loopback API origin. That profile has an in-memory vault for tests. Use a normal profile and compile with `COMMIT_BIRD_API_ORIGIN` set to an HTTPS staging origin for native vault and restart testing. The compiled default is `https://api.commitbird.com`.

For offline verification run the contract tests below. They require no external signup, real audio, credentials, or paid requests.

## Staging and production

Use distinct Supabase projects, Postgres databases, SMTP accounts, API hostnames, speech credentials and Railway environments. The deployment files are [Dockerfile](Dockerfile) and [railway.toml](railway.toml). Configure Railway's service root to be `/service` and the config file to be `/service/railway.toml`. Use Railway's assigned port and HTTPS edge. Restrict direct backend access. Configure the environment values from the example through Railway secrets. Set `BIRD_ENV` to `staging` or `production`. Set the origin to the exact HTTPS domain used to load the browser page. Require `sslmode=verify-full` in the Postgres URL. Supply the trusted CA via the database configuration if the provider requires a private CA.

On startup the service binds the database to its environment, issuer and origin. Existing mismatches stop startup. The readiness endpoint, versioned API and cleanup workers recheck that binding at runtime. A mismatch makes readiness and supported API requests return a generic 503 before identity or usage processing. Process health stays available to distinguish a running process from a ready one. Restore the correct connection or binding before resuming service. A domain move requires a reviewed database change after backup. Check the public certificates, the origin header and forwarding behavior in staging. Only set `BIRD_TRUST_PROXY=1` behind a trusted edge that writes the rightmost forwarded IP and does not expose a direct route. Without that setting the peer IP supplies the network limit.

Select `groq` for [Groq speech to text](https://console.groq.com/docs/speech-to-text) or `openai` for the alternate configuration. No silent provider switching. Set funded [limits](#included-transcription-per-plan) before launch. The example value is solely for development. Set spend alerts at the provider and network rate limits at the edge. Configure log retention and redact request query strings, headers and bodies before exposing a deployment. No remote environment is created by the repository tests.

## Deployment order

Use one image for all steps. With no arguments only a local development instance can migrate and serve. For hosted builds use a full lower-case 40-character Git commit in `BIRD_REVISION` or let Railway supply `RAILWAY_GIT_COMMIT_SHA`. When both are present they must match. Name the Railway environments `staging` and `production` to match `BIRD_ENV`. Never share a database, issuer, mail sender, budget or provider key between the two.

The [Railway service](railway.toml) runs [a pre-deploy command](https://docs.railway.com/deployments/pre-deploy-command) before starting the [container](Dockerfile). `commit-bird-api --prepare-deploy` validates the full configuration, migrates with a 90-second timeout, checks the resulting schema and exits. The image starts with `commit-bird-api --serve-only`. With this single-service configuration, the database login needs migration permissions. For separate roles, run steps 1–4 below as separate jobs and override the service pre-deploy command with `commit-bird-api --check-database` after the migration job. Keep the owner credential out of the running API.

Verify a deployment from the service directory with `python ops/probe.py staging https://staging-api.commitbird.com "$REVISION"`, substituting the actual staging hostname. Repeat with `production` and the configured production origin after staging passes. The probe checks health, readiness, environment and source revision, the account page and rejection of an anonymous session. It follows no redirects and uses no credentials. A failing check stops promotion. Restore the previous compatible image or restore a verified backup to a separate database before redirecting traffic. Rehearse both paths in staging.

1. Run `commit-bird-api --check-config` with the runtime environment. This validates settings without a database connection, provider request, listener or worker. It cannot confirm that credentials work. The database URL must include a host, with no host overrides in its query. Use a nonzero port.
2. Back up the dedicated database and verify the proposed changes work with the currently deployed API. Run one `commit-bird-api --migrate-only` job with the migration role. Use a direct or session connection with `public` as the first schema. This initializes an empty database or upgrades a matching one, verifies the result and exits. Stop for review if an existing schema has lost its binding.
3. Run `commit-bird-api --check-database` with the runtime role. This read-only check compares environment, issuer, origin, migration versions, success flags and checksums. It checks for missing application tables, the session ID, password recovery and billing check columns and the operations view. It does not verify every column, grant or constraint. Keep the migration files at LF line endings as [configured](.gitattributes). Investigate any mismatch against the deployed build and backup before proceeding.
4. Start `commit-bird-api --serve-only` with the full runtime environment. It repeats the database check before starting workers or accepting requests. Give this role schema usage, read access to `public._sqlx_migrations` and `bird.environment`, and the required application table permissions, including SELECT on the view `bird.allowance`. Keep schema ownership and DDL with the migration job.
5. Check health and readiness, sign in through the browser and exercise the current and oldest supported desktops before updating the site. Verify the public downloads and callbacks again after the site change. Test payment flows in Stripe test mode once enabled. Keep the previous image, site and backup available.

Both database-only commands require just `BIRD_ENV`, `BIRD_DATABASE_URL`, `BIRD_ORIGIN` and `BIRD_SUPABASE_URL`. Keep speech and identity keys out of those jobs. Exit codes 2, 3 and 4 indicate invalid arguments or configuration, a failed connection and a failed migration or database check respectively.

For rollback, revert the site first. An older binary will reject newer migration history. Check the previous build against an isolated restored copy before routing traffic. If incompatible, keep traffic paused and use a forward fix or a reviewed restore with reconciliation of intervening writes. Never rewrite migration history to bypass a failed check.

## Version 1 contract

Use `X-Commit-Bird-Version: 1`. Omission defaults to v1. Unsupported versions receive 426 with `update_desktop`. Extra optional JSON fields are ignored. Session operations use `Authorization: Bearer <access>`. The account derives from the session. Client-supplied account IDs cannot select another user.

| Operation | Request and result |
| --- | --- |
| Browser authorization | Desktop binds an ephemeral IPv4 loopback port, generates a random state and a 32-byte verifier, and opens `GET /authorize?port=…&state=…&challenge=…`. The challenge uses PKCE S256. |
| Identity | The same-origin page posts `action`, `email`, `challenge` and the applicable `password` or `otp` to `/v1/identity`. Actions are `signup`, `resend`, `confirm`, `login`, `recover` and `reset`. Supabase receives these over HTTPS. The application issues its own grant after verifying the returned user. Passwords and Supabase tokens never enter the application database. |
| Callback and session | The browser returns a single-use code and state to the initiating loopback port. The desktop checks state, times out after five minutes and posts `{"code":"…","verifier":"…"}` to `/v1/exchange`. The database atomically consumes the matching grant within 90 seconds. The result includes `id`, `token`, `refresh` and `expiresAt`. |
| Sign out everywhere | Confirm in `/account`. Send `POST /v1/logout-all` with the bearer token and `X-Confirm-Sign-Out: all-devices`. A 204 revokes this account’s Commit Bird sessions and unused grants. Pending older logins cannot issue grants. Local files and third-party logins are unchanged. An offline device learns of the revocation on its next connection. |
| Refresh and sign-out | `POST /v1/refresh` with `{"refresh":"…"}` rotates both credentials. The access window is 15 minutes, bounded by the original 30-day session. `POST /v1/logout` revokes that device. Offline sign-out removes the local credential. A disconnected server session expires on its existing schedule. |
| Access | `GET /v1/session` or `/v1/access` returns version, expiry, logout path and access. Example below. |
| Speech | `POST /v1/transcriptions` with `Content-Type: audio/wav`, UUID `Idempotency-Key` and two-letter `X-Audio-Language`. Send a canonical 16 kHz mono 16-bit PCM WAV of at most 60 seconds. Returns `{"text":"…","access":{…}}`. |
| AI answers | `POST /v1/answers` with a UUID `Idempotency-Key` and `{"instructions":"…","text":"…","image":{"mime":"image/png","data":"<base64>"}}`. `text` or `image` can be left out. Returns `{"text":"…","cutOff":false,"access":{…}}`. Without answer settings it returns 409 with `answers_not_enabled`. See [AI answers](#ai-answers). |
| Deletion | `DELETE /v1/account` with `X-Confirm-Delete: delete-my-account` disables the account, revokes other sessions, deletes the Supabase identity and removes the application record and dependent rows. A failed provider call leaves access disabled. A confirmed deletion can retry even after logout or a server restart. A subscription or responsibility for another account’s billing returns 409. An account that has opened checkout is also [checked with Stripe](#checkout-and-manage-billing) first. | Export local work first. |
| Billing | `POST /v1/checkout` with `{"plan":"plus"}` and `POST /v1/portal` return `{"url":"https://…"}` to open in a browser. Only the billing owner may call them. Others receive 403. Without Stripe settings both return 409 with `billing_not_enabled`. See [checkout](#checkout-and-manage-billing). |
| Billing events | Stripe posts signed events to `POST /v1/stripe/events`. Without Stripe settings the route returns 409. See [billing events](#billing-events). |

```json
{
  "version": 1,
  "expiresAt": "2027-01-15T10:15:00Z",
  "signOut": "/v1/logout",
  "access": {
    "id": "00000000-0000-4000-8000-000000000001",
    "email": "example@example.test",
    "plan": "free",
    "state": "active",
    "billingOwner": true,
    "coding": "personal_subscription",
    "speechProvider": "groq",
    "includedSeconds": 3600,
    "remainingSeconds": 3510,
    "resetsAt": "2027-02-01T00:00:00Z",
    "refreshAfterSeconds": 60
  }
}
```

With [AI answers](#ai-answers) configured, `access` also has `includedAnswers`, `remainingAnswers` and `answerProvider`. The desktop offers the included assistant only when they are present.

A client can request the same access object with the following headers. See [the v1 contract](#version-1-contract) for version handling.

```http
GET /v1/access HTTP/1.1
X-Commit-Bird-Version: 1
Authorization: Bearer <access>
```

### Errors and limits

A rejected request returns a status and a short JSON error. For example, an unsupported client receives HTTP 426 and `{"error":"update_desktop"}`. Request values, JSON parser details and provider responses stay out of the error body.

| Status | Example error codes | Client action |
| --- | --- | --- |
| 400, 422 | `invalid_request`, `unknown_plan` | Check the JSON fields, plan name, origin or audio format. |
| 401 | `sign_in_again`, `check_details_or_request_new_code` | Start a new sign-in or request a fresh code. |
| 403 | `owner_only`, `allowance_exhausted`, `answers_not_included` | Check billing ownership, `resetsAt` or the plan. |
| 404, 405 | `unknown_route`, `method_not_allowed` | Check the endpoint and HTTP method. |
| 503 | `included_speech_paused` | Included speech cannot cover this upload. The user keeps their remaining time. |
| 408, 503 | `request_timeout`, `temporarily_unavailable` | Check connectivity and reuse the same ID for an interrupted segment. |
| 409 | `already_submitted`, `answers_not_enabled`, `billing_not_enabled`, `manage_subscription_first`, `purchase_in_progress`, `nothing_to_manage` | Avoid resubmitting completed work. Open Manage billing for an existing subscription, and resolve any ownership or subscription issue before deletion. Retry a purchase in progress after a few seconds. `nothing_to_manage` means the account never opened checkout. |
| 413, 415 | `request_too_large`, `unsupported_media_type` | Keep JSON at or below 8 KiB and use `application/json`. Speech uses `audio/wav` with a 1,920,044 byte maximum. An AI answer takes up to 240,000 bytes of text and a 3 MB picture. |
| 426 | `update_desktop` | Update the app before retrying. |
| 429 | `retry_later` | Observe the `Retry-After: 60` header. |

Each one-minute window allows 10 identity attempts per normalized email address and 20 per source IP. Exchange, refresh, authenticated speech and authenticated AI answers each have an independent limit of 240 per IP. Usage checks, uploads, AI answers and eligible billing requests also share the configured per-account limit. The service caps JSON read from either provider at 128 KiB.

An upstream speech failure releases the reservation. In-flight work expires after two minutes if the process exits. Audio duration is rounded up to whole seconds once per chunk, and a chunk shorter than five seconds counts as five. Concurrent uploads share a locked per-account budget. The API uses no persistent audio or transcript cache. Repeating a completed ID cannot replay its text. If the response was lost, the original upload may have been charged once.

## Password recovery

Requesting an email or submitting an invalid recovery code leaves existing sessions intact. Once Supabase verifies the recovery code and the confirmed email matches, the API revokes all desktop sessions and unused grants before requesting the password change. This also blocks an earlier sign-in whose identity response arrives late.

The [recovery timestamp](migrations/0006_password_recovery.sql) temporarily prevents new grants for that account. A successful change for the same user clears the wait and issues one new grant. If the service stops or the provider reply is lost, the block expires one minute after verification. Old sessions stay revoked. The user can then sign in with the current password or request a fresh code. No database transaction stays open during the password update.

Drain API instances that predate this migration before accepting password changes through the upgraded service. They cannot enforce the recovery timestamp.

## Included transcription per plan

For staging and production set `BIRD_SPEECH_BUDGET_SECONDS` explicitly. Zero pauses included speech for everyone. A funded ceiling accepts 10 through 1,000,000,000,000 whole seconds per UTC calendar month across **all** plans, users and API replicas on that database. Local tests default to 1,000,000. Set the same value on all replicas. Drain older workers before relying on a reduced cap or enabling public traffic. Do not direct requests to an older API without the budget check.

Each accepted dispatch consumes the rounded duration with a ten-second minimum against this shared limit. The monthly row stores only a date and aggregate seconds. Personal time still uses the five-second minimum below. Failed calls release the personal reservation but keep the shared debit because the provider may have received the upload. Duplicate IDs and rejected uploads consume no new dispatch budget. A 503 with `included_speech_paused` means that the shared limit cannot cover that segment. Leave personal settings intact and stop automatic retries. No personal provider is selected automatically.

Set a separate alert using `python ops/status.py --environment staging --warn-dispatch-seconds 800` with an operator-selected threshold below the funded limit. That option needs SELECT on `bird.speech_dispatch` and returns `dispatched_seconds` and a `dispatch_budget` warning. Include the aggregate table in backups. On recovery, reconcile dispatches after the snapshot with the provider before resuming. The seconds ceiling bounds dispatched audio, not an invoice. Set a provider-side spending limit and review the chosen model’s terms separately.

`BIRD_INCLUDED_SECONDS` is the limit on Free. `BIRD_PLAN_SECONDS` sets one for each paid plan, for example `plus=108000,pro=360000` for 30 and 100 hours. Startup fails if a plan in `BIRD_STRIPE_PLANS` has no limit or a smaller one than Free. An account whose plan is no longer configured gets the Free limit. Each account has one allowance for all its devices.

| Situation | What counts |
| --- | --- |
| Free | Usage since the first of the month in UTC |
| Paid plan | Usage since the start of the current Stripe billing period |
| Free to a paid plan | The new period starts empty |
| Change between paid plans | The new limit applies at once and earlier usage in the period still counts |
| Payment overdue | Usage since the start of the last paid period. No new allowance starts until the customer pays. |
| Plan ended | The Free limit, with everything used since the first of the month |

A renewal resets the allowance when Stripe reports the new period, not at a guessed time. The worker also checks one minute after the expected renewal in case the event gets lost. Sell monthly prices only, since a yearly price would get one allowance for the whole year.

The provider bills very short requests at a minimum length, so a chunk counts as at least five seconds. In a voice room each speaker has separate chunks.

The view `bird.allowance` in the [plan migration](migrations/0010_plan_allowance.sql) is the only place that defines what counts and when it resets. Usage records are removed after the calendar month on Free. A paid account keeps those of its current period and the month before, because an unpaid renewal returns to the earlier period.

Stop older API instances before this migration runs. They still use a column that it removes, so their uploads and usage checks would fail.

## AI answers

Answers are off until `BIRD_ANSWER_PROVIDER`, `BIRD_ANSWER_KEY` and `BIRD_PLAN_ANSWERS` are all set. `openai` is the only provider so far, and `fixture` is accepted only when `BIRD_ENV` is `local`. `BIRD_PLAN_ANSWERS` sets the answers per billing period, for example `plus=500,pro=1500`. Startup fails if some of these settings are missing, if a plan in `BIRD_STRIPE_PLANS` has no number or if a number is above 100,000. Free has none.

One answer is one request: a question, a screenshot, or one pass over a transcript for notes or ticket drafts. The desktop splits a transcript of more than about an hour into sections. Neighboring sections share a few minutes, so a short discussion at the border is complete in one of them, and one more request combines the results. When a meeting of one section gives an empty ticket list, the desktop asks once more. A meeting without any work therefore uses one more answer. The limit resets together with [transcription](#included-transcription-per-plan), and the view `bird.allowance` in the [answers migration](migrations/0011_included_answers.sql) counts both. When it is used up, requests stop with `allowance_exhausted`. Nothing is charged on top.

The service sets the model and these limits. A client cannot change them.

| What | Limit |
| --- | --- |
| Model | Set in [the source](src/answers.rs), with hidden reasoning turned off |
| Instructions and text | 240,000 bytes together, about 60,000 tokens of ordinary text |
| Picture | One PNG or JPEG up to 3 MB, read by the provider at a bounded size |
| Answer | `BIRD_ANSWER_TOKENS`, 4,000 by default and between 500 and 8,000 |
| At the same time | Three per account |

The text limit counts bytes. Digits, code, Chinese or text made to be expensive can have several times more tokens than ordinary text of the same size, and a picture adds its own. So this limits the cost of an answer, but not to exactly 60,000 tokens. Compare `answer_tokens_in` in the [operational summary](#read-only-operations-check) with what the plans assume.

The service asks the model to stay well below the longest answer. An answer that still reaches it counts, and comes back with `cutOff` set to true. The desktop then says so, and creates no tickets from half a list.

A request reserves one answer before the provider is asked. If the provider fails or needs more than 45 seconds, the reservation is released. An answer that arrives counts, even if the desktop disconnected or signed out in the meantime. A completed request ID cannot be used again and the text cannot be fetched later, because the service stores none. The table `bird.answers` holds the account, request ID, time and token counts.

The provider receives the instructions, text and picture, with a request not to store them. It gets no account ID, email or file name. Check its [data retention](https://developers.openai.com/api/docs/guides/your-data) before enabling this for customers, and state it in the privacy text. Set a spending limit at the provider.

The contract test uses a simulated provider. On 2026-12-29 [quality.py](tests/quality.py) sent 107 requests with made-up meetings to OpenAI. The code read the end reason and the token counts correctly, no hidden reasoning was billed, and the slowest answer took 13 seconds. With 1,500 tokens per answer, meetings with 20 or more tasks got no ticket drafts, because the list was cut off in each of six runs. With 4,000 tokens, now the default, the same meetings got 17 to 23 drafts. The longest list used 2,721 tokens. A list near the desktop's limit of 30 was not tested and might still be cut off. In one of the 24 runs that were not cut off, the ticket list came back empty although the meeting had clear tasks. In two of three runs with a two-hour meeting, work discussed at the border of two sections was lost or had no owner. The shared minutes and the second question were added after this test and have not been tried with OpenAI. The largest text the service accepts used 82,193 input tokens. The provider also bills input that it stores for a later discount, at a higher price than plain input. These are a few invented meetings, not a benchmark.

The script sends [made-up meetings](tests/quality) through this service with the desktop's own code, counts what the notes, tickets and answers miss or invent, and measures tokens, waiting time and cost with answers of up to 1,500 and 4,000 tokens. Without `--paid` it costs nothing: the answers are pretended, and the script has to notice the bad ones. It needs PostgreSQL through the usual `PG` variables, psycopg 3, Pillow and the desktop's unit tests, built with `cargo test -p commit-bird --no-run` in `rust/`.

```text
python -B tests/quality.py target/debug/commit-bird-api ../rust/target/debug/deps/commit_bird-<hash>
```

With `--paid` it asks for an OpenAI key in the terminal and keeps it in memory. Use a project with its own spending limit. The script sends each planned request once and stops at the first refusal, or before the next request could pass `--ceiling` dollars. `--only "two hours"` runs the meetings with that text in their name with the longest answers they are tried with, and `--times 5` repeats all runs, which shows how often something rare happens. The report goes to `target/quality/`, which Git ignores. Read the answers there too, since the counts only compare patterns.

## Interrupted transcription and retries

A request reserves whole seconds against the signed-in account before the provider receives a segment. Both devices see that reservation in the remaining allowance. An account may have two uploads in progress. An upload running while the allowance resets keeps its slot and request ID, and its seconds count toward the earlier period.

Once the service accepts the segment, disconnecting the desktop cannot recall it. The API gives the provider up to 35 seconds and allows up to 45 seconds for the call and database update together, even if the client disconnects. A successful provider result counts once. A provider failure releases the seconds. The service never stores a transcript for replay.

If the API process or database fails before recording the result, the reservation expires after two minutes. A retry can then reuse the same ID without waiting for scheduled cleanup. A late response from the original attempt cannot overwrite the retry. Compare the operational summary with provider billing separately, since an interrupted provider request can still incur vendor costs.

## Session changes during transcription

The API checks the device session before reading an upload, before reserving time and before returning the transcript. A private [session ID](migrations/0005_session_identity.sql) stays the same when the client refreshes both credentials. A separate sign-in on the same account cannot take over an upload. The API never returns that ID to clients.

If a user signs out online, resets their password or loses access while the provider works, the API withholds the transcript and returns `401` with `{"error":"sign_in_again"}`. A successful upstream call still counts toward usage, even when the result cannot be delivered. Sign-out cannot recall audio already sent to the provider. A pending account deletion also blocks credential refresh.

## Interrupted account deletion

The API first locks the account and its access row, checks subscriptions and any dependent accounts, and records the user's confirmation with a retry date. It invalidates grants and other sessions before contacting the identity service. Failed requests may be retried with the confirming credential. New sign-ins cannot reactivate the account while deletion is pending.

Every minute a worker claims up to eight due confirmations using five-minute leases. It checks subscription and dependent ownership again. It only removes application records after the identity service reports deletion or an already absent identity. Rows with no retry date are never processed automatically. Review the count of overdue rows and repeated failure messages without exposing identity details. Keep outbound requests disabled on restored databases until the operator has reconciled pending deletions with the authoritative environment.

## Account page

`GET /account` is the page the [website](../site/README.md#account-links) links to. A visitor signs in or creates an account there, sees the email address and current plan, and can choose a plan, open Manage billing or sign out. `/authorize` stays reserved for sign-in from the desktop.

The page uses the same identity and exchange routes as the desktop and proves with PKCE that it started the sign-in. Its session stays in the page's memory. It ends on sign-out and right before the page leaves for Stripe, so nothing is stored in the browser. Signing in or out here leaves the desktop signed in. Resetting the password signs out every device, as it does from the desktop. Coming back means signing in again, and choosing the same plan then continues the open purchase.

`GET /v1/plans` tells the page and the desktop app what to offer, for example `{"plans":["plus","pro"],"includedSeconds":{"plus":108000,"pro":360000},"manage":false,"status":null,"renewsAt":null,"endsAt":null}`. Plans appear in the order of `BIRD_STRIPE_PLANS`, and `includedSeconds` has the monthly transcription of each. The list is empty without Stripe settings, for an account someone else pays for and for one with a subscription. An `incomplete` subscription keeps the list, because choosing the same plan again finishes its first payment. `manage` is true once the owner has opened checkout. `status` is the last stored Stripe status. `renewsAt` is the next renewal of a running plan, or the end of a trial. `endsAt` replaces it once a cancellation is scheduled. Both come from the last check with Stripe, are left out once they have passed and never decide access. All three stay empty for anyone but the billing owner. The purchase routes still make the decision.

## Checkout and Manage billing

The [account page](#account-page) and **Settings → Transcription** in the desktop app use these routes. Both only return a Stripe link, and nothing the browser does afterwards changes access. The plan changes when Stripe reports a subscription, as described under [billing events](#billing-events).

The client sends a plan name and nothing else that counts. The server takes the customer from the session, the price from `BIRD_STRIPE_PLANS` and the return address from `BIRD_ORIGIN`. If a plan has several prices, the first is sold and the others only keep earlier subscribers on their plan.

`POST /v1/checkout` does the following:

1. It locks the account's billing for up to a minute, across all servers. A second click waits up to eight seconds, then receives `purchase_in_progress`. If a server stops, the lock ends by itself. No database transaction stays open while Stripe responds.
2. It creates the Stripe customer once, with only the account ID attached, and saves it. Stripe asks the buyer for an email address.
3. It reads the open payment pages, then the subscriptions. The order matters: a payment that finishes in between shows up as a subscription. Any subscription that has not ended returns `manage_subscription_first`, closes open pages and starts a plan check.
4. If the first payment was declined or waits for the bank, Stripe reports the subscription as `incomplete`. The buyer can only finish on the same page, so that page is returned and stays open. Another plan returns `purchase_in_progress` until the payment succeeds or Stripe ends the subscription.
5. Otherwise it returns the open page for the same plan, closes pages for other plans and looks again, or creates a new page that expires after one hour.

A plan check also runs just after the page expires, in case the event about a payment never arrives.

`POST /v1/portal` returns a new short-lived link for the account's own customer each time. Set up the portal in the Stripe Dashboard first: allow card updates, invoices, cancellation and changes between the sold prices. Both flows return to `GET /billing`, a fixed page that asks the user to go back to Commit Bird and links to the account page.

Each account can make 10 of these requests per minute. If Stripe is unavailable or refuses a request, the client receives `temporarily_unavailable` and the server log names the reason without customer details.

**Account deletion.** Deleting an account takes the same lock, closes its open payment pages and asks Stripe for subscriptions. A subscription, including an `incomplete` one, returns `manage_subscription_first`, even if its event has not arrived. If Stripe cannot answer, nothing is deleted. If the Stripe settings were removed after an account opened checkout, deletion returns `billing_not_enabled` until they are restored. The customer record stays in Stripe until D6 decides how long to keep it.

**Confirm in a sandbox before launch.** Stripe's documentation leaves two points open:

- When exactly the subscription appears in the list after a page is paid. The guards against a second purchase and against deleting a paying account assume that it is there as soon as the page is complete.
- The names of the restricted-key permissions. Customers, checkout sessions and portal sessions need write access, subscriptions need read access.

The [customer creation key](src/billing.rs) uses ten-minute windows to permit recovery from a cached failure. An upstream outage can still block checkout.

## Billing events

This part keeps an account's plan in step with Stripe. It is off, together with checkout and Manage billing, until `BIRD_STRIPE_KEY`, `BIRD_STRIPE_WEBHOOK_SECRET` and `BIRD_STRIPE_PLANS` are all set. A partial set, or a key from the wrong mode, stops startup. Production needs a live key and every other environment needs a test key.

Create the Stripe endpoint with snapshot payloads and API version `2026-12-16.endive`. Send it `customer.subscription.created`, `updated`, `deleted`, `paused` and `resumed`, plus `invoice.paid` and `invoice.payment_failed`. The restricted key needs to read subscriptions, and to create what [checkout and Manage billing](#checkout-and-manage-billing) use.

1. The API checks the [signature](https://docs.stripe.com/webhooks) on the raw body, a five-minute age limit and the test or live mode. A rejected request writes nothing.
2. It stores the event ID, type, account and time in one statement that also marks the customer as due, then returns 204. A repeated ID changes nothing. The event body is never stored.
3. A worker asks Stripe for that customer's current subscriptions and derives the plan from the reply. The event's own contents never change access, so a late or reordered delivery cannot restore a canceled plan. A slow reply loses to one from a later check, including on another server.

| Stripe reports | Result |
| --- | --- |
| `active`, `trialing` or `past_due` | The plan for its price in `BIRD_STRIPE_PLANS` |
| `unpaid`, `paused` or `incomplete` | `free`. The subscription still blocks account deletion. |
| `canceled`, `incomplete_expired` or no subscription | `free`, and the subscription reference is removed |
| Two paid subscriptions | The older one sets the plan. Support sees `duplicate_subscription`. |
| An unknown price or status, or no usable reply | The current plan stays and the check is retried |

Keeping access while a payment is `past_due`, but [without a new allowance](#included-transcription-per-plan), is a working choice until D4 sets the policy. A plan never changes `state`, which gates the free features, and never replaces the personal coding subscription.

Failed checks retry after one minute, then double the wait up to six hours. Every linked customer is also checked once a day, which repairs a missed event. Events for an unknown customer or a connected seller account return 204 and leave no record, because another product can share the Stripe account. Checkout saves `customer_ref` before anything can be paid, so events about a purchase always find their account.

Event IDs stay until the account is deleted. D6 decides whether they expire sooner.

### Paid but still locked

Ask for the account ID or a Stripe event ID, never for payment or meeting details. From `service/` run:

```text
python -B ops/billing.py --environment staging --account <account ID>
python -B ops/billing.py --environment staging --event evt_… --retry
```

The report shows the plan, Stripe references, the period its usage counts for, last and next check, any problem and the ten latest events. An event without a `processed` date is still waiting. `--retry` requests a check within a minute and cannot set a plan. The command returns 0 when nothing is waiting, 1 when something needs attention or was not found, and 2 if the connection or environment check fails.

Give this login SELECT on `bird.environment`, `bird.access` and `bird.events`, and UPDATE on the `billing_check_at` column of `bird.access` only.

| Problem | Next step |
| --- | --- |
| `not_found` | The event belongs to an unknown customer. Check that the account has the right `customer_ref`. |
| `unknown_price` | Add the price to `BIRD_STRIPE_PLANS` and restart. |
| `duplicate_subscription` | Cancel and refund the extra subscription in Stripe. |
| `customer_rejected` | Check the customer in the same Stripe account and mode. |
| `stripe_access_denied` | Check the key and its permissions. |
| `stripe_unavailable`, `unexpected_reply` | Check Stripe's status, then compare its reply with the pinned API version. |

## Read-only operations check

The [status command](ops/status.py) reads one row from `bird.operational_summary` using psycopg 3. Assign the monitoring login only database connection rights, schema usage and SELECT on that view. Do not grant table access or reuse the API or migration role. Supply connection settings through the monitoring environment using PostgreSQL’s standard PG variables. Hosted checks require a trusted certificate and full hostname verification.

From `service/` run `python -B ops/status.py --environment staging` for a snapshot. Add `--warn-seconds N`, `--warn-answers N`, `--warn-stalled N` or `--warn-overdue N` with positive thresholds chosen by the operator. The command returns 0 for a clean check, 1 when a configured threshold is reached or there are deletions or billing checks requiring review, and 2 if the connection or environment check fails. Error output omits connection details. There is no HTTP metrics endpoint.

| Signal | Interpretation and response |
| --- | --- |
| Completed and reserved seconds | Current UTC month, limited to retained account records. The threshold uses the sum. Compare with vendor billing separately because rounding, retries and deleted accounts can change actual cost. |
| Stalled uploads | Incomplete chunks at least two minutes old, excluded from current reservations. Check upstream availability and cleanup if this persists. |
| Overdue deletions | Confirmed deletions past the next attempt. Check the worker, database and provider. Never print identity responses. |
| Manual review | A disabled account has no recorded retry date. Reconcile evidence of the request before taking action. |
| Billing problems | Accounts whose last Stripe check failed or needs a decision. Look each one up with the [support command](#paid-but-still-locked). |
| Active sessions | Unexpired access credentials for accounts outside deletion. These are sessions, not unique people. |

The script does not contact a support recipient or install a scheduler. Set thresholds and designate the on-call recipient for each hosted environment before enabling alerts.

## Verification and recovery

For a single disposable run on Windows or macOS install PostgreSQL 17 tools on PATH, Python with `psycopg[binary]==3.3.11`, Chrome and Node. In this directory run `cargo build --locked`, `npm ci --prefix tests --ignore-scripts`, then `python -B tests/native.py --browser --desktop`. The test initializes and removes a separate loopback cluster with a temporary password. It exercises the desktop contract with a memory vault and never contacts real identity, payment or speech providers. The full Rust desktop validation workflow runs this on both operating systems. Dispatch the service workflow to build and probe the container on Linux.

In `service/` run `cargo fmt --check`, `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo build --locked`. For the next test set `TEST_DATABASE_URL` to an empty disposable database on loopback. The test binds it to temporary addresses, so allocate a new database each run.

```text
python -B tests/contract.py target/debug/commit-bird-api
python -B tests/restore.py
```

Append `.exe` to the API path on Windows. Choose the relevant contract options before starting `contract.py`.

| Environment | Additional coverage |
| --- | --- |
| `CB_DB_FAULTS=1` | With psycopg 3, modify the disposable database to check migrations, schema drift, mismatched environments and restart. |
| `CB_DESKTOP_CONTRACT=1` | Exercise the Windows or macOS client with a simulated vault. |
| `CB_BROWSER_CONTRACT=1` | Install Chrome and psycopg 3, then run `npm ci --prefix tests --ignore-scripts` from `service/`. The tests use simulated email and Stripe for registration, resend, reset, sign-in and account management. |

[Restore tests](tests/restore.py) require psycopg 3 and a loopback database role with database creation rights. Configure `PGHOST`, `PGPORT`, `PGUSER` and `PGPASSWORD` in the test environment. The drill creates and drops disposable databases. It migrates the restore target, loads synthetic data and disconnects labeled API sessions to check recovery, error redaction and billing uniqueness. It uses the debug build by default or accepts a binary path.

For a hosted recovery drill, take an encrypted backup, restore it into a separate isolated environment with outbound delivery disabled, compare owner links, account counts, access rows, usage and event counts and measure the recovery interval. Invalidate sessions and grants before permitting access to a restored system. Review the environment binding before a controlled cutover. Retention, backup expiry and a live restore require hosting-owner approval and evidence.
