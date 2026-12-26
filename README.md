# Parapar (পারাপার)

Share one mouse, keyboard and clipboard between Windows PCs on the same network.
The name is a working title.

## Quick start

1. Copy `parapar.exe` to both PCs.
2. On the PC with the mouse and keyboard, run it and choose **Host**. Note the pairing code.
   If Windows Firewall asks, allow **Private networks**.
3. On the other PC, run it and choose **Peer**. Enter the code and say which side of the host it is on.
4. Push the pointer past that edge of the host's screen.

Run `parapar setup` to change these answers. Settings live in `%APPDATA%\Parapar\config.toml`;
that file contains the pairing code, so do not share it.

| Hotkey on the host (Ctrl+Alt+Shift +) | Action |
| --- | --- |
| Arrow key | Switch to the PC on that side |
| Backspace | Return to the host |
| L | Lock or unlock the pointer to the current screen |

## Known limits in 0.1

- Windows only. No tray icon or settings window yet; it runs in a console window.
- The host controls the peers, not the other way round.
- Clipboard sync covers text up to 1 MB, not images or files.
- To control a program that runs as administrator, run Parapar as administrator on that PC.
  The login screen, UAC prompts and Ctrl+Alt+Del cannot be controlled.
- The pointer is positioned absolutely, so games that capture the mouse may not work on a peer.

## How it works

| File | Role |
| --- | --- |
| `src/router.rs` | Decides where each input event goes. No I/O, fully unit-tested |
| `src/geometry.rs` | Multi-monitor edges and coordinates |
| `src/net.rs` | Encrypted transport (`Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`) and discovery |
| `src/host.rs`, `src/peer.rs` | The two roles |
| `src/platform/` | Operating system interface, with the Windows implementation |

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
