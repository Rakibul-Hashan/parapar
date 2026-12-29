# Changelog

Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [SemVer](https://semver.org/).

## [0.10.0] - 2026-12-29

Install once, and never download Parapar again.

### Added

- `Parapar-Setup.exe` installs Parapar on Windows with one double-click, without a zip and without administrator rights. It is then in the Start menu, on the desktop and in the list of installed apps. Your settings and paired computers stay.
- A copy that runs from a download folder offers to **Install** itself.
- A round arrow at the top of every page looks for a new version at once. The same settings are now under General as well.
- In the Android app, **Updates** at the top leads to the updates.

### Changed

- Parapar looks for new versions every hour instead of every six hours.

### Details

- Older versions update themselves as before. Click **Install** there once afterwards, or open `Parapar-Setup.exe`.
- Windows Firewall may ask once more, because the program has a new place. Allow private networks.
- Windows may warn about the setup, because it has no paid certificate: click More info, then Run anyway.

## [0.9.2] - 2026-12-29

The pointer comes back instead of getting lost on another PC.

### Fixed

- When the PC that you control shows a program with administrator rights (Task Manager or an installer, for example), Windows ignores the mouse and keyboard that Parapar sends there. The pointer then was on neither of the two PCs. It now returns to your own PC after about a second, and a sign tells why.
- The same happens when that PC shows a question for administrator rights or is locked.

### Details

- To control such programs as well, open Parapar on that PC and choose **General > Restart as administrator**. Questions for administrator rights and the lock screen still have to be answered there.
- Both PCs need this version for it. It still connects to 0.9.1.
- The return is tested between two simulated PCs. Whether Windows blocks the input can only be seen on real Windows, where this is not tested yet.
- The Android app has not changed.

## [0.9.1] - 2026-12-28

Repairs Parapar for Windows, which did not open.

### Fixed

- `parapar.exe` from the download page crashed at the moment it was started, without a window or a message. This concerns the downloads of 0.6.0, 0.8.0 and 0.9.0. The compiler on GitHub was newer than the one used for testing, and together with its linker it damaged the program in a way that shows on Windows but not in Wine.
- Those versions cannot start, so they cannot update themselves either. Download this version once by hand. Your settings and paired computers stay.

### Details

- The compiler version is now fixed, a damaged program is refused, and every release has to start on a real Windows computer at GitHub before it is published.
- The Android app has not changed.

## [0.9.0] - 2026-12-28

Updates that install by themselves and are signed, on PCs and phones, and an About tab.

### Added

- New versions install by themselves on Windows. Parapar downloads one, and restarts when its window is closed and nobody has used the PC for five minutes. **Restart now** does it at once. Both can be turned off under About > What's new.
- The Android app updates itself as well. Allow it once with **Update automatically** at the end of the app. From Android 12 on, new versions then install without a question while you do not use Parapar. Android 10 and 11 ask each time.
- Every release is signed with a secret key. Parapar on Windows and Android installs only what this key has signed, even if someone gets into the GitHub page.
- An **About** tab with three parts: what Parapar is and who makes it, What's new, and a Roadmap of what is planned. Mac support is on it.
- Links to the maker's website, LinkedIn, Facebook and Buy Me a Coffee, in the About tab and at the end of the Android app.

### Changed

- What's new moved from the star button at the top right into the About tab.
- The tabs no longer cover the name of the app in a small window.

### Details

- Versions 0.6 to 0.8 on Windows need one last click on **Update now** to get here. Android apps before 0.9 cannot update themselves, so install this version once from the download page.
- Tested in Wine and in an Android 14 emulator, not on real PCs or phones yet.

## [0.8.0] - 2026-12-28

See and control the PC of a teammate on another Wi-Fi, and get in without asking where they allow it.

### Added

- **Internet access** on the Team page reaches teammates on any other network. Both turn it on, one copies their internet address and the other pastes it under **Connect by address**. That is needed once. Afterwards **Connect** in the list is enough.
- **Do not ask again** in the question for access. That teammate can then connect at any time, also while nobody is at the PC. Leave it off to be asked every time.
- A switch for each teammate on the Team page turns access without asking on and off.

### Changed

- Both PCs need version 0.8 for the Team page.

### Details

- Internet access is off at first. It uses the free public servers of [iroh](https://iroh.computer), so you need none of your own. They help the two PCs find each other, and pass on the encrypted data when no direct connection is possible. They see IP addresses, times and the amount of data, but not your screen, keys or text.
- Those servers have no guarantee and a speed limit. Without them, the same Wi-Fi still works.
- Access without asking is only for teammates who connected with a code or belong to your group, and never for strangers. The sign with the Stop button appears then as well. **Forget** ends it.
- The PC must be on, awake and unlocked, with Parapar open. **Start with Windows** under General helps after a restart.
- `parapar.exe` is about twice as large as before because of the internet part.
- This is the first download since 0.6.0, so it also brings what is listed under 0.7.0: the Team page, and opening the phone from the PC. The phone part was tested in Android emulators, not on a real phone yet.
- Tested between two simulated desktops (Wine), each behind its own simulated router, with a test server. Not tested yet with the public servers, a direct connection through two routers, or real PCs.

## [0.7.0] - 2026-12-28

See and control the PC of a teammate on the same Wi-Fi, and open your phone from the PC without fetching it.

### Added

- **Open** on the Phone page starts your Android phone from the PC. It wakes the phone and shows it in a window. You unlock it with the PC's mouse and keyboard, answer Android's screen question there too, and then use the phone as before.
- For that, turn on **Let my PCs open this phone** once in the Android app with control (`Parapar-Android-Control.apk`, Android 11 or newer). It is off at first. While it is on, the phone shows a notification with **Turn off**.
- The **Team** page lists every PC with Parapar on the network. **Connect** opens the other PC in a window, with mouse and keyboard, without a server and without joining your group of computers.
- The first time, your teammate tells you a six-digit code. After that they only click Allow. They are asked every time, and choose between mouse and keyboard, or only watching.
- While someone is connected, a sign with a Stop button stays at the top of the shared screen.
- If the other PC has several monitors, buttons below the picture choose the one to see.
- Text copied with Ctrl+C in the window can be pasted on your PC, and your text can be pasted there with Ctrl+V. Other things that are copied stay where they are. The Clipboard switch turns this off as well.

### Details

- Every pair of teammates has a key of its own. It opens nothing by itself, and Forget removes it.
- Both PCs need version 0.7. It works inside one network, not over the internet.
- The login screen, UAC prompts and programs that run as administrator cannot be controlled, unless Parapar runs as administrator there.
- Tested between two simulated desktops (Wine), not on real PCs yet. The choice of monitor was only tested without real monitors.
- Only PCs that joined with the PIN can open the phone, and only on the same network. The phone's power button ends it. A phone that was locked is locked again when the window closes, or after two minutes without anyone using it at the lock screen.
- After a restart, the phone has to be unlocked once by hand. Android starts no downloaded app like this one before that.
- Android 16 hides the PIN page from the PC. Parapar shows a hint there, with dots to draw a pattern over. Typing the PIN works as well.
- Opening the phone was tested in Android 14 and Android 16 emulators, not on a real phone yet.

## [0.6.0] - 2026-12-27

Updates from inside the app, and an Android app that installs with fewer warnings.

### Added

- Parapar looks for a new version once a day and shows it on every page. **Update now** downloads it, checks it and restarts Parapar. Nothing is installed without that click. The settings for this are at the top of What's new.
- The Phone page has a button that opens the download page.

### Changed

- The Android app comes as two files. `Parapar-Android.apk` shows the phone on the PC and controls the PC. It no longer contains the accessibility permission, for which Google Play Protect blocks downloaded apps in many countries.
- `Parapar-Android-Control.apk` is the same app, and the PC can also control the phone. It needs that permission. Each file installs over the other, and the phone stays connected to your PCs.
- The Android app says that “Show on PC” works without any security setting, and lists the steps for Android's “Restricted setting” message.

### Details

- The computers and phones on 0.5 and 0.6 can connect to each other.
- To look for a new version, Parapar asks api.github.com. It sends no names, settings or identifiers.
- The first update has to be downloaded by hand, because 0.5.1 and older cannot update themselves.
- The update was tested in Wine with a test server, not on real Windows and not with GitHub yet. The Android app was tested in an Android 14 emulator.

## [0.5.1] - 2026-12-27

Less delay for the pointer and for pictures.

### Fixed

- The search for devices no longer runs while the window is hidden or minimised, or while computers control each other or share a screen. It sent hundreds of packets every 30 seconds, also in the background, since 0.3.0.
- The pointer goes before other work of the computer. Drawing the Parapar window could hold it up.
- Pictures that are shown larger or smaller than the original are drawn about three times faster. This concerns the phone window, and Duplicate between screens of different sizes.
- When two small parts of a picture change, only those are drawn again, not everything between them.

### Added

- The Computers page shows the slowest answer of the last minute next to the usual delay. A high number points to the network.

### Details

- Update every PC. The Android app is the same as in 0.5.0 and does not need an update.
- Measured between two simulated desktops (Wine), not on real PCs or real Wi-Fi.

## [0.5.0] - 2026-12-27

Android phones: see and control the phone on the PC, and the PC on the phone.

### Added

- An Android app, `parapar.apk`, for Android 10 and newer. It lists the PCs on the network and connects with the same PIN as a PC.
- "Show on PC" opens the phone's screen in a window on the PC. Click to tap, drag to swipe, use the wheel to scroll, and type on the keyboard. Ctrl+V pastes the PC's text. The right button is Back, the middle one is Home, and the bar below the picture has Back, Home and Recents. The window follows when the phone is turned.
- "Control PC" shows the main monitor of the PC on the phone. Tap to click, hold to right-click, drag to drag. Two fingers scroll, or zoom when they move apart. The keyboard button types in any language that the phone's keyboard has.
- New page "Phone" with the steps, the connected phones and a switch that keeps phones out.

### Details

- The connection has the same encryption as between PCs. A phone stays connected only while one of the two functions is in use.
- To let the PC control the phone, turn on "Parapar control" in Android's accessibility settings. Without it the PC can only watch. Android 13 and newer first need "Allow restricted settings" in the app info.
- Android asks every time before an app may show the screen, and stops when the phone is locked. No app can change that.
- 0.5.0 works with PCs that have 0.2.0 to 0.4.0. Phones need 0.5.0 on the PC.

### Limits

- The Android app was tested in an Android 14 emulator with the PC app running in Wine, not on a real phone or real Windows yet.
- No sound. Apps that protect their content, such as banking and video apps, stay black.
- Before Android 13, typing into password fields does not work.

## [0.4.0] - 2026-12-27

Use the screen of another PC as a monitor.

### Added

- New page "Extend", next to "Computers". It is a separate mode: the other PC's desktop is not controlled, its screen becomes part of this PC's desktop.
- "Extend" makes the other PC an additional monitor. Drag windows onto it as with any monitor. It gets the position it has on the Computers page and its own screen size where possible. Two PCs can be additional monitors at the same time.
- "Duplicate" shows the main monitor of this PC on the other one, for presentations. It needs no driver.
- On the PC that is used as a monitor, press Esc or click the note at the top to stop.
- "Let others use this screen" turns this off for a PC. It is on at first, only for PCs in your group.
- "Set up additional monitors" installs the display driver that Extend needs, after Windows asks for permission. "Remove" takes it out again.

### Details

- The picture travels over the same encryption as everything else, on a connection of its own, so the mouse and keyboard stay fast. Only the parts that change are sent. On a slow network the picture gets coarser while it moves and sharp again when it stands still.
- The driver is the open source Virtual Display Driver (release 25.7.23, MIT license), unchanged and signed by SignPath Foundation.
- 0.4.0 still shares the mouse, keyboard and clipboard with 0.2.0 and 0.3.0. Extend and Duplicate need 0.4.0 on both PCs.

### Limits

- Extend has not been tried on real Windows yet. The driver only runs there, and this version was tested between two simulated desktops (Wine). Duplicate, installing and removing were tested in that way.
- No sound, no touch input and no HDR on the additional monitor.
- Not available for extending from PCs with an ARM processor. They can duplicate, and they can be used as a monitor.

## [0.3.0] - 2026-12-27

A new look, and a list of every device on your network.

### Added

- "On this network" on the Computers page lists every device found on the same network, with its name, type and IP address: Windows PCs and laptops, MacBooks and other Macs, Linux computers, phones, tablets, TVs, printers and the router.
- The list shows which computers can connect now, and which need Parapar opened first.
- "Find all devices" turns this on or off. It is on at first. It searches only while the Computers page is open, and there is a button to search again.
- Handles between touching screens show where the pointer can cross.
- A card on each settings page says in one sentence what the current settings do.

### Changed

- New light design: soft grey, translucent panels, grainy colour gradients, thin line drawings and rounded buttons. Dark mode has the same shapes.
- Pages are at the top of the window. Pause and "What's new" are the round buttons on the right.
- New icon and new lettering (Urbanist).
- How sharing works has not changed. 0.2.0 and 0.3.0 can connect to each other.

### Limits

- Only computers with Parapar open can be controlled. Parapar runs on Windows only for now, so Macs, Linux computers and phones are listed but cannot connect.
- A device that hides its name or type is listed as "Unknown device". Some networks, such as guest Wi-Fi, keep devices from seeing each other.
- Tested between two simulated Windows desktops (Wine) with simulated network devices, not on physical PCs or a real home network.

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
