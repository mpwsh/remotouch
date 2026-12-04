# Changelog

## 0.1.1

- Fixed (Android): the keyboard button often brought the keyboard up
  and closed it again at once, so it took several taps. While the
  keyboard slides in, Android can report it as gone for a moment;
  the app took that for Back closing it. It now waits until the
  keyboard has been up and then stays down before treating it as
  closed.

## 0.1.0 — first release

A new look, after the Nokia N9:

- Black, with title bars in a dark violet and Open Sans on both apps,
  and a new icon: a white touchpad on violet.
- The computer's window has its own slim title bar instead of the
  OS's; macOS keeps its traffic lights.
- Settings → Color: six colours to choose from, or your own from a
  colour and a strength; the app keeps it dark enough for white text.
- Back is at the top left of every page, beside the title; the page's
  actions (add, Settings) at the top right.
- macOS releases ship `remotouch.app` in a zip next to the disk image,
  in place of the bare binaries, which macOS wouldn't open.
- Android releases also build an app bundle and send it to Google
  Play's internal testing (android/README.md §6).
- With the keys hidden, the keyboard button floats over the pad as a
  bubble you can drag anywhere; it stays where you put it.
- Settings is a page of its own, behind the gear. Holding a computer
  in the list removes it.
- Fixed: turning the phone while typing left the keyboard in the old
  orientation's shape; it now closes and opens again.
- Fixed: the keyboard stayed open over Settings; it now goes away
  first. Turning the phone on Settings no longer leaves space for a
  keyboard that isn't there.
- Fixed: on its side on iPhone (the SE and other home-button
  models), the status bar sat on the title bar and the pad.
- Fixed: Settings scrolled sideways, and the phone name's field could
  sit under the keyboard.
- The custom button editor is a sheet: Cancel and Save at the top.
- Questions before removing or forgetting are full-screen dialogs.
- On its side, the remote is full screen: the pad and its click
  buttons fill most of the screen, the tabs and keys two slim columns
  on the right.
- Settings can hide the click buttons, the scroll strip and the keys
  for more touchpad; two fingers scroll and right-click instead.
- Android: two fingers scroll and right-click, as on the iPhone.
- Buttons, keys and tabs look like the N9's: rounded, lit from above,
  with a soft edge underneath.
- Fixed: a computer scanned from an expired or wrong code stayed in
  the list.
- Fixed: closing the computer's window left the pairing code valid.
- Error messages say what to do next.

Typing:

- What you type shows over the pad, then fades.
- Fixed: holding the keyboard's delete key deleted only once on the
  computer.

Windows:

- The computer app controls Windows: pointer, clicks, wheel, keys,
  typing in any language, shortcuts and media keys.

Android:

- The Android app: everything the iPhone app does. The camera reads codes inside the app; Back closes what is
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
