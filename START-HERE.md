# Start here

remotouch: a Mac with an iPhone or an Android phone, paired by QR
code, with the touchpad, the scroll strip, typing and the keys strip.
`SPEC.md` is the design; this page gets it running.

## What this drop is

| Works | Not yet |
|---|---|
| The computer app (window, tray, pairing, phone list) on macOS, Windows and Linux | Clicks and keys on **Linux**: the app runs and pairs, but injects nothing (it logs one warning) |
| Input on **macOS** and **Windows** (pointer, clicks, drag, scroll, typing, shortcuts, media keys) | Two-finger scroll and tap on **Android** (the iPhone has them) |
| The **iPhone** and **Android** apps: scan or paste a code, touchpad, scroll strip, typing, keys strip, custom buttons, settings, landscape | Opening a code from the phone's own Camera app |
| English, Spanish (es-AR), Portuguese (pt-BR) | Start at login, a settings page on the computer |

Everything here builds and passes its tests on Linux, and the Mac and
iPhone code type-checks for both targets with clippy clean. **None of
it has run on Apple hardware yet**: that is what `DEVICE-CHECKLIST.md`
is for. Expect the first fixes in the parts only a device shows: the
camera preview's position, the keyboard's height, and the pointer's
feel.

## 1. Unpack

```sh
tar -xzmf remotouch.tar.gz
cd remotouch
rustup show                     # installs the pinned toolchain (1.95)
cargo +nightly fmt --all        # optional: the import grouping .rustfmt.toml asks for
```

The files were formatted with stable rustfmt, which ignores the
nightly-only options. CI checks with `nightly-2026-10-10`, so run the
second line once before the first commit.

## 2. The Mac

```sh
cargo run -p desktop
```

macOS asks for Accessibility access, and the window shows a banner:
**Allow remotouch to control this Mac**. Click **Open Settings** (or
the system prompt's button) and turn on the app you ran it from
(Terminal, iTerm, Ghostty…) under Privacy & Security → Accessibility.
Under `cargo run`, macOS gives the permission to the terminal, not to
remotouch. The banner goes away by itself within a couple of seconds.

The app keeps its data in `~/Library/Application Support/remotouch`
(`identity.key`, `devices.json`, `settings.json`). Logs go to the
terminal; `RUST_LOG=debug cargo run -p desktop` for more.

To try the packaged app instead, see `macos/README.md` §3.

## 2b. Windows

```powershell
cargo run -p desktop
```

The first time, Windows Defender Firewall asks whether remotouch may
use the network: allow it on **Private networks**, or phones cannot
reach it. No other permission is needed. Windows does not let any app
send input into a window running as administrator (Task Manager, an
admin terminal) unless that app runs as administrator too; the log
says so when it happens.

## 3. The iPhone

Once:

```sh
brew install xcodegen
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
```

Then:

```sh
ios/run.sh             # the simulator
ios/run.sh --device    # your iPhone over USB
```

`ios/README.md` has the signing steps for the phone (a free Apple ID
works) and the TestFlight setup. The first build takes several
minutes.

**Pairing in the simulator** (it has no camera): on the Mac, click
**Pair a phone**, then **Copy link**. In the simulator, tap **Add
computer**, then **Paste link**.

On the phone, allow **Local Network** when iOS asks. Without it the
phone cannot reach the computer.

## 3b. Android (on Windows)

`android/README.md` §1 sets up Android Studio, the NDK, `cargo-ndk`
and the environment once. Then:

```powershell
cd android
.\run.ps1            # the emulator
.\run.ps1 -Device    # your phone over USB (USB debugging on)
```

The Android app has not run on a device yet: `DEVICE-CHECKLIST.md`
§10 lists what is new there.

## 4. Then

Walk through `DEVICE-CHECKLIST.md` and note what differs. The quickest
loop for a fix on the phone is `ios/run.sh --device --no-log` after an
edit; the computer app restarts with `cargo run -p desktop`.

## The repository

```
crates/protocol     wire messages, key codes, the pairing link
crates/transport    QUIC (quinn-proto, sans-IO), identities, pinning
crates/inject       input injection per OS, held-key bookkeeping
crates/server-core  the computer's server: pairing, devices, input
crates/desktop      the computer app (bin `remotouch`)
crates/remote-core  the phone's logic: gestures, typing, session
crates/remote-ui    the phone's screens, behind a Host trait
crates/ios          the iPhone host (bin `remotouch`)
crates/android      the Android host (`libremotouch_android.so`)
crates/i18n         the three catalogs
crates/ui-kit       the shared Slint theme and widgets
ios/  android/      Xcode project, Gradle project
macos/              Mac packaging
.github/workflows   PR check, desktop, iOS and Android releases
```
