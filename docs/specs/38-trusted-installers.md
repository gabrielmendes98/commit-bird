# 38 · Trusted Windows and Mac distribution

[Launch plan](README.md) · [distribution](05-distribution.md) · [brand](18-brand.md)

Issue reproducible installers for each supported architecture from one reviewed commit.

## Acceptance

- [ ] **SHIP-01** Sign and timestamp the Windows executable, uninstaller and installer. Sign, notarize and staple Mac artifacts. Verify publisher and identity on clean machines. Review bundled runtime notices and redistribution terms.
- [ ] **SHIP-02** Install offline and online, launch bundled helpers and remove without losing customer data. Reject altered artifacts and fail the release if any required signature or notice is missing.

## Verification and release decision

Attach hashes, certificate identities, notarization references, runtime inventory and install logs to the candidate.

Pending. Record the owner, candidate, environment, test outcome and any exception before sign-off.
