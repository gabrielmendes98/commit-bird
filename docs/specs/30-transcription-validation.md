# 30 · Transcription provider validation

Before a meeting, verify the saved speech configuration from Settings → Transcription. Keep a credentials check separate from a transcription request.

## Acceptance

- [x] **CHECK-01** Place Test connection beside the saved transcription settings. If edits are pending, require Save or Reset first. A check never starts listening or reads meeting content.
- [x] **CHECK-02** For OpenAI and Groq, check access to the selected transcription model. Reject redirects, bound the request and response, and distinguish key, access, model, rate limit, quota, network and service failures. Never promise available quota on the basis of model access.
- [x] **CHECK-03** Offer a separate cloud audio test with explicit confirmation. Explain that one second of generated silence will be sent and charges may apply. Use no microphone, system audio or prior transcript. Ignore returned text. Cancel before sending or abandon an in-flight result.
- [x] **CHECK-04** Check included-plan access and on-device capability locally. Identify the scope of each result. Clear stale results on settings changes. Never include keys, server messages or raw errors in UI, automation output or reports.

## Provider scope

Use each provider’s single-model metadata endpoint for the connection check. See the [OpenAI model reference](https://platform.openai.com/docs/api-reference/models/retrieve) and [Groq model reference](https://console.groq.com/docs/api-reference#models-retrieve). A restricted key can have different permissions for this lookup and transcription.

## Verification

Exercise the saved settings and a local mock with success, denied access, model missing, rate limiting, quota exhaustion, invalid replies and delayed results. Verify no audio upload on a connection check and no request on cancel. Paid provider tests are opt-in.

## Evidence

| ID | Owner | State | Build | Environment | Result |
| --- | --- | --- | --- | --- | --- |
| CHECK-01–04 | Codex | Verified | [6dd1989 and de78c41](readiness-evidence.md) | Windows and macOS, development | 16 [speech tests](../../rust/crates/ai/src/tests/stt.rs) cover model access, the generated WAV, request limits and error handling. The [Windows rehearsal](../../rust/e2e/hidden_desktop_diagnostics.py) verified the request bodies, unsaved edits and cancellation against a loopback server. Provider billing and production key permissions remain opt-in checks. |

The [installed-device round](../../rust/TESTING.md#before-the-hardware-round) remains open for release sign-off.
