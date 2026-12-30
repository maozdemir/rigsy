# Rigsy

Unofficial control app for HyperX and Logitech devices, written in Rust from
the USB layer to the interface.

Rigsy was called Halyard up to 0.3.0.

![Painting keys on a simulated Alloy Origins](docs/screenshot.png)

Rigsy is an independent project. It is not made, endorsed or supported by
HyperX, HP or Logitech. The brands and product names are trademarks of their owners and
are used here only to say which hardware works.

> Cloud III S Wireless has been tested on real hardware. The Pulsefire Dart
> encoders are checked against captured USB traffic. On the G502 X LIGHTSPEED,
> battery and live DPI are tested through its receiver; the cable is not. macOS is
> untested.

## What it does

- **Lighting:** stack effects in layers, paint single keys, limit a layer to
  chosen keys.
- **Mouse:** DPI stages, polling rate, button assignments, macros, and saving
  to the mouse's own memory.
- **Headset:** battery, microphone mute, sidetone, auto-off, voice prompts,
  equaliser.
- **Profiles:** one file for all devices, switched by hand or when an app starts.
- **Command line:** the same settings without a window.

What works depends on the model:

| Devices | Supported |
| --- | --- |
| G502 X LIGHTSPEED (receiver and cable) | Battery, live DPI and polling rate. Receiver reads tested on real hardware. |
| Other HID++ mice on the LIGHTSPEED receiver | Name and battery. Not tested on real hardware. |
| Pulsefire Dart (wired and wireless) | Lighting, DPI, polling rate, buttons, macros, on-board memory |
| Pulsefire Haste, Surge, FPS Pro, Core, Raid | Lighting |
| Alloy Origins, Origins Core, Origins 60, Origins 65, Elite 2 | Lighting |
| Cloud III S Wireless | Battery, mute, sidetone, auto-off, voice prompts, 10-band equaliser |
| Cloud Alpha Wireless | Battery, mute, sidetone, auto-off, voice prompts |
| Cloud III Wireless (05B7, 0C9D) | Battery, colour, mute, sidetone and level, auto-off |
| Cloud III Wireless (0FCC) | Battery, colour, mute, sidetone on/off, auto-off. Not tested on real hardware |
| Cloud III | Colour, sidetone on/off. Not tested on real hardware |
| Cloud Stinger 3 Wireless (PC, Xbox, PlayStation) | Battery, colour, link, mute status, sidetone, auto-off. Not tested on real hardware |
| Cloud Alpha 2 Wireless | Firmware, colour, battery, link, audio status, auto-off. Not tested on real hardware |
| Cloud Flight 2, CloudX Flight 2 | Firmware, colour, battery, link, mute and sidetone status, auto-off. Not tested on real hardware |
| SoloCast 2 | Firmware, colour, filter status. Filters can be changed when the full audio reply is safe to write back. Not tested on real hardware |
| SoloCast 2 Pro | Firmware, colour, mute, levels and monitoring status. Not tested on real hardware |
| FlipCast | Firmware, colour, monitor balance status. Not tested on real hardware |
| QuadCast 2 S | Mute, polar pattern, monitor balance and a centre control. Not tested on real hardware |
| Cloud II Wireless, Cloud Flight S | Battery, sidetone, auto-off |
| Cloud Flight | Battery |
| QuadCast S, DuoCast, Pulsefire Mat RGB, Fury Ultra | Lighting |

`rigsy models` prints the same list. Keyboard remapping and firmware updates
are unavailable.

Device pictures are optional and off by default. Rigsy reads them from your
own NGENUITY installation, keeps them in memory, and ships and saves no device
pictures. They may stop working after an NGENUITY update.

## Sound engine on Windows

The Cloud III S Wireless headset can use the optional sound engine for
surround, EQ, bass and microphone clean-up. It needs NGENUITY installed with
its virtual audio driver. Keep NGENUITY closed while Rigsy uses the engine.
Rigsy starts the installed engine as needed. If the headset is disconnected,
Rigsy waits for it to return. If NGENUITY is using the engine, close NGENUITY
and Rigsy will try again. Playback can run while mic clean-up waits for the
headset microphone. No HP software, drivers or assets are included.

