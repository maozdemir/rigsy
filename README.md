# Halyard

An unofficial control app for HyperX keyboards, mice, headsets and microphones,
written in Rust from the USB layer to the interface.

![Painting keys on a simulated Alloy Origins](docs/screenshot.png)

Halyard is an independent project. It is not made, endorsed or supported by
HyperX or HP. HyperX and the product names are trademarks of their owners and
are used here only to say which hardware works.

> **Not yet tried on real hardware.** The packets follow public protocol notes,
> and the Pulsefire Dart encoders are checked against captured USB traffic, but
> so far everything has run against simulated devices only. macOS is untested.

## What it does

- **Lighting:** stack effects in layers, paint single keys, limit a layer to
  chosen keys.
- **Mouse:** DPI stages, polling rate, button assignments, macros, and saving
  to the mouse's own memory.
- **Headset:** battery, microphone mute, sidetone, auto-off, voice prompts.
- **Profiles:** one file for all devices, switched by hand or when an app starts.
- **Command line:** the same settings without a window.

What works depends on the model:

| Devices | Supported |
| --- | --- |
| Pulsefire Dart (wired and wireless) | Lighting, DPI, polling rate, buttons, macros, on-board memory |
| Pulsefire Haste, Surge, FPS Pro, Core, Raid | Lighting |
| Alloy Origins, Origins Core, Origins 60, Origins 65, Elite 2 | Lighting |
| Cloud III S Wireless | Battery, mute, sidetone, auto-off, voice prompts |
| Cloud Alpha Wireless | Battery, mute, sidetone, auto-off, voice prompts |
| Cloud III Wireless | Battery, mute, sidetone, auto-off |
| Cloud II Wireless, Cloud Flight S | Battery, sidetone, auto-off |
| Cloud Flight | Battery |
| QuadCast S, DuoCast, Pulsefire Mat RGB, Fury Ultra | Lighting |

`halyard models` prints the same list. Keyboard remapping and firmware updates
are unavailable.

## Sound engine on Windows

The Cloud III S Wireless headset can use the optional sound engine for
surround, EQ, bass and microphone clean-up. It needs NGENUITY installed with
its virtual audio driver. Keep NGENUITY closed while Halyard uses the engine.
Halyard starts the installed engine as needed. If the headset is disconnected,
Halyard waits for it to return. If NGENUITY is using the engine, close NGENUITY
and Halyard will try again. Playback can run while mic clean-up waits for the
headset microphone. No HP software, drivers or assets are included.

Missing sound settings use neutral defaults. Switching to a profile without
sound settings turns processing off. A refused setting is shown in the Sound
engine section while other processing continues.

For surround, set your games to use **NGENUITY - 8 Channel Spatial** in
Windows sound settings. For microphone clean-up, choose **NGENUITY - Microphone**
in your apps (it may appear as **NGENUITY - Microphone Mix**).

`halyard sound` checks engine availability. `halyard sound surround on` saves
the setting to your active profile. Keep the Halyard window or `halyard run`
open to apply sound processing.

## Headset equaliser on Windows

The Cloud III S Wireless stores its ten-band equaliser in the headset. It keeps
working after Halyard closes and adds to any EQ from the sound engine. In the
Headset tab, adjust the gains or choose **Flat**. Profiles without a headset
equaliser setting leave the stored gains alone.

Halyard briefly starts the installed NGENUITY hub after the gains settle. If
the hub is already in use, close NGENUITY and press **Retry**. The CLI applies
the active profile's headset EQ with `halyard sound equalizer <ten gains>` or
`halyard sound equalizer flat`. Enter gains from −8 to +8 dB in order from
32 Hz through 16 kHz. Use `--demo` to try it with a simulated headset.

## Try it without hardware

```bash
cargo run --release -p halyard-gui -- --demo
```

Demo profiles are kept apart from real ones.

## Install

### Windows

Download the `.msi` from the [latest release](https://github.com/maozdemir/halyard/releases/latest)
and open it. It adds Halyard to the Start menu and the `halyard` command to
PATH; a newer installer replaces the old version and keeps your profiles.

The installer isn't code-signed, so Windows SmartScreen may warn about an
unknown publisher.

Close NGENUITY before starting Halyard: two programs driving one device will
fight over it.

### From source

You need a current stable Rust toolchain.

```bash
cargo install --path crates/halyard-gui && cargo install --path crates/halyard-cli
```

### Linux

The window needs OpenGL and, on X11, `libxkbcommon-x11` (package
`libxkbcommon-x11-0` on Debian and Ubuntu).

Linux reserves USB devices for root by default. Run this once, then unplug your
devices and plug them back in:

```bash
halyard udev-rules | sudo tee /etc/udev/rules.d/70-halyard.rules && sudo udevadm control --reload
```

## Command line

```bash
halyard list
```

```bash
halyard light --help
```

```bash
halyard run --follow-apps
```

`run` keeps the active profile applied without a window, for example as a login
service. Add `--demo` to any command to use simulated devices.

## Where settings live

Profiles are TOML files in the folder shown at the bottom of the Profiles page.
A device that a profile doesn't mention is left alone. Changes to a mouse last
until it loses power unless you save them under **On-board memory**.

## Code

| Crate | Contents |
| --- | --- |
| `halyard-core` | Protocols, effects, profiles, device threads, simulator |
| `halyard-cli` | The `halyard` command |
| `halyard-gui` | The window, drawn with egui |

[docs/PROTOCOLS.md](docs/PROTOCOLS.md) describes the USB messages and where the
knowledge came from. Run the tests with:

```bash
cargo test --workspace
```

## Releases

Every push to `main` that changes more than documentation is tested, built and
published as a GitHub release with a Windows installer. Commit messages since
the last release set the version:

| Commit message | Version |
| --- | --- |
| `feat: …` | 0.1.0 → 0.2.0 |
| `feat!: …`, or a `BREAKING CHANGE:` line | 1.2.0 → 2.0.0 (0.1.0 → 0.2.0 before 1.0) |
| anything else | 0.1.0 → 0.1.1 |

To jump ahead, raise `version` in `Cargo.toml`. Pull requests and `ci/…`
branches build the installer without releasing it.

## Licence

MIT, see [LICENSE](LICENSE). The bundled Barlow fonts are under the SIL Open
Font License, see `crates/halyard-gui/assets/fonts/OFL.txt`.
