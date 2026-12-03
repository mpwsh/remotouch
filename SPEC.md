# remotouch — technical spec (1.0)

remotouch turns a phone into a touchpad and keyboard for a computer on
the same network. A small desktop app (the **server**) runs on the
computer; the **remote** app runs on Android and iPhone. Everything is
Rust, the UI on every platform is Slint, and the structure, transport,
identity and CI come from baucord (`mpwsh/baucord`).

This document is the plan and the record of decisions. The decisions
log (§13) is authoritative: where the text and the log disagree, the
log is right and the text needs fixing. Items to prove on a device
before they are relied on are marked **V-n** (§12).

---

## 1. Scope

### 1.0 (this spec)

- Pairing by QR code shown on the computer; nothing connects without it.
- Touchpad: move, tap to click, double-click, right-click, drag; a
  scroll strip on the edge, with momentum.
- The phone's keyboard, shown with a button: every key goes to the
  computer as it is typed, Backspace included; no autocorrect.
- Above the keyboard, the computer's modifiers (⌘, ⌥ and Ctrl on a Mac;
  Ctrl/Win/Alt on Windows; Ctrl/Super/Alt on Linux) and the keys the
  phone's keyboard lacks; with the keyboard down, a keys strip with
  special keys, OS-aware shortcuts, media keys, and user-mappable buttons.
- Several phones connected at once, all with full control.
- Desktop window: the computer's name and addresses, Pair a phone,
  the list of paired and connected phones (name, model, OS version) with
  Disconnect and Forget. Tray icon with Pause input. Start at login.
- Platforms. Server: Windows 10+, macOS 11+ (universal), Linux (X11 and
  Wayland). Remote: Android 10+ (API 29), iOS 17+.
- CI from the first commit; signed releases for every platform.

### Not in 1.0

- **Microphone / virtual mic → 2.0** (§11 keeps the notes).
- Discovery without a QR scan (mDNS), air-mouse (gyro), horizontal
  scroll, translations, the remote on tablets laid out for tablets,
  controlling a computer over the internet.

---

## 2. Shape

```
 phone (remote)                                computer (server)
┌───────────────────────────┐   QUIC / UDP   ┌──────────────────────────────┐
│ Slint UI (remote-ui)      │ ─────────────▶ │ net thread (server-core)     │
│ gestures, typing, strips  │   LAN, pinned  │   pairing, device store,     │
│ (remote-core)             │   + device key │   per-client input state     │
│ transport client          │                │ input backend (input crate)  │
│ android / ios host        │ ◀───────────── │   SendInput / CGEvent /      │
└───────────────────────────┘  welcome, kick │   uinput / XTest             │
                                             │ Slint window + tray (desktop)│
                                             └──────────────────────────────┘
```

No relay, no cloud, no accounts. The phone talks straight to the
computer. One computer serves up to 8 phones (setting).

---

## 3. Crates

One Cargo workspace, one version line (`[workspace.package] version`),
baucord's lints, profiles and `rust-toolchain.toml` (1.96).

