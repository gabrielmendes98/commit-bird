# 31 · Device changes and microphone recovery

A returning headset should be easy to reconnect without changing the healthy route or opening a new meeting.

## Acceptance

- [ ] **ROUTE-01** Check the audio inventory on a background worker during listening. Recognize added and removed USB and Bluetooth endpoints and default changes using OS endpoint identities. Keep the active routes until the user chooses a change.
- [ ] **ROUTE-02** Distinguish loss from silence. When the original input returns, identify it and offer Reconnect. Never silently replace an explicit device or guess between devices sharing a name.
- [ ] **ROUTE-03** Retry only the affected input through the current capture session. Preserve the other stream, keep a single interruption record and show the recovered duration. Retain the existing selection if opening fails.
- [ ] **ROUTE-04** Stop monitoring on pause or stop. Discard stale inventories and prevent retries after a session ends or loses permission.

## Verification

Replay device inventory, a changed default, a repeated disconnect and a 12-second gap. Check the returned endpoint, failure preservation, retry and late-stop protection. Repeat with a real headset and independent playback during the hardware round.
