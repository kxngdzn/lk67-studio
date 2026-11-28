# LK67 Studio

A Windows control surface for the **GamaKay LK67 65% keyboard**: per-key RGB, remapping, macros and
music- or screen-reactive lighting. Rust + `eframe`/`egui`; no vendor software, SDK or driver needed.

## Quick start

```bash
cargo run --release
```

Windows 10/11, Rust 1.85+ (edition 2024).

1. Start the app. It matches the keyboard by VID/PID (`0x3151:0x4015`), and dry-run is on by
   default, so nothing is written until you clear **Dry-run** in the top bar.
2. **Remap & keymap** → select a key and assign a key, combo, media key, macro, RGB command or
   profile action.
3. **Lighting** → pick one of the 13 hardware effects, or Custom / Picture / Music / Screen.
   Changes are written as soon as the control settles.

Settings save automatically to `%APPDATA%\LK67 Studio\config.json` (debounced, atomic write).

## Features

- **Profiles** — four independent profiles with their own keymaps, macros and lighting. Switch from
  the top bar, with `Ctrl+Alt+1..4`, or from the Driver page.
- **Remap** — 65% canvas with live LED colours; assign keys, combos, media keys, macros, RGB/profile
  actions, FN or Disabled, on both the normal and FN layers. Software remapping runs through
  `WH_KEYBOARD_LL` + `SendInput`, so it works in any Windows app without flashing firmware.
- **Knob** — the press is a normal remappable key (Play/Pause by default); rotation can send volume
  to Windows or drive LED brightness, animation speed and effect cycling. Its detents are HID
  consumer-control reports, which the app reads directly; LED modes cancel the OS volume step.
- **Macros** — record live or build steps (down, up, tap, combo, delay), set repeats or
  hold-to-repeat, bind to a key and preview playback on a cancellable thread.
- **RGB** — 13 hardware effects with a 14-slot palette, brightness, speed and direction; custom
  per-key painting, four-colour gradient fills and presets; picture effects for PNG, JPEG, GIF, BMP
  and WebP (animated GIFs use their first frame); music-reactive (WASAPI loopback or mic, FFT) and
  screen-follow (GDI) modes. Effects preview in the app even in dry-run.
- **Key tester** — press counters, hold times, heatmap and a per-key log, fed by the hook and the
  app's own input.
- **Updates** — checks the latest GitHub release on launch (and on demand in Settings), downloads
  the Windows executable, verifies its SHA-256 digest, then replaces the running app and relaunches.

## Architecture

```
src/
├── main.rs                 eframe entry point and diagnostic modes
├── app.rs                  shell: tick loop, events, save, hotkeys
├── update.rs               GitHub release check, verified download, in-place update
├── model/                  keycodes, layout, actions, macros, lighting, pictures, profiles, store
├── driver/
│   ├── mod.rs              KeyboardDriver trait, device matching, dry-run
│   └── lk67.rs             yc500 report IDs, packet builders, checksums
├── rgb/
│   ├── effects.rs          software renderer for all effects
│   ├── music.rs            WASAPI capture, FFT, beat detection
│   └── screen.rs           GDI capture and downsampling
├── input/
│   ├── inject.rs           SendInput helpers
│   ├── macro_player.rs     macro playback thread
│   └── hook.rs             keyboard hook, FN layer, hotkeys, remap dispatch
└── ui/                     theme, widgets, keymap canvas and one file per page
```

### Firmware protocol (ROYUAN yc500)

| Item | Value |
| --- | --- |
| Report ID | `0` (64 data bytes, 65-byte feature report) |
| Opcode | data byte 0 |
| Checksum | `0xFF - sum(data[0..at])`; `at = 7` normally, `8` for LEDPARAM |
| Lighting | GET `0x87`, SET `0x07` |
| Keymap read | GET `0x89`, 8 pages of 64 bytes |
| Keymap write | single slot `0x13` base / `0x15` FN, profile in byte 1, slot in byte 2, value in bytes 8–11 |
| Per-key colours | USERPIC `0x0C`, 7 pages of 56 bytes, shown by LEDPARAM mode 13 |
| Music stream | `0x0D`, 42 band heights (0–6) at ~50 Hz, LEDPARAM mode 20/22 |
| Screen colour | `0x0E`, one RGB colour for the board, LEDPARAM mode 21 |
| Profile select | `0x05` |

