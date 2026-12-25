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

## Meeting data flows

**SEC-01 · Desktop paths.** This inventory describes the code and local fixtures. Independent checks against the recording indicators, system permissions, network traffic and product copy remain open, including disabled integrations, GitHub, rooms and billing.

| Action | What moves | What remains |
| --- | --- | --- |
| Record and transcribe | [Live transcription](../../rust/crates/ai/src/live.rs) prepares short WAV chunks. A [personal cloud provider](../../rust/crates/ai/src/stt.rs) receives the audio, model, language and optional previous transcript prompt with the user's key. The upload uses memory. [Included speech](account-evidence.md#account-data-and-isolation) uses the product session and quota. [Mac on-device speech](../../rust/crates/ai/src/stt/macos.rs) gives a private WAV path to the local helper. | The helper's file is temporary. [Checkpoints](../../rust/crates/app/src/meetings/checkpoint.rs) and [pending recovery](../../rust/crates/app/src/meetings/recovery.rs) intentionally survive interruption. [History](../../rust/crates/core/src/history.rs) retains saved transcripts and notes until deletion. Deleting local history cannot recall a provider request. |
| Import and ask | The [context library](../../rust/crates/core/src/context.rs) extracts text locally. A [question](../../rust/crates/ai/src/request.rs) can include mode instructions, recent turns, transcript, notes and selected references. An empty reference list keeps notes only. An unspecified list allows all references. Archive questions omit library references and mode instructions. | The profile stores document snapshots and notes in `context-files.json` and `context-text.json`. Removing an imported item leaves the original file alone. Previously sent content follows the recipient's retention rules. |
| Ask about the screen | The [controller](../../rust/crates/app/src/controller.rs) sends the selected region or screen as a PNG with the prompt and applicable context. Cancelling region selection supplies no image. The [Mac screenshot tool](../../rust/crates/platform/src/macos/screen.rs) writes to a temporary directory. | A successful answer enters the conversation and is copied to the system clipboard. The OS and clipboard managers control their copies. |
| Use a meeting assistant | [Codex](../../rust/crates/term/src/meeting.rs) reads the prompt from stdin and images from numbered files. The [Cursor bridge](../../scripts/cursor-bridge.cjs) receives the request through a pipe only when selected. | The Codex answer and images are temporary. [Cursor](../../rust/crates/ai/src/cursor.rs) owns a temporary SDK store for the request. Crash recovery for that store and provider-side retention still need verification. |
| Draft tickets or share work | The [ticket assistant](../../rust/crates/ai/src/tickets.rs) receives meeting content, speaker names and repository hints. The [GitHub reader](../../rust/crates/app/src/github.rs) uses the user's `gh` login. The [shared board](../../rust/crates/app/src/workbench/shared.rs) polls while open. Writes to issues and [invitations](../../rust/crates/app/src/people.rs) require user actions. | Drafting alone creates no GitHub issue. Published issues, labels, assignments and invitations remain at GitHub when the local project is removed. [Workspace removal](13-workspace-removal.md) describes what stays locally. |
| Join a voice room | With the helper installed, the [room client](../../rust/crates/app/src/rooms.rs) connects to the team's server with a room pass. Without the helper it cannot join. When someone takes notes their [speaker session](../../rust/crates/ai/src/speakers.rs) transcribes active speakers separately and the client shares lines with participants. | The note taker saves a local meeting. Other participants may retain shared content. The team operates the room server. Its logging and retention require separate review. |
| Invite a remote agent | Only builds enabling `meeting-agent` can send a [new invitation](../../rust/crates/app/src/agents.rs). After confirmation, the [selected service](../../rust/crates/ai/src/meeting_agent.rs) receives the meeting link, agent name and supported notice. It supplies status, speaker names and transcript lines. | A prior run can be recovered even when new invitations are disabled. Leaving a call and requesting provider deletion are separate operations. Verify remote deletion and local history removal independently. |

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

**SEC-02 · Temporary files.** The [capture lifecycle tests](../../rust/crates/core/src/capture_temp.rs) seed audio, screenshots, Codex images and an answer. A child exits without running destructors. The next cleanup pass takes an exclusive lock on each abandoned marker and removes only the declared files. Repeated cleanup preserves active captures, unrelated files, deliberate saves and recovery data. The [app](../../rust/crates/app/src/main.rs) runs this in the background at normal launch. It skips isolated test profiles and leaves older unmarked folders alone. Unix directories use mode 0700. The app creates WAVs, Codex input images and markers with mode 0600 there.

On 25 December 2026, a locked Windows development run passed 231 core tests, 123 AI tests and all four [Codex meeting tests](../../rust/crates/term/tests/meeting.rs). These cover normal completion, provider failure, timeout, cancellation, excess output and concurrent requests with a fake CLI. The child-process test covers a hard exit and a repeated cleanup pass. Native Mac helper tests, a full restart with the packaged app and inspection of the Cursor SDK store remain open.

**SEC-03 · Transcription and requests.** [Local endpoint tests](../../rust/crates/ai/src/tests/stt.rs) inspect the multipart upload and check that redirects cannot forward audio. Both declared and streamed responses are limited to 128 KiB. Fixed messages replace private response bodies, request URLs and unexpected helper details. [Request formatting tests](../../rust/crates/ai/src/tests/request.rs) cover seeded prompts, images, speaker names and history. [Replay tests](../../rust/crates/ai/tests/parity_replay.rs) check the new error messages against the original request cases.

**SEC-03 · Assistant responses.** The [OpenAI adapter](../../rust/crates/ai/src/openai.rs) rejects redirects and reports status-specific guidance without reading rejected response bodies. Chat and Ultrafast streams report fixed errors for failed events and malformed data. [Two local endpoints](../../rust/crates/ai/src/tests/openai.rs) check that a redirect receives no second request containing a prompt or screenshot. Synthetic markers also cover assistant credentials, buffered audio, speaker labels, generated notes, ticket input and repository hints. A second locked Windows run passed 119 AI unit tests and seven replay suites, including all 56 OpenAI and 28 cloud transcription scenarios. Broader log, telemetry, crash report and packaged-device checks remain open.

**SEC-04 · Website fixture.** [Download tests](../../site/scripts/test-downloads.mjs) substitute fresh synthetic markers for database, service, provider, repository, billing and signing settings in the test process. They check Vite’s exposed environment, client assets, server bundles and rendered HTML. Text and binary fixtures confirm the scanner rejects marked output. This checks literal marker inclusion. Production role assignments, rotation, native vault permissions and release artifacts still need separate evidence.

**SEC-06 · Verified on Windows in the 0.1.0 development build.** In [Settings → Updates](../troubleshooting.md#review-and-save-a-support-report) the preview and the JSON file use the same [five-field snapshot](../../rust/crates/app/src/diagnostics.rs). The capture reads state flags and chooses fixed descriptions. A random reference ID identifies this report only. The save path uses the profile’s atomic writer and has no network request, analytics or clipboard step. Two Rust tests verified seeded private fields stay out of the report and an unavailable destination cannot overwrite an existing file. The [hidden desktop update suite](../../rust/e2e/hidden_desktop_updates.py) passed 32/32 checks on 25 December 2026, including preview, cancellation with no file, exactly one local export and retention after closing. Physical-device and signed-release checks remain separate.

[Free beta accounts and transcription](account-evidence.md) records local verification, data handling and remaining hosted checks.

Record the item ID, build or commit, environment, observed result and a link to the test or redacted report.
