# 39 · Update discovery and rollback

[Launch plan](README.md) · [desktop](01-desktop.md) · [distribution](05-distribution.md)

Notify users of a verified compatible update while preserving user control over installation.

## Acceptance

- [ ] **UPDATE-01** Use the signed catalog, honor manual checks and the chosen schedule, and defer interruptions during recordings or terminal work. Reject expired, corrupt, downgraded and mismatched entries.
- [ ] **UPDATE-02** Withdraw a release, interrupt an upgrade and restore the last verified binary with its matching profile. Preserve existing meetings, projects, credentials and settings.

## Upgrade exercise

Start on the previous signed build with a populated disposable profile. Record hashes of saved meetings and board state. Exercise offline, expired catalog, wrong architecture and current-version responses. Confirm a supported update remains optional and installation waits for the user to finish work.

Follow [the rollback drill](../desktop-updates.md) for an interrupted installation and a withdrawn release. Confirm the restored app opens its matching profile and credentials still resolve through the system vault. Report any loss of local work before expanding distribution.

## Verification and release decision

Record both build IDs, catalog revision, seeded profile comparison and recovery time on each supported OS.

Pending. Record the owner, candidate, environment, test outcome and any exception before sign-off.
