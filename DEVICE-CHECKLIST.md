# Device checklist: Mac + iPhone, Android, Windows

What only real hardware shows. Each row: do this → expect that. Note
the row number of anything that differs, with the log lines around it
(the Mac's terminal; the iPhone's `ios/run.sh` stream or Files → On My
iPhone → remotouch → `remotouch.log`).

Setup: `START-HERE.md` §2 and §3. The Mac and the iPhone on the same
Wi-Fi.

## 1. The computer app alone

| # | Do | Expect |
|---|---|---|
| 1.1 | `cargo run -p desktop` | The window opens: the Mac's name, its address and port 47600, **Ready**. A tray icon appears in the menu bar |
| 1.2 | Before allowing Accessibility | The banner **Allow remotouch to control this Mac**; **Open Settings** opens Privacy & Security → Accessibility |
| 1.3 | Allow the terminal there | The banner goes within 2 s, without restarting |
| 1.4 | Close the window | The app keeps running; tray → **Open remotouch** brings it back |
| 1.5 | **Pair a phone** | A QR code on white, a countdown from 2:00, **New code**, **Copy link**, **Done** |
| 1.6 | Wait out the countdown | **This code expired.** **New code** makes a fresh one |
| 1.7 | **Copy link** | Toast **Link copied**; the clipboard holds a `remotouch://pair?…` link |
| 1.8 | Start a second copy in another terminal | It says the port is in use |
| 1.9 | Tray → **Quit remotouch** | The app quits |

## 2. Pairing

| # | Do | Expect |
|---|---|---|
| 2.1 | Open the iPhone app the first time | **No computers yet** and **Add computer** |
| 2.2 | **Add computer** | iOS asks for the camera; allow. The camera fills the finder, rounded like it. *(V-7: the preview sits exactly inside the finder, also after the keyboard was open)* |
| 2.3 | Point it at the Mac's code | Within a second: the remote opens, **Connecting…**, then connected. iOS asks for **Local Network** the first time; allow, and it connects |
| 2.4 | On the Mac | The panel closes, a toast **iPhone paired**; the list shows the phone with its model (`iPhone16,1` style) and iOS version, **Connected** |
| 2.5 | Scan the same code again from a second phone or the simulator's **Paste link** | **That code was already used.** |
| 2.6 | Scan a code that expired | **That code expired.** |
| 2.7 | Scan any other QR code | **That isn't a remotouch code.**; the camera keeps looking |
| 2.8 | Deny the camera (Settings → remotouch → Camera off), then **Add computer** | **Allow camera access…** with **Open Settings**, which opens remotouch's page in Settings |
| 2.9 | Quit both apps; open the Mac app, then the phone app; tap the Mac | It connects with no code |

## 3. Touchpad and scrolling

| # | Do | Expect |
|---|---|---|
| 3.1 | Drag a finger slowly, then fast | The pointer follows without lag; slow is precise, fast crosses the screen in one swipe *(V-6: under 30 ms feels instant)* |
| 3.2 | Tap | Left click, a light tap felt on the phone |
| 3.3 | Two quick taps on a word in a text editor | Double click: the word is selected |
| 3.4 | Tap, then touch again and move | Drag: a Finder window moves, or text is selected |
| 3.5 | Long press without moving | Right click, a stronger tap felt |
| 3.6 | Tap **Left click**, then **Right click** | A left click, then a right click |
| 3.7 | Drag along the scroll strip | The page scrolls with the finger; a tick felt per step |
| 3.8 | Flick the strip | Scrolling coasts and slows; a touch stops it |
| 3.9 | Scroll with your thumb on the very edge of the phone, right of the strip | It scrolls just the same |
| 3.10 | Two fingers on the pad, moving up, down and sideways | The page scrolls both ways; a flick coasts. The pointer does not move, and nothing is clicked |
| 3.11 | Tap two fingers together on the pad | A right click |
| 3.12 | Settings → **Natural scrolling** off | The strip scrolls the other way |
| 3.13 | Settings → **Pointer speed** to each end | The pointer gets slower and faster |
| 3.14 | Move the pointer across two displays, if you have them | It crosses between them and stops at the outer edges |

## 4. Typing

