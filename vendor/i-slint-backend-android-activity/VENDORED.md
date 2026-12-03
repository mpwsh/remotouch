# Vendored: i-slint-backend-android-activity 1.18.1

Slint's Android backend, as published on crates.io, with one addition
for remotouch (SPEC.md D45): a listener that hears every finger of every
touch before Slint does. Slint's core turns two fingers into pinch and
rotation events only, so a two-finger pan or tap never reaches an app;
remotouch scrolls and right-clicks with them.

The root `Cargo.toml` puts this copy in place of the published one with
`[patch.crates-io]`; the workspace excludes `vendor/`.

Changed, each marked "remotouch addition":

- `rawtouch.rs`, new: `set_raw_touch_listener` and `RawTouchPhase`.
- `lib.rs`: `mod rawtouch;` and the two re-exports.
- `androidwindowadapter.rs`: one call to `rawtouch::report` at the top of
  the motion event branch of `process_inputs`.

Everything else is unchanged, under its own licences (`LICENSES/`;
remotouch uses Slint under the Royalty-free 2.0 licence).

On a Slint upgrade: copy the new version's crate from
`~/.cargo/registry/src/*/i-slint-backend-android-activity-<version>/`
here, drop `.cargo-ok`, `.cargo_vcs_info.json` and `Cargo.lock`, and make
the same three changes. If Slint by then passes raw touches itself, drop
this copy and the patch.
