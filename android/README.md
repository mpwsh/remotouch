# remotouch for Android: building it

The phone app for Android: the Rust remote and its Slint UI
(`crates/remote-ui`, the iPhone's too) in a NativeActivity.
`app/build.gradle.kts` runs `cargo ndk` on `crates/android` and packages
what it produces with a little Java (`app/src/main/java/dev/remotouch/`:
the Activity, and the QR scanner on CameraX and ML Kit). Written for a
Windows machine with Android Studio; adapted from baucord's.

## 1. Install (once)

1. **Android Studio** — <https://developer.android.com/studio>. In its
   SDK Manager (*More Actions → SDK Manager*):
   - *SDK Platforms*: **Android 16 (API 36)**.
   - *SDK Tools* (tick *Show Package Details*): **Build-Tools 36.x
     and 35.0.0** (AGP 8.13 insists on 35.0.0 and downloads it itself
     only if the SDK licences were accepted — `sdkmanager --licenses`,
     or just tick it), **NDK (Side by side) 29.x**, **Platform-Tools**,
     **Emulator**.
   - Note the **Android SDK Location** shown at the top of that page:
     it is what `ANDROID_HOME` must be. It is never the Studio install
     directory — `Using Android SDK: D:\android\jbr` in a Gradle
     error means the variable points at Studio's Java runtime.
   - *Virtual Device Manager*: create a device with a **Google APIs,
     x86_64, API 36** image (any phone profile). Its camera can be the
     PC's webcam (*Advanced settings → Back camera → Webcam0*) to try
     the scanner, or use **Paste link**.
2. **Rust targets** — from inside the repo, so they land on the pinned
   1.96 toolchain (`rust-toolchain.toml`), not on `stable`:
   ```powershell
   cd <repo>
   rustup target add aarch64-linux-android x86_64-linux-android
   cargo install cargo-ndk
   ```
3. **Environment variables** — *user* variables (Settings → System →
   About → Advanced system settings → Environment Variables), because
   Studio's Gradle daemon inherits those, not a PowerShell session:
   | variable | value |
   |---|---|
   | `ANDROID_HOME` | the SDK Manager's *Android SDK Location* (usually `C:\Users\<you>\AppData\Local\Android\Sdk`) |
   | `ANDROID_SDK_ROOT` | the same (older tools read this name) |
   | `ANDROID_NDK_HOME` | `%ANDROID_HOME%\ndk\<the 29.x folder>` |
   | `JAVA_HOME` | a **JDK 21** (e.g. Temurin: `winget install EclipseAdoptium.Temurin.21.JDK` → `C:\Program Files\Eclipse Adoptium\jdk-21…`). Not Studio's `jbr`: that is JDK 25 in 2026 builds, and Gradle 8.14 runs on 17–24 only — the symptom is `What went wrong: 25.0.3` while compiling the settings script |
   | `ANDROID_JAR` | `<sdk>\platforms\android-36\android.jar` — only needed when running `cargo ndk` by hand; the Gradle tasks set it themselves. (cargo-ndk's `ANDROID_PLATFORM=29` otherwise sends Slint's build script after a `platforms\android-29` nobody has: "No Android platforms found") |
   | `PATH` (append) | `%ANDROID_HOME%\platform-tools`; `%USERPROFILE%\.cargo\bin` (rustup adds this one) |

   Android Studio ignores `JAVA_HOME` and runs Gradle on its own JBR
   (25) unless told otherwise — before the first sync of `android/` in
   the IDE: *Settings → Build, Execution, Deployment → Build Tools →
   Gradle → Gradle JDK* → the Temurin 21. Same `25.0.3` failure
   otherwise, just inside the IDE.

   Open a **new** terminal and check:
   ```powershell
   cargo ndk --version      # 4.x
   adb version
   javac -version           # 21.x — Gradle 8.14 refuses 25 (see the table)
   dir $env:ANDROID_HOME\platforms   # android-36
   ```

## 2. Run it: `run.ps1`

`run.ps1` is `cargo run`: it builds the APK, starts the emulator if
none is running (and waits for Android to boot), installs, launches,
and tails `logcat` until Ctrl+C.

```powershell
cd android
.\run.ps1                   # emulator, debug build
.\run.ps1 -Avd "Pixel 10"   # a specific AVD (default: the running one, else the first)
.\run.ps1 -Device           # the USB phone instead (arm64, debug)
.\run.ps1 -Device -Release  # the signed release on the phone (§5)
.\run.ps1 -NoBuild          # just reinstall + relaunch
.\run.ps1 -ColdBoot         # full boot, skipping the AVD's quick-boot snapshot
```

`run.cmd` is the same for a plain Command Prompt (it bypasses the
PowerShell script policy for this one file).

The first build takes several minutes: Gradle and its plugin download,
Slint's Android backend compiles its Java helper (needs `JAVA_HOME` and
`ANDROID_HOME`), and `skia-bindings` downloads a prebuilt Skia from
GitHub. If it stops, paste the first `error:` with its `-->`.

If the emulator loads its snapshot and then sits at `adb: device
offline`, close it and run with `-ColdBoot` once.

**The emulator and the computer**: the emulator reaches the PC it runs
on at `10.0.2.2`, not at the PC's LAN address the QR code lists. Pair a
real phone, or run the computer app on another machine on the network.

## 3. Your phone

Settings → About phone → tap *Build number* seven times; then
Developer options → **USB debugging**. Plug it in, allow the computer,
then `.\run.ps1 -Device`.

