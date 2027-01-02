# 38 · Trusted Windows and Mac distribution

[Launch plan](README.md) · [distribution](05-distribution.md) · [brand](18-brand.md)

Issue reproducible installers for each supported architecture from one reviewed commit.

## Acceptance

- [ ] **SHIP-01** Sign and timestamp the Windows executable, uninstaller and installer. Sign, notarize and staple Mac artifacts. Verify publisher and identity on clean machines. Review bundled runtime notices and redistribution terms.
- [ ] **SHIP-02** Install offline and online, launch bundled helpers and remove without losing customer data. Reject altered artifacts and fail the release if any required signature or notice is missing.

## Candidate handoff

Use [Windows packaging](../windows-release.md) and the [platform matrix](desktop-evidence.md#platform-matrix) to choose the files to test. Keep the publisher certificate, private key and notarization credentials outside the repository and pull-request builds. Verify each package again after download on a clean machine. Compare its hash with the release record, run a first meeting, then test repair, upgrade and uninstall with a seeded profile.

Hand only verified files to [update discovery](39-update-discovery.md) and [website integration](40-public-downloads.md). A failed architecture stays unavailable.

## Verification and release decision

Attach hashes, certificate identities, notarization references, runtime inventory and install logs to the candidate.

Pending. Record the owner, candidate, environment, test outcome and any exception before sign-off.
