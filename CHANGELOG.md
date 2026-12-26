# Changelog

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [SemVer](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-26

First working version, for Windows.

### Added

- Move the pointer past a screen edge to control the PC on that side. Up to four PCs, one per side, with multi-monitor support.
- Mouse buttons (including side buttons), vertical and horizontal wheel, and keyboard.
- Two-way clipboard sync for text up to 1 MB. Content that password managers mark as private is skipped.
- Always-on encryption, unlocked by a generated pairing code.
- Automatic host discovery and automatic reconnection.
- Hotkeys to switch, return and lock the pointer (Ctrl+Alt+Shift + arrow, Backspace, L).
- First-run setup in the console.

### Safety

- Held keys and buttons are released when control leaves a PC or the connection drops.
- If a peer stops responding, control returns to the host within about 4 seconds.
- The pointer does not switch screens during a drag or in the last 8 pixels of a corner.

### Not verified yet

- Tested between two Wine desktops, not on physical Windows PCs.