| # | Do | Expect |
|---|---|---|
| 4.1 | Open TextEdit. Tap the keyboard button, bottom right | The keyboard opens; the tabs go and the row above it shows ⌘ ⌥ Ctrl, Esc, Tab, the arrows… and the button, now highlighted |
| 4.2 | Look at the keyboard | No suggestions bar, no auto-capital at the start, no autocorrect *(V-1)* |
| 4.3 | Type `ls -la`, fast, then a whole sentence | Each key reaches the Mac once, as typed |
| 4.4 | Backspace, past what you typed | Backspace keeps deleting on the Mac |
| 4.5 | Return | Return on the Mac |
| 4.6 | Accents and emoji: `Año ação 👍` | Exactly that on the Mac |
| 4.7 | With the keyboard open | The touchpad shrinks; the row sits just above the keyboard, nothing hidden behind it *(V-2)* |
| 4.8 | Swipe-type a word | The Mac gets the same word the phone's keyboard chose |
| 4.9 | Tap the keyboard button again | The keyboard closes; the tabs and the page's keys come back |

## 5. Keys strip

| # | Do | Expect |
|---|---|---|
| 5.1 | Keyboard up: look at the modifiers | ⌘ ⌥ Ctrl (the Mac's; Shift is the keyboard's own) |
| 5.2 | Tap ⌘, then type `c` | Copy on the Mac; ⌘ turns off after the key |
| 5.3 | Tap ⌥, then the ← beside it, in a text field | The cursor jumps a word left |
| 5.4 | Double-tap ⌘ | Locked: it stays on for several keys; tap again to turn it off |
| 5.5 | Keyboard down, **Keys** page: hold ← in a text field | Repeats after a short pause, like a held key |
| 5.6 | **F-keys** page: F11 | Shows the desktop (or whatever F11 does on this Mac) |
| 5.7 | **Media** page: volume up, mute, play/pause | The Mac's volume and Music respond, with the on-screen indicator |
| 5.8 | **Shortcuts** page: Switch app, Select all, New tab, **Desktop** | Each does what its name says; Desktop shows the desktop from any app |
| 5.9 | **Custom** page: tap **+**. Turn on Ctrl, tap the key box, type `]`, **Save** | A **Ctrl+]** button; tapping it sends Ctrl+] |
| 5.10 | Hold that button | The editor opens with Ctrl and `]`; **Remove** takes the button away |
| 5.11 | Add buttons until there are ten | The **+** goes away at ten |
| 5.12 | A US and a non-US keyboard layout on the Mac (System Settings → Keyboard → Input Sources), ⌘ + `z` in each | Undo in both: shortcuts follow the layout's letters |

## 6. Several phones

Use the simulator (**Paste link**) or a second iPhone.

| # | Do | Expect |
|---|---|---|
| 6.1 | Pair a second phone | Both listed on the Mac; both move the pointer |
| 6.2 | Phone A holds **Left click**, phone B taps | No stuck button: A's hold ends when A lets go |
| 6.3 | On the Mac, **Disconnect** phone B | B shows **… disconnected this phone.**; A carries on |
| 6.4 | On the Mac, **Forget** phone B, confirm | B shows **… forgot this phone.**; B's next connection needs a new code |

## 7. Leaving and coming back

| # | Do | Expect |
|---|---|---|
| 7.1 | Hold **Left click** and, with another finger, swipe up to the home screen | On the Mac the button is not stuck: the Mac's own trackpad moves the pointer without dragging |
| 7.2 | Come back to the app | It reconnects by itself within a second |
| 7.3 | Lock the phone for a minute, unlock | Same as 7.2 |
| 7.4 | While the remote is open, wait past the phone's auto-lock time | The screen stays on |
| 7.5 | Quit the Mac app while connected | The phone shows **Reconnecting…**, then **Can't reach …** |
| 7.6 | Start the Mac app again | The phone reconnects without a code |
| 7.7 | Tray → **Pause input** | The phone says **Input is paused on the computer.**; nothing moves. **Resume input** brings it back |
| 7.8 | Turn the phone's Wi-Fi off, then tap the Mac | **Can't reach …** with **Try again** |

## 8. Languages

| # | Do | Expect |
|---|---|---|
| 8.1 | iPhone set to Español, open the app | Spanish throughout (voseo: "Apuntá la cámara…") and the camera prompt in Spanish |
| 8.2 | iPhone set to Português (Brasil) | Portuguese throughout |
| 8.3 | Mac set to Spanish or Portuguese, start the app | The window and tray in that language |

## 8b. On its side

| # | Do | Expect |
|---|---|---|
| 8b.1 | Turn the phone on its side on the remote | A wide pad, the tabs and keys under it; nothing under the notch |
| 8b.2 | Lay it flat and use it as a touchpad, scrolling on the right edge | Same as §3 |
| 8b.3 | Show the keyboard | The pad goes; the row with the modifiers sits on the keyboard. Hide the keyboard and the pad comes back |
| 8b.4 | **Add computer** on its side | The words on the left, the camera on the right, the picture upright. Turn the phone: the camera follows |
| 8b.5 | Open Settings and the custom button editor on its side | Both fit; Settings scrolls if needed |

