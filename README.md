# remotouch

Your phone as a touchpad and keyboard for your computer, over Wi-Fi.
Scan the code your computer shows once; after that the phone connects
by itself.

## What it does

- **Touchpad**: move, tap to click, two fingers to scroll, a two-finger
  tap to right-click. Click buttons and a scroll strip are there too,
  and each can be hidden in Settings.
- **Keyboard**: type on the phone's own keyboard; the text appears on
  the computer as you type, with a short echo of the last few letters.
- **Keys and shortcuts**: pages of ready-made keys (arrows, function
  keys, media, editing) plus buttons of your own, built from any
  shortcut. On the phone's side they move to a slim column next to the
  touchpad.
- **Your colour**: six accent colours, or pick your own.
- **Private by default**: nothing connects until you pair it, and the
  connection is encrypted (QUIC, TLS 1.3).

## Where it runs

| | |
| --- | --- |
| Phone | iPhone and Android |
| Computer | macOS and Windows; Linux runs and pairs, but doesn't send clicks or keys yet |

All Rust, with [Slint](https://slint.dev) for both the phone and the
computer app.

## More

- **[START-HERE.md](START-HERE.md)**: build and run it.
- **[DEVICE-CHECKLIST.md](DEVICE-CHECKLIST.md)**: what to check on real devices.
- **[SPEC.md](SPEC.md)**: the design and its decisions.
- **[CHANGELOG.md](CHANGELOG.md)**: what changed.
- [ios/README.md](ios/README.md), [android/README.md](android/README.md),
  [macos/README.md](macos/README.md): the iPhone and Android projects
  and the Mac app bundle.

Licensed under Apache-2.0. The bundled Open Sans font is Apache-2.0 too.
