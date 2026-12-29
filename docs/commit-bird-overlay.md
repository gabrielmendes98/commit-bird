# Commit Bird floating overlay

Use `Ctrl+\` on Windows or `Cmd+\` on macOS to show the floating window. Select **… → Overlay layout** or **Settings → Meeting and overlay → Floating overlay**. The choice saves immediately on this computer. Changing the floating window leaves the main [Meeting layout](active-meeting-layouts.md) alone.

## Glance

The default keeps the question, answer and follow-up field together. The waveform responds to local audio while listening. Use the transcript button to bring the conversation into view.

![Glance with a live waveform, a reply and the follow-up field](commit-bird-overlay/glance.png)

## Cue strip

The large text is designed for reading aloud. The arrows page through a completed prose answer. Formatted responses, including code blocks and tables, stay together in a scrollable view. **Ask** opens the follow-up field. **Save** bookmarks the whole answer, including the other cues.

![Cue strip on the first of two cues, with the floating controls below](commit-bird-overlay/cue-strip.png)

## Sidecar

The narrow window opens with the transcript above the answer. A voice room can supply speaker names. Unattributed speech appears as **Meeting audio**. For longer meetings, the overlay shows the latest 24 segments and links to the full transcript.

![Sidecar showing a question from Maya and the suggested reply](commit-bird-overlay/sidecar.png)

## Shared controls

Drag the top handle to move the window. Use **−** to collapse it and keep audio controls nearby. Click **×** in the upper right to hide the entire overlay, even when collapsed. You can also press **Esc** while the overlay has focus. Listening continues, and the current answer and unsent draft are preserved. Reopen it with the floating widget button in the main window or the [overlay shortcut](../README.md#default-shortcuts).

**Shorten** and **Restore** change the answer shown in both windows. **Copy** and **Save** use the displayed version. In Cue strip, open **…** for the additional answer controls.

![Cue strip after recording stops, with the close button in the top right](commit-bird-overlay/cue-ready.png)

![The overlay menu with Glance selected and two other layouts available](commit-bird-overlay/menu.png)

## Reproducing the screenshots

These are native Windows renders with sample meeting data in the Dark theme. From the `rust` directory, run `cargo build -p commit-bird`, then use PowerShell to capture the layouts.

```powershell
$env:COMMIT_BIRD_SHOT_THEME = 'dark'
foreach ($id in 'GLANCE', 'CUE-STRIP', 'CUE-READY', 'SIDECAR', 'OVERLAY-MORE') {
    .\target\debug\commit-bird.exe --shot $id --out "$id.png" | Out-Host
}
```
