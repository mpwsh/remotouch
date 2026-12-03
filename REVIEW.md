# remotouch review, December 2026

A staff-engineer review of the whole repository, with the fixes applied
in the same change. Line references are to the reviewed snapshot: the
uploaded tree plus `remotouch-typing-echo.patch` (§ Scope).

## 1. Summary

The core is sound and should stay as it is: the sans-IO server and
transport, the pairing scheme, the controller with its pure,
well-tested parts (gesture, scroll, live typing, echo), and the
platform seams. Clippy (pedantic) and every test were clean before
the review. What needed work was the interface: a generic dark
dashboard look that the owner called "vibecoded", plus a handful of
waste and correctness issues around it.

Five things done first:

1. **A new interface after the Nokia N9** (SPEC.md D40), on both apps.
   - Black, one highlight colour (now the person's choice, violet by
     default), Open Sans bundled, coloured title
     bars, bottom toolbars with Back and a menu, sheets, query dialogs,
     group headers, list rows with drill arrows.
   - New ui-kit: `ViewHeader`, `ToolBar`, `ToolIcon`, `ListItem`,
     `GroupHeader`, `Switch`, `Slider`, `TextField`, `Sheet`,
     `QueryDialog`, `ActionMenu`, `MenuItem`, `Notice`, `InfoBanner`,
     `Spinner`.
   - Controls match the guidelines' Buttons page (D43): rounded
     rectangles lit from above, joined button rows.
   - The landscape remote is full screen (D42): pad and clicks fill
     about 85 % of the width; tabs and keys are two slim columns.
2. **P1-1** The modifier model was rebuilt on every touch event and
   every 16 ms tick. Now only when a level changes.
3. **P1-2** A computer scanned from a code that failed stayed in the
   list. Now kept only once it welcomes the phone (D41).
4. **P2-1** A full computer paired a phone and then refused it: the
   code was spent and the phone listed. Now refused first, with a test.
5. **P2-2, P2-3** Hiding the computer's window left the pairing code
   valid and a timer running. Both stop now.

How to read: P0 is a bug users hit today that loses data or locks
them out, or a hazard to every install; P1 is hot-path waste, a large
simplification or a likely bug; P2 is worth doing; P3 is polish.
Effort: S an afternoon, M a few days, L a week or more. Every item
says whether it was fixed here. No backlog file exists, so no item
repeats one. No statement in SPEC.md was found wrong beyond the drift
in §5.

## 2. P0 — fix first

None found.

## 3. P1 — high value

**P1-1 The modifier keys were rebuilt on every touch event (fixed).**

- `after_input()` runs after every pad, strip and button event
  (`crates/remote-ui/src/app.rs:377` `on_pad_move` → `:676`), and the
  16 ms tick calls `show_modifiers()` too.
- `show_modifiers()` (`app.rs:747`) built three `SharedString`s, a
  `Vec`, a `VecModel` and a `ModelRc` each time and replaced the
  model, so Slint re-evaluated the strip's repeater.
- While a finger moves that is 60–120 events a second plus 60 ticks:
  up to about 180 model rebuilds a second, estimated from the code.

*Fix:* keep the levels on screen in `App::mods_shown`; compare first,
build only on a change; clear the cache when the computer's OS (and so
the labels) changes. Effort S. Compatibility: none.

**P1-2 A failed scan left a dead computer in the list (fixed).**

- `use_link()` calls `saved.remember(&link)` (`app.rs:571`), which
  saves to disk at once, before the computer has answered.
- An expired code, a wrong network or a refused pairing leaves a row
  "Not used yet" that can never connect.

*Fix:* `App::unconfirmed` holds a computer first added by this scan;
`Welcome` clears it; leaving the remote before that removes it
(`leave_remote`). A computer already known is never removed this way.
Effort S. Compatibility: none. SPEC.md D41.

## 4. P2 — worth doing

### Correctness

