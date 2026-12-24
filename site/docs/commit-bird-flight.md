# Commit Bird in flight

## Current landing page

The [landing page](landing.md) uses **Commit Bird beside the answer**. The Bank animation shows how the Ask shortcut leads to an answer. The headline, links and button are available immediately. A gentle ripple travels continuously through the gold waveform. At the close of the page, scrolling lifts the waveform behind the still Commit Bird on plum.

| Role                           | Colour                  |
| ------------------------------ | ----------------------- |
| Deep plum background           | `#110F13`               |
| Ivory text                     | `#FAF5ED`               |
| Champagne headline and speaker | `#F7CA7E`               |
| Gold button and progress line  | `#EFBF70`               |
| Hover and focus                | `#FFDDA0`               |
| Original wings and body        | `#FFAD00` and `#FFF2DC` |

The [three scenes](../src/components/Cinema.tsx) use the [original silhouette](../src/components/CommitBird.tsx). The [player](../src/cinema.ts) measures the shortcut and the answer after layout, on resize and after fonts load. The same flight works on a phone and a desktop. Each scene starts once when at least 55% of it is visible. Clicking its shortcut replays the flight. Spotlight and Briefing also offer pause, replay and a seek bar.

| Element                     | Role    | Starts  | Duration | Motion                           | Relationship                              |
| --------------------------- | ------- | ------- | -------- | -------------------------------- | ----------------------------------------- |
| Shortcut                    | Support | 1450 ms | 260 ms   | Both keys press                  | Starts the flight                         |
| Spotlight slide and caption | Support | 1510 ms | 670 ms   | Slide dims as the question rises | Leaves space for the reply                |
| Commit Bird                        | Lead    | 1530 ms | 720 ms   | Wings bank once, then settle     | Moves from the shortcut to the reply      |
| Answer                      | Lead    | 2020 ms | 380 ms   | Card fades in as one unit        | Catches the bird on landing               |
| Briefing                    | Lead    | 4670 ms | 600 ms   | A saved page covers the reply    | Turns the two commitments into follow-ups |

The headline, links, call frame and playback controls stay still so the visitor can keep reading and use the page at any time. With reduced motion or scripting disabled the answer and saved recap appear immediately. The [gold waveform](../src/components/SoundWave.tsx) beside the headline and in Gold Thread uses a 7.2-second CSS cycle with 52 ms between adjacent strands. Both stop for reduced motion.

For a visual check, pause at 1.9 seconds to see the bank and at 2.25 seconds to check the landing. At 4.95 seconds in Briefing the saved page should cover the answer without superimposing text. Check the caption at phone, tablet and short laptop sizes.
