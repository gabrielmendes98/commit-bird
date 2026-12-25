# SEC · Security, privacy and data isolation

[Technical launch plan](README.md) · [Source checklist](https://github.com/gabrielmendes98/commit-bird/blob/e258e97d459749e544767d5dea5bb64b401bef4c/TODO.md#L92-L95)

## Starting point

Meeting history lives locally. Enabled providers and integrations can send selected data outside the device. Document the actual data paths before adding account and billing traffic.

Inventory the existing app immediately. Extend the tests whenever API, AUTH, PAY or a packaged integration changes. D6 records retention, diagnostic consent and deletion boundaries.

## Acceptance criteria

- [ ] **SEC-01 · Data flows** — For each capture, screenshot, prompt, file import, transcript, GitHub, CLI, room, auth and billing action, record what is read, sent, retained and deleted, by whom and when. Compare observed requests with permissions, recording indicators and product copy. Include the disabled state.
- [ ] **SEC-02 · Temporary content** — Exercise successful capture, failed upload, cancellation, crash and next launch. Search the app’s temporary locations for seeded audio and screenshots. Remove expired temporary copies while preserving deliberate saves and recovery data.
- [ ] **SEC-03 · Redaction** — Place unique synthetic markers in keys, paths, prompts and meeting text. Trigger errors. No secret or meeting payload appears in normal logs, telemetry, crash reports or generated diagnostics.
- [ ] **SEC-04 · Credential access** — Document which component can access provider keys, account refresh credentials, deployment credentials and signing material. Test least-privilege access, revocation and rotation. Provider and signing secrets must stay out of site bundles, child shells and pull request artifacts.
- [ ] **SEC-05 · Isolation** — As user B try to access A’s profile, project data, cached access and billing portal through normal account switching and the API. Verify access follows membership and authorization before and after [workspace removal](13-workspace-removal.md). Revoke membership and test again after refresh.
- [x] **SEC-06 · Diagnostic export** — Offer a preview containing build, platform, operation, error category and correlation ID. Allow cancellation and local export. Verify no automatic upload of a support bundle and no meeting content in the export.
- [ ] **SEC-07 · Deletion and retention** — Delete test data with an active plan and with an expired plan. Verify the documented behavior for local files, recovery copies, hosted records, backups and billing references. Test interruption, retry and revocation on another device.

## How to verify

Use synthetic content and disposable accounts. Attach a sanitized inventory, marker scan summary, lifecycle test results and any unresolved exception. Never attach credentials, raw audio, meeting content or payment details to an issue.

## Implementation references

[Profile paths](../../rust/crates/core/src/paths.rs) · [Secret storage](../../rust/crates/platform/src/secrets.rs) · [AI requests](../../rust/crates/ai/src/request.rs) · [Account lifecycle](03-accounts.md) · [Sharing checks](../stealth-compatibility.md)

## Credential access

| Component | Credentials and boundaries |
| --- | --- |
| [Desktop account client](../../rust/crates/app/src/account/client.rs) | The native store holds the refresh credential and account ID. Access credentials live in memory. Sign-out clears memory and removes the saved login. A locked store requires a retry after unlock. |
| [Personal provider settings](../../rust/crates/core/src/settings.rs) | The app reads the selected profile’s assistant and transcription keys when configured. Included speech uses the product session instead. |
| [Terminal environment](../../rust/crates/term/src/environment.rs) | Child shells exclude app settings beginning with `AGENT_`, `STT_`, `BIRD_` and `COMMIT_BIRD_`. General shells can inherit the user’s own provider and GitHub variables. Keep deployment and signing credentials out of desktop sessions. Coding access requires separate subscription verification. |
| [API and migration jobs](../../service/README.md#deployment-order) | Identity and speech keys belong to the API runtime. Migration and read-only verification require database access and public environment identifiers. Keep the monitoring role separate. |
| [Website](../../site/src/lib/env.ts) | Only public download configuration belongs in the site build. Never place credentials in a `VITE_` variable. |
| [Release catalog](../../scripts/sign-desktop-release.cjs) and [platform signing](../../scripts/sign-windows.cjs) | The offline catalog signer reads its private key. The desktop uses the public verification key. The Windows signer refers to a certificate in the system store. The [Mac packager](../../scripts/package-rust-mac.cjs) selects a signing identity or signs a temporary preview. |

## Evidence

**SEC-04 · Website fixture.** [Download tests](../../site/scripts/test-downloads.mjs) substitute fresh synthetic markers for database, service, provider, repository, billing and signing settings in the test process. They check Vite’s exposed environment, client assets, server bundles and rendered HTML. Text and binary fixtures confirm the scanner rejects marked output. This checks literal marker inclusion. Production role assignments, rotation, native vault permissions and release artifacts still need separate evidence.

**SEC-06 · Verified on Windows in the 0.1.0 development build.** In [Settings → Updates](../troubleshooting.md#review-and-save-a-support-report) the preview and the JSON file use the same [five-field snapshot](../../rust/crates/app/src/diagnostics.rs). The capture reads state flags and chooses fixed descriptions. A random reference ID identifies this report only. The save path uses the profile’s atomic writer and has no network request, analytics or clipboard step. Two Rust tests verified seeded private fields stay out of the report and an unavailable destination cannot overwrite an existing file. The [hidden desktop update suite](../../rust/e2e/hidden_desktop_updates.py) passed 32/32 checks on 25 December 2026, including preview, cancellation with no file, exactly one local export and retention after closing. Physical-device and signed-release checks remain separate.

[Free beta accounts and transcription](account-evidence.md) records local verification, data handling and remaining hosted checks.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