| Id | Finding | Where | Fix | Effort |
|---|---|---|---|---|
| P2-1 | A full computer spent the code, stored the phone and sent `Paired`, then refused it as Full: the window listed a phone that never got in (fixed) | `crates/server-core/src/server.rs:278-279`, `:301` | Refuse Full in `on_hello` before the code is checked; e2e test `a_full_computer_refuses_a_new_phone_without_pairing_it` | S |
| P2-2 | Closing the window to the tray left the pairing panel open and its code valid, with the 1 s countdown running (fixed) | `crates/desktop/src/app.rs:136` | `App::hidden()` closes pairing (`CancelOffer`) | S |
| P2-3 | Three error messages named no way out: `phone-full`, `pc-start-failed`, `phone-not-a-code` (fixed) | `crates/i18n/locales/en.ftl:76, :53, :81` and both translations | Each says what to do next | S |

### Efficiency

| Id | Finding | Where | Fix | Effort |
|---|---|---|---|---|
| P2-4 | The phone name field saved `settings.json` on every keystroke (`edited` → `read_settings` → `save`), and `read_settings` never reads the name (fixed) | `crates/remote-ui/slint/sheets.slint:129`, `app.rs:984` | The name is read and sent when Settings closes, as before; the per-key hook is gone | S |
| P2-5 | The "last used" minute timer ran forever, also with the window hidden in the tray (fixed) | `crates/desktop/src/app.rs:365` | Stops on hide, restarts with a refresh on Open | S |
| P2-6 | The keyboard layout is polled every 10 s while a phone is connected (open) | `crates/desktop/src/app.rs:33, :359` | Listen for the OS's change notification (`kTISNotifySelectedKeyboardInputSourceChanged` on macOS); keep the poll on Windows | M |

### Simplification

