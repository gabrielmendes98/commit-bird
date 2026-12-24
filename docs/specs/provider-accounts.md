# Provider accounts for Commit Bird and future apps

**Recommendation for review · 24 December 2026**
Assume the same company owns and publishes the apps. Commit Bird is the first product. Confirm the legal entity and the name customers should see as publisher before enrollment. The [brand decision](18-brand.md#identity) names the product and website. It does not establish the legal entity.

Use one company team per publishing platform. Give each person their own login with multi-factor authentication. Separate each app's infrastructure, permissions and release pipeline. Choose the payment account based on who sells the product and what customers will recognize on a bank statement.

## What to set up

| Service | For Commit Bird | When a second app launches |
| --- | --- | --- |
| [Cloudflare](https://developers.cloudflare.com/fundamentals/concepts/accounts-and-zones/) | If selected for hosting or DNS, use one company account with a zone for commitbird.com. | Give a new domain its own zone. Separate deployments, data, secrets and tokens by app and environment. Check [permission scopes](https://developers.cloudflare.com/fundamentals/manage-members/scope/) because account-level services such as Workers can span zones. Split accounts when teams need stronger isolation than those controls provide. |
| [Apple Developer Program](https://developer.apple.com/programs/) | Enroll the eligible organization once. The standard US annual fee is $99 for membership. For direct Mac downloads, use Developer ID signing and notarization. | Reuse the membership for the same publisher. Assign a distinct bundle ID and a separate store record if listed. Keep the current Commit Bird bundle ID stable for upgrades. |
| [Google Play Console](https://support.google.com/googleplay/android-developer/answer/9844686?hl=en) | Defer enrollment until there is an Android release. | Use one organization account for the same publisher. Keep each app's package name, release tracks and app permissions separate. |
| [Microsoft Partner Center](https://learn.microsoft.com/en-us/windows/apps/publish/get-started) | Use a company developer account if publishing in the Microsoft Store. Plan signing of the directly downloaded Windows installer separately under [DIST-01](05-distribution.md). | Create a distinct product listing under the same publisher and grant [product-specific access](https://learn.microsoft.com/en-us/windows/apps/publish/partner-center/assign-product-level-custom-permissions-to-account-users). |
| [Stripe](https://docs.stripe.com/get-started/account/multiple-accounts) | Start with one payments account for Commit Bird. Test the checkout, receipt, support information and statement descriptor customers will see. | Reuse the account for a suite with a shared billing identity. Prefer a separate account for an unrelated paid brand with its own support, statements or reconciliation. Separate legal entities with different tax IDs require separate accounts. Group related accounts in a [Stripe organization](https://docs.stripe.com/get-started/account/orgs) for administration and reporting. |

**Decide the Apple publisher name before the first listing.** Apple shows the [organization's legal name as seller](https://developer.apple.com/programs/enroll/). An eligible organization can choose a registered trade name as its [developer name](https://developer.apple.com/help/app-store-connect/create-an-app-record/set-your-developer-name/) when it adds its first app. Apple says that field cannot be edited later. Choose a name that makes sense across the portfolio.

## How to apply the Stripe decision

For example, another Commit Bird subscription tier belongs in the same account as a new price. A separately branded paid app with a different support team and a name customers would not associate with Commit Bird is a good candidate for a second account. Adding an app owned by the same company does not by itself call for Stripe Connect. Reserve the seller onboarding flow for third-party sellers.

For [billing](04-billing.md) and the [backend](02-backend.md), scope product and price mappings, customer references and webhook processing to the Stripe account and environment. Map a verified subscription to its intended app. Before launching the second product, test that paying for one app cannot unlock the other, and that cancelling one subscription leaves the other intact.

## Before creating accounts

1. Confirm who owns the company accounts, who can recover access and who can authorize releases. Use named roles and document recovery without recording secrets here.
2. Record the planned public publisher name and billing identity for each app. Check them against the store listing and a sample receipt.
3. If an app has a different legal owner, an upcoming sale or an independent operations team, revisit account separation before publishing. Verify each vendor's transfer requirements before relying on a future transfer.
