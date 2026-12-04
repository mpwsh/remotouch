# remotouch for iPhone

The phone app: the Rust remote and its Slint UI in an Xcode project
with no Swift in it. The app is `crates/ios` (the host) around
`crates/remote-ui` (the screens); this folder is only what Xcode needs
to bundle, sign and install it. Adapted from baucord's `ios/`.

## 1. One-time setup (on the Mac)

| What | How | Why |
|---|---|---|
| Xcode 16 or later | App Store; open it once | the SDK, the simulator, signing |
| Command-line tools | `sudo xcode-select -s /Applications/Xcode.app` | so `xcodebuild` is Xcode's |
| Xcode's own iOS platform | `xcodebuild -downloadPlatform iOS` | Xcode builds for no iPhone until it is there; `run.sh` says so when it happens |
| XcodeGen | `brew install xcodegen` | writes `remotouch.xcodeproj` from `project.yml` |
| Rust | <https://rustup.rs> | |
| The iOS targets | `cd <repo> && rustup target add aarch64-apple-ios aarch64-apple-ios-sim` | `rust-toolchain.toml` pins the toolchain; run it inside the repo |

An Apple-silicon Mac is assumed. Any iPhone simulator on iOS 17 or
later runs the app.

## 2. Run it

```sh
ios/run.sh                # the simulator
ios/run.sh --device       # your iPhone (see §3)
ios/run.sh --help         # --release, --os 18.1, --sim "iPhone 16", --no-build, --no-log, --open
```

`run.sh` generates the project, builds (Xcode calls cargo through
`scripts/build_with_cargo.sh`), installs, launches and streams the log
until Ctrl+C. The first build downloads a prebuilt Skia and compiles
everything for iOS: several minutes. `ios/run.sh --open` opens the
project in Xcode instead.

If the shell says *permission denied*, run `bash ios/run.sh`.

**In the simulator** there is no camera. To pair, open the computer's
pairing panel, press **Copy link**, then in the simulator press
**Paste link** on the scan page (the simulator shares the Mac's
clipboard). The computer is reachable at its LAN address as usual.

## 3. Your iPhone

1. Xcode → Settings → Accounts → **+** → your Apple ID. Then Manage
   Certificates → **+** → *Apple Development*.
2. `ios/run.sh --device` takes the signing team from that certificate
   and writes it into `Config/Local.xcconfig`. A free Apple ID works:
   the app then stops opening after 7 days until you run this again.
3. If Xcode says the bundle id is taken, set
   `REMOTOUCH_BUNDLE_ID = dev.remotouch.<yourname>` in
   `Config/Local.xcconfig`.
4. Connect the iPhone by USB, unlock it, tap **Trust**. Open Xcode →
   Window → Devices and Simulators once with it connected; then turn
   on Settings → Privacy & Security → **Developer Mode** and restart.
5. `ios/run.sh --device`. With a free Apple ID the first launch is
   refused until you trust yourself: Settings → General → VPN & Device
   Management → your Apple ID → Trust. Run it again.

The first time the app reaches the network, iOS asks for **Local
Network** access. Allow it: without it the phone cannot reach the
computer, and the remote says it cannot find it.

`--device` builds Debug; `--device --release` is what users get, and
the one to judge the pointer's feel by.

## 4. TestFlight from GitHub Actions

`.github/workflows/ios-release.yml` builds a signed build when a release
is published, or by hand (Actions → ios-release → Run workflow), and
uploads it to TestFlight when the secrets below are set. Without them
it only proves the tag builds.

Once, in the Developer Program:

1. developer.apple.com → Identifiers → **+** → App ID with the bundle
   id `dev.remotouch.app` (or yours, then add a repository *variable*
   `IOS_BUNDLE_ID`).
2. App Store Connect → Apps → **+** → New App with that bundle id.
3. An *Apple Distribution* certificate, exported from Keychain Access
   (My Certificates, with its private key) as a `.p12` with a password.
   Certificates belong to the team, not the app: one another app of the
   team already uses is the one to take (a team may only have a few).
   None yet: Xcode → Settings → Accounts → Manage Certificates → **+**.
4. developer.apple.com → Profiles → **+** → *App Store Connect* → the
   app id → that certificate → download the `.mobileprovision`.
5. App Store Connect → Users and Access → Integrations → App Store
   Connect API → **+** (App Manager) → download the `.p8`; note its Key
   ID (its row in that list) and the Issuer ID (above the list).
6. Repository secrets (with the GitHub CLI, from the clone:
   `… | gh secret set NAME`, or paste in Settings → Secrets and
   variables → Actions):
   ```sh
   base64 < distribution.p12 | tr -d "\n" | pbcopy              # IOS_CERTIFICATE_P12_BASE64
                                                               # IOS_CERTIFICATE_PASSWORD
   base64 < remotouch_App_Store.mobileprovision | tr -d "\n" | pbcopy  # IOS_APPSTORE_PROFILE_BASE64
   base64 < AuthKey_XXXXXXXXXX.p8 | tr -d "\n" | pbcopy         # ASC_API_KEY_P8_BASE64
                                                               # ASC_API_KEY_ID, ASC_API_ISSUER_ID
   ```

The build number is the workflow's run number, so upload from CI only.

## 5. Logs

- Live: the stream `run.sh` shows, or Xcode's console.
- On the phone: **Files → On My iPhone → remotouch → remotouch.log**.

Normal in the simulator's log, and not errors: wgpu's `Missing
downlevel flags …` and Skia's `Compilation took longer than 1000 ms`
on a first launch.

## 6. What is here

```
project.yml                  XcodeGen: target, Info.plist keys, build phases
Config/Base.xcconfig         shared settings; includes Version.xcconfig and Local.xcconfig
Config/Local.xcconfig.example
scripts/build_with_cargo.sh  the cargo build phase (Xcode runs it)
scripts/render_icon.sh       ../assets/icons/icon.png → AppIcon
Resources/                   the icon, the launch colour, the permission prompts, the privacy manifest
run.sh                       generate, build, install, launch, log
```

Generated, not committed: `remotouch.xcodeproj/`, `Generated/`,
`Config/Version.xcconfig`, the rendered icon, `build/`. Cargo's output
for Xcode builds is `target/xcode/` at the repo root.
