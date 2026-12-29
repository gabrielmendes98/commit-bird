# Recorded behaviour fixtures

The [core](../crates/core/tests/parity_replay.rs) and [AI](../crates/ai/tests/parity_replay.rs) test suites replay the JSON in [fixtures](fixtures) against the current Rust code. These cases came from the retired TypeScript desktop app. Keep the original inputs and expected results independent of the Rust implementation. The recording tools and original app remain in Git history.

Run either suite from `rust/` without Node or live credentials.

```sh
cargo test --locked -p commit-bird-core --test parity_replay
cargo test --locked -p commit-bird-ai --test parity_replay
```

## File format

```json
{ "recordedOn": "win32", "node": "v24.11.1", "cases": [] }
```

This minimal example shows the envelope. Actual fixtures include populated cases and can carry additional metadata.
- `{ "name", "input", "output" }` for a value or a successful result. `null` stands for `undefined`/void.
- `{ "name", "input", "error" }`, where `error` is the exact `error.message`. `errorName` is added when the error class is not plain `Error`, for example `TranscribeError`, `SyntaxError` or `APIConnectionError`.

Optional case fields:

| Field | Meaning |
| --- | --- |
| `fn` | Which function the case exercises, when one file covers several. |
| `platform` | The `process.platform` the case ran under, where results depend on it. |
| `engineDependent: true` | The message text comes from V8, Node or the `openai` SDK, not from app code (JSON parse errors, `EISDIR`, SDK HTTP errors), or from ICU (locale dates). Match these loosely or map them to the port's own text, and document any deliberate differences. |

Encodings:
- `{"$undefined": true}` in an input means a JavaScript `undefined` argument or a missing property.
- Strings are stored in full, including the 60k to 130k-character ones.
- Lone UTF-16 surrogates appear as JSON `\udXXX` escapes. These come from JS slicing a non-BMP character in half, and a Rust `String` cannot hold them. See "Surrogate hazards" below.

## Fixtures

| File | Cases | What it holds |
| --- | --- | --- |
| `auto_answer.json` | 268 | `isAcknowledgment` and `isInterviewPrompt` for 134 texts: English and Portuguese cues, unfinished sentences, unpunctuated prompts, and the places where JavaScript's `\b` and `\s` differ from Rust's. |
| `normalize_shortcut.json` | 142 | `normalizeShortcut(value, platform)` for 71 accelerators: all defaults, legacy defaults, aliases (`CmdOrCtrl`, `Command`, `Option`, `Control`, `Return`, `Esc`, `Backslash`, `Comma`), case, spacing, `Ctrl++`, `+`, empty, duplicated modifiers, non-ASCII. Each runs under `darwin` and `win32`. Input `{ value, platform }`. |
| `validate_settings.json` | 278 | `validateSettings(input)`: defaults, unknown keys dropped, trimming, non-object inputs, and missing, number, blank and whitespace for each of the 28 keys. Also the 200/201 limits (UTF-16 units, astral characters), every enum value and boundary, 27 opacity strings parsed with JS `Number()` (`0x32`, `5e1`, `030`, `-0` and so on), error precedence, and secrets (trimmed, dropped, `Invalid API key.`). 19 shortcut-conflict cases run under both `win32` and `darwin`, because validation normalizes with `process.platform`. |
| `settings_tables.json` | 22 | `settingDefaults` and `legacyShortcutDefaults` as ordered `[key, value]` pairs, `secretKeys`, `shortcutKeys`, and `meetingLanguages` as ordered pairs. Also the keys that accept a blank value (derived by behaviour), and `outputLanguage()` for 16 `OUTPUT_LANGUAGE` values. |
| `settings_store.json` | 30 | `loadSettings` (stored JSON plus env produces env, legacy-shortcut migration, `shortcutVersion`), `publicSettings` (env produces the UI JSON) and `saveSettings` (exact `settings.json` text written, env after, the encryption-unavailable error). `safeStorage` is faked: the stored secret is base64 of `"enc:" + value`. |
| `agent_config.json` | 53 | `readAgentConfig` and `missingAgentKeys` over 20 envs, `missingKeys()` from `env.ts` over 9 `process.env` setups, and `createAgentProvider` (missing-key error or adapter class name). |
| `transcription_config.json` | 68 | `pickTranscriptionProvider`, `readTranscriptionConfig` and `missingTranscriptionKeys` over 21 envs (aliases, case, blanks, legacy keys, unknown providers), plus `createTranscriptionProvider`. |
| `constrain_overlay.json` | 39 | `constrainOverlay(bounds, workArea)`: 6 work areas (negative x/y origins, offset, tiny) times 6 bounds (inside, overflow, far negative, oversize, fractional, zero), plus exact fit, negative size and right edge. |
| `bounded_text.json` | 32 | `boundedText(text, max, label, optional)`: trim, length checked before trim, non-strings, astral and combining characters counted in UTF-16 units, NBSP/ideographic/BOM trimming, ZWSP not trimmed, and error wording for required and optional text. |
| `wav.json` | 46 | `wavHasAudio` and `assertWavHasAudio` (one case each, `fn`) on 23 generated WAVs. The bytes live once in the stamp-level `wavs` map (base64), and `input.wav` names the entry. The WAVs: empty, header-only, 43 bytes, data sizes 23038/23039/23040 and 38398/38399/38400, silent, constant ±119/±120, a single −32768 or 120 sample at either end, an odd trailing byte, loud header bytes, and 16 kHz mono headers. `assertWavHasAudio` returns `null` or an `error`. Thresholds are byte counts (23,040 and 38,400 data bytes, peak 120); the header is never parsed. |
| `agent_requests.json` | 57 | Every `AgentRequest` passed to `AgentService.answer` (see below). |
| `openai_adapter.json` | 56 | `OpenAIProvider.answer`, including the Fast and Ultrafast tiers, built exactly as in production (no injected client) with `globalThis.fetch` scripted. Each case holds the request, the scripted `responses` (status, headers and raw SSE body), `httpCalls[]` (URL, method, stable headers, parsed JSON body; two calls mean the SDK retried once), the `onText` sequence, and the result or error. Covers normal, image, image-only and instructions-only requests; refusal, length, content filter, empty, whitespace and usage chunks; content after `stop`; HTTP 401, 400, 404, 500×2, 500 then 200, 429 then 200; network failure; a stream error event; malformed SSE; and `reasoning_effort` for 8 model ids. Stamp `openaiSdk` is the SDK version. |
| `cloud_stt.json` | 28 | `CloudTranscriptionProvider.transcribe(file, allowEmpty)` with a fake `fetch`. `httpCalls[].form` lists the FormData entries in order (file name, type, size, base64; `model`; `language`; `response_format`). Covers ok, groq, whitespace and empty text with and without `allowEmpty`, non-JSON, HTTP 401/500 (body cut to 400 characters)/413/429, network and non-Error throws, 0/44/45-byte files, a disposed provider, and 7 `MEETING_AUDIO_LANGUAGE` values. |
| `meeting_modes.json` | 15 | `list()` and `active()` on a fresh install, with every built-in mode in full. Then sequences: `load()` of saved files (`meeting` alias, legacy `technical`, unknown id, bad `custom`, malformed JSON, `null`) and choose/save/remove steps. `output[i]` holds each step's `ok` or `error` plus `state` (selected, active, list ids, custom modes, the file written). |
| `history.json` | 50 | A fixed directory (stamp `directory`: 4 meetings, plus a malformed file, a non-UUID name, an upper-case UUID name, a file whose id differs from its name, a `.txt` file and a directory named `<uuid>.json`). Covers `list(query)` for 18 queries plus the no-argument and missing-directory calls, `markdown` for each meeting, `get`/`edit`/`delete` results and every error message, and `add()` with pinned `Date.now` (titles depend on the `intl` stamp: `en-US`, `America/Sao_Paulo`). |

