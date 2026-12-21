# Settings spec (validation, storage, environment)
Sources: `src/settings-config.ts`, `src/settings.ts`, `src/env.ts`, settings parts of `src/main.ts`. Fixtures: `rust/parity/fixtures/{settings_tables,validate_settings,normalize_shortcut,settings_store,agent_config}.json`.
Recorded 2026-11-28 from branch rust-app.

### Rust workspace settings

`workbench-settings.json` stores the optional Boolean `pairProgramming`. Missing or false keeps pairing off. Saving **Settings → Code and reviews** changes this preference. The Meeting and floating overlay layout pickers preserve it when they save immediately. Pairing is limited to ticket sessions. Direct project terminals remain available independently.

Tags: `proven` = code read or a recorded fixture case shows it (fixture cases are cited as `fixture <file>#"<case name>"`); `inferred` = likely, not shown; `unknown` = not settled. Nested bullets and numbered steps inherit the tag of the line that introduces them.

## 1. Model: settings live in `process.env`

- There is no settings object. `loadEnv` copies `.env` files and `loadSettings` copies `settings.json` into `process.env`. Every reader (`publicSettings`, `readAgentConfig`, `readTranscriptionConfig`, `outputLanguage`, the cloud STT language, `shortcutValue`) reads `process.env` at call time. (proven: src/settings.ts:27, src/env.ts:8-19, src/settings-config.ts:7, src/transcription/cloud.ts:31, src/main.ts:365-367)
- Startup order is `loadEnv()`, then the history and modes stores, then `loadSettings()`. A `loadSettings` throw sets `startupError` to `Saved settings could not be loaded. Review and save your settings again.` and startup continues. (proven: src/main.ts:1020-1024)
- `.env` candidates, in order: `cwd/.env`, `<appPath>/.env`, `dirname(appPath)/.env`, each loaded with `override: false`. Values already set (an earlier file, or the real environment) win. (proven: src/env.ts:9-17)
- `settings.json` values override `.env` and the real environment, through `Object.assign(process.env, loaded)`. (proven: src/settings.ts:27; fixture settings_store.json#"stored values override env (Object.assign)")

## 2. Tables (exact values in `settings_tables.json`)

- `settingDefaults` has 26 keys in a fixed order (9 plain settings and 17 shortcuts). Order matters: it is the validation order, the order of the `validateSettings` output, and the key order of `settings.json`. (proven: src/settings-config.ts:11-25; fixture settings_tables.json#"settingDefaults")
- Default shortcuts: `HOTKEY` `CommandOrControl+Shift+\`, `SCREENSHOT_HOTKEY` `Alt+Shift+Space`, `FULL_SCREENSHOT_HOTKEY` `Alt+Ctrl+Space`, `STEALTH_HOTKEY` `Alt+Shift+S`, `OVERLAY_TOGGLE_HOTKEY` `CommandOrControl+\`, the move keys `CommandOrControl+Left/Right/Up/Down`, scroll `CommandOrControl+Shift+Up/Down`, opacity `Alt+Shift+-` / `Alt+Shift+=`, reset `Alt+Shift+0`, `SCREEN_ASSIST_HOTKEY` `CommandOrControl+Enter`, `CLEAR_CHAT_HOTKEY` `CommandOrControl+R`, `SETTINGS_HOTKEY` `CommandOrControl+,`. (proven: src/settings-config.ts:16-24)
- `secretKeys` = `AGENT_API_KEY`, `STT_PROVIDER_API_KEY`. `shortcutKeys` lists 17 keys in the order of `settingDefaults`. (proven: src/settings-config.ts:26-27)
- Every shortcut except `STEALTH_HOTKEY` may be blank. (proven: src/settings-config.ts:28; fixture settings_tables.json#"blank-allowed keys (behavioural)")
- `legacyShortcutDefaults` holds 10 entries, the pre-version-2 defaults that get migrated. (proven: src/settings-config.ts:29-35)
- `meetingLanguages` has 9 locales, in order `en-US`, `pt-BR`, `es-ES`, `fr-FR`, `de-DE`, `it-IT`, `ja-JP`, `ko-KR`, `zh-CN`, each mapped to a display name such as `Portuguese (Brazil)` or `Mandarin Chinese`. (proven: src/settings-config.ts:1-4)

## 3. `outputLanguage()`

- Returns `meetingLanguages[process.env.OUTPUT_LANGUAGE] || "English"`. There is no trim and no case folding: `" pt-BR "` and `pt-br` give English. (proven: src/settings-config.ts:6-9; fixture settings_tables.json#"outputLanguage OUTPUT_LANGUAGE=\" pt-BR \"")
- Quirk: an inherited property name such as `toString` or `constructor` returns a function, and the prompt then reads `Write the response in function toString() { [native code] } unless …`. `validateSettings` blocks this, but `.env` does not. The port should treat it as English. (proven: fixture settings_tables.json#"outputLanguage OUTPUT_LANGUAGE=\"toString\""; fixture agent_requests.json#"OUTPUT_LANGUAGE=toString")

## 4. `normalizeShortcut(value, platform = process.platform)`

1. Lower-case the whole string, split on `+`, and trim each token. The last token is the key; `pop() || ""` makes an empty key `""`. (proven: src/settings-config.ts:40-41)
2. Modifier aliases: `commandorcontrol` and `cmdorctrl` become `cmd` on darwin and `ctrl` everywhere else; `command` becomes `cmd`, `option` becomes `alt`, `control` becomes `ctrl`. Other tokens are kept verbatim (`super`, `meta`, `shift`, unknown words). Duplicates are not removed. (proven: src/settings-config.ts:42-48; fixture normalize_shortcut.json#"win32 \"Alt+Alt+X\"")
3. Key aliases: `return` to `enter`, `esc` to `escape`, `backslash` to `\`, `comma` to `,`. Arrow names, `plus` and the rest are not aliased. (proven: src/settings-config.ts:49)
4. Output is the modifiers sorted (JS default sort, UTF-16 order) plus the key, joined with `+`. Example: `Ctrl++` becomes `+ctrl+` (modifiers `["ctrl", ""]`, key `""`). (proven: src/settings-config.ts:50; fixture normalize_shortcut.json#"win32 \"Ctrl++\"")
- Lower-casing is Unicode-aware: `İ` becomes `i̇`, two code units. (proven: fixture normalize_shortcut.json#"win32 \"Ctrl+İ\"")
- It is used only to compare bindings (conflict detection and workspace key matching). The value stored and registered is the user's text, trimmed. (proven: src/settings-config.ts:59,73-74; src/main.ts:354-357,463)

## 5. `validateSettings(input)`: checks in order; the first failure throws

| # | Check | Error text | Evidence |
|---|---|---|---|
| 1 | `!input` or `typeof input !== "object"` (arrays pass and then fail step 2) | `Invalid settings.` | (proven: src/settings-config.ts:54; fixture validate_settings.json#"non-object input: array") |
| 2 | For each key in `settingDefaults` order: value not a string, or blank after trim when the key is not an optional shortcut | `Enter a value for <KEY>.` | (proven: src/settings-config.ts:57-58) |
| 3 | Same loop: trimmed value longer than 200 UTF-16 units | `<KEY> is too long.` | (proven: src/settings-config.ts:59-60; fixture validate_settings.json#"AGENT_MODEL 101 astral chars (202 UTF-16 units)") |
| 4 | `AGENT_PROVIDER` not in `openai`, `cursor` (case-sensitive) | `Choose a supported agent provider.` | (proven: src/settings-config.ts:62; fixture validate_settings.json#"AGENT_PROVIDER=\"OpenAI\"") |
| 5 | `STT_PROVIDER` not in `auto`, `macos`, `openai`, `groq` (the aliases `speech`/`local` are rejected here) | `Choose a supported transcription provider.` | (proven: src/settings-config.ts:63) |
| 6 | `MEETING_AUDIO_LANGUAGE`, then `OUTPUT_LANGUAGE`, not an own key of `meetingLanguages` | `Choose a supported language.` | (proven: src/settings-config.ts:64-66) |
| 7 | `AUDIO_SOURCE` not in `system`, `microphone`, `both` | `Choose an audio source.` | (proven: src/settings-config.ts:67) |
| 8 | `OVERLAY_DISPLAY` not matching `^(primary\|cursor\|[0-9]+)$` (ASCII digits, any length) | `Choose a display.` | (proven: src/settings-config.ts:68; fixture validate_settings.json#"OVERLAY_DISPLAY=\"12345678901234567890\"") |
| 9 | `AUTO_LAUNCH` not in `on`, `off` | `Choose a login preference.` | (proven: src/settings-config.ts:69) |
| 10 | `Number(OVERLAY_OPACITY)` not an integer in 30..100 | `Overlay opacity must be a whole percentage between 30 and 100.` | (proven: src/settings-config.ts:70-71) |
| 11 | Two non-blank shortcuts with equal `normalizeShortcut` (platform = `process.platform`) | `Each action needs a different shortcut.` | (proven: src/settings-config.ts:73-74) |
| 12 | A secret present (not `undefined`) but not a string (`null`, number, bool, object) | `Invalid API key.` | (proven: src/settings-config.ts:76; fixture validate_settings.json#"secret null rejected") |

- Output: the 26 keys trimmed, in `settingDefaults` order, then each secret that is non-blank after trimming. Unknown keys are dropped and blank secrets are omitted. (proven: src/settings-config.ts:56-59,75-79; fixture validate_settings.json#"secrets both, output order")
- Opacity is rewritten as `String(Number(v))`, using JS `Number()` grammar: `0x32`, `0b110010`, `0o62`, `5e1`, `.5e2`, `50.`, `+50` all become `50`; `030` becomes `30` (decimal, not octal); `30.000000000000001` becomes `30` (float rounding); `-0`, `1_0`, `50abc` and `Infinity` are rejected. (proven: src/settings-config.ts:70-72; fixture validate_settings.json cases `OVERLAY_OPACITY=*`)
- Platform dependence: on win32 `Ctrl+R` conflicts with `CommandOrControl+R` and `Cmd+R` does not; darwin is the reverse. `Return` = `Enter` and `Backslash` = `\` everywhere. (proven: fixture validate_settings.json#"shortcuts win32: Ctrl+R vs CommandOrControl+R (win32 only)", #"shortcuts darwin: Cmd+R vs CommandOrControl+R (darwin only)")
- Shortcut strings are not checked for syntax (`not a shortcut` passes). An invalid accelerator fails later, at `globalShortcut.register`. (proven: fixture validate_settings.json#"shortcuts win32: garbage shortcut text is accepted"; src/main.ts:463)
- Secrets have no length limit. (proven: src/settings-config.ts:75-78; fixture validate_settings.json#"secret 1000 chars has no length limit")

## 6. `loadSettings()`

- Reads `<userData>/settings.json` if it exists. `JSON.parse` errors propagate, and main.ts maps them to the startup error above. (proven: src/settings.ts:9; fixture settings_store.json#"malformed settings.json throws")
- Copies only `settingDefaults` keys whose stored value is a string. Non-strings and unknown keys are ignored. (proven: src/settings.ts:11-13; fixture settings_store.json#"non-string stored values ignored")
- Secrets: a stored string is base64, decoded and passed to `safeStorage.decryptString`. Decrypt errors propagate. (proven: src/settings.ts:14-18)
- Legacy migration runs when `stored.shortcutVersion !== "2"` (strict: the number `2` still migrates). For each shortcut key with a legacy default, the effective value (`loaded[key] ?? process.env[key]`, trimmed and lower-cased) is compared to the legacy default lower-cased; on a match the key is set to the current default. Env-only legacy values are migrated too. (proven: src/settings.ts:19-26; fixture settings_store.json#"legacy migration with shortcutVersion 2 (number) still migrates", #"legacy value only in env is migrated")
- Windows port: `safeStorage` maps to the Credential Manager (`KeyringSecretStore`, ARCHITECTURE.md). The original keeps ciphertext inside `settings.json`; a Windows store keeps it outside. (inferred: rust/docs/ARCHITECTURE.md secrets row — deliberate difference)

Only in the Rust app: `codex` is a third `AGENT_PROVIDER`. It needs no `AGENT_API_KEY` (`missingAgentKeys` is empty), and a blank `AGENT_MODEL` shows `cli-default`, which names no model.

## 7. `publicSettings()` (what the UI sees)

- Each key reads `process.env[key]?.trim()`. Shortcuts use `?? default`, so a blank stays blank. Other keys use `|| default`, so a blank falls back. (proven: src/settings.ts:31; fixture settings_store.json#"blank shortcut stays blank, whitespace trims to blank")
- `AGENT_PROVIDER` and `STT_PROVIDER` are lower-cased; `speech` and `local` are shown as `macos`. If `AGENT_MODEL` is blank and the provider is `cursor`, the model shows `composer-2.5`. (proven: src/settings.ts:32-35)
- Returns `{ values, shortcutDefaults, hasAgentKey, hasTranscriptionKey }`. Secrets never appear, only the two trimmed-non-empty flags. Invalid env values (`Anthropic`, `abc`) pass through unvalidated. (proven: src/settings.ts:36-41; fixture settings_store.json#"invalid values are passed through")

## 8. `saveSettings(input)` and the save IPC

- Writes `{...input, shortcutVersion: "2"}`. For each secret, the value is `input[key] || process.env[key]?.trim()`, so a blank input keeps the current secret; it is encrypted to base64. With no secret anywhere the key is omitted. (proven: src/settings.ts:45-53; fixture settings_store.json#"blank input keeps env secret")
- If a secret must be written and encryption is unavailable, it throws `macOS credential encryption is unavailable. Settings were not saved.` and writes nothing. (proven: src/settings.ts:50; fixture settings_store.json#"encryption unavailable with secret")
- The file is pretty-printed JSON (2 spaces), with the input keys in order, `shortcutVersion` next, then the secrets. It is written through `settings.json.tmp` plus a rename, with mode 0600 (no effect on Windows). The whole file is replaced. (proven: src/settings.ts:54-57; fixture settings_store.json#"existing file fully replaced")
- After writing, every input entry is copied into `process.env`. Keys absent from the input are not deleted. (proven: src/settings.ts:58)
- The `app-save-settings` handler runs these steps in order: (proven: src/main.ts:452-486)
  1. Reject during stealth: `Turn off stealth mode before changing settings.`
  2. Reject when busy or in a session: `Stop listening and wait for the current action before changing settings.`
  3. `validateSettings`.
  4. Unregister all hotkeys and register every non-blank shortcut. The first failure throws `Cannot register <accelerator>. Choose a different shortcut.`, restores the previous env shortcut values and re-registers them; nothing is saved.
  5. `saveSettings`.
  6. Mark busy, then: recompute opacity; apply `AUTO_LAUNCH` (darwin only); reset the overlay layout if `OVERLAY_DISPLAY` changed; `resetAgent()`; `resetTranscription()`; clear `startupError`.
  7. Return `publicSettings()`.
- If `resetAgent` or `resetTranscription` throws, the settings are already on disk while the request rejects. (inferred: src/main.ts:465,481-482 — ordering)
- `defaultOverlayOpacity()` = `OVERLAY_OPACITY/100` when it is an integer in 30..100, otherwise `1`. (proven: src/main.ts:403-406)

## 9. Quirks the port should know

- Settings live in process-global env, so `.env` values for keys never saved stay active, and keys missing from a save input keep their old env value. (proven: src/settings.ts:27,58)
- `validateSettings` normalizes shortcuts with the host platform; the Windows port must use win32 semantics (`CommandOrControl` = `ctrl`). (proven: src/settings-config.ts:43,73)
- The UTF-16 length limit (200) counts emoji as 2. (proven: fixture validate_settings.json#"AGENT_MODEL 199 chars plus one astral (201 units)")
- The error text mentions macOS even though the port targets Windows: `macOS credential encryption is unavailable…`. (proven: src/settings.ts:50)