The first time **Add computer** opens, Android asks for the camera.

## 4. Logs

- Live: what `run.ps1` shows, or `adb logcat -s remotouch`.
- The file: `files/remotouch.log` in the app's private folder; on a
  debug build `adb shell run-as dev.remotouch.app cat files/remotouch.log`.

## 5. Signed releases

`.github/workflows/android-release.yml` builds the APK and the app
bundle when a GitHub Release is **published** (arm64), signs both with
the release key and, once the PR checks have passed on the tagged
commit, attaches the APK to the release as
`remotouch-<tag>-android-arm64.apk` and sends the bundle to Google
Play's internal testing (§6). *Run workflow* with a
release tag rebuilds and re-attaches that release's APK; with anything
else it is a dry run whose unsigned APK and bundle are workflow
artifacts.

Once, make the release key (keep an offline backup: an installed app
only updates from an APK signed with the same key):

```powershell
keytool -genkeypair -v -keystore $env:USERPROFILE\remotouch-release.jks `
  -alias remotouch -keyalg RSA -keysize 4096 -validity 10000
```

Repository secrets (*Settings → Secrets and variables → Actions*):

| secret | value |
|---|---|
| `REMOTOUCH_KEYSTORE_BASE64` | `[Convert]::ToBase64String([IO.File]::ReadAllBytes("$env:USERPROFILE\remotouch-release.jks")) \| Set-Clipboard`, then paste (macOS: `base64 -i remotouch-release.jks \| tr -d '\n' \| gh secret set REMOTOUCH_KEYSTORE_BASE64`) |
| `REMOTOUCH_KEYSTORE_PASSWORD` | its password |
| `REMOTOUCH_KEY_PASSWORD` | the key's password (empty: the keystore's) |

The alias, `remotouch`, is in the workflow (`KEY_ALIAS`), not a secret:
GitHub would mask it in every file name.

To build signed releases locally (`.\run.ps1 -Device -Release`), put
the same key in `%USERPROFILE%\.gradle\gradle.properties`, never in
the repo:

```
REMOTOUCH_KEYSTORE=C:/Users/you/remotouch-release.jks
REMOTOUCH_KEYSTORE_PASSWORD=…
REMOTOUCH_KEY_ALIAS=remotouch
REMOTOUCH_KEY_PASSWORD=…
```

A debug APK and a release APK are signed with different keys: switching
between them on one phone needs `adb uninstall dev.remotouch.app` first,
which forgets the paired computers.

## 6. Google Play (internal testing)

The app is `dev.remotouch.app`. Play takes app bundles only, and the
first bundle of a new app from Play Console only; after that the
workflow's `play` job sends every release's bundle to the internal
testing track.

Once:

1. Set the release key's secrets (§5), then publish a release (or *Run
   workflow* with a release tag). With no `PLAY_SERVICE_ACCOUNT_JSON`
   yet, the `play` job only says so; download the signed
   `remotouch-<tag>-android.aab` from the run's artifacts.
2. Play Console → **Create app**: name, default language, *App*, *Free*,
   accept the declarations.
3. **Test and release → Testing → Internal testing → Create new
   release**. Play App Signing: keep *Google-generated key*. Our key
   then becomes the **upload key**: Play checks it and signs what it
   serves with its own. (So a phone with the GitHub APK and one with
   the Play build hold differently signed apps: switching between them
   means uninstalling, which forgets the paired computers.) Upload the
   `.aab`, save, review, **Start rollout to Internal testing**. Play
   lists any declarations it still wants on the app's dashboard.
4. **Testers**: add an email list, copy the opt-in link to the phones.
5. The service account (Google Cloud → IAM → Service accounts; one
   already used for another app does): Play Console → **Users and
   permissions → Invite new users** → its email → *App permissions* →
   this app → *Release apps to testing tracks*. In Google Cloud, the
   project needs the *Google Play Android Developer API* enabled; make
   a JSON key for the account (Keys → Add key → JSON) and set it:
   `gh secret set PLAY_SERVICE_ACCOUNT_JSON < key.json`, then delete
   the file.

From then on a published release reaches internal testing by itself.
`versionCode` is the workflow's run number, which only grows; a bundle
built elsewhere with a higher code would make CI's be refused.

## 7. Knobs

| property | default | meaning |
|---|---|---|
| `-PcargoTargets=` | `arm64-v8a,x86_64`; `arm64-v8a` for a release task | ABIs to build (both doubles the Rust build time) |
| `-PremotouchVersionCode=` | 1 (`run.ps1`: what the phone has) | the release workflow's run number |
| `-PremotouchVersionName=` | the workspace version | the release tag without its `v` |

## 8. What is here

```
app/build.gradle.kts          the APK: cargo-ndk, signing, CameraX + ML Kit, the launcher icon
app/src/main/AndroidManifest.xml
app/src/main/java/dev/remotouch/RemotouchActivity.java   NativeActivity + what Rust asks of Android
app/src/main/java/dev/remotouch/Scanner.java             the camera over the finder, reading QR codes
app/src/main/res/             theme, colours, the adaptive icon's background
run.ps1, run.cmd              build, install, launch, log
```

The launcher icon is `assets/icons/icon.png`, rendered into the
adaptive icon on every build. Generated, not committed:
`app/src/main/jniLibs/` (cargo-ndk's output), `build/`, `.gradle/`.
