# 35 · Production environments and deployment

[Launch plan](README.md) · [backend](02-backend.md) · [release](10-release.md)

Deploy the same API image to independent staging and production services. Each has its own PostgreSQL database, Supabase project, sender and speech credentials.

## Acceptance

- [x] **ENV-01** A configuration error stops deployment before SQL runs. Build the Docker image from the service directory, including the SQLx build script. Run migrations once before starting replicas. Normal hosted startup only verifies schema and binding.
- [ ] **ENV-02** Verify the public HTTPS origin, environment, source revision, service readiness and account routes without credentials. Reject redirects and mismatched targets. Verify restore and a failed rollout in staging before promoting an image.

## Rollout procedure

1. For each environment, record an owner, API hostname, region, database, identity project, sending domain and the location of the last tested backup. Store only public names in release evidence. Keep credentials in the relevant host’s secret store.
2. Build from `service/`. Validate the full configuration before the migration step. In staging, deliberately use a mismatched environment and confirm the process exits without changing migration history. Start two replicas against the migrated schema and compare their revisions.
3. Use the [deployment probe](../../service/ops/probe.py) from outside the hosting network. Compare the returned commit with the image under review. Stop if the hostname redirects, the API reports a different revision, the anonymous session succeeds or readiness fails.
4. Rehearse restoration in isolation and verify compatibility with the previous client. Promote the approved image only after staging passes. Keep the last known working image and its matching backup until the post-deployment probe passes.

## Verification and release decision

Use the [service runbook](../../service/README.md#deployment-order). Record the host, image commit, region, operator, backup and probe outcome, excluding credentials.

Track development checks and external sign-off separately in [beta verification](beta-evidence.md).
