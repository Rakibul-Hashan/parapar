# Parapar (পারাপার)

Share one mouse, keyboard and clipboard between Windows PCs on the same network.
The name is a working title.

## Quick start

1. Copy `parapar.exe` to every PC and open it. If Windows Firewall asks, allow **Private networks**.
2. On one PC, click **Connect** next to the other PC's name. The other PC shows a PIN; type it in.
3. Drag the screens so they match your desk.
4. Push the pointer past the edge where two screens touch.

Closing the window keeps sharing on. Use the icon in the notification area to open it again or to exit.
What changed in each version is under **What's new** in the app, and in `CHANGELOG.md`.

| Ctrl + Alt + Shift + | Action |
| --- | --- |
| Arrow key | Go to the computer on that side |
| Backspace | Return to this computer |
| L | Pause or resume switching |

## Known limits in 0.2

- Windows only.
- Files are copied and pasted, not dragged from one PC to another. They travel when you copy, so large
  files need a moment before you can paste.
- To control a program that runs as administrator, use **General > Restart as administrator** on that PC.
  The login screen, UAC prompts and Ctrl+Alt+Del cannot be controlled.
- The pointer is positioned absolutely, so games that capture the mouse may not work on another PC.
- The app is not code-signed, so Windows SmartScreen may warn the first time.
- Tested between two Wine desktops, not yet on physical Windows PCs.

## Security

- All traffic is encrypted with the Noise protocol, using a random 256-bit group key.
- The PIN is used once, for a SPAKE2 key exchange. A computer that does not know it learns nothing, and
  three wrong attempts block pairing for a minute.
- `%APPDATA%\Parapar\settings.toml` contains the group key, so do not share that file.
- Content that password managers mark as private is never sent.

## How it works

| File | Role |
| --- | --- |
| `src/router.rs` | Decides where each input event goes. No I/O |
| `src/layout.rs`, `src/geometry.rs` | Where the screens are, snapping and crossing |
| `src/engine.rs` | Connections, shared layout and everything that runs in the background |
| `src/net.rs` | Encrypted transport (`Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`) and discovery |
| `src/pairing.rs` | PIN pairing |
| `src/clipboard.rs` | Detecting, sending and receiving clipboard content |
| `src/platform/` | Operating system interface, with the Windows implementation |
| `src/ui/` | Window and notification icon |

Port 47810 is used for TCP (all traffic) and UDP (discovery only).

## Build and test

```sh
cargo test                                               # any OS
cargo build --release                                    # on Windows
cargo build --release --target x86_64-pc-windows-gnu     # on Linux, needs mingw-w64
```

## Origin

Parapar is original code. ShareMouse was studied for its feature set only: no ShareMouse code,
artwork or protocol is used here, and the two programs cannot talk to each other.
The Inter font is included under the SIL Open Font License (`assets/Inter-LICENSE.txt`).
