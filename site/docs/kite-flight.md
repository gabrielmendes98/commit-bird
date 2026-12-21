# Kite in flight

## Current landing page

The [landing page](landing.md) uses **Kite beside the answer**. The Bank animation shows how the Ask shortcut leads to an answer. The headline, links and button are available immediately. A gentle ripple travels continuously through the gold waveform. At the close of the page, scrolling lifts the waveform behind the still Kite on plum.

| Role                           | Colour                  |
| ------------------------------ | ----------------------- |
| Deep plum background           | `#110F13`               |
| Ivory text                     | `#FAF5ED`               |
| Champagne headline and speaker | `#F7CA7E`               |
| Gold button and progress line  | `#EFBF70`               |
| Hover and focus                | `#FFDDA0`               |
| Original wings and body        | `#FFAD00` and `#FFF2DC` |

The [three scenes](../src/components/Cinema.tsx) use the [original silhouette](../src/components/Kite.tsx). The [player](../src/cinema.ts) measures the shortcut and the answer after layout, on resize and after fonts load. The same flight works on a phone and a desktop. Each scene starts once when at least 55% of it is visible. Clicking its shortcut replays the flight. Spotlight and Briefing also offer pause, replay and a seek bar.

| Element                     | Role    | Starts  | Duration | Motion                           | Relationship                              |
| --------------------------- | ------- | ------- | -------- | -------------------------------- | ----------------------------------------- |
| Shortcut                    | Support | 1450 ms | 260 ms   | Both keys press                  | Starts the flight                         |
| Spotlight slide and caption | Support | 1510 ms | 670 ms   | Slide dims as the question rises | Leaves space for the reply                |
| Kite                        | Lead    | 1530 ms | 720 ms   | Wings bank once, then settle     | Moves from the shortcut to the reply      |
| Answer                      | Lead    | 2020 ms | 380 ms   | Card fades in as one unit        | Catches the bird on landing               |
| Briefing                    | Lead    | 4670 ms | 600 ms   | A saved page covers the reply    | Turns the two commitments into follow-ups |

The headline, links, call frame and playback controls stay still so the visitor can keep reading and use the page at any time. With reduced motion or scripting disabled the answer and saved recap appear immediately. The [gold waveform](../src/components/SoundWave.tsx) beside the headline and in Gold Thread uses a 7.2-second CSS cycle with 52 ms between adjacent strands. Both stop for reduced motion.

For a visual check, pause at 1.9 seconds to see the bank and at 2.25 seconds to check the landing. At 4.95 seconds in Briefing the saved page should cover the answer without superimposing text. Check the caption at phone, tablet and short laptop sizes.

## Design exploration

<details>
<summary>Original storyboard and comparison brief before the Bank and gold treatment</summary>

Keep the [existing landing page](landing.md) and give Kite a job in the demo. When Marcus asks “What else is open before launch?”, the visitor sees the Ask keys press. The bird crosses the gap from the keys to the overlay. Its beak comes to rest beside the first words, “Two things.” The visitor can now read about Elena’s legal check and Daniel’s help articles. The bird stays still.

**Why here?** The current blue arrow already explains the connection. A right-facing Kite can replace it in the same space. That makes the flight part of using Meeting Copilot. The header still identifies the product, the headline is visible on arrival, and the main button works immediately. Keep its existing destination and label for setup or download.

## Images to review

| Placement          | Composition                                                                                                                                                                                                                                            | Source and crop                                                                                                                                                                                                                                                              |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Hero               | Keep the illustrated call, Marcus’s caption, the keycaps and the readable answer. Use a single untiled bird in the gap where the arrow is today.                                                                                                       | Use the [original vector bird](../src/components/Kite.tsx) at 32–40 px. Its cream tail points back toward the keys. Its beak stops 12 px short of the overlay. Keep the actual app icon in the toolbar.                                                                      |
| Product tour       | Show the experience in the order someone uses it. Listen, ask, find the meeting again. Keep History, Transcript and Modes as the tour controls. Use the existing [tour stills](../public/shots/) as the baseline and check the phone crops separately. | Use the merged `rust-app` branch for future captures. Review the Dark versions of `S01` or `LISTEN`, `GLANCE`, `S07`, `S08` and `S10`. Choose the best few. Compare the existing [overlay demo](../src/components/OverlayDemo.tsx) with Glance before updating it.           |
| End of the meeting | Keep the existing four clock stops. At **42:10** the saved row for “Weekly product sync” should be easy to find. Compare it with a still of Briefing showing one decision and one owner.                                                               | Use `S08` for the saved row. The current `RECAP` fixture says “Checkout review”. Only use Briefing in this story after matching its sample content to the same meeting.                                                                                                      |
| Closing band       | Try a plum panel with one large, still Kite ascending to the right. Give the wings most of the right third and let the tail lead back toward the button. Keep the head and wing tips in frame.                                                         | Use the original vector at about 280 px wide, with a tighter wing crop below the button on phones. Keep the headline and button on the left. Replace the oversized moving keycaps in this version, retaining the shortcut as ordinary text. Compare with the current ending. |
| Share image        | Reuse the closing composition at 1200 × 630 with the full wordmark, one short line and a legible crop of the answer.                                                                                                                                   | Keep essential text inside the middle 80%. Check the image at thumbnail size. No motion required.                                                                                                                                                                            |