| crate | what | from baucord |
|---|---|---|
| `protocol` | wire messages, lanes, feature bits, key codes, actions, the pairing URL | pattern of `protocol`; new content |
| `transport` | QUIC driver over `quinn-proto` (sans-IO), UDP, identity (server key + fingerprint, pinned verifier, client device key), simulator for tests | `transport`, trimmed: video groups, media uploads and system-audio lane removed |
| `inject` | injection backends behind one trait: Windows, macOS, Linux uinput, Linux X11, and a recording mock for tests; per-client held-key bookkeeping (named `inject`, not `input`: a dependency already has that name, which made `cargo -p input` ambiguous) | new (`keywatch`'s per-OS module layout) |
| `server-core` | the server: net loop thread, pairing, device store, client registry, events to the UI | new, structure of `server` |
| `desktop` | the server app: Slint window, QR, tray, start at login; bin `remotouch` | `desktop` + `frontend`'s tray/instance bits |
| `remote-core` | the phone's logic, no UI: connections, saved computers, gesture recognizer, Live-mode text diff, strip model, settings | pattern of `client`/`app-core` |
| `remote-ui` | the phone's `.slint` files and their glue, behind a `Host` trait for what only the platform does | pattern of `ui` |
| `i18n` | Fluent catalogs (en, es-AR, pt-BR) and the `t!` macro, shared by both apps | `i18n` |
| `ui-kit` | the shared Slint theme and widgets, and the build helper that fills the `Tr` global from the catalogs | new |
| `android` | `cdylib` for `NativeActivity`, a small Java activity | `android` + `android/` (no service) |
| `ios` | the app binary; XcodeGen `project.yml`, cargo build phase, no Swift | `ios` + `ios/` |

Phone crates build only with `-p android` / `-p ios` (baucord rule: a
workspace build unifies desktop features into shared crates).

---

## 4. Wire protocol

### 4.1 Transport

- QUIC (TLS 1.3) over UDP, baucord's `Driver`. Default port **47600**
  (setting), bound on all interfaces, IPv4 and IPv6.
- ALPN `remotouch/1`. Additive changes use feature bits exchanged in
  `Hello`/`Welcome`; ALPN changes only for a deliberate break.
- Keep-alive 1 s, idle timeout 5 s: a phone that walks out of range is
  dropped (and its keys released, §6.2) within 5 s.
- Messages are `postcard` enums. **The wire is append-only**: never
  reorder or insert fields or variants.

### 4.2 Lanes

| lane | carrier | used for |
|---|---|---|
| `Control` | one bidi stream, client-opened, u32 length prefix | hello/welcome, pairing, keys, text, chords, actions, buttons, release-all, kick |
| `Motion` | DATAGRAM frames | pointer movement and scrolling |

Anything whose loss would leave the computer in a wrong state (a key
up, a button up) is on `Control`. Movement is on datagrams so a lost
packet never stalls the cursor behind a retransmission.

### 4.3 Movement that survives loss (D7)

`Motion` packets carry **running totals**, not increments:

```
Motion { seq: u32, pointer: (i32, i32), scroll: (i32, i32) }
```

`pointer` is the sum of every pointer delta since the connection began
(in 1/16 px, wrapping); `scroll` likewise in 1/120 wheel notches. The
server keeps the last totals it applied and moves by the difference,
so a lost packet merges into the next one and no movement is lost;
packets older than the last `seq` are dropped. A `Button` on `Control`
carries the pointer total at the moment of the click; the server first
moves to that total, then clicks — a click never lands before the
movement that preceded it, with no waiting.

The phone sends at most one `Motion` per display frame (60–120 Hz),
only when something moved.

### 4.4 Messages

Client → server (`Control`):

| message | fields |
|---|---|
| `Hello` | features, device key (Ed25519 public), signature over the TLS exporter, device name, model, OS + version, app version, `pair: Option<PairProof>` |
| `Key` | `HidUsage` (u16, USB HID keyboard page), down/up |
| `Text` | UTF-8 string (typed text) |
| `Chord` | modifiers bitset + `Char(char)` or `Hid(u16)` — a shortcut typed with sticky modifiers |
| `Action` | `Copy`, `Cut`, `Paste`, `Undo`, `Redo`, `SelectAll`, `Find`, `SwitchApp`, `NewTab`, `CloseTab`, `ShowDesktop`, `PlayPause`, `NextTrack`, `PrevTrack`, `VolumeUp`, `VolumeDown`, `Mute`, … (append-only) |
| `Button` | left/right/middle, down/up, pointer total |
| `ReleaseAll` | sent when the remote screen closes or the app goes to the background |
| `Rename` | new device name |

Server → client (`Control`):

| message | fields |
|---|---|
| `Welcome` | features, computer name, OS + version, app version, keyboard layout name, `paired: bool` (true on first pairing) |
| `Refused` | `Unpaired`, `PairingExpired`, `PairingUsed`, `BadProof`, `Full`, `Outdated` |
| `Kicked` | `Disconnected` (by the user), `Forgotten`, `Paused` (input paused) |

Modifiers on the wire are logical — `Ctrl`, `Alt` (⌥), `Shift`, `Meta`
(⌘ / Win / Super). Labels are the phone's job (§7.5).

---

## 5. Pairing and authentication

### 5.1 Keys

- **Computer**: an Ed25519 identity key (`identity.key`, baucord's
  `ServerIdentity`), a self-signed certificate made from it at start.
  Its fingerprint (`SHA256:` of the public key info) is what phones pin.
- **Phone**: one Ed25519 device key (baucord's `ClientKey`), created on
  first launch, kept in app storage (Android app-private files; iOS
  app data, excluded from backup). `device_id = SHA-256(public key)`.

### 5.2 The QR code

Shown only after **Pair a phone** is pressed; it expires after
**2 minutes** and after **one successful use**, then a new one appears
until the panel is closed. Content is a URL:

```
remotouch://pair?v=1&n=<name>&a=<addr>,<addr>&p=<port>&f=<fingerprint>&i=<pair id>&s=<secret>
```

- `a`: every usable LAN address (IPv4 first; link-local IPv6 omitted).
  The phone tries them all at once and keeps the first that answers.
- `f`: the computer's fingerprint (base64url).
- `i`: 8 random bytes naming this pairing offer.
- `s`: **16 random bytes, the pairing secret.** It is never sent over
  the network.

A URL (D9) means the phone's own camera app can also open it (V-3).

### 5.3 First connection (pairing)

1. The phone connects to `a:p` **pinned to `f`**. A computer with
   another key is refused inside the TLS handshake, before anything is
   sent — a lookalike on the network gets nothing.
2. Both sides derive `E = TLS exporter("remotouch-pair", 32)` — unique
   to this connection.
3. `Hello` carries the device key, its signature over
   `TLS exporter("remotouch-client-auth", 32)` (baucord's scheme), and
   `PairProof { pair_id: i, mac: HMAC-SHA256(s, "remotouch/pair/v1" ‖ E ‖ device public key) }`.
4. The computer checks the offer `i` is live and unused, recomputes the
   MAC in constant time, verifies the signature, and stores the device.
   The offer is spent; the panel shows "Pixel 8 paired" and a new code.
5. `Welcome { paired: true }`. The phone saves the computer (name,
   fingerprint, addresses, OS).

Because the MAC covers this connection's exporter and the device key,
a captured `Hello` cannot be replayed on another connection or with
another key, and the secret cannot be recovered from it.

### 5.4 Later connections

`Hello` without `pair`. The computer looks the device key up in its
paired list; unknown → `Refused(Unpaired)` and close. The phone then
offers "This computer doesn't know this phone anymore — scan again".

Connections that have not sent a valid `Hello` within 5 s are closed.
They wait in baucord's waiting room (few seats, a cap per address,
QUIC Retry under pressure) and never reach the input code.

### 5.5 Changing addresses

The phone identifies a computer by its fingerprint, not its address.
If no saved address answers, the remote shows "Can't reach <name>";
scanning a fresh code from that computer updates the addresses without
creating a second entry (same fingerprint, device already paired: the
proof is checked but nothing new is stored).

### 5.6 Threat model

| attacker | result |
|---|---|
| on the same network, knows the IP | refused before `Hello` is processed; can't inject |
| sniffs traffic | sees TLS only |
| impersonates the computer | phone's pin fails; nothing sent |
| replays a captured pairing | exporter differs; MAC fails |
| guesses the secret | 2^128, and the offer dies after a few failed proofs |
| photographs the QR in its 2-minute window | **can pair.** Mitigated: QR hidden by default, single use, visible "paired" notice and device list with Forget |
| malware on the computer or phone | out of scope |

Server identity rotation (baucord's successor proofs) is not in 1.0:
losing `identity.key` means phones re-scan.

### 5.7 Storage

Computer, in the OS config dir (`dirs::config_dir()/remotouch`):
`identity.key`, `devices.json` (device id, public key, name, model,
OS, paired at, last seen), `settings.json`. Phone: `device.key`,
`computers.json`, `settings.json` (incl. custom buttons per computer).

---

## 6. Server: input

### 6.1 The backend trait

```rust
trait Injector {
    fn move_by(&mut self, dx: f64, dy: f64);
    fn button(&mut self, b: Button, down: bool);
    fn scroll(&mut self, notches_x: f64, notches_y: f64);
    fn key(&mut self, usage: HidUsage, down: bool);
    fn text(&mut self, s: &str);
    fn chord(&mut self, mods: Mods, key: ChordKey);
    fn action(&mut self, a: Action);   // mapped per OS, §6.4
}
```

The net thread owns one injector; clients' events are applied in
arrival order.

### 6.2 Per-client state (D11)

Each client has its own set of held keys, modifiers and buttons. On
`ReleaseAll`, disconnect, timeout, Kick or Pause, the server releases
exactly what that client holds. A phone leaving can never leave a
stuck Shift or a held mouse button. Pause input (tray / window)
releases everything and ignores input until resumed.

### 6.3 Per OS

**Windows** (`windows-sys`, D37)
- `SendInput`: absolute moves over the virtual desktop (current
  position + delta × the monitor's DPI scale, remainders carried), so
  Windows' own acceleration is not stacked on the phone's; wheel and
  hwheel in 1/120 notches; keys as virtual keys with their scan codes,
  extended where a real keyboard's are.
- Text: `KEYEVENTF_UNICODE` per UTF-16 unit — layout independent.
- Chord chars: `VkKeyScanExW` with the foreground window's layout.
- Limit: input into elevated windows needs the server elevated (UIPI);
  documented, not worked around.

**macOS** (`objc2-core-graphics`, `objc2-app-kit`)
- Accessibility permission required: on first start the window explains
  and calls `AXIsProcessTrustedWithOptions` with the prompt. The app is
  a signed `.app` so the grant survives updates (baucord `macos/`).
- Pointer: macOS takes absolute positions — current location + delta,
  clamped to the union of displays. While a button is held, send
  `*MouseDragged`, not `MouseMoved`.
- Double-click: set `kCGMouseEventClickState` (1, 2) on the event, or
  apps see two single clicks.
- Scroll: `CGEventCreateScrollWheelEvent2`, pixel units, continuous.
- Text: `CGEventKeyboardSetUnicodeString`. Chord chars: reverse lookup
  in the current layout (`UCKeyTranslate` over the layout's keys).
- Media keys: `NSEvent` system-defined events (`NX_KEYTYPE_*`).

**Linux** (D12)
- **uinput** (`/dev/uinput`) for pointer, buttons, scroll, keys and
  chords: works on X11 and Wayland. Needs write access: the package
  ships a udev rule (`uaccess` tag) — documented setup for a bare zip.
- Text through uinput: each character resolved to keycode + modifiers
  with `xkbcommon` on the active layout; characters the layout lacks
  are dropped and logged.
- **X11 sessions** additionally use XTest (`x11rb`) for text, remapping
  a spare keycode for characters the layout lacks — full Unicode.
- Wayland full Unicode (libei / RemoteDesktop portal) is 1.x.

### 6.4 Actions

| action | macOS | Windows / Linux |
|---|---|---|
| Copy / Cut / Paste | ⌘C / ⌘X / ⌘V | Ctrl+C / X / V |
| Undo / Redo | ⌘Z / ⇧⌘Z | Ctrl+Z / Ctrl+Y (Win), Ctrl+Shift+Z (Linux) |
| SelectAll / Find | ⌘A / ⌘F | Ctrl+A / Ctrl+F |
| SwitchApp | ⌘Tab | Alt+Tab |
| NewTab / CloseTab | ⌘T / ⌘W | Ctrl+T / Ctrl+W |
| ShowDesktop | F11 (macOS default; user-changeable) | Win+D / Super+D |
| media | system-defined events | media virtual keys / `KEY_PLAYPAUSE` etc. |

Letters in chords go through the layout lookup, so ⌘Z is right on
AZERTY too.

### 6.5 Running

A per-user app, never a system service: a Windows service (session 0)
or a macOS LaunchDaemon cannot reach the user's desktop. Start at
login: Windows `HKCU\…\Run`; macOS `SMAppService` login item; Linux
`~/.config/autostart/remotouch.desktop`. One instance per user
(baucord's `instance` check).

---

## 7. The remote app

### 7.1 Screens

The phone app follows the Nokia N9's Swipe UI (D40) with one change
(D46): every page has a title bar at the top in the highlight colour,
with Back at its left and the page's actions at its right; there is no
toolbar at the bottom and no action menu. The first page has no Back.
Sub-tasks are sheets (Cancel left, the verb right, in the top bar);
questions are query dialogs (title, words, stacked buttons).

1. **Computers** — saved computers, last used; tap to connect, hold
   to remove (the only way, D46). Title bar: **+** (the scanner),
   Settings.
2. **Scanner** — camera view, decodes the QR (§9), connects, pairs.
   Title bar: Back.
3. **Remote** — portrait:

```
┌───────────────────────────┐
│ ← Office-Mac            ⚙ │  title bar: Back, name, and Connected /
│   Connected               │  Connecting… (spinner) / Input paused; Settings
├───────────────────────┬───┤
│                       │ ▲ │
│       touchpad        │ s │  scroll strip
│                       │ ▼ │
├─────────┬─────────────┴───┤
│  Left   │     Right       │  click buttons
├─────────┴─────────────────┤
│ Keys F-keys Media Shortcuts Custom │  page tabs (a button row)
│ ⏮ ⏯ ⏭ 🔉 🔊 🔇            ⌨ │  the page's keys, keyboard button
└───────────────────────────┘
```

**Settings** (the gear) is a page over the remote (Back returns, the connection stays); its changes
apply at once. Under **On the remote** it can hide the click buttons,
the scroll strip and the keys (D44).

The keyboard button shows the phone's keyboard. Then the tabs go, and
the row above the keyboard holds the computer's modifiers, the keys
the keyboard lacks, and the button again, to hide it (D26). Turning
the phone while typing closes the keyboard and opens it again, so it
takes the new orientation's shape (iOS keeps the old one otherwise):

```
│ ⌘ ⌥ Ctrl │ esc tab ← ↑ ↓ → home end … │ ⌨̸ │
├───────────────────────────────────────┤
│            phone keyboard             │
```

The touchpad shrinks to fit. On its side (D23, D42) the remote is full
screen: the pad and its click buttons take about 85 % of the width,
and two slim columns on the right hold the page tabs (icons), Settings
and Back, and the page's keys over the keyboard button. With the
keyboard up there, the keys become a row over it, and what is typed
shows in the pad's place until the keyboard is hidden again.

The scroll strip's touch area runs past what is drawn to the screen's
right edge, so a thumb finds it by the phone's side (D30).

### 7.2 Touchpad gestures (`remote-core::gesture`, pure and tested)

| gesture | result |
|---|---|
| one finger moves | pointer moves |
| tap (< 180 ms, < 6 pt movement) | left click |
| two taps within 300 ms | double click |
| tap, then touch again within 300 ms and move | drag (left held until lift) |
| long press (500 ms, no movement) | right click, with haptic |
| two fingers move | scroll, both ways, with the strip's flick (`remote-core::twofinger`) |
| two fingers tap (< 250 ms, < 8 pt) | right click |
| Left / Right buttons | press-and-hold buttons; Left can be double-tapped to lock a drag |

Slint's `TouchArea` delivers one pointer, so the phone also reads the
raw touches for the two-finger gestures: Slint's winit event hook on
the iPhone (D27), a listener in a patched copy of Slint's Android
backend on Android (D45). Two fingers take over only when the first is on the pad, and
hold it until every finger lifts.

Pointer feel: delta × sensitivity × acceleration, where acceleration
grows with finger speed (curve and its constants are settings with
tuned defaults; `remote-core` tests pin the curve). Sub-pixel remainders
carry over (the 1/16 px totals), so slow movement is smooth.

### 7.3 Scroll strip

Drag to scroll (1:1 feel), flick keeps scrolling with exponential decay
(stops on touch), haptic tick per notch, natural/reverse setting.

### 7.4 Typing (D8)

One way to type (D26): the keyboard types into a hidden single-line
field, never seen, with autocorrect, suggestions,
auto-capitalisation and smart punctuation turned off (V-1). After every
change the field is compared with its previous contents: inserted
characters → `Text`, removed characters → that many Backspace `Key`s,
Enter → Enter. The field always holds one invisible sentinel character
so Backspace on an "empty" field still produces a change. Keyboards
that rewrite whole words still come out right, because only the
difference is sent. With a sticky modifier active, the next character
is sent as a `Chord` instead of text.

Backspace with nothing typed in the field goes straight to the
computer as a key, every press and every repeat of a held key (D38):
the field cannot shrink, and waiting for it to be refilled lost the
repeats of a long press. After every change the field's cursor is put
back at its end.

**Echo** (D39): the end of what was typed shows over the pad, read
only, at most three lines, newest last. It follows what was sent:
Backspace takes a character off; Enter, a strip key or a shortcut
starts it afresh with the next character. It fades 6 s after the last
key, or at once when the pad, the strip or a click button is touched
or the keyboard goes away. Shortcuts are not shown.

### 7.5 Keys strip

The computer's OS from `Welcome` picks the labels and order:

| server | modifiers |
|---|---|
| macOS | ⌘ ⌥ Ctrl |
| Windows | Ctrl ⊞Win Alt |
| Linux | Ctrl Super Alt |

No Shift: the phone's keyboard has one. The modifiers show only with
the keyboard up, where they change the next key typed or tapped.

Modifiers are sticky: tap = for the next key; double tap = locked;
tap again = off; they show their state. Pages: **Keys** (Esc, Tab,
arrows, Home/End, PgUp/PgDn, Delete), **F1–F12**, **Media**
(play/pause, prev/next, volume, mute), **Shortcuts** (the actions of
§6.4), **Custom**. Held strip keys repeat after 400 ms at 30/s (the
phone repeats; computers don't auto-repeat injected keys reliably).

**Custom buttons** (the original "two mappable keys"): up to ten per
computer (D28), added with the + at the end of the page. Each is a
shortcut built from modifiers (Shift included) and a key typed on the
keyboard or picked from a list ("Ctrl+]", "Shift+Cmd+Z"), or any key,
shortcut or media key from the other pages. Hold one to change or
remove it.

### 7.6 Phone behaviour

- Haptics: click, long-press, modifier lock, scroll ticks (Android
  `performHapticFeedback` over JNI; iOS `UIImpactFeedbackGenerator`).
- Screen stays on while the Remote screen is open.
- Background: on leaving the app the remote sends `ReleaseAll` and
  closes; returning reconnects (QUIC, one round trip). No background
  service, no iOS background mode in 1.0 (D10).
- Device name: Android's device name setting; iOS returns only
  "iPhone" without a special entitlement; the name is editable in
  Settings, and computers also see the hardware model (`iPhone16,1`).

---

## 8. Desktop window

One window, closes to the tray.

The same look as the phone's (D40): a title bar in the default accent
(violet), black below. Above it, the window's own slim black title bar
with its name (D48): on Windows and Linux there is no OS frame, and the
bar holds minimise, maximise and close; on macOS the traffic lights sit
over its left end. Dialogs leave it free.

- **Title bar**: computer name, state (Ready / Input paused) with the
  addresses and port, and **Pause input** / **Resume input**. Under it,
  the macOS permission notice when missing.
- **Pair a phone**: QR, countdown, "Scan with the remotouch app";
  shows "<name> paired" and the next code after a success.
- **Phones** (a group header): every paired device — name, model, OS version, connected
  since / last seen. Connected rows: **Disconnect**. All rows:
  **Forget** (confirm; disconnects and removes the key).
- **Settings**: none in the window in 1.0 (D21). Port and max phones
  are in `settings.json` in the data folder, written with the defaults
  on first start.
- **Pair a phone** is the window's one primary button, bottom right.
- **Tray**: Open, Pause input / Resume, Quit.
- The window opens at launch; closing it keeps the app in the tray,
  closes the pairing panel (its code stops working) and stops the
  minute timer that keeps "last used" current.
  The pairing panel closes by itself when a phone pairs (D20).

---

## 9. QR scanning on the phones (D9)

baucord has no phone camera code; this is new.

- **iOS**: `AVCaptureSession` + `AVCaptureMetadataOutput` with the QR
  type (the system decodes), preview through an
  `AVCaptureVideoPreviewLayer` added over the Slint view, via `objc2`.
  `NSCameraUsageDescription`.
- **Android** (D33): CameraX's `LifecycleCameraController` and a
  `PreviewView` in a `PopupWindow` laid over the finder (NativeActivity's
  own window draws only Slint), codes read by ML Kit's bundled barcode
  model (offline, no Play services). `CAMERA` permission when the
  scanner opens; a refusal shows the same Open Settings message as
  iOS.
- **Paste link**: the scan page reads a `remotouch://` link from the
  clipboard; the computer's pairing panel has **Copy link**. This is
  how the iOS simulator pairs (no camera), and the fallback anywhere.
- **Later**: the URL scheme (`CFBundleURLTypes`, Android intent filter)
  so the phone's own camera app opens a code straight into pairing
  (V-3). Not in the first drop.

---

## 10. Build, CI, release

Mirrors baucord's `.github/workflows`, minus FFmpeg/PipeWire/video.

**`pr-check.yaml`** (pull requests, main, and called by every release):
- `fmt` — nightly rustfmt, dated.
- `check` (Linux) — clippy all targets `--locked`, tests.
- `android` — cargo-ndk clippy `-p android`, NDK 29.
- `ios` — clippy `--target aarch64-apple-ios -p ios` on `macos-26`.
- `macos` — clippy and tests on `macos-latest` of `inject`,
  `server-core`, `desktop` (the CGEvent code is macOS-only).
- `windows` — clippy on `windows-latest` (no FFmpeg, so a real
  runner is cheaper than baucord's cross-check).

**`release.yml`** (tag `vX.Y.Z` = workspace version, checked):
Linux x86_64 zip, Windows x86_64 zip, macOS universal
`remotouch.app` in a DMG, Developer ID signed and notarized when the
secrets exist (baucord `macos/package.sh`).

**`android-release.yml`**: a release's arm64 APK, signed with
`REMOTOUCH_KEYSTORE_*` and attached to the release (no Play Store yet).
**`ios-release.yml`**:
TestFlight, and an Ad Hoc `.ipa` when that profile is given. Secrets
have baucord's names (`IOS_*`, `ASC_*`, `MACOS_DEVELOPER_ID_*`), so its
setup notes apply as written. Bundle id `dev.remotouch.app`; the Mac
app is `dev.remotouch.desktop`.

**Tests that run in CI**: protocol round-trips and append-only guard;
pairing end to end over the transport simulator (good proof, wrong
secret, replay on another connection, expired, used twice, unknown
device, wrong fingerprint); motion totals with dropped and reordered
packets; gesture recognizer from scripted touch streams; Live-mode diff
(insert, delete, word rewrite, sentinel); per-client release on
disconnect with the mock injector; action mapping per OS.

**What only a device shows** goes into `DEVICE-CHECKLIST.md` (do this →
expect that), as in baucord.

---

## 11. 2.0: microphone (parked)

Phone mic → Opus 48 kHz, 20 ms frames → a `Voice` datagram lane →
server decodes and writes, unprocessed, into a microphone the OS sees.
Linux: a PipeWire `Audio/Source` node (user space). macOS: our own
AudioServerPlugIn, or an installed loopback (BlackHole — GPL, so not
bundled). Windows: an installed loopback (VB-Cable); our own driver
needs Microsoft driver signing. Several phones: mix or one talker.
baucord's `audio` crate already captures and encodes on both phones.

---

## 12. To verify on devices

| id | what | if it fails |
|---|---|---|
| V-1 | The typing field turns off autocorrect, suggestions and auto-caps. Slint 1.18's `input-method-hints` asks for exactly this; whether iOS's keyboard honours it is the check | set the traits from the host (`UITextInputTraits` via objc2; Java `EditorInfo` on Android) |
| V-2 | Slint reports the keyboard height on both phones so the layout can move above it | baucord's iOS `insets.rs` and Android handling as reference |
| V-3 | iOS Camera and common Android cameras (Pixel, Samsung, Lens) open a `remotouch://` QR | in-app scanner is the path anyway |
| V-4 | uinput text with `xkbcommon` on GNOME and KDE Wayland | X11-only full text in 1.0, noted |
| V-5 | macOS Accessibility grant survives an update of the signed app | baucord's signing setup |
| V-6 | Touch latency end to end on Wi-Fi feels instant (target < 30 ms phone touch → cursor) | send rate, coalescing, QUIC pacing off for datagrams |
| V-8 | Names in scripts Open Sans lacks (Chinese, Japanese, Arabic) still show | Slint's font fallback; else the system font for names |

---

## 13. Decisions

| id | decision | why |
|---|---|---|
| D1 | Rust everywhere, Slint UI on every platform, baucord's structure | proven to ship on all five platforms |
| D2 | Mic moves to 2.0 | 1.0 nails pairing, keyboard and touchpad feel; the virtual mic needs drivers on Windows/macOS |
| D3 | QUIC via baucord's `transport`, port 47600, ALPN `remotouch/1` | reuse: pinned TLS, device keys, waiting room, simulator |
| D4 | Pairing by single-use, 2-minute QR with a 128-bit secret; MAC bound to the TLS exporter and device key | in-person scan is the authorization; nothing on the network reveals or replays it |
| D5 | Paired phones reconnect by device key; unknown keys refused before input | no re-scan per session; strangers never reach injection |
| D6 | ~~No multi-finger in 1.0~~ — two-finger scroll and tap added (D27) | |
| D7 | Motion as running totals on datagrams; buttons carry the total | no lost movement, clicks never before the move |
| D8 | ~~Two typing modes, Compose and Live~~ — replaced by D26 | |
| D9 | QR is a `remotouch://` URL; in-app scanner on both phones | system camera works where it can; the app never depends on it |
| D10 | No background mode on the phones in 1.0 | nothing to do in the background without a mic; ReleaseAll on leave |
| D11 | Per-client held-input state, released on any departure | multi-phone safety: no stuck keys |
| D12 | Linux: uinput primary, XTest for text on X11 | works on Wayland without portals; full Unicode where X11 allows |
| D13 | Server is a per-user tray app, not a service | services can't inject into the user's session |
| D14 | English, Spanish (es-AR) and Portuguese (pt-BR) from the first drop, in Fluent, as baucord; the OS language picks | asked for; a catalog test keeps the three in step |
| D15 | Apache-2.0, like baucord | code moves between the two freely |
| D16 | IPv4 only in 1.0; the server binds `0.0.0.0` and the QR lists private IPv4 addresses first | every home network has it; dual-stack sockets and link-local scopes are a second set of bugs |
| D17 | `Button` carries the motion `seq` as well as the total | a click can arrive before an older motion datagram; the server catches up to the click's position and then ignores the stale datagram |
| D18 | `InputPaused(bool)` from the server | the phones say "Paused on the computer" instead of looking broken |
| D19 | Dark only, on both apps | asked for; one theme to tune |
| D20 | The pairing panel closes when a phone pairs, and the list shows it | the panel's job is done; the next code is one click away |
| D21 | No settings page on the computer in 1.0 | the defaults fit; `settings.json` for the rest |
| D22 | First pair: Mac + iPhone; Windows, Linux and Android follow (M3) | what gets tested first is what ships first |
| D23 | Portrait and both landscapes, not upside down | asked for after the first device run: the phone lies flat as a touchpad |
| D24 | iOS haptics through one `UIImpactFeedbackGenerator` at two intensities | the style initialiser is deprecated and its replacement needs iOS 17.5 |
| D25 | The iOS camera preview is a `UIView` over the Slint window at the finder's rectangle | Slint cannot draw under a native layer; the finder is drawn around it |
| D26 | One typing mode: every key live, no autocorrect, keyboard shown and hidden with a button; the modifiers (without Shift) and the missing keys ride above the keyboard | found on the first device run: Compose could not erase on the computer or send a shortcut, and a field on screen took a row for nothing |
| D27 | Two-finger scroll and tap from raw touches (`unstable-winit-030`), beside the strip | Slint delivers one finger and turns two into pinch events; the feature is pinned with Slint |
| D28 | Up to ten custom buttons per computer, any shortcut | asked for; 0.1.0's two empty slots read as none |
| D29 | macOS: F-keys and navigation keys carry the Fn (and arrows the keypad) flag, as a real keyboard's do | the system matches its shortcuts with them: without, F11 never showed the desktop |
| D30 | The scroll strip's touch area reaches the screen edge | the strip is found by feel, not by looking |
| D31 | The hidden typing field keeps its cursor at the end | focused from code it started before the sentinel, and every key retyped the field |
| D32 | Android is NativeActivity (Slint's `backend-android-activity-06`), as baucord; Java only for what Rust cannot reach | baucord's proven setup; one small Activity |
| D33 | Android's scanner: CameraX + ML Kit (bundled) in a popup over the finder | asked for: the camera inside the app, like iOS |
| D34 | ~~No two-finger gestures on Android yet~~ — added (D45) | |
| D35 | Android Back: closes what is open, goes a page up, and on the first page sends the app home (never ends it) | android_main runs once per process |
| D36 | Android builds on Windows (`run.ps1`), APK on GitHub releases | asked for |
| D37 | Windows input: absolute pointer moves scaled by the monitor's DPI, not relative ones | relative moves get Windows' pointer acceleration on top of the phone's, and the feel would differ from the Mac's |
| D38 | Backspace on an empty typing field is caught before the field (`capture-key-pressed`) and sent as a key | iOS keeps repeating delete on a long press, but the field's reset put the cursor before the sentinel, so only the first one changed it; Android's empty field gets Backspace as key events |
| D39 | An echo of what was typed over the pad, read only, gone after 6 s or a touch | asked for: see what the computer got without looking up |
| D40 | The look follows the Nokia N9 (MeeGo Harmattan) in its inverted theme: true black, one highlight colour (first magenta; since D47 the person's choice, a dark violet by default), Open Sans (Apache-2.0, bundled), coloured title bars, bottom toolbars with Back and a menu, sheets, query dialogs, group headers | asked for: the first UI read as generic; the N9's rules give one consistent, quieter language. Nokia Pure is not free to ship; Open Sans is close in spirit |
| D41 | A computer added by a scan is kept only once it welcomes the phone; leaving the remote before that removes it | an expired or wrong code left a dead row in the list |
| D42 | On its side the remote is full screen: no title bar or toolbar; the pad with its click buttons under it takes about 85 % of the width; on the right two slim columns: the page tabs as icons with Settings and Back under them, and the page's keys (two-line labels) over the keyboard button. Input paused shows on the pad | the N9's Full Screen pattern for immersive views, and asked for: a phone laid flat is mostly touchpad. The scroll strip sits beside the columns, not on the phone's edge, in this orientation; two fingers still scroll |
| D44 | Settings → On the remote: Click buttons, Scroll strip, Keys and shortcuts, all on by default. Hidden, a tap still clicks, two fingers scroll and right-click; with the keys hidden only the keyboard button stays (a floating bubble over the pad upright, D49; under Back on its side). On both phones (D45) | asked for: people who know the gestures want the space back |
| D45 | Android's raw touches come from a vendored copy of `i-slint-backend-android-activity` 1.18.1 with one addition, a raw-touch listener (`vendor/…/VENDORED.md`), patched in with `[patch.crates-io]` | Slint's backend sends every finger to Slint's core, which turns two fingers into pinch and rotation only; a Java overlay would have had to take the whole pad from Slint. Cost: the copy is redone on each Slint upgrade, until Slint passes raw touches itself |
| D46 | Back and the page's actions go in the title bar, not in an N9 toolbar at the bottom; no action menu: Settings is a gear in the title bar, and removing a computer is holding its row in the list | asked for: phones have room at the top, and the bottom belongs to the pad. Departs from the N9 guidelines (toolbar at the bottom; long press never the only way) on purpose |
| D47 | The accent colour is the person's: six presets (violet, the default, then the N9's blue, teal, green, orange, magenta) and their own from a hue and a strength. Every colour gets its shades from `remote-core::accent`, darkened until white text reads on it (4.5:1) with a text tint that reads on black (7:1). The computer's window and the app icon keep the violet | asked for: the magenta was too bright, and people like their own colour. Automatic contrast means no choice can make the app unreadable |
| D49 | Upright with the keys hidden, the keyboard button floats over the pad as a round bubble in the accent colour: tap for the keyboard, drag to move it. It stays on the touch surface, clear of the scroll strip and the click buttons; it starts centre-right and its place is saved as fractions of that area, so it survives turning the phone and resizing. It hides while typing and on its side, where the column has the button | asked for: the title bar holds only Back, the name and Settings, and the keyboard stays in reach of the thumb |
| D50 | The keyboard never outlives its page or a turn: opening Settings puts the remote's keyboard away first, and it doesn't come back over Settings. After a turn the app assumes no keyboard until the keyboard reports a frame again; on Settings a turn ends the name's editing. While the name is being edited the page shows its end, so the field sits above the keyboard, and scrolling the page by hand ends the editing. Scrolling pages move up and down only. On iOS the safe area and status bar are read again once a turn has settled | found on the iPhone: Slint drops iOS's keyboard notice when the frame is converted mid-turn, so the landscape keyboard's frame went on reserving most of the upright screen; iOS 26 and later can hand out the old orientation's safe area during a turn, which put the status bar over the title bar and the pad on its side |
| D51 | On its side, a home-button iPhone (no insets at the sides) keeps room at the top for the status bar even when `UIKit` reports none: the height last measured upright, 20 pt by default. Phones with a notch or island keep `UIKit`'s numbers. The log line "safe area: …" shows both what the app used and what `UIKit` said | found on the user's iPhone SE: the status bar is drawn on its side (the app shows it everywhere) while `UIKit` reports no status bar and a top inset of 0, so the title bar and the pad sat under the clock and battery; asking again after the turn (D50) changed nothing |
| D48 | The computer's window draws its own slim title bar: frameless on Windows (with its shadow) and Linux, with our minimise, maximise and close; on macOS a transparent OS title bar over full-size content, keeping the traffic lights. Moving is Slint's `WindowMoveArea`, resizing Slint's own edges | asked for: the OS title bar cut the window in two. macOS keeps native controls because people expect them there |
| D43 | Controls follow the guidelines' Buttons page: rounded rectangles with corners about 30 % of their height (never pills), a gradient down the face, a bevel and a lip under the edge; button rows join segments with thin lines, round only the outer corners and fill the chosen one | the first pass was flat with small corners and read as blocky |

---

## 14. Milestones

| | content | testable result | state |
|---|---|---|---|
| M0 | workspace, `protocol`, trimmed `transport`, `pr-check` | builds everywhere | done |
| M1 | `server-core` with pairing and device store; desktop window with QR and list; pairing e2e tests | pair from a test client | done |
| M2 | iPhone remote + the macOS input backend: touchpad, strip, buttons, typing, keys strip | use a Mac from an iPhone | built; on-device check next (DEVICE-CHECKLIST.md) |
| M3 | Android, the Windows and Linux backends | all combinations | Android and Windows built; on-device check next. Linux input not started |
| M4 | start at login, Linux packaging | installable builds from CI | tray, macOS DMG, iOS TestFlight, Android APK done |
| 1.0 | checklist passed on devices | | |
