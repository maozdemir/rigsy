# Protocols

The USB HID messages Rigsy sends and reads. Numbers are hexadecimal unless
marked otherwise. "Report" offsets include the report ID at byte 0; "message"
offsets start after it.

## Sources

Rigsy's code is its own. The facts below came from:

- [hyperx_pulsefire_dart_reverse_engineering](https://github.com/santeri3700/hyperx_pulsefire_dart_reverse_engineering)
  (CC0): Pulsefire Dart messages and USB captures. Tests compare Rigsy's
  output with those captures.
- [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB) (GPL-2.0): USB IDs,
  lighting packet layouts and LED order. No code was copied.
- [HyperHeadset](https://github.com/LennardKittner/HyperHeadset) (MIT):
  headset commands and replies.

The Dart encoders have been compared with real traffic. Cloud III S Wireless
has been tested on real hardware. Newer audio models are tested with simulated
devices and hand-built reports.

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
one is refused. Rigsy reads the report descriptors and opens the collection
that declares the command report (the first byte of each request below).

The Cloud III S answers with `0C … cmd value` and announces changes made on the
headset with `0D 00 00 00 kind value`.

Its equaliser takes one band per message: `band hi lo`, where bands 0 to 9 are
32 Hz to 16 kHz in octaves and `hi lo` is the gain in hundredths of a decibel,
signed; Rigsy stays within 8 dB either way, as NGENUITY does. The headset doesn't report its curve, so Rigsy
sends the whole curve when it takes over and again whenever the headset wakes.

| Family | Request | Settings (decimal) |
| --- | --- | --- |
| Cloud II Wireless, Flight S | an input-report read, then `06 00 02 00 9A 00 00 68 4A 8E 0A 00 00 00 BB cmd value` | 24 auto-off, 25 sidetone |
| Cloud III Wireless | `66 cmd value` | 1 sidetone, 2 auto-off, 3 mute, 5 sidetone volume |
| Cloud III S Wireless | `0C 02 03 q 00 cmd value`; `q` is 1 to ask, 0 to set | 1 mute, 11 voice prompts, 13 sidetone, 74 auto-off (seconds, two bytes, high first), 95 equaliser |
| Cloud Alpha Wireless | `21 BB cmd value` | 16 sidetone, 17 sidetone volume, 18 auto-off, 19 voice prompts, 21 mute |
| Cloud Flight | `21 FF 05` | none; replies with cell voltage, which Rigsy converts to a percentage |

### Cloud III Wireless

PID `0FCC` uses collection `FF13/0001`. The 62-byte output report starts with
`66`. Queries `82`, `84`, `85`, `86` and `8F` read link, sidetone,
auto-off, mute and colour, respectively. The answer repeats the command and
carries the value at byte 2. Colour 0 is black and colour 2 is black and red.
Colour `FF` means no answer, so Rigsy keeps asking. Battery requests `89`
and `8A` go out in that order. The percentage on `89` is interpreted from
byte 4 as on earlier units. Charging changes can arrive as notifications.
Only PIDs `05B7` and `0C9D` use `88` to read and `05` to set sidetone volume.

### Cloud Stinger 3 Wireless

PC `01C6`, Xbox `0DC5` and PlayStation `03C6` use `01C0/0001` and the
Cloud III S frame. Queries are `02` link (2 means connected), `06` battery
(byte 6), `04` mute, `16` sidetone, `4B` auto-off and `4D` colour.
Writes are `0D` for sidetone on/off and `4A` for auto-off. The timer is two
bytes, high first, and takes 0, 600, 1,200 or 1,800 seconds (decimal).

Report `0D` announces battery (1), mute (3), sidetone (5), microphone boom
(9) and link (`0C`, value 1 connected). Charging notification polarity is
unconfirmed. Mute has no write message. Sidetone level is omitted because
its range is unknown. Voice prompts, playback mute and equaliser messages
for Cloud III S are outside this model's command set.

### Cloud III wired

PIDs `03CC` and `089D` use `01C0/0001`. Send a 64-byte feature report,
wait 10 ms (decimal), then read feature report `20`. `20 04` asks for
colour and `20 06` asks whether sidetone is on. Both replies carry the
value at byte 2. `20 86 v` sets sidetone (0 off, 1 on). The sidetone level
reply is unconfirmed. Battery and mute have no messages in this family.

## Universal audio

64-byte output reports begin with a report ID and command. The answer uses
the next report ID and the same command. The high two command bits select a
child device. These messages address the device itself. `FF 01` acknowledges
a write.

| Model | Audio PID and collection | Separate light PID and collection |
| --- | --- | --- |
| Cloud Alpha 2 Wireless | `08BE FF13/FF00` | Shares the audio collection |
| Cloud Flight 2, CloudX Flight 2 | `0AC1`, `0CC1 FF90/FF00` | Shares the audio collection |
| SoloCast 2 | `0FBF FF90/FF00` | None |
| SoloCast 2 Pro | `02C8 FF90/FF00` | `01C8 FF00/0001` |
| FlipCast | `09C0 FF90/FF00` | `0BC0 FF00/0001` |

| Request | Reply |
| --- | --- |
| `10 01` | `11 01`. Firmware at `2B`, secondary firmware at `2F` if a secondary PID is present at `2D`, two bytes low first. Colour at `33`, feature masks at `38` to `3B`. The identifier at `02` to `1E` is skipped. |
| `52 01` | `53 01`. Byte 2 is 1 when connected. Wireless reads wait for link. |
| `50 02` | `51 02`. Percentage at 2, charging state at 3 (0 idle, 1 charging, 2 full, 3 error), temperature at 4-5, voltage at 6-7, low battery threshold at `0A`. |
| `54 02 01` | `55 02`. The profile 1 auto-off timer occupies bytes 2-4, seconds, low first. |
| `54 01 01 00 t0 t1 t2` | Set the profile 1 timer on the wireless headsets. Values are 0, 600, 1,200 or 1,800 seconds (decimal). |
| `60 02` | `61 02`. Feature bits at 2-3, audio values at 4-`10` and `1B`. |

Audio offsets in the next table are decimal.

| Audio field | Read | Write | Read offset |
| --- | --- | --- | --- |
| Microphone mute, level | 4, 5 | 2, 3 | Confirmed mute, inferred level |
| Polar pattern | 6 | 4 | Inferred |
| Filters (bit 0 high-pass, bit 1 low-pass) | 7 | 5 | Confirmed |
| Sidetone on, level | 8, 9 | 6, 7 | Confirmed on/off, inferred level |
| Balance on, level | 10, 11 | 8, 9 | Confirmed on/off, inferred level |
| Chat mix | 12 | 10 | Inferred |
| Playback unmuted, level | 13, 14 | 11, 12 | Confirmed mute state, inferred level |
| Playback and microphone equaliser indices | 15, 16 | 13, 14 | Inferred |
| Reverse mute light | 27 | 15 | Confirmed |

In the first feature byte, bits 0-7 mark microphone, polar pattern, filters,
sidetone, balance, chat mix, playback and microphone equaliser. Bits 0 and 1
of the second mark playback equaliser and reverse mute light.

`60 01` writes the entire audio block. Rigsy reads a fresh full 64-byte
answer first, checks it, changes one field, writes once, then reads again.
Preserved fields must have confirmed read offsets. Features declared absent
are sent as zero. An unverified write locks further writes for the session
and shows a warning. Rigsy also blocks a write if an earlier audio request
went unanswered and a late reply could be mistaken for a fresh one.

SoloCast 2 filters can be changed when the reply passes these checks. Mic
mute and sidetone on Alpha 2 and Flight 2 stay read-only because their
features also contain unconfirmed level bytes. Active balance on FlipCast
and SoloCast 2 Pro has the same issue. Other fields in the audio block are
shown where the model uses them, with inferred values displayed in their
reported units. Unknown level ranges also prevent offering level controls.

Notifications begin with `FB kind value`. Rigsy handles profile (`02`),
charging (`09`), link (`0A`), low battery (`0B`), microphone mute
(`0D`), boom (`0F`), mic level (`10`), battery level (`13`), balance
(`16`), chat mix (`17`), playback mute (`18`), playback level (`19`),
playback equaliser index (`1A`), sidetone level (`1D`) and polar pattern
(`25`). Sidetone notification `0E` triggers an audio read because its
polarity is uncertain.

## QuadCast 2 S audio

Both audio PIDs (`0D84`, `0FB4`) use `FF90/0001`. The separate light
collection `02B5 FF13/FF00` is unused. The 64-byte messages are:

| Get | Set | Meaning |
| --- | --- | --- |
| `77 85` | `77 05 v` | Polar pattern. 0 bidirectional, 1 cardioid, 2 omnidirectional, 3 stereo. |
| `77 86` | `77 06 v` | Microphone mute. 1 muted. |
| `77 8A` | `77 0A 03` | Monitor balance. 3 is the centre. The remaining write range is unconfirmed. |
| `77 8C` | | Balance status. |

Replies repeat the query and carry the value at byte 2. Notifications use the
setting command and the same value offset. Balance echoes within 50 ms
(decimal) of a write are ignored. Filters have unconfirmed bit meanings and
the two level controls have unconfirmed ranges.

### Excluded audio features

These newer models have no lighting controls in Rigsy. Live light framing
details and stored colour packing remain unconfirmed. Stored equalisers,
including SoloCast 2 presence boost, are outside this change. Key
reassignment is incomplete. Clutch Tachi uses a different transport.
QuadCast 2 and devices identified by USB ID alone stay outside this audio
support. Detection-only and update-mode interfaces are excluded from
opening, as are the separate light collections. Reset, pairing, calibration
and macro management messages are excluded from the universal builders.

## Windows sound engine

These interface facts come from observing the locally installed NGENUITY
audio engine for interoperability. The engine opens loopback ZMTP sockets for
requests and notifications. It echoes the three-byte greeting `77 01 24`.
Synchronous requests and replies each carry one FlatBuffers message with a
tagged payload. Start, playback mode and device assignment can take up to
15 seconds. Other requests normally have a two-second deadline.
Published messages start with the topic `0D 01 00`.

The engine starts in microphone-only mode. Rigsy enables playback and
assigns the Windows friendly names of the physical headset output and, when
needed, its microphone.

Windows switches its default output to **NGENUITY - 8 Channel Spatial** while
the engine runs. Rigsy switches it back afterwards. Set apps with their own
output choice to use it too.

With mic clean-up on, Windows switches its default microphone to
**NGENUITY - Microphone** while the engine runs. Rigsy switches it back
afterwards. Select it in apps with their own microphone choice.

Rigsy sends the active profile's complete effective settings at startup,
including neutral defaults for omitted fields. It refreshes endpoint names
while running, waits for a missing headset, and resumes microphone processing
when capture returns. A rejected setting is reported separately from a
transport failure. A transport failure allows up to three retries with backoff,
and a healthy minute restores the retry budget.

Rigsy checks periodically for another owner and waits for that owner to
release the engine. It also keeps its own process alive briefly after settings
return to neutral so a slider crossing zero can reuse the connection.
