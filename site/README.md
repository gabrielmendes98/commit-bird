# Commit Bird · [commitbird.com](https://commitbird.com)

The public page that says what Commit Bird does and sends a visitor to get it. It presents the Rust desktop app in [`../rust`](../rust/README.md) for Windows and macOS. The product tour uses Windows screenshots. Refresh the captures with the [new brand](../docs/specs/18-brand.md#tracker) before publishing.

The page itself is specified in [docs/landing.md](docs/landing.md). This file holds the rules every page of the site follows.

## Run and build

Use Node 22.12 or later for the locked site build. The Linux site job uses Node 22. The site is its own npm package and does not share dependencies with the repository root.

```sh
cd site
npm ci
npm run dev        # http://localhost:5180
npm run build      # writes dist/
npm run preview    # serves dist/ on http://localhost:5181
```

After building, run `npm run test:browser` with Chrome installed. The headless test follows the download links with Tab and Enter, checks their accessible names and focus outlines, and verifies browser history and retry links. It covers phone and desktop widths, a page without JavaScript and a 320 × 205 CSS pixel viewport that simulates 400% zoom. External requests are blocked.

Other scripts include `npm run typecheck`, `npm run format:check`, `npm run check-facts` and `npm run test:downloads`.

The build needs no env file. `.env.example` lists the optional release and account settings.

## How it is built

- Pages are written as React components and **rendered to HTML at build time**. The built page is complete with JavaScript switched off.
- **No React runtime ships.** `scripts/prerender.mjs` fails the build if the JavaScript in `dist/` (files and inline scripts together) exceeds **15 kB gzipped**.
- The final HTML check verifies local images, the social preview, the favicon, scripts and stylesheets in the output. File names must match case even on Windows.
- The build runs in this order: `overlay-css` → `check-facts` → `vite build` → `vite build --ssr` → `prerender` → `tsc --noEmit`.
- In dev, a plugin in `vite.config.ts` fills the same two markers of `index.html` that `prerender.mjs` fills after a build.
- The build must not depend on the machine that runs it: no locale-default or time-zone-default formatting, and no "current year".

## Conventions

### No outside requests

The site makes no API calls and no request to any other host: no analytics, no cookies, no `localStorage`, no third-party scripts. Fonts come from npm packages and are served by the site itself. A change to this needs this section updated first.

### Strings

Every user-facing string, the page title and description included, goes through `t('site.…')` from `src/lib/i18n.ts`. A key the catalog does not have fails the build (`scripts/prerender.mjs`), because it would show as itself.

### Cinematic examples

[Spotlight, Gold Thread and Briefing](src/components/Cinema.tsx) illustrate one fictional meeting. The page renders their final frames at build time. [Playback](src/cinema.ts) runs locally and uses no microphone, screen capture or external service. See [the timing and visual checks](docs/commit-bird-flight.md).

### The interactive product tour and meeting timeline

The overlay shown on the page is drawn with the vendored overlay stylesheet in `src/vendor/overlay.css`.

- `scripts/overlay-css.mjs` reads `src/vendor/overlay.css` and writes `src/generated/overlay.css`, with every rule scoped under `.mc-overlay`. It drops the page-level rules (`html, body`), turns `:root` into the wrapper, and turns element ids into classes, because the page shows the overlay several times. The generated file is not committed.
- `src/components/OverlayDemo.tsx` renders the overlay structure with the key labels and status names the app shows.
- Answers are rendered by `src/vendor/overlay-markdown.js`, at build time.
- The overlay is a picture of the interface: its buttons and input are `inert`, so they are not tab stops. The answer text stays readable by screen readers, and every example is labelled as an example.
- It leaves out the Stealth key and the Protect button (see Copy).
- On narrow screens it keeps its status, answer and composer and drops the key row and toolbar. The real overlay is 840 px wide and would be unreadable scaled down.

### GitHub workspace example

The [project demo](docs/github-workspaces.md) at `#workspaces` uses fictional GitHub accounts. Select a project to view its board and repository. Following the checkout decision selects its ticket, and Open in Code continues the example. No GitHub request is made.

### From conversation to code

**Follow a decision** opens the Alerts transcript and its matching recap. The ticket link opens the fictional Amber board. **Open in Code** on #24 selects the ticket path. Ordinary visits to the [Windows Code example](src/components/CodeDemo.tsx) start with a local project and no ticket.

Both paths let visitors select Claude Code or Codex. Pair review follows committed changes in the checkout ticket’s separate worktree. Swap roles, send the finding back, review the fix, and inspect the final diff and checks. **Create demo draft** shows a fictional GitHub draft linked to #24. The local branch and the GitHub repository are never touched.

The [controller](src/code-demo.ts) changes the displayed example in memory. It never connects to a CLI, an account, a repository or a backend. With JavaScript disabled, the initial diff and both starting points remain visible. With reduced motion, all actions are immediate.

### Downloads

**Get the app** opens the [platform picker](src/components/Download.tsx) at `#platforms`. With JavaScript, recognizable Windows and Mac desktops go directly to `#download` and `#mac-setup` respectively. Mobile, unfamiliar and conflicting browser hints keep the picker. Visitors always choose the Mac architecture themselves. Explicit choices are preserved. Each screen has a fragment link, so the picker, instructions and browser Back work with JavaScript disabled. With JavaScript enabled, a normal download click also opens `#install` while the browser handles the file. The browser does not tell the page whether a visitor saved or ran the app.

| Build setting           | Windows button and guide                                                    |
| ----------------------- | --------------------------------------------------------------------------- |
| Verified GitHub release | Download the tested setup file and see the version, size and release notes. |
| No release or override  | Download the public `main` source ZIP, then extract and build with Rust.    |
| URL ending in `.zip`    | Download a portable build and extract it before running the app.            |
| Installer URL           | Download the installer and follow the setup prompts.                        |

#### Mac download evidence

Keep [mac-release.json](src/content/mac-release.json) empty until a signed, notarized package passes installation and offline launch on its intended architecture. Follow the [desktop release guide](../docs/desktop-updates.md) and record each clean Mac result in a separate local JSON report. Use the exact tested `version`, `target` (`macos-aarch64` or `macos-x86_64`), `bytes` and lowercase hex `sha256` of the ZIP. Record `notarized`, `cleanInstall` and `offlineLaunch` as booleans from the test. Retain the underlying reports with the release. The connector checks the operator's evidence and cannot perform the native installation tests itself.

After publication, set `COMMIT_BIRD_UPDATE_PUBLIC_KEY` to the same pinned public key used by the desktop. From the repository root run `node scripts/connect-mac-release.cjs /path/to/desktop.json /path/to/arm.tested.json /path/to/intel.tested.json` with just the reports for tested architectures. This replaces the list of Mac targets after verifying the signed, current catalog, stable GitHub release, release notes, public URLs, byte counts and SHA-256 values. Rebuild and test the site. To withdraw all Mac downloads, restore the empty pin with null version and an empty assets array, then rebuild and redeploy. Site links are static.

#### Preview builds

For a preview, set `VITE_DOWNLOAD_URL` before building to an HTTPS URL or a root-relative file path. This overrides the pinned release and clears its metadata. Host the file separately or place it at the matching path under `public/`. For a different origin, the server must return a downloadable attachment. Check both download buttons, **Download again** and the first launch step against the real file before publishing.

#### Windows installer

Run `node scripts/package-windows.cjs` at the root of the **main** checkout with its root npm dependencies installed. From the landing page checkout, pass the Rust checkout as the first argument. The script builds the locked Rust release and uses the NSIS toolset from electron-builder. The first run may download the compiler.

The unsigned output in `rust/target/release/` is for local evaluation. It installs the desktop app and a Commit Bird shortcut for the current Windows account. Removing it leaves meeting history and settings intact. The separate voice room helper is outside this package. Sign and verify the release before publishing. Keep binaries and signing material out of Git.

For a local build, run these commands from `site/` on the merged branch. Replace the filename when the version changes. The local preview label and file size come from the build settings.

```powershell
$installer = Get-Item '../rust/target/release/CommitBird-0.1.0-Setup.exe'
$env:VITE_DOWNLOAD_URL = '/' + $installer.Name
$env:VITE_DOWNLOAD_VERSION = $installer.VersionInfo.FileVersion
$env:VITE_DOWNLOAD_BYTES = [string]$installer.Length
$env:VITE_DOWNLOAD_PREVIEW = 'true'
npm run build
if ($LASTEXITCODE -eq 0) {
    Copy-Item -LiteralPath $installer.FullName -Destination dist
    npm run preview -- --host 127.0.0.1
}
```

Use a fresh shell for a normal build. Follow the [Windows release guide](../docs/windows-release.md) to sign, test and pin a public release. The site derives all three download URLs and release notes from [the verified version](src/content/windows-release.json). A normal build and a visit to the page require no GitHub API calls.

### Facts come from the Rust source

`scripts/check-facts.mjs` runs at the start of every build. It fails when:

- a shortcut in `src/content/shortcuts.json` differs from `SETTING_DEFAULTS` in `../rust/crates/core/src/settings.rs`;
- `src/content/modes.json` differs from `BUILT_IN_MODES` in `../rust/crates/core/src/modes.rs`, in name, group or order;
- the app lost a button, provider, document format, credential store, or audio source that a sentence of the page relies on (Copy Markdown; OpenAI/Codex/Cursor; PDF/DOCX/PPTX/TXT; Credential Manager/Keychain; the PC, the microphone, both);
- the commands in `src/content/build.json` are not the Windows and macOS "Build and run" blocks of `../rust/README.md`;
- the card, provider, label or placeholder in `src/content/key-field.json` differs from the agent key field in [the Rust settings](../rust/crates/app/src/ui/settings/).

### Identity

The header, footer, overlay demo and favicon use the [Commit Bird exports](public/). The SVG masters and guide live in [brand/commit-bird](../brand/commit-bird/README.md). Run `node brand/commit-bird/export.cjs` from the repository root on `main` to refresh the site artwork. The landing page pairs deep plum and ivory with champagne gold. The application retains its own theme and status colours.

- [Colour tokens](src/index.css) define the page ground (`graphite`, `#110F13`), text (`ink`, `#FAF5ED`), headline accent (`sand`, `#F7CA7E`), primary action (`signal`, `#EFBF70`) and focus ring (`signal-bright`, `#FFDDA0`).
- [Commit Bird](src/components/CommitBird.tsx) uses the untiled paths from `brand/commit-bird/bird.svg` so the wings can move independently. Keep these paths in sync when updating the master. [SoundWave](src/components/SoundWave.tsx) draws the gold waveform once at build time. CSS staggers the strands for a continuous ripple beside the headline and lifts the wave on scroll behind the closing bird.
- Status colours (recording red, reply blue, listening amber) appear only inside the overlay, where the app uses them. Whoever speaks in the drawn call is marked in `sand`, a warm neutral.
- Type: Bricolage Grotesque for headlines, Instrument Serif italic for the gold line, the system interface font for text (Segoe UI on Windows, as in the app), JetBrains Mono for keys and times.
- The [Codex icon](../brand/providers/README.md) identifies the integration in the coding demo. Keep it separate from the Commit Bird identity.

### Copy

A claim on the site must be true of the app as it is today.

- **May claim:**
    - It runs on Windows 10 and 11 and on macOS 13 or later, and nowhere else. There is no Linux app and no iOS app in this repository.
    - It listens to what the computer plays, the microphone, or both, and shows a live transcript.
    - Questions about the conversation or the screen (a region or the whole screen), answered in an overlay that stays on top.
    - The built-in modes plus your own, with your documents (PDF, Word, PowerPoint, text).
    - Meetings saved to History on the computer with AI notes, search, and Markdown export.
    - No account required. Your own API key, kept in Windows Credential Manager, or encrypted on a Mac. An account is only needed for included transcription and paid plans.
    - The Windows app can start Claude Code or OpenAI Codex using the installed tool’s own sign-in. Tickets are optional for direct edits. Pair programming reviews committed changes in a ticket session. The tool names describe the coding workflow and are separate from meeting transcription.
- **May not claim:**
    - That it is undetectable or invisible on a shared screen. The app's own text says that protection is best effort.
    - "Nothing leaves your PC." Audio, questions and screenshots go to the AI provider the user chooses, and the page says so. With an included option they go through Commit Bird first, and the page says that too.
    - Zoom, Meet or Teams by name. The app has not been run on a real call. The page says "any call app".
    - On-device transcription. The Cursor provider is named once, in What goes where, because on a Mac it can be sent things.
    - Linux, iOS or any system without an app in this repository.
    - "Free" or "open source" (the repository has no license), prices, speed or accuracy figures, model names, customer names or testimonials.
- **Not shown:** stealth mode, screen-share protection and auto-answer. They exist in the app, but they don't fit a page about meetings, and the first two can't be promised. Interview modes appear by name in the list of modes.
- **Examples are fictional.** The example meeting is the product sync the mock server uses (`../rust/crates/mock/src/script.rs`). Every example is labelled as one.

### Links

`src/lib/links.ts` holds every destination. A link without a destination is not rendered, so the page has no dead links.

| Link                                   | Destination                                                                                                                                                |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Main button                            | The platform picker at `#platforms`, enhanced for recognized desktops. The [Windows link and its guide](#downloads) depend on the configured release file. |
| GitHub                                 | The repository.                                                                                                                                            |
| Sign in, Choose a plan, Manage billing | The [account page](../service/README.md#account-page) at `VITE_ACCOUNT_URL`. Not rendered without that setting.                                            |
| Support                                | Not rendered until a support channel is agreed (BRAND-06).                                                                                                 |
| Privacy, Terms                         | Not rendered until the pages exist.                                                                                                                        |

#### Account links

Set `VITE_ACCOUNT_URL` to the public HTTPS address of the account service, without a path. The build refuses anything else. The page only links there and never sends a request, so signing in, plans and payments stay on the service. Set it for the production build only after the service passed its own checks, and never to a staging address. Prices stay off the page until D4 settles them. Stripe shows the price before anyone pays.

## Screenshots of the app

The [product stills](public/shots/) use the Dark theme and fictional data from the desktop app. The site build never opens the desktop app.

The [gallery and close-ups](src/components/ProductTour.tsx) and [decision trail](src/components/DecisionTrail.tsx) share six captures. [ProductStill](src/components/ProductStill.tsx) frames each image using its original pixel coordinates. When replacing a capture, check the crop, text alternatives, mobile excerpts and email highlights together.

| PNG stem           | Windows example                       | Size       |
| ------------------ | ------------------------------------- | ---------- |
| product-glance     | Glance overlay                        | 546 × 317  |
| product-live       | Conversation                          | 940 × 620  |
| product-briefing   | Checkout review recap                 | 1180 × 800 |
| product-board      | Checkout review action board          | 1180 × 800 |
| product-followup   | Checkout review email                 | 1180 × 800 |
| product-transcript | Checkout review transcript highlights | 1180 × 800 |

To refresh the workspace tour and product stills, run these commands in the `rust/` directory on Windows. Copy the resulting PNGs into `site/public/shots/`. The Glance overlay is a separate capture.

```powershell
cargo build --locked -p commit-bird
$env:COMMIT_BIRD_SHOT_THEME = "dark"
.\target\debug\commit-bird.exe --shot S08 --size 1280x800 --out window-history.png
.\target\debug\commit-bird.exe --shot S07 --size 1280x800 --out window-transcript.png
.\target\debug\commit-bird.exe --shot P07 --size 1280x800 --out window-modes.png
.\target\debug\commit-bird.exe --shot CONVERSATION --size 940x620 --out product-live.png
.\target\debug\commit-bird.exe --shot RECAP --size 1180x800 --out product-briefing.png
.\target\debug\commit-bird.exe --shot RECAP-BOARD --size 1180x800 --out product-board.png
.\target\debug\commit-bird.exe --shot RECAP-MAIL --size 1180x800 --out product-followup.png
.\target\debug\commit-bird.exe --shot RECAP-TRANSCRIPT --size 1180x800 --out product-transcript.png
```

Check that no hover tooltip obscures the content. The desktop tour shows the top of Saved meetings and Modes and the bottom of Transcript. On smaller screens, CSS frames each pane at its native size with horizontal scrolling when needed. At 42:10 the example meeting reuses the Saved meetings pane and marks the first card. Recheck the crops and highlight when replacing a still.

| View                                      | Left | Top | Width | Height |
| ----------------------------------------- | ---: | --: | ----: | -----: |
| Saved meetings                            |  327 |  32 |   953 |    354 |
| Transcript                                |  327 | 540 |   953 |    260 |
| Release review mode                       |  576 |  81 |   704 |    560 |
| Weekly product sync within Saved meetings |   16 | 169 |   299 |    169 |

## Before launch

- [ ] A signed release on a public host, with the matching URL and metadata in the site build.
- [ ] A license for the repository.
- [ ] The repository owner's agreement to publish the page.
- [ ] Hosting and a domain. `dist/` works on any static host.
- [ ] One run of the app against a real AI provider.
- [ ] One real call, so the page can say which call apps it was tried with.
- [ ] A privacy text, and its link in the footer.
- [x] A [social preview image](public/commit-bird.png).
