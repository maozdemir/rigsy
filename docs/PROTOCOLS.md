# Protocols

The USB HID messages Halyard sends and reads. Numbers are hexadecimal unless
marked otherwise. "Report" offsets include the report ID at byte 0; "message"
offsets start after it.

## Sources

Halyard's code is its own. The facts below came from:

- [hyperx_pulsefire_dart_reverse_engineering](https://github.com/santeri3700/hyperx_pulsefire_dart_reverse_engineering)
  (CC0): Pulsefire Dart messages and USB captures. Tests compare Halyard's
  output with those captures.
- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB) (GPL-2.0): USB IDs,
  lighting packet layouts and LED order. No code was copied.
- [HyperHeadset](https://github.com/LennardKittner/HyperHeadset) (MIT):
  headset commands and replies.

Only the Dart encoders have been compared with real traffic. The lighting and
headset messages are tested against these descriptions, not against devices.

## Lighting

Colours are live: the device shows them until the next frame.

A *cell* is four bytes, `81 RR GG BB`.

| Devices | Transfer | Layout |
| --- | --- | --- |
| Origins, Origins 60/65, Elite 2, mat, Fury | 65-byte feature reports | `00 04 F2 …` first (byte 9 holds the packet count on boards that want it), then 16 cells per report |
| Origins Core | output reports | `00 A2 seq 00 len`, then up to 60 bytes of a 380-byte plane buffer |
| Haste | 65-byte feature reports | `00 04 F2` with byte 8 = `02`, then one cell with byte 8 = `02` |
| Surge | 264-byte feature report | `07 14 00 A0`; red at 08, green at 28, blue at 48 (32 each); logo at 6C |
| FPS Pro, Core, Raid | 264-byte feature report | `07 0A`, two RGB triples, byte 8 = `A0` |
| QuadCast S, DuoCast | 65-byte feature reports | two cells, then `00 04 F2` with byte 9 = `01` |

The Origins Core buffer is planar. Each block of 48 (decimal) bytes holds 12
LEDs as 16 bytes of green, 16 of red and 16 of blue; each plane is two runs of
six values with two bytes of padding.

## Pulsefire Dart

64-byte messages: command, two arguments, payload length, payload.

| Message | Meaning |
| --- | --- |
| `D0 00 00 01 rate` | Polling rate |
| `D1 00 00 01 pct` | Low battery warning |
| `D2 led mode 08 rgb rgb brightness speed` | Lighting. LED 00 logo, 10 wheel, 20 both |
| `D3 00 00 01 stage` | Select DPI stage |
| `D3 01 00 01 mask` | Which stages are on |
| `D3 02 stage 02 lo hi` | DPI in units of 50 (decimal) |
| `D3 03 stage 03 rgb` | Stage colour |
| `D4 button kind 02 code bit` | Button. Kind 0 off, 1 click, 2 key, 3 media, 4 macro, 7 DPI |
| `D5 button 00 05 count 00 repeat` | Macro summary. Repeat 0 once, 2 toggle, 3 while held |
| `D6 button hh hh events…` | Macro data, six events per message |
| `DE FF` | Save everything to the mouse |
| `50`, `50 03`, `51`, `46` | Queries; `50 03` reads the DPI stages back, `51` the battery |

### Macro data header

The two `hh` bytes are one big-endian number: `(index of first event << 6) |
events in this message`. The published notes leave these bytes unexplained; this
reading reproduces every message in the 64-event (decimal) capture.

Each event is a snapshot of what is held down, followed by a delay in units of
2 ms. Keyboard events take ten bytes and mouse events five.

## Headsets

Windows gives every HID collection its own path, and a report sent to the wrong
one is refused. Halyard reads the report descriptors and opens the collection
that declares the command report (the first byte of each request below).

The Cloud III S answers with `0C … cmd value` and announces changes made on the
headset with `0D 00 00 00 kind value`.

| Family | Request | Settings (decimal) |
| --- | --- | --- |
| Cloud II Wireless, Flight S | an input-report read, then `06 00 02 00 9A 00 00 68 4A 8E 0A 00 00 00 BB cmd value` | 24 auto-off, 25 sidetone |
| Cloud III Wireless | `66 cmd value` | 1 sidetone, 2 auto-off, 3 mute, 5 sidetone volume |
| Cloud III S Wireless | `0C 02 03 q 00 cmd value`; `q` is 1 to ask, 0 to set | 1 mute, 11 voice prompts, 13 sidetone, 74 auto-off (seconds, two bytes, high first) |
| Cloud Alpha Wireless | `21 BB cmd value` | 16 sidetone, 17 sidetone volume, 18 auto-off, 19 voice prompts, 21 mute |
| Cloud Flight | `21 FF 05` | none; replies with cell voltage, which Halyard converts to a percentage |

## Windows sound engine

These interface facts come from observing the locally installed NGENUITY
audio engine for interoperability. The engine opens loopback ZMTP sockets for
requests and notifications. It echoes the three-byte greeting `77 01 24`.
Synchronous requests and replies each carry one FlatBuffers message with a
tagged payload. Start, playback mode and device assignment can take up to
15 seconds. Other requests normally have a two-second deadline.
Published messages start with the topic `0D 01 00`.

The engine starts in microphone-only mode. Halyard enables playback and
assigns the Windows friendly names of the physical headset output and, when
needed, its microphone. Windows and individual apps control which virtual
endpoints receive their audio.

Halyard sends the active profile's complete effective settings at startup,
including neutral defaults for omitted fields. It refreshes endpoint names
while running, waits for a missing headset, and resumes microphone processing
when capture returns. A rejected setting is reported separately from a
transport failure. A transport failure allows up to three retries with backoff,
and a healthy minute restores the retry budget.

Halyard checks periodically for another owner and waits for that owner to
release the engine. It also keeps its own process alive briefly after settings
return to neutral so a slider crossing zero can reuse the connection.

## Cloud III S Wireless headset equaliser

On Windows, a changed `headset.equalizer` value starts a short Communication
Hub session. Halyard checks for an existing hub or listener, starts the
installed hub with `server` in a private kill-on-close job, and connects only
to its child's loopback REQ listener on 6890–6898. The headset's USB worker
closes its HID handle to release any pending read. It reopens the handle
after the session and asks for fresh readings.

After the `77 01 24` greeting, Halyard requests `DeviceList` and checks each
base ID with `DeviceInformation`. It matches the connected headset's USB
vendor and PID against the reported vendor and either product field. It sends
one `OnboardEQConfiguration` to the matching 03F0:06BE or 03F0:02CC headset
and checks `ErrMessage`. Each band
contains the frequency and gain with filter type `NotSupported`. The four
optional selectors are omitted. Missing profile values leave the headset
alone. The tests use independent wire fixtures and a fake loopback peer.