Verified on hardware: LEDPARAM readback after a static write, an Esc→A keymap write with readback
and restore, a paced USERPIC upload, and live `0x0D` band frames. The board drops the bulk keymap
command, so the app writes one slot at a time and waits ~550 ms for the control endpoint to settle.
`KEY_SLOTS` comes from the factory keymap (`slot = column * 6 + row`); the knob press is slot 75.

The knob press arrives as mute (`0xAD`) on this firmware although the layout models it as Play/Pause
(`0xB3`); both map to the Knob key.

### HID collections on Windows

A keyboard exposes several HID collections. Windows denies output writes on OS-claimed ones, and the
LK67's control collection (vendor interface 2, `0xFFFF/0002`) has a 65-byte feature report but no
output report, so packets are sent with `HID SetFeature`. The app picks a writable vendor
collection automatically. Dry-run builds the same packets without sending them.

## Limitations

- **Tray icon** — closing the window hides it to the tray; quit from the tray menu.
- **Onboard keymaps are simple-action only.** Keys, media keys, FN and swallow can be stored on the
  board; macros, combos and app commands stay in software.
- **One remap path at a time.** While software remapping is on (the default), onboard keymap writes
  and firmware profile switching are skipped so a key is never remapped twice. Turn it off to use
  Driver → Write keymap. Driver → Clear onboard remaps restores stock entries.
- **Lighting edits apply immediately** (about 120 ms after the control settles), including on
  profile switches.
- **Live modes use the firmware's host-fed lighting**: music in modes 20/22 from `0x0D`, screen
  follow in mode 21 from `0x0E`. The board's rendering is simpler than the in-app preview.
- **Per-key pictures are flash-backed** and uploaded on demand from a worker thread; streaming them
  would stall the control endpoint. A **Picture** effect maps one still image, so an animated GIF is
  reduced to its first frame.
- Software remapping, macros and reactive effects need the app running.
- Screen follow captures the primary monitor with GDI; music needs a render device or microphone.
- **OTA updates replace the executable in place.** The app must live in a writable folder, so a copy
  under `Program Files` cannot update itself; move the portable exe to a user-writable folder first.
  Install errors are written to `update.log` beside the config file.

## Troubleshooting

- `HID write failed ... 0x00000005` (access denied) or `0x00000001` — the app could not open the
  writable control collection. Reconnect the keyboard and try **Driver → Rescan / reconnect**.
- `lk67-studio.exe --probe` prints the collection and interface the app opens.
- `lk67-studio.exe --check-updates` prints the current version, latest release and update asset
  without opening the UI (use a console build to see the output).
- If an update downloads but the restart does not install it, check
  `%APPDATA%\LK67 Studio\update.log` and confirm the app folder is writable.
- No device found — rescan and confirm the cable and VID/PID (`0x3151:0x4015`).

## Releases

The updater reads the latest non-prerelease GitHub release and expects a `v<version>` tag plus an
asset named `lk67-studio-v<version>-windows-x64.exe`. GitHub must report a SHA-256 digest for the
asset; an update without one is refused. The app compares numeric versions, so `v0.10.0` is newer
than `v0.9.0`.

## Code signing policy

Windows release executables are built from source by GitHub Actions and prepared for free code signing by [SignPath Foundation](https://signpath.org/). See the [code signing policy](CODE_SIGNING.md) for the signed-artifact scope, signing roles, privacy statement, system changes and uninstall instructions. Releases published before signing is enabled remain unsigned.

## License

LK67 Studio is released under the [MIT License](LICENSE).

## Development

```bash
cargo test     # model, layout, storage, effects, macros
cargo check
cargo build --release
```
