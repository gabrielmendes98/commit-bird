# 35 · Production environments and deployment

[Launch plan](README.md) · [backend](02-backend.md) · [release](10-release.md)

Deploy the same API image to independent staging and production services. Each has its own PostgreSQL database, Supabase project, sender and speech credentials.

## Acceptance

- [ ] **ENV-01** A configuration error stops deployment before SQL runs. Build the Docker image from the service directory, including the SQLx build script. Run migrations once before starting replicas. Normal hosted startup only verifies schema and binding.
- [ ] **ENV-02** Verify the public HTTPS origin, environment, source revision, service readiness and account routes without credentials. Reject redirects and mismatched targets. Verify restore and a failed rollout in staging before promoting an image.

## Verification and release decision

Use the [service runbook](../../service/README.md#deployment-order). Record the host, image commit, region, operator, backup and probe outcome, excluding credentials.

Track development checks and external sign-off separately in [beta verification](beta-evidence.md).
