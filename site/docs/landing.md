# Landing page and demo checks

[LandingPage.tsx](../src/LandingPage.tsx) defines the order of the sections at `/`. Use the [site guide](../README.md) for build commands, checked facts, release metadata and image updates. The page illustrates a fictional meeting and its follow-up work. It never needs a real meeting, GitHub account or CLI.

## Flight and playback

The [cinematic scenes](../src/components/Cinema.tsx) connect the Ask shortcut to the bird beside the answer, then to a saved briefing. The [playback controller](../src/cinema.ts) uses a seven-second clock. Check this sequence when changing the path, captions or playback controls. Use the [site tokens](../src/index.css) and the [brand masters](../../brand/commit-bird/README.md) for artwork.

| Element                     | Role    | Starts  | Duration | Motion                           | Relationship                              |
| --------------------------- | ------- | ------- | -------- | -------------------------------- | ----------------------------------------- |
| Shortcut                    | Support | 1450 ms | 260 ms   | Both keys press                  | Starts the flight                         |
| Spotlight slide and caption | Support | 1510 ms | 670 ms   | Slide dims as the question rises | Leaves space for the reply                |
| Commit Bird                 | Lead    | 1530 ms | 720 ms   | Wings bank once, then settle     | Moves from the shortcut to the reply      |
| Answer                      | Lead    | 2020 ms | 380 ms   | Card fades in as one unit        | Catches the bird on landing               |
| Briefing                    | Lead    | 4670 ms | 600 ms   | A saved page covers the reply    | Turns the two commitments into follow-ups |

The headline, links, call frame and playback controls stay still so the visitor can keep reading and use the page at any time. With reduced motion or scripting disabled the answer and saved recap appear immediately. The [gold waveform](../src/components/SoundWave.tsx) beside the headline and in Gold Thread uses a 7.2-second CSS cycle with 52 ms between adjacent strands. Both stop for reduced motion.

For a visual check, pause at 1.9 seconds to see the bank and at 2.25 seconds to check the landing. At 4.95 seconds in Briefing the saved page should cover the answer without superimposing text. Check the caption at phone, tablet and short laptop sizes.

## One meeting, start to finish

[MeetingClock](../src/components/MeetingClock.tsx) generates its timing from [the meeting stops](../src/content/meeting.ts). This is a scroll-driven timeline, independent of the hero player. Check the transition between captions, the highlighted speaker and the screenshot selection. Where scroll animation is unavailable or motion is reduced, the steps must remain readable in order.

| Time  | Keys                 | What happens                                       | Overlay                    | Drawn small            |
| ----- | -------------------- | -------------------------------------------------- | -------------------------- | ---------------------- |
| 00:00 | Start or end session | You start a session and it listens                 | Recording                  | What Priya says        |
| 07:42 | Ask                  | Someone asks, and you ask about the conversation   | Answer from the transcript | What Marcus said       |
| 19:05 | Region screenshot    | You drag a box around part of the screen           | Answer from the screenshot | The chart in its box   |
| 42:10 | Start or end session | You end the session and the app prepares the recap | Ready                      | The meeting in History |

The briefing and [decision trail](../src/components/DecisionTrail.tsx) connect the conversation to owners and follow-ups. For the underlying product views use the [native screenshot instructions](../README.md#screenshots-of-the-app).

## GitHub workspaces

The [project demo](../src/components/WorkspaceSwitcher.tsx) keeps the existing `#workspaces` link. It uses the [fictional projects](../src/content/workspaces.ts) and never contacts GitHub.

- Choose Checkout or Storefront. The account, role, and board change together.
- Open Project details to see the repository and ticket count. Board restores the ticket.
- Follow the checkout decision after selecting Storefront. The example returns to Checkout and shows ticket 24. Open in Code continues the story.
- Without JavaScript, Checkout remains readable. The project selector is disabled. Reduced motion keeps the wings still.

The [browser script](../src/workspaces.ts) does not read profile files, browser storage or credentials.

## From conversation to code

Use the [coding example](../src/components/CodeDemo.tsx) with and without a ticket. Follow the decision into the correct project, switch between Claude Code and Codex, then check that the pair review follows the committed ticket work. [Demo state](../src/code-demo.ts) stays in memory.

## Download

Check [platform selection and setup](../README.md#downloads) with and without release metadata. Fallback links must describe the source archive accurately.

## Set up your first meeting

[SetupSteps](../src/components/SetupSteps.tsx) illustrates installation, an assistant configuration and the start shortcut. The example assistant key is separate from the transcription credential. Compare the illustrated labels with [desktop settings](../../rust/crates/app/src/ui/settings/).

## Privacy and permissions

[What goes where](../src/components/WhatGoesWhere.tsx) distinguishes saved local work from requests to personal and included providers. Check its claims against [desktop data flows](../../rust/README.md#what-leaves-this-pc). The footer omits unset destinations. [Entry metadata](../src/entry-server.tsx) sets the canonical company URL.

## Behaviour

Check phone, tablet and laptop widths, short viewports, keyboard navigation, reduced motion and JavaScript disabled. Ensure controls have visible focus, decorative overlay examples stay out of tab order and captions do not overlap. Verify the [built page](../README.md#run-and-build) before publishing.
