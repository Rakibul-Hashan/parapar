# Changelog

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [SemVer](https://semver.org/).

## [0.2.0] - 2026-12-27

A real Windows application replaces the console program.

### Added

- Application window with a picture of all screens. Drag them to match your desk.
- Icon in the notification area. Closing the window keeps sharing on; Exit is in the icon's menu.
- Any computer can control any other. There is no fixed main computer any more.
- Computers on the same network appear by themselves. Connect them with a 6-digit PIN.
- Copy and paste pictures, formatted text, files and folders, up to a size limit you choose (200 MB at first).
- Switching options: edge delay, only while holding a key, corners, full-screen apps, and going around.
- Pointer speed, scroll speed, reversed scrolling, and darkening the screens you are not using.
- Start with Windows, restart as administrator, light and dark appearance.
- This page, "What's new".

### Changed

- Settings are now in `%APPDATA%\Parapar\settings.toml`. Computers paired in 0.1.0 must be paired again.
- 0.1.0 and 0.2.0 cannot connect to each other. Update every computer.

### Removed

- The console window, the setup questions and the pairing code.

### Not verified yet

- Tested between two simulated Windows desktops (Wine) on separate networks, not on physical Windows PCs.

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
