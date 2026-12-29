# Commit Bird · [commitbird.com](https://commitbird.com)

The [landing page](docs/landing.md) presents the [desktop app](../rust/README.md) and links to downloads and optional account services. Run commands in `site/` unless a different directory is specified.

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
- **No React runtime ships.** `scripts/prerender.mjs` fails the build if the JavaScript in `dist/` (files and inline scripts together) exceeds **15 KiB gzipped**.
- The final HTML check verifies local images, the social preview, the favicon, scripts and stylesheets in the output. File names must match case even on Windows.
- The build runs in this order: `overlay-css` → `check-facts` → `vite build` → `vite build --ssr` → `prerender` → `tsc --noEmit`.
- In dev, a plugin in `vite.config.ts` fills the same two markers of `index.html` that `prerender.mjs` fills after a build.
- The build must not depend on the machine that runs it: no locale-default or time-zone-default formatting, and no "current year".

## Conventions

### No outside requests

Page rendering uses local assets. Keep analytics, cookies, browser storage and third-party scripts out of the demos. Fonts ship with the site. Account and download actions use [explicit links](#links).

### Strings

Every user-facing string, the page title and description included, goes through `t('site.…')` from `src/lib/i18n.ts`. A key the catalog does not have fails the build (`scripts/prerender.mjs`), because it would show as itself.

### The interactive product tour and meeting timeline

The overlay shown on the page is drawn with the vendored overlay stylesheet in `src/vendor/overlay.css`.

- `scripts/overlay-css.mjs` reads `src/vendor/overlay.css` and writes `src/generated/overlay.css`, with every rule scoped under `.mc-overlay`. It drops the page-level rules (`html, body`), turns `:root` into the wrapper, and turns element ids into classes, because the page shows the overlay several times. The generated file is not committed.
- `src/components/OverlayDemo.tsx` renders the overlay structure with the key labels and status names the app shows.
- Answers are rendered by `src/vendor/overlay-markdown.js`, at build time.
- The overlay is a picture of the interface: its buttons and input are `inert`, so they are not tab stops. The answer text stays readable by screen readers, and every example is labelled as an example.
- It leaves out the Stealth key and the Protect button (see Copy).
- On narrow screens it keeps its status, answer and composer and drops the key row and toolbar. The real overlay is 840 px wide and would be unreadable scaled down.

Use the [landing page checks](docs/landing.md) for the flight, workspace switcher and coding demo. Keep accounts and meeting content fictional.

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

Use the [Windows release guide](../docs/windows-release.md) for packaging, clean-machine verification and publishing. For a local preview, run the following from `site/` after building an unsigned installer. Substitute the actual version.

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

Use a fresh shell for a normal build. Follow the [Windows release guide](../docs/windows-release.md) to sign, test and pin a public release. The site derives the Windows download URL and release notes from [the verified version](src/content/windows-release.json). A normal build and a visit to the page require no GitHub API calls.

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

- Match [desktop capabilities](../rust/README.md) and name the relevant platform and prerequisites. Separate local listening, supported Mac on-device speech, personal cloud keys and signed-in included services.
- Distinguish assistant access from transcription access. Tickets are optional for project coding. Pair review uses committed work in a ticket session.
- Explain what leaves the device. Avoid guarantees of invisible screen sharing or unverified call compatibility, performance, prices or licensing. Keep stealth and auto-answer out of the meeting demo.
- Use [the release matrix](../docs/specs/desktop-evidence.md#platform-matrix) to qualify claims about tested builds.

### Links

[Link definitions](src/lib/links.ts) omit unset destinations. The permissions link scrolls to the page’s data-flow explanation.

| Link                                   | Destination                                                                                                                                                |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Main button                            | The platform picker at `#platforms`, enhanced for recognized desktops. The [Windows link and its guide](#downloads) depend on the configured release file. |
| GitHub                                 | The repository.                                                                                                                                            |
| Sign in, Choose a plan, Manage billing | The [account page](../service/README.md#account-page) at `VITE_ACCOUNT_URL`. Not rendered without that setting.                                            |
| Support                                | Not rendered until a support channel is agreed (BRAND-06).                                                                                                 |
| Policy pages                           | Not rendered until the pages exist.                                                                                                                        |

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

Use [website acceptance checks](../docs/specs/09-website.md) and [the launch checklist](../TODO.md#finish-the-site-policies-and-documentation). Confirm publication approval, licensing, privacy and support destinations, verified packages, [provider marks](../brand/providers/README.md) and real-device results before advertising them.