Missing sound settings use neutral defaults. Switching to a profile without
sound settings turns processing off. A refused setting is shown in the Sound
engine section while other processing continues.

Windows switches its default output to **NGENUITY - 8 Channel Spatial** while
the engine runs. Rigsy switches it back afterwards. Set apps with their own
output choice to use it too.

With mic clean-up on, Windows switches its default microphone to
**NGENUITY - Microphone** while the engine runs. Rigsy switches it back
afterwards. Select it in apps with their own microphone choice. It may appear
as **NGENUITY - Microphone Mix**.

If Rigsy was ended abruptly and you lose sound or microphone input, open
Rigsy again or select the headset in Windows sound settings.

`rigsy sound` checks engine availability. `rigsy sound surround on` saves
the setting to your active profile. Keep the Rigsy window or `rigsy run`
open to apply sound processing.

The headset's own equaliser is separate: Rigsy sends it over USB, without
NGENUITY. If both equalisers are on, they add up.

## Try it without hardware

```bash
cargo run --release -p rigsy-gui -- --demo
```

Demo profiles are kept apart from real ones.

## Install

### Windows

Download the `.msi` from the [latest release](https://github.com/maozdemir/rigsy/releases/latest)
and open it. It adds Rigsy to the Start menu and the `rigsy` command to
PATH; a newer installer replaces the old version and keeps your profiles.

The installer isn't code-signed, so Windows SmartScreen may warn about an
unknown publisher.

Close NGENUITY before starting Rigsy: two programs driving one device will
fight over it.

#### Startup and the tray

The installer ticks **Launch at startup** by default. Start Rigsy once after
installation to apply the setting to your Windows account. For silent installs,
pass `LAUNCHATSTARTUP=yes` or `LAUNCHATSTARTUP=no` to make an explicit choice.
The property counts on a first install only. An update keeps your choice, and
turns startup on if you have never set it.

The first time you press X, Rigsy asks whether to keep running in the tray or
quit. To reopen the window, click the Rigsy tray icon. To exit, choose **Quit**
from its menu. Change either setting under **General** on the **Profiles** page.

### From source

You need a current stable Rust toolchain.

```bash
cargo install --path crates/rigsy-gui && cargo install --path crates/rigsy-cli
```

### Linux

The window needs OpenGL and, on X11, `libxkbcommon-x11` (package
`libxkbcommon-x11-0` on Debian and Ubuntu).

If you're upgrading, remove the old `/etc/udev/rules.d/70-halyard.rules` file.

Linux reserves USB devices for root by default. Run this once, then unplug your
devices and plug them back in:

```bash
rigsy udev-rules | sudo tee /etc/udev/rules.d/70-rigsy.rules && sudo udevadm control --reload
```

## Updates

Rigsy checks the [latest release endpoint](https://api.github.com/repos/maozdemir/rigsy/releases/latest)
on GitHub a few seconds after starting and every 24 hours while Rigsy is
running, including in the tray. When Rigsy is in the tray, an available update
appears in the tray icon tooltip. The check sends the running Rigsy version in
the user agent. In **Profiles**, turn off **Check for updates** to stop automatic checks, or use
**Check now** to check by hand. Demo mode skips update checks.

On Windows, Rigsy downloads and installs an update only after you click
**Update**. Windows asks for permission to install it. The installer is unsigned.
The download sends the same version text in its user agent as the check.
Updating closes Rigsy and opens it again after a successful install. If you
started Rigsy with `--config`, open it again with the same option. If you refuse
the Windows prompt, Rigsy stays closed and you can still open the old version.
The SHA-256 check confirms that the download matches the file on GitHub.
It cannot confirm who made the installer.

## Command line

```bash
rigsy list
```

```bash
rigsy light --help
```

```bash
rigsy run --follow-apps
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
| `rigsy-core` | Protocols, effects, profiles, device threads, simulator |
| `rigsy-cli` | The `rigsy` command |
| `rigsy-gui` | The window, drawn with egui |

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
Font License, see `crates/rigsy-gui/assets/fonts/OFL.txt`.
