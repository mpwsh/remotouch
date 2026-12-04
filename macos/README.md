# remotouch for macOS: the app, its disk image and zip

On a Mac the computer app ships as **`remotouch.app`**: one universal
bundle (Apple silicon and Intel) in a disk image,
`remotouch-v<version>-macos.dmg`, which opens to the app and an
Applications shortcut to drag it onto, and the same app in
`remotouch-v<version>-macos.zip` for those who'd rather unzip it. Both
are signed and notarized, with the ticket stapled to the app.

| File | What | Used by |
|---|---|---|
| `Info.plist` | the bundle's Info.plist; `package.sh` writes the version in | — |
| `Resources/*.lproj` | the Local Network prompt in each language | — |
| `package.sh` | binaries → `remotouch.app` → the `.zip` and the `.dmg`; signs and notarizes | `release.yml`, job `macos-app` |

Settings and the computer's identity live in
`~/Library/Application Support/remotouch` (`devices.json`,
`identity.key`), never inside the bundle.

## 1. Accessibility

remotouch moves the pointer and types by posting events, which macOS
allows only to apps the user has added under System Settings → Privacy
& Security → **Accessibility**. The app shows a banner with a button
that opens that page until it is allowed.

macOS ties the permission to the app's signature:

- **Developer ID–signed** (a release with the secrets below): allowed
  once, kept across updates.
- **Signed ad hoc** (no secrets, or a local build): each new build is a
  new app to macOS. After an update, remove remotouch from the list
  with **–** and add it again.
- **`cargo run` from a terminal**: the permission belongs to the
  terminal app (Terminal, iTerm, Ghostty…), not to remotouch.

## 2. Signing and notarizing (needs the paid Developer Program)

Without these secrets the workflow still builds the app and the disk
image, signed **ad hoc**: users then open System Settings → Privacy &
Security → **Open Anyway** the first time. With them, both are signed
with your Developer ID and, on a release, **notarized**.

1. A **Developer ID Application** certificate (only the Account Holder
   can make one): Xcode → Settings → Accounts → your team → Manage
   Certificates → **+** → *Developer ID Application*.
2. Export it with its key: Keychain Access → login → My Certificates →
   *Developer ID Application: …* → right-click → Export → `.p12`, with
   a password.
3. Two repository secrets:
   ```sh
   R=<owner>/remotouch
   base64 < developer-id.p12 | tr -d '\n' | gh secret set MACOS_DEVELOPER_ID_P12_BASE64 -R $R
   gh secret set MACOS_DEVELOPER_ID_PASSWORD -R $R    # prompts: the .p12's password
   ```

Notarizing uses the App Store Connect API key of the iPhone's
TestFlight setup (`ASC_API_KEY_P8_BASE64`, `ASC_API_KEY_ID`,
`ASC_API_ISSUER_ID`; ios/README.md §4).

## 3. Building it on your Mac

```sh
MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --locked --profile deploy \
  --target aarch64-apple-darwin -p desktop

VERSION="$(awk -F'"' '/^version = "/ { print $2; exit }' Cargo.toml)"
bash macos/package.sh "$VERSION" target/aarch64-apple-darwin/deploy/remotouch - dist
open "dist/remotouch-v$VERSION-macos.dmg"
```

`-` in place of the Intel binary makes an Apple-silicon-only app,
enough to try it; releases are always universal.
