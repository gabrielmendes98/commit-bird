# Project selection on the landing page

The [project demo](../src/components/WorkspaceSwitcher.tsx) keeps the existing `#workspaces` link. It uses the [fictional projects](../src/content/workspaces.ts) and never contacts GitHub.

- Choose Checkout or Storefront. The account, role, and board change together.
- Open Project details to see the repository and ticket count. Board restores the ticket.
- Follow the checkout decision after selecting Storefront. The example returns to Checkout and shows ticket 24. Open in Code continues the story.
- Without JavaScript, Checkout remains readable. The project selector is disabled. Reduced motion keeps the wings still.

The [browser script](../src/workspaces.ts) does not read profile files, browser storage or credentials.