The `openai_adapter.json` and `cloud_stt.json` fixtures preserve the original errors for comparison. The [Rust replay](../crates/ai/tests/parity_replay.rs) checks exact local messages for 11 assistant failures and six transcription failures. These messages omit provider bodies, echoed prompts, parser details and private connection information. The replay still compares requests, multipart fields, retries, streaming updates and successful answers.

### `agent_requests.json` in detail

Each case records one function from the retired TypeScript agent module.
- `askWithContext` (`input.args`),
- `askFromScreenshot` or `askFromFullScreenshot` (`input.args.pngPath`, `referenceIds`, `modeInstructions`),
- `generateMeetingNotes` (`input.args.transcript`, `input.scriptedAnswers`).

The original recording used `getAgentContext` against the context library named in `input.library`. Libraries are defined once in the stamp's `libraries`: `files` become `context-files.json`, `text` becomes `context-text.json`, and `legacyFiles` are written next to them and referenced by relative path.

`output.requests` is the sequence of requests. Each has `keys` (own property order; `signal`, `images` and `text` can be present with value `undefined`), `instructions`, `text` (`null` for undefined), `imageCount` and `images` (`mimeType` plus base64). The fake service answers `answer-<n>`, or the `scriptedAnswers`, and `output.result` is what the function returned. Failing cases add `requestsBeforeError`.

What the cases cover:
- question only, transcript, empty question, empty transcript, mode, empty mode, smart;
- history of 0, 3 and 10 turns (the last 8 are kept), and answers cut to 24,000 units;
- a transcript over 80,000 units (the last 80,000 are kept), and archive (whole transcript, no references, no mode, no coding rules);
- reference selections: all, `[]`, one document, an errored document, notes only, a legacy file, a missing legacy file (error), and over 120,000 characters (error);
- a screenshot, JSON escaping, every field at once, and `OUTPUT_LANGUAGE` variants including `toString`;
- both screenshot prompts with and without context and mode, and a missing PNG;
- meeting notes for an empty, short, exactly-60,000, 60,001 and 130,000-unit transcript (three sections plus a combining request).

## Surrogate hazards

JS `slice` and the `/[\s\S]{1,60000}/g` sectioning count UTF-16 code units. When a cut lands inside a non-BMP character, `JSON.stringify` emits a lone-surrogate escape (`\ud83d` / `\ude00`). Three cases show this:
- `history answers cut to 24000 …`
- `transcript over 80000 keeps the last 80000 units …`
- `130000 units: three sections …`

[The Rust string helpers](../crates/ai/src/js.rs) retain UTF-16 units for slices destined for JSON and escape unpaired surrogates. For a Rust string, a truncated pair is dropped.

Use [the desktop test guide](../TESTING.md) for native capture, permissions, timing and external integrations. The fixtures cannot verify those behaviours.
