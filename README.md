# Parapar (পারাপার)

Share one mouse, keyboard and clipboard between Windows PCs on the same network.
The name is a working title.

## Quick start

[Download for Windows](https://github.com/Rakibul-Hashan/parapar/releases/latest/download/Parapar-Setup.exe) ·
[Download for Android](https://github.com/Rakibul-Hashan/parapar/releases/latest/download/Parapar-Android.apk)

1. Open `Parapar-Setup.exe` once on every PC. It needs no administrator rights, and Parapar updates itself from then on.
   If Windows Firewall asks, allow **Private networks**.
2. On one PC, click **Connect** next to the other PC's name. The other PC shows a PIN; type it in.
3. Drag the screens so they match your desk.
4. Push the pointer past the edge where two screens touch.

Closing the window keeps sharing on. Use the icon in the notification area to open it again or to exit.
What changed in each version is under **About > What's new** in the app, and in `CHANGELOG.md`.
What is planned, Mac support for example, is under **About > Roadmap**, and in `ROADMAP.md`.

| Ctrl + Alt + Shift + | Action |
| --- | --- |
| Arrow key | Go to the computer on that side |
| Backspace | Return to this computer |
| L | Pause or resume switching |

## The PC of a teammate

The **Team** page shows and controls the PC of someone else, on the same Wi-Fi or on another one. You need no server.

1. Open Parapar 0.8 on both PCs. On the same Wi-Fi, yours lists the other one under **Team**; click **Connect**.
   On different networks, see below.
2. The first time, the other PC shows a code. Your teammate tells it to you and you type it in.
3. Your teammate chooses **Allow mouse and keyboard** or **Only let them watch**. They are asked every
   time, unless they turn on **Do not ask again**.
4. Either of you ends it: close the window, or click **Stop** at the top of the shared screen.

Teammates do not join your group: the pointer does not cross to their PC and the clipboard is not shared. Only text
that is copied or pasted in the window with Ctrl+C and Ctrl+V travels. Turn requests off with **Let teammates ask**.

### On another Wi-Fi

1. Both turn on **Internet access** on the Team page.
2. One of you clicks **Copy** next to **Your internet address** and sends it to the other, for example in a chat.
3. The other one pastes it under **Connect by address**. After the first time, **Connect** in the list is enough.

The address only says where a PC is. Without the code nobody gets in. The connection is direct if the routers allow
it. The public relay servers of [iroh](https://docs.iroh.computer/iroh-services/relays/public) help to set it up, and
pass on the encrypted data otherwise. They are free, limited in speed and come without a guarantee. They see IP
addresses, times and the amount of data, never the content.

### While nobody is there

**Do not ask again** lets one teammate in at any time. Change it with **Let … in without asking** on the Team page.
The PC must be on, awake and unlocked, with Parapar open; turn on **Start with Windows** under General. The login
screen cannot be reached. Only allow this for people you trust with everything on that PC.

## Another PC as a monitor

The **Extend** page is a separate mode. Instead of controlling the other PC, it uses its screen.

1. Connect both PCs as above. Both need version 0.4.
2. Open **Extend** and click **Install** once. Windows asks for administrator rights and whether to trust
   SignPath Foundation, which signs the driver.
3. Click **Extend** next to the other PC. Its screen is now a monitor of this PC.
4. To stop, click **Stop**, or press Esc on the other PC.

**Duplicate** shows the main monitor on the other PC and needs no driver.

The driver is the open source [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver).
It runs outside the Windows kernel. Its additional monitors are disconnected while they are not in use.
If the screen stays black after an update of the graphics driver, start Windows in safe mode and remove
"Virtual Display Driver" in Device Manager; this is a known problem of that project.

## Updates

Parapar looks for a new release on GitHub every hour and installs it by itself. On Windows it restarts when its
window is closed and nobody has used the PC for five minutes, or at once with **Restart now**. Both can be turned off
under **General**. The round arrow at the top looks for a new version at once.

`Parapar-Setup.exe` puts the program into `%LOCALAPPDATA%\Programs\Parapar`, with shortcuts in the Start menu and on the
desktop. Windows lists it under **Installed apps**, where it can be removed. `Parapar-Windows.zip` has the same program for
use without installing. It offers to install itself as well.

On Android, tap **Update automatically** at the end of the app once and allow it in the settings. From Android 12 on,
new versions then install without a question while Parapar is not in use. Android 10 and 11 ask each time.

Every release has a list of its files, `Parapar-Update.txt`, signed with a secret Ed25519 key. The public half,
`assets/update-key.txt`, is in both apps. They install nothing that this key has not signed, and nothing older.

## Android phones

The Android app shows the phone on the PC, or the PC on the phone. It needs Android 10 or newer.

There are two files of the same app. Each installs over the other, and the phone stays connected.

| File | Phone on the PC | PC on the phone | PC controls the phone |
| --- | --- | --- | --- |
| `Parapar-Android.apk` | Yes | Yes | No |
| `Parapar-Android-Control.apk` | Yes | Yes | Yes, needs the accessibility permission |

Google Play Protect [blocks downloaded apps](https://developers.google.com/android/play-protect/warning-dev-guidance)
that contain the accessibility permission in many countries, so start with the first file.

1. Download the file on the phone and open it. Android asks whether to allow apps from this source.
2. Open Parapar on the PC and on the phone, both in the same network.
3. On the phone, tap the PC and type the PIN that the PC shows.
4. Tap **Show on PC** or **Control PC**.

Android asks before every screen share. That is normal: allow it.

To control the phone from the PC, install `Parapar-Android-Control.apk` and turn on **Parapar control** once: tap
**Turn on** in the app, then choose it in the accessibility settings. If Android says "Restricted setting", close the
message, tap **App info** in Parapar, then the three dots at the top, then **Allow restricted settings**, and try
again. The three dots appear only after the message was shown once.

| In the phone's window | On the phone |
| --- | --- |
| Click, drag, wheel | Tap, swipe, scroll |
| Right button or Esc | Back |
| Middle button | Home |
| Keyboard, Ctrl+V | Types and pastes text |

### Open the phone without fetching it

Needs `Parapar-Android-Control.apk`, **Parapar control** turned on, and Android 11 or newer.

1. Once, on the phone: open Parapar and turn on **Let my PCs open this phone**. Allow the notification, and allow
   Parapar to run in the background.
2. From then on, on the PC: open the **Phone** page and click **Open** next to the phone.
3. Unlock the phone in the window with its PIN, password or pattern, and say yes to Android's question about sharing
   the screen. Both happen on the PC.

The phone must be on and in the same network. What still needs the phone in your hand:

- After a restart, unlock it once. Android does not start the app before that.
- A fingerprint or your face cannot be used from the PC. Use the PIN, password or pattern.
- If the phone maker's battery saver or **Force stop** closed Parapar, open the app once.

Android 16 hides the PIN page from the PC, so it is black there. Type the PIN anyway, or draw the pattern over the
dots. The power button of the phone ends the session at once. **Turn off** in the phone's notification ends the
permission for every PC, and **Remove** on the PC forgets the phone.

## Devices on the network

The Computers page lists everything on the same network. Only computers with Parapar open can connect.
While that page is open, Parapar sends mDNS, NetBIOS and SSDP questions to the local network about every
30 seconds. It opens no connections to the devices and sends nothing outside the network. Turn it off with
**Find all devices**.

## Known limits in 0.9

- Team was tested between two Wine desktops only, over the internet part with a test server and not with the public ones.
- The Android app was tested in Android 14 and Android 16 emulators, not on a real phone yet.
- Updates were tested in Wine and an Android 14 emulator with a test server, not on real PCs or phones yet.
- Android 17 with Advanced Protection turned on does not allow Parapar control at all.
- Macs, Linux computers and iPhones are listed but cannot connect.
- Extend is not tested on real Windows yet; everything else was tested between two Wine desktops.
- The PC app runs on Windows only.
- Files are copied and pasted, not dragged from one PC to another. They travel when you copy, so large
  files need a moment before you can paste.
- To control a program that runs as administrator, use **General > Restart as administrator** on that PC.
  Otherwise the pointer returns to your own PC when such a program is in front.
  The login screen, UAC prompts and Ctrl+Alt+Del cannot be controlled.
- The pointer is positioned absolutely, so games that capture the mouse may not work on another PC.
- The app is not code-signed, so Windows SmartScreen may warn the first time.

## Security

- All traffic is encrypted with the Noise protocol, using a random 256-bit group key.
- The PIN is used once, for a SPAKE2 key exchange. A computer that does not know it learns nothing, and
  three wrong attempts block pairing for a minute.
- `%APPDATA%\Parapar\settings.toml` contains the group key, so do not share that file.
- Teammates do not get the group key. Each pair has a key of its own, made with SPAKE2 and a code that is used once.
  The key only proves who asks; somebody at the PC has to allow every session, or has chosen not to be asked.
- Over the internet, only the Team page is reachable. That traffic is encrypted between the two PCs twice, by Parapar
  and by iroh.
- Content that password managers mark as private is never sent.

## How it works

| File | Role |
| --- | --- |
| `src/router.rs` | Decides where each input event goes. No I/O |
| `src/layout.rs`, `src/geometry.rs` | Where the screens are, snapping and crossing |
| `src/engine.rs` | Connections, shared layout and everything that runs in the background |
| `src/net.rs` | Encrypted transport (`Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`) and discovery |
| `src/pairing.rs` | PIN pairing |
| `src/scan.rs` | Finding and naming other devices on the network |
| `src/remote.rs`, `src/engine/remote.rs` | Seeing and controlling the PC of a teammate |
| `src/internet.rs` | Reaching teammates on other networks through iroh |
| `src/projector.rs` | Sending a monitor to another PC and showing it there |
| `src/video.rs`, `src/stage.rs` | Compressing the changes of a picture, and drawing it |
| `android/core/` | The connection and the picture format in Java, without Android |
| `android/app/` | The Android app |
| `src/update.rs` | Finding, checking and installing a new version |
| `src/clipboard.rs` | Detecting, sending and receiving clipboard content |
| `src/platform/` | Operating system interface, with the Windows implementation |
| `src/ui/` | Window and notification icon |

Port 47810 is used for TCP (all traffic) and UDP (finding other computers with Parapar).

## Publish a new version

On Windows, double-click one of these. Both use only Git and the GitHub sign-in that Git keeps.

| File | What it uploads |
| --- | --- |
| `Push everything.bat` | All changes in this folder. It raises the version when the app changed. |
| `Push website.bat` | Only the changes in `website/`. Other changes stay on the PC, and there is no new version. |

When the app changed, GitHub Actions (`.github/workflows/release.yml`) tests, builds and publishes it under
[Releases](https://github.com/Rakibul-Hashan/parapar/releases). The file names there stay the same, so
`releases/latest/download/Parapar-Setup.exe` is always the newest version.

The build needs these [Actions secrets](https://github.com/Rakibul-Hashan/parapar/settings/secrets/actions):

| Secret | What it is for |
| --- | --- |
| `UPDATE_SIGNING_KEY` | Signs `Parapar-Update.txt`. Without it nothing is published, because installed apps would refuse it. |
| `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD` | Sign the Android apps. Without them the build takes the signed apps from `android/signed/<version>/`, or those of the last release. |

Never put a key into this folder, and keep a copy of each in a safe place. GitHub does not show a secret again. If the
update key is lost, everybody has to install the next version by hand. If the Android key is lost, everybody has to
remove the Android app first and connect the phone again. To change the update key while you still have it, publish a
version signed with the old key that contains the new `assets/update-key.txt`, then replace the secret.

## Build and test

```sh
cargo test                                               # any OS
cargo build --release                                    # on Windows
cargo build --release --target x86_64-pc-windows-gnu     # on Linux, needs mingw-w64
tools/check-exe.sh target/x86_64-pc-windows-gnu/release/parapar.exe   # after it: would Windows start it?
android/check.sh                                         # the Java code against the real engine
android/build.sh                                         # both Android apps, on Debian or Ubuntu
```

## Website

The download page is in `website/`, with its own README. Vercel publishes it after every push
to `main`, with the settings in `website/vercel.json`.

## Origin

Parapar is original code. ShareMouse was studied for its feature set only: no ShareMouse code,
artwork or protocol is used here, and the two programs cannot talk to each other.
The Urbanist font is included under the SIL Open Font License, and some Phosphor icons under the MIT
license. Both texts are in `assets/fonts/`.
The display driver in `assets/display-driver/` is the unchanged release 25.7.23 of Virtual Display Driver, under
the MIT license in the same folder. The JPEG encoder `jpeg-encoder` is based in part on the work of the
Independent JPEG Group.
The Android app includes parts of Bouncy Castle under the MIT license, see `android/BouncyCastle-LICENSE.txt`.

## Support and contact

Parapar is made by Rakibul Hashan Rabbi. If you like it, you can
[buy me a coffee](https://www.buymeacoffee.com/rakibulhashanrabbi).

[Website](https://rakibulhashanrabbi.com/) ·
[LinkedIn](https://www.linkedin.com/in/rakibulhashanrabbi/) ·
[Facebook](https://www.facebook.com/rakibulhashanrabbi/)