Follow the [Kite guide](../README.md#identity). Keep the asymmetrical amber wings, cream body, open gaps and long tail. The plum field uses `#3F0248`, original wings `#FFAD00` and cream `#FFF2DC`. Keep the [header lockup](../public/lockup-light.svg) unchanged. Try the Rust Dark charcoal `#2B2C30` and warm amber `#FFC35A` for page surfaces and the primary button in a separate color comparison after choosing the composition. Leave app status colors intact. No feathers, eyes, glowing trails or sky scenery.

## Flight storyboard

The [hero](../src/components/Hero.tsx#L57) already has a stage, keyboard and answer. At 1280 px and wider, measure the clear space occupied by [the connector](../src/index.css#L2611). Start just beyond Enter, lift by about one third of the bird’s height, then level off beside the answer. The body follows a single shallow curve. The wings can dip once at their roots and open back into the exact master silhouette. Keep the beak steady and the wing gaps open. No bounce or repeated flapping.

### Proposed timing for the first view

Times are relative to the hero appearing. The bird replaces the moving wire and arrowhead. The proposed flight starts during the keypress so the answer can keep its [current start time](../src/index.css#L3002).

| Element                                             | Role               | Start   | Duration          | Motion                                   | Relationship                                    |
| --------------------------------------------------- | ------------------ | ------- | ----------------- | ---------------------------------------- | ----------------------------------------------- |
| [Call window](../src/components/Hero.tsx#L58)       | Support            | 80 ms   | 480 ms            | One gentle rise with its contents        | Establish the call first                        |
| [Question](../src/index.css#L604)                   | Support            | 400 ms  | 300 ms            | Bring in Marcus’s caption as a line      | Overlap the end of the call entrance            |
| [Overlay](../src/index.css#L400)                    | Support            | 780 ms  | 380 ms            | Settle in the listening state            | Keep the question visible                       |
| [Ask keys](../src/components/Hero.tsx#L69)          | Support            | 860 ms  | 300 ms            | Appear together                          | Settle with the overlay                         |
| [Shortcut and matching key](../src/index.css#L2636) | Support            | 1220 ms | 260 ms            | Press and release together               | Launch the bird at the bottom of the press      |
| Kite                                                | Lead               | 1300 ms | 320 ms            | Glide right and slow into the still pose | The final 60 ms overlap the answer              |
| Wings                                               | Support            | 1300 ms | 260 ms            | One small dip and recovery               | Open fully before the body settles              |
| [Answer](../src/components/Hero.tsx#L85)            | Lead after landing | 1560 ms | Finish by 2700 ms | Reveal the existing answer once          | The first two words take over as the bird stops |

### What stays still

- The header, headline, facts and both links stay readable and usable from the first frame.
- The illustrated people and slide provide context. Keep attention on the question.
- Keep the [meeting clock](../src/components/MeetingClock.tsx#L77) under the visitor’s scroll control. Its playhead already carries the story at **00:00**, **07:42**, **19:05** and **42:10**. A second bird following the page would compete with it.
- The closing illustration is a still. The first flight is enough.

### Smaller screens and accessibility

- Below 1280 px the keys and overlay stack. Keep the existing vertical reading order and use the static toolbar mark where visible. On phones, let the header and closing artwork carry the identity. Keep the status, answer and composer readable. Skip the flight at any width if the clear gap is under 96 px.
- For reduced motion or unavailable animation, show the complete answer, unpressed keys and a resting bird where it fits. The four clock stops remain readable in the static layout. No delayed content, moving connector or simulated typing.
- Treat the flying bird as decoration. It never receives focus or intercepts clicks. Keep the question and answer as text in the rendered HTML. Give meaningful product captures descriptive alternative text. Reserve image dimensions so nothing shifts.
- Stay within the [site’s build and privacy rules](../README.md). Prefer local SVG and CSS, with zero additional runtime JavaScript. Keep the artwork independent of the app’s exported icons. No remote images, animation library or video player.

## Review together before building

1. **Review this plan first.** Decide whether the short flight belongs beside the answer and whether the larger closing illustration should replace the oversized keys.
2. **Then compare stills.** Prepare three 1440 × 900 frames with the same copy, UI, palette and button. **A** keeps today’s arrow as a control. **B** puts the resting bird in the arrow’s place and uses the large closing illustration. **C** keeps the hero completely product-led and reserves Kite for the closing illustration. Pair each with a 390 × 844 phone view and its closing crop. Use only fictional meeting data.
3. **Then sample movement separately.** If B wins, compare a simple glide against a glide with one wing dip, using the same path and timing. Review a short standalone clip and its reduced-motion still before authorizing any website changes.
4. **Approve one direction before implementation.** The pass condition is that someone watching once can say what was asked, how to ask it and where the answer appeared. If they remember the bird but miss the answer, use the still version.

**Playback review.** Scrub the press at 1.30 s and the handoff at 1.56–1.62 s. Check that the bird appears to leave the key, clears the caption and stops before the answer needs attention. At full speed, compare how quickly you can read “Two things” with and without the flight. Check fast scrolling, jumping to the meeting, resizing during flight and returning to the tab. A missed entrance should leave a complete, usable page.

For the later build review, check widths of 375, 390, 768, 1024, 1279, 1280 and 1440 px, including a short laptop screen and 200% zoom. Verify keyboard focus, reduced motion, no JavaScript, no clipped key labels, and a stable button position. Recheck the page against the merged Rust app and the Mac app before promising features on both platforms.

</details>
