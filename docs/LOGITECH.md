# Logitech in Rigsy

Windows receiver reads were tested with a G502 X LIGHTSPEED and the main G HUB
program closed. The receiver is USB `046D:C547`, interface `MI_02`. Short
reports (`10`) on `Col01` got no ping reply on any slot. Long reports (`11`)
on `Col02` worked on slot 1, which reported HID++ 4.2. Rigsy sends on the long
collection and reads both handles, since a short reply can arrive on the
short collection. The cable USB ID is `046D:C098`. Cable and all writes are
unverified on real hardware. Both paths use the profile key
`g502-x-lightspeed`. The MIT libratbag G502 X Wireless entry lists wireless
identity `409F`.

## Observed features

```text
00:0000 01:0001 02:0003 03:0005 04:1d4b 05:0020 06:1004 07:2201
08:2121 09:8100 0a:8110 0b:8060 0c:1500 0d:1802 0e:1803 0f:1806
10:1811 11:1805 12:1830 13:1875 14:1861 15:1890 16:18a1 17:1801
18:1e00 19:1e22 1a:1eb0 1b:18b1 1c:18c0
```

| Feature | Reading or use |
| --- | --- |
| `0005` | G502 X LIGHTSPEED |
| `1004` | 62%, level 4, status 0, external power 0 |
| `2201` | One sensor. 1200 DPI live, 1600 default. 100–25600 in steps of 50. |
| `8060` | 2 ms live. Mask 139 offers 1, 2, 4 and 8 ms. |
| `8100` | Mode read is function 2, first payload byte. 1 means on-board, 2 means host, per libratbag. The hardware capture omitted this read. |

The LIGHTSPEED model exposes no lighting feature. Other HID++ mice on the
same receiver show their reported name and supported battery status. Rigsy
labels them “Not tested on real hardware”.

## Request order on the receiver

All requests below use report `11` and a software ID reserved for the
process from `2–7` or `9–15`. The reply must echo that ID. Feature/function
pairs use feature IDs for readability. The actual command contains the
confirmed index. Omitted payload bytes are zero.

1. Ping slot 1 with cookie 1.
2. Root lookup `0001`, verify the documented bootstrap index `01`, then read
   count with `0001/0` and feature IDs with `0001/1` at indices `00–1c`.
3. Root lookup `0005`, name length, name chunks at offsets 0 and 16.
4. Root lookup `1004`, battery status.
5. Root lookup `2201`, sensor count, sensor 0 DPI choices.
6. Root lookup `8060`, supported interval mask.
7. Read sensor 0 DPI, read the interval, Root lookup `8100`, read mode.
8. Ping slots 2, 3, 4, 5 and 6 in order. If the active profile sets values,
   apply them after this discovery pass.

Changing DPI on an awake mouse sends `2201/1` (DPI choices),
`2201/3` (sensor 0 followed by the new big-endian DPI), then `2201/2`
(sensor 0 read-back). Rate changes similarly use `8060/0`, `8060/2`,
`8060/1`. A live write is sent once, including when a busy reply arrives.
The read-back is shown after a refusal or a conflicting change. When the
read-back differs from the requested value, Rigsy reads `8100/2` to check
whether the mouse's own memory is in charge. A later matching read clears
the notice.

One worker owns the receiver and keeps one outstanding request across all
slots. After a timeout, it drops replies until a ping echoes the new cookie.
A Root lookup that disagrees with the Feature Set clears the cached lookups
and restarts discovery. Rigsy reads live settings every 15 seconds and
battery about once a minute. It retries a recently ready slot every 1.5
seconds and considers it asleep after three consecutive failures.
Unavailable slots are checked every 30 seconds and on connection
notifications. A disconnect notification or the sleep threshold permits
one profile reapplication after the slot recovers.

Root, name, feature listing, battery, DPI, interval and mode reads share a
command allow-list with the two live setters. Rigsy leaves on-board memory
and mode, pairing, reset and firmware alone. The mouse page shows a note if
the process scan finds `lghub.exe` or `lghub_agent.exe`.

The read-only probe is available as an example. Its feature listing uses
`0001` and includes Root at index 0. The protocol reference is libratbag's
`hidpp20.h`, `hidpp20.c`, `hidpp-generic.h`, `driver-hidpp20.c` and the G502
`.device` entries.

## Live changes tested on a G502 X LIGHTSPEED

Through receiver `C547`, with the mouse in onboard mode (`8100` function 2
returned 1) and G HUB closed:

- `2201` set DPI: 1200 to 1250 was accepted, read back, and set back to 1200.
- `8060` set interval: 2 ms to 1 ms was not taken. The mouse kept 2 ms.

So DPI can be changed live in onboard mode, and the polling rate cannot. Rigsy
shows the polling rate as read-only there and does not switch modes. Whether a
live DPI survives switching the mouse off has not been tested.
