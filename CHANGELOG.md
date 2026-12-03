# Changelog

## 0.1.0 — first drop (unreleased)

Windows:

- The computer app controls Windows: pointer, clicks, wheel, keys,
  typing in any language, shortcuts and media keys.

Android:

- The Android app: everything the iPhone app does but two-finger
  gestures. The camera reads codes inside the app; Back closes what is
  open and goes a page up.
- Signed APKs on GitHub releases.

After the first device run:

- Fixed: one key on the iPhone keyboard could type several characters.
- Fixed: Show Desktop (F11) and other system shortcuts sent from the
  phone did nothing on the Mac.
- Two fingers on the pad scroll, both ways; a two-finger tap is a
  right click. The side strip stays.
- The scroll strip works all the way to the phone's edge.
- Landscape, to use the phone lying flat as a touchpad.
- Custom buttons: up to ten per computer, each any shortcut you build
  (Ctrl+], Shift+Cmd+Z…) or pick.
- The Control modifier reads "Ctrl" on the Mac.

First drop:

The Mac and the iPhone, for testing on devices (`DEVICE-CHECKLIST.md`).

- Pair a phone by scanning a QR code on the computer, or pasting its
  link. The code works once, for two minutes, and only for the phone
  that scanned it.
- Paired phones reconnect by themselves; the computer lists them with
  model and OS version, and can disconnect or forget each one.
- Touchpad: move, tap to click, double tap, tap-and-drag, long press
  for a right click; Left and Right click buttons.
- Scroll strip with flick and natural scrolling.
- Typing: a button shows the phone's keyboard, and each key goes to
  the computer as you type, Backspace included. Above the keyboard,
  the computer's own modifiers and the keys the keyboard lacks (Esc,
  Tab, arrows…).
- With the keyboard down, a keys strip with navigation keys, F-keys,
  media keys, shortcuts and two custom buttons per computer.
- Several phones at once, with no stuck keys when one leaves.
- English, Spanish (Argentina) and Portuguese (Brazil).
- The computer app runs on Windows and Linux too, but does not inject
  input there yet.
