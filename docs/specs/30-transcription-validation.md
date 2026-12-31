# 30 · Transcription provider validation

Before a meeting, verify the saved speech configuration from Settings → Transcription. Keep a credentials check separate from a transcription request.

## Acceptance

- [ ] **CHECK-01** Place Test connection beside the saved transcription settings. If edits are pending, require Save or Reset first. A check never starts listening or reads meeting content.
- [ ] **CHECK-02** For OpenAI and Groq, check access to the selected transcription model. Reject redirects, bound the request and response, and distinguish key, access, model, rate limit, quota, network and service failures. Never promise available quota on the basis of model access.
- [ ] **CHECK-03** Offer a separate cloud audio test with explicit confirmation. Explain that one second of generated silence will be sent and charges may apply. Use no microphone, system audio or prior transcript. Ignore returned text. Cancel before sending or abandon an in-flight result.
- [ ] **CHECK-04** Check included-plan access and on-device capability locally. Identify the scope of each result. Clear stale results on settings changes. Never include keys, server messages or raw errors in UI, automation output or reports.

## Provider scope

Use each provider’s single-model metadata endpoint for the connection check. See the [OpenAI model reference](https://platform.openai.com/docs/api-reference/models/retrieve) and [Groq model reference](https://console.groq.com/docs/api-reference#models-retrieve). A restricted key can have different permissions for this lookup and transcription.

## Verification

Exercise the saved settings and a local mock with success, denied access, model missing, rate limiting, quota exhaustion, invalid replies and delayed results. Verify no audio upload on a connection check and no request on cancel. Paid provider tests are opt-in.