## 9. The packaged Mac app

Only once the above passes from `cargo run`. Build it with
`macos/README.md` §3.

| # | Do | Expect |
|---|---|---|
| 9.1 | Open `remotouch.app` from the disk image's copy in Applications | It opens after **Open Anyway** (ad hoc signature) |
| 9.2 | Allow it in Accessibility | It injects; the terminal's permission is not involved |
| 9.3 | Build and install a new copy over it | *(V-5)* With an ad hoc signature macOS treats it as a new app: remove and re-add it in Accessibility. With a Developer ID it keeps working |

## 10. Android

Everything in §2–§8b applies, with these differences. `android/README.md`
has the build; `adb logcat -s remotouch` is the log.

| # | Do | Expect |
|---|---|---|
| 10.1 | `.\run.ps1 -Device` | The app opens dark, edge to edge, nothing under the camera cutout or the navigation bar |
| 10.2 | **Add computer** the first time | Android asks for the camera. Allow: the camera shows inside the finder's rounded square, upright *(V-7 for Android)* |
| 10.3 | Deny the camera instead | **Allow camera access…**; **Open Settings** opens remotouch's app info |
| 10.4 | Scan the Mac's code | It pairs; the Mac lists the phone with its maker, model and Android version |
| 10.5 | Back on the scanner, in Settings, in the custom button editor, on the remote | Each closes or goes one page up |
| 10.6 | Back on the computer list | The app goes to the background; opening it again shows the list, still running |
| 10.7 | Keyboard button, type with Gboard (or the phone's keyboard) | Each key reaches the Mac once; no suggestions or autocorrect *(V-1 for Android)* |
| 10.8 | With the keyboard up, Back | The keyboard closes, and the strip goes back to its tabs |
| 10.9 | Tap and long-press on the pad | A light tap and a stronger buzz, if touch vibration is on in the phone's settings |
| 10.10 | Leave the remote open past the screen timeout | The screen stays on |
| 10.11 | Turn the phone on its side; on the scanner too | As in §8b; the camera stays upright |
| 10.12 | Home, then back to the app on the remote | It reconnects by itself |
| 10.13 | Two fingers on the pad | Not supported yet on Android: expect a click, not a scroll (SPEC.md D34) |

## 11. Windows

The phone side is the same; these are what Windows adds. Run the
computer app with `cargo run -p desktop` (START-HERE.md §2b).

| # | Do | Expect |
|---|---|---|
| 11.1 | Start the app the first time | Windows Defender Firewall asks; allow **Private networks**. The window shows the PC's name and address |
| 11.2 | Pair a phone | It lists the phone; the phone shows the PC with **Windows 11** (or 10) |
| 11.3 | Move the pointer slowly, then fast, on a 100 % and a 150 % display if you have both | The same feel on each; no extra acceleration from Windows' *Enhance pointer precision* |
| 11.4 | Move across two monitors | It crosses, and stops at the outer edges |
| 11.5 | Tap twice on a word; tap then drag a window | A double click selects it; the window moves |
| 11.6 | Scroll with the strip and two fingers (iPhone) in a browser | Smooth, both ways; sideways scrolls a wide page |
| 11.7 | Keyboard up: modifiers | Ctrl, Win, Alt |
| 11.8 | Type `Año ação 👍` into Notepad | Exactly that |
| 11.9 | Win then `e`; Ctrl then `c` and `v`; ← and Home in a text field | File Explorer opens; copy and paste work; the cursor moves (not the number pad's keys) |
| 11.10 | **Shortcuts** page: Desktop, Switch app | Win+D shows the desktop; Alt+Tab goes to the last window |
| 11.11 | **Media** page | Volume shows the Windows volume flyout; play/pause controls the player |
| 11.12 | A custom **Ctrl+]** button on a non-US layout (German: AltGr+9 types `]`) | It sends what that layout needs for `]` |
| 11.13 | Open Task Manager (it runs as administrator) and try to click in it | Nothing happens, and the log says Windows blocked it. Everything else still works |

## What the V-items are

From `SPEC.md` §12, plus one:

| | Row | If it fails |
|---|---|---|
| V-1 | 4.2 | Set the text traits from the host (`UITextInputTraits` via objc2) |
| V-2 | 4.7 | Use the keyboard frame from `UIKeyboardWillChangeFrameNotification` in `crates/ios` |
| V-5 | 9.3 | Developer ID signing (`macos/README.md` §2) |
| V-6 | 3.1 | Tune the send rate and the acceleration curve (`remote-core::gesture`) |
| V-7 | 2.2, 10.2 | The preview's frame: `crates/ios/src/scanner.rs` (points) and `Scanner.java` (logical × density) get the finder's rectangle |
