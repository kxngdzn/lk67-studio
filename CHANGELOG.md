# Changelog

## 0.2.1 - 2026-11-28

### New features

- **Picture lighting mode.** Map a PNG, JPEG, GIF, BMP or WebP image onto the 68 key footprints
  with Cover, Contain or Stretch fit and brightness control. The mapped result is uploaded to the
  keyboard as one flash-backed still picture; animated GIFs use their first frame.
- **Four-colour gradient fills.** Palette slots 1-4 act as stops for a left-to-right gradient
  across the custom key layout.
- **GitHub update checks and OTA updates.** The app checks the latest release at launch and from
  Settings, downloads the Windows executable with progress, verifies its SHA-256 digest, then
  replaces the running app and relaunches it.
- **`--check-updates`.** A one-shot release lookup for diagnosing updater connectivity without
  opening the UI.

### Bug fixes and cleanup

- Firmware effects with fixed colours now hide the palette controls they ignored.
- Picture uploads map the image to the physical LK67 LED slots, including the knob, and use the
  same still-image path as the board's flash-backed per-key layout.
- Removed animated GIF playback and keyframe animation tooling; the keyboard stores one still
  image, so those controls could not affect the hardware.
- Removed the Music response card and Smoothing control, which did not change the output.
- Removed the obsolete Driver protocol controls, HID discovery list and packet log.

## 0.2.0 - 2026-11-27

### New features

- **Direct knob rotation input.** The app now reads the knob's detents from the keyboard's HID
  consumer-control collection instead of relying on the low-level keyboard hook, which Windows
  never lets see them. Rotation drives Windows volume or the LED brightness, speed and effect
  cycling, and the volume step is cancelled in the LED modes.
- **`--knob-probe`.** A diagnostic mode that logs every consumer and vendor input report from the
  keyboard for five minutes to `knobprobe.log` in the config folder.
- **Firmware-accurate effect preview.** The 13 hardware effects now render from the yc500
  firmware's model: a 5 ms frame clock, the real 128-slot LED matrix, per-effect timing and
  brightness tables, and the seven-colour preset palette. Random effects (ripple, stars, snowfall,
  meteor) remain deterministic approximations because the firmware seeds are unreadable.

### Bug fixes

- The colour and rainbow waves now travel left to right for **Left to right** and right to left for
  **Right to left**; the two directions were swapped in the preview.
- The in-app keyboard now places the knob in the top-right corner above **Del**, matching the
  physical LK67 instead of the stock 65% End position.
- The preview addresses the same LED slots as the board (including the knob at slot 75) and uses
  the firmware's five brightness and speed levels.
- Brightness and speed move 25 points per detent, so a click always crosses a firmware level
  instead of being swallowed by rounding.
- Knob rotation for LED modes no longer leaves a Windows volume step behind.

### Internal

- Removed the hook-based knob-turn command path; `KnobTurn` handling now lives in the app's HID
  reader.