| Id | Finding | Where | Fix | Effort |
|---|---|---|---|---|
| P2-7 | Hard-coded colours outside the theme (`#FFB54759`, `#16191FE6`, `#0D0F13B8`, `#0F1216`, `#4ADE801A`, `#FF8A8033`) would drift from it (fixed) | `remote.slint:139, :165, :204, :249`, `desktop main.slint:79`, `widgets.slint:29` | Every colour is a `Theme` token now (the QR's white aside) | S |
| P2-8 | std widgets (`LineEdit`, `ListView`, `ScrollView`) mixed Fluent's look into a custom one (fixed) | `sheets.slint:126`, `desktop main.slint` | Own `TextField`, `Flickable` lists; no std widget left | S |

## 5. P3 — polish

| Id | Finding | Fix | Where |
|---|---|---|---|
| P3-1 | The tray's pause label uses `i18n::translate(label, None)` where the rest uses `t!` (open) | Use `t!` | `crates/desktop/src/app.rs:247` |
| P3-2 | `save()` clones every device to serialise them (open) | Serialise a `File<'a> { devices: &'a [PairedDevice] }` | `crates/server-core/src/store.rs:178` |
| P3-3 | The sheets closed on a tap on the dimmed area, losing a half-made custom button (fixed) | Sheets close only with Cancel; dialogs only with a button | `sheets.slint:21` |
| P3-4 | A trash icon on every computer row: noise for a rare action (fixed) | Hold the row, or ⋮ → Remove computer on the remote | `computers.slint:68` |
| P3-5 | Icon tiles behind list icons and empty-state icons: decoration without meaning (fixed) | Plain icons; empty states are words and one button | `computers.slint:37`, `desktop main.slint` |
| P3-6 | The app icon was a glowing amber dot (fixed) | Flat white touchpad on the highlight colour; the tray icon white only | `assets/icons/` |

Documents that no longer matched the code (all fixed):

| Document | Says | Code does |
|---|---|---|
| START-HERE.md:28, SPEC.md:69, android/README.md:29 | toolchain 1.95 | `rust-toolchain.toml` pins 1.96 |
| SPEC.md:349 | "Pair a computer" on the first screen; a pause/disconnect control in the remote's header | "Add computer"; no such control |
| SPEC.md §8 | the header holds the permission banner | it was a separate banner under the header |

## 6. Cost audit: work per touch on the phone, wakes while idle

The phone's hot path is a moving finger; the computer's idle state is
the window hidden in the tray. Estimated from the code (not measured):

| Site | Trigger | Before | After |
|---|---|---|---|
| `show_modifiers` model rebuild (phone) | each pad/strip event, each 16 ms tick while touching | up to ~180/s | 0 unless a modifier changes |
| `settings.json` write (phone) | each key typed in Phone name | 1 per key | 1 when Settings closes |
| Minute timer (computer) | always | 1 wake/min, model rebuild | 0 while hidden |
| Pairing countdown (computer) | while the panel is open | 1 wake/s, also hidden | stops on hide |
| Layout poll (computer) | while a phone is connected | 0.1 wake/s | unchanged (P2-6) |
| Permission poll (computer, macOS) | while Accessibility is missing | 0.5 wake/s | unchanged (stops when granted) |
| Spinner (phone) | while connecting | n/a | redraws only while shown (`if busy`) |

Measure on a device with Instruments' Time Profiler (iOS) or
`adb shell dumpsys gfxinfo` (Android) while dragging on the pad, and
Activity Monitor's "Idle Wake Ups" for the Mac app in the tray.

## 7. Dead code removed

| Item | Where | Evidence | Action |
|---|---|---|---|
| `Segmented` | `crates/ui-kit/slint/widgets.slint:171` | no use in any `.slint` | removed |
| `Toast`, `Card`, `IconBtn`, `Range`, `Toggle` | `widgets.slint` | replaced by `InfoBanner`, plain lists, `ToolIcon`, `Slider`, `Switch` | removed |
| `close`, `phone-disconnect`, `phone-paused` | `crates/i18n/locales/*.ftl` | no `t!`, `translate` or `Tr.` use | removed in all three |
| `Tr.pc-tray-open`, `Tr.pc-tray-quit` | `crates/desktop/slint/tr.slint` | set from Rust on the tray, never read from `Tr` | removed from `tr.slint` (the messages stay) |
| `Tr.done`, `Tr.close` (phone) | `crates/remote-ui/slint/tr.slint` | unused by the phone's screens | removed |

## 8. Looks over-engineered, but stays

| Item | Why it stays |
|---|---|
| Hand-placed pad and keys strip in `RemotePage` (no layout) | The strip holds the hidden typing field: one element in portrait and landscape keeps the keyboard's focus through a rotation or a typing toggle; a layout per orientation would recreate it |
| The sentinel field, `capture-key-pressed` and `to-end()` | Each fixed a device-found bug (D26, D31, D38) |
| `thread_local` `APP` with `with_app` | Slint callbacks cannot borrow the app; one owner on the UI thread is the simplest correct shape |
| Unbounded channels between UI and network threads | Fed at user-input rate and drained every loop; a bound would add a blocking path on the UI thread |
| Theme tokens for every size (`header`, `toolbar`, `row`, `control`) with `desktop` and `landscape` switches | One set of widgets serves a phone upright, on its side, and a desktop window |

## 9. Scope and method

- Snapshot: the uploaded `remotouch.tar.gz` (toolchain 1.96) plus
  `remotouch-typing-echo.patch`, which it did not have yet; about
  15k lines of Rust, Slint, Java and scripts, 22k with documents.
- Read: README, START-HERE, SPEC (all decisions), CHANGELOG,
  DEVICE-CHECKLIST; every `.slint` file; the desktop and phone app
  layers; the server; the stores; the CI workflows. The transport and
  the platform injectors were read at the seams only (limits, threads,
  timers).
- Lens: the owner's skills (rust-best-practices, slint, better-ui,
  better-writing, ui-copy, better-interface) and the Nokia N9 UX
  guidelines. Behaviour changes allowed for the interface; none for
  the protocol. Compatibility: no wire or storage format changed.
- Compiled: `cargo clippy --all-targets` (pedantic) for Linux, macOS,
  iOS, Android and Windows targets, all clean; tests for every crate,
  all passing (the new e2e test fails without its fix).
- Rendered: every phone screen upright and on its side, every desktop
  state, in English, Spanish and Portuguese, with `slint-viewer`.
- Not run: the apps on devices. The look, Open Sans on device, the
  camera corners (now 12 px on both hosts) and names in other scripts
  (V-8) are in DEVICE-CHECKLIST.md §12.
- The review ran in one pass, area by area, by one reviewer; no
  separate verifier was used.
