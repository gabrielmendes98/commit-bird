# commit-bird-mock

A local stand-in for the OpenAI and Groq HTTP APIs, so Commit Bird can be run and tested without real API keys. The source is in `rust/crates/mock`. Replies are deterministic.

## Start and stop

From the repository root, on a trusted development machine. Compose publishes port 8787 on all interfaces. To limit access to loopback, use the direct Cargo command below. Use only synthetic requests and mock keys.

```sh
docker compose -f rust/docker/compose.yml up -d --build   # build and start on port 8787
docker compose -f rust/docker/compose.yml logs -f         # one line per request
docker compose -f rust/docker/compose.yml down            # stop and remove
```

The container reports `healthy` once `GET /health` answers. The image builds from a one-crate workspace (`docker/workspace.toml`) plus the real `Cargo.lock`, so the Windows-only crates are never compiled. If the root `Cargo.toml` changes `[workspace.package]` or a dependency the mock inherits, update `workspace.toml` to match.

To run it without Docker:

```sh
cd rust
HOST=127.0.0.1 cargo run --locked -p commit-bird-mock
```

| Variable | Default | Meaning |
| --- | --- | --- |
| `PORT` | `8787` | Listening port |
| `HOST` | `0.0.0.0` | Listening address |
| `MOCK_DELAY_MS` | `25` | Pause between streamed chunks (compose passes it through from your shell) |

## Point the app at it

Use these settings in a disposable profile. For a PowerShell session see [the Windows walkthrough](../TESTING.md#start). Any non-empty key works, because the mock only checks that the key is sent as `Bearer`:

```sh
COMMIT_BIRD_OPENAI_BASE_URL=http://127.0.0.1:8787/v1
COMMIT_BIRD_GROQ_BASE_URL=http://127.0.0.1:8787/openai/v1
AGENT_PROVIDER=openai
AGENT_API_KEY=mock-key
STT_PROVIDER=groq            # or openai
STT_PROVIDER_API_KEY=mock-key
```

## Endpoints

| Route | Behaviour |
| --- | --- |
| `POST /v1/chat/completions` | Chat Completions. With `stream: true` it sends SSE: a role chunk, one `delta.content` per word, a chunk with `finish_reason`, then `data: [DONE]`. Without it, a plain `chat.completion` object. `stream_options.include_usage` adds a usage chunk. |
| `POST /v1/responses` | Responses (the Ultrafast tier), always streamed: `response.output_text.delta` per word, then `response.completed` (or `response.refusal.delta` / `response.incomplete` with the control headers). Same replies as chat. |
| `POST /v1/audio/transcriptions` and `POST /openai/v1/audio/transcriptions` | Multipart: `file` (WAV), `model`, optional `language`, `response_format` (`json`, `text` or `verbose_json`) and `prompt`. Returns the next sentence of a fixed 30-sentence product meeting, cycling. Silent audio (peak below 120 on 16-bit samples) returns `{"text":""}` and does not advance the script. A file that is not RIFF/WAVE gets a 400. |
| `GET /health` | `{"status":"ok",...}`, without auth |
| `GET /__requests` | The last 50 requests as a JSON array, oldest first: path, status, auth state, model, image count, a summary of the messages or form fields, the reply kind, and a timestamp. Image data and keys are never stored. |
| `DELETE /__requests` | Clears the log and rewinds the meeting script to its first sentence |

Chat replies are picked from the request, checking in this order:

1. **Notes.** The instructions mention "meeting notes" or "Combine these meeting note sections". The reply is Markdown with Summary, Decisions, Action items and Open questions.
2. **Improve.** The payload's `question` contains "Improve the previous programming solution". The reply is the optimized solution. Earlier questions in `conversation` are not checked, so follow-up questions stay normal answers.
3. **Archive.** The instructions mention saved meetings, or the `transcript` is the archive JSON. The reply cites the first meeting's title and date.
4. **Coding.** An image is attached and the instructions mention a screenshot. The reply follows the `CODING_RESPONSE_RULES` format: problem recap, Python code, time and auxiliary space complexity, an edge case, and an "Improve solution" next step.
5. **Answer.** Everything else gets two to four sentences that quote the payload's `question` and the latest transcript sentence.

## Control headers

API routes need `Authorization: Bearer <anything>`. Without it they return a 401 with an OpenAI-style body: `{"error":{"message","type","param","code"}}`.

| Header | Routes | Effect |
| --- | --- | --- |
| `x-mock-status: <400-599>` | all API routes | Returns that status with a matching OpenAI-style error body. It is checked after auth. Values outside 400-599 get a 400. |
| `x-mock-finish: length` or `content_filter` | chat | Streams the first half of the reply, then ends with that `finish_reason` |
| `x-mock-refusal: 1` | chat | Sends `delta.refusal` chunks instead of content (non-streamed: `message.refusal`, `content: null`) |
| `x-mock-delay-ms: <n>` | all API routes | Chat: overrides `MOCK_DELAY_MS` for this request. Transcription: waits n ms before answering. |

Example:

```sh
curl -N http://127.0.0.1:8787/v1/chat/completions \
  -H "Authorization: Bearer mock" -H "Content-Type: application/json" -H "x-mock-finish: length" \
  -d '{"model":"gpt-4.1-mini","stream":true,"messages":[{"role":"system","content":"Answer"},{"role":"user","content":[{"type":"text","text":"{\"question\":\"Status?\"}"}]}]}'
```
