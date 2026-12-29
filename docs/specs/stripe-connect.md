# Stripe Connect · Seller payments

[Billing specification](04-billing.md) · [Technical launch plan](README.md)

This addendum governs seller onboarding, direct charges and payouts for commitbird.com. PAY-01 through PAY-08 govern Commit Bird subscriptions. Keep seller payment events separate from subscription entitlements. A successful seller payment alone grants no desktop access.

**Proposed integration for the existing service.** Review a file-by-file plan with the owner before implementation. There is no seller flow in the [subscription backend](../../service/src/billing.rs). Retain the selected configuration, use the existing authentication and secrets conventions, and review any migration from v1 accounts separately.

## Locked Connect configuration

```json
{
  "api": "Accounts v2 (POST /v2/core/accounts)",
  "dashboard": "full",
  "defaults": {
    "responsibilities": {
      "fees_collector": "stripe",
      "losses_collector": "stripe"
    }
  },
  "configurations": [
    "merchant",
    "customer"
  ],
  "charge_type": "direct",
  "onboarding": "stripe-hosted"
}
```

## Seller workflow

Provision the seller server-side with the merchant and customer configurations above. Use a hosted onboarding link created on demand. Keep it out of storage and email. Test return and refresh using a preview URL. The return redirect alone cannot authorize a charge.

Create the PaymentIntent on the connected account with `Stripe-Account`. The intended model makes the seller the merchant of record. Use `application_fee_amount` for the platform fee only. Verify fees, losses, refunds, disputes and payouts against the sandbox ledger.

## Acceptance criteria

1. **Accounts.** Create each seller with `POST /v2/core/accounts` using exactly the locked `dashboard`, `defaults.responsibilities`, and `configurations`. Prefill known seller details (email, country, website). Store the account ID against the user record on the server. Never accept it from the client.
2. **Readiness.** Only charge or pay out once `configuration.merchant.capabilities.card_payments.status` is `active`. Don't rely on reaching `return_url` or on `charges_enabled`.
3. **Payments.** Compute every amount on the server from trusted order data, in the smallest currency unit. Send an idempotency key on every create call.
4. **Webhooks.** Verify every signature and fail closed if the secret is missing. Handle v2 thin events for accounts (`v2.core.account.updated`, `v2.core.account[requirements].updated`, `v2.core.account[configuration.*].capability_status_updated`) plus `payment_intent.succeeded`, `payment_intent.payment_failed`, `charge.dispute.created`, `charge.refunded`, `payout.failed`. Return 2xx fast and make handlers idempotent.
5. **Errors.** Show card errors to the buyer, retry connection errors with backoff, log invalid requests as bugs, and send sellers with outstanding requirements back through onboarding.

## Guardrails

Use sandbox credentials only and obtain owner approval before Stripe writes through MCP. Keep secrets server-side and expose only publishable keys. Pin the API version consistently for the client and webhooks. Exclude v1 account types, the Charges API, `on_behalf_of` and other charge types.

## Done when

- `stripe listen --forward-to <url>/webhook --forward-connect-to <url>/webhook --forward-thin-to <url>/webhook --thin-events '*'` shows events arriving and verifying.
- A test seller completes onboarding using Stripe's test identity values (DOB `1901-01-01`, address `address_full_match`, SSN last 4 `0000`, bank routing `110000000` / account `000123456789`) and the readiness capability is `active`.
- One test payment succeeds, one refund and one disputed payment (`4000000000000259`) are handled, and the funds land where this configuration says they should.
