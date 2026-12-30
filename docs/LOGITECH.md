# Logitech in Rigsy

This groundwork targets the G502 X LIGHTSPEED (`046D:C098` by cable) and its
LIGHTSPEED receiver (`046D:C547`). The libratbag G502 X Wireless entry lists
`C098` and wireless identity `409F`, with a one-based onboard profile index.
`C547` is the receiver's USB identity. Its USB product ID identifies the
endpoint, while the HID++ target index identifies a peripheral behind it.
The protocol reference is libratbag's `hidpp20.h`, `hidpp20.c`,
`hidpp-generic.h`, `driver-hidpp20.c` and G502 `.device` entries.

## HID++ 2.0 on the wire

- A short report starts with `10` and is 7 bytes. A long report starts with
  `11` and is 20 bytes. Both have a four-byte header and zero-padded parameters.
- After the report ID come the device index, feature index, and a byte packing
  the function in the high nibble and the software ID in the low nibble.
  Use a non-zero software ID (the session defaults to `8`). Events use zero.
- Root is always index `0`. Function `1` pings for the major and minor
  protocol version and echoes a cookie. Function `0` takes a big-endian
  16-bit feature ID and returns the device's index, flags and feature version.
  A zero index for a non-root ID means the feature is absent. Discover the
  Feature Set (`0001`) this way, then read its count and entries by index.
  The count excludes Root, so read indices `0` through count inclusive.
- A normal reply echoes device index, feature index, function and software ID.
  An error uses `FF` (HID++ 2.0) or `8F` (older/register error) in the feature
  byte and shifts the echoed feature and address one byte to the right, then
  gives an error code. `FF:08` and `8F:07` mean busy. A matching `8F:01` on
  ping identifies HID++ 1.0. A long request may get a short error reply.
- Keep one outstanding request per endpoint. Ignore unrelated reports and
  bound each wait. Retry matching busy replies with a short delay. Most
  functions have no sequence number, so late replies to identical headers
  can be ambiguous after a timeout. A write that times out needs a fresh read
  before any repeat. The ping cookie helps reject a stale ping reply.
- On a direct endpoint, start with `FF` as in libratbag and check whether the
  wired `00` address applies. A raw receiver uses slot indices for peripherals
  and reserves `FF` for the receiver itself. The reference can rely on Linux
  to route some per-device paths. Confirm raw routing separately on Windows.
  A silent, absent or sleeping slot is unavailable. Leave it alone and read
  again after the user wakes it. Refresh feature indices after loss of contact.

## Features to look for

| Feature ID | Use and evidence |
| --- | --- |
| `0005` | Device name by length and byte offset. The reference names the feature. Confirm the chunk replies and encoding. |
| `1004`, `1000`, `1001` | Unified percentage, level and charge/power status, older current/next percentage and status, or voltage and flags. The reference describes the older two. Confirm unified support and status fields. Voltage stays in mV. |
| `2201` | Adjustable DPI. The reference reads sensor count, choices and live/default DPI, and sets the live value. Lists can include discrete values and stepped ranges. |
| `8060` | Adjustable report interval in milliseconds, with a supported-interval bitmask and live get/set. The reference also stores a profile's rate via `8100`. |
| `8100` | Onboard profiles and their stored DPI stages, interval and button bindings. The reference's G502 X Wireless entry specifies the index offset. |
| `1B04`, `1B00` | The reference covers special controls/remapping and older reprogrammable keys. Check which controls and remap modes this mouse exposes. Stored gaming bindings can live in `8100`. |
| `1300`, `8070`, `8071` | Status LED control, colour effects and RGB effects in the reference. Its LED-slot quirk applies to the X PLUS. Check indicator support on the LIGHTSPEED model before offering lighting controls. |

The table lists candidates. Record the IDs, versions and flags the actual
mouse returns in each mode. Confirm the battery feature, DPI limits and step,
supported intervals, profile mode and writable controls. Check whether the
mouse exposes extended DPI (`2202`) or report rate (`8061`). The reference
only describes the basic adjustable variants. Extra IDs stay visible in the
probe and need their own layouts before use.

## Writes and G HUB

Treat live DPI and report interval as candidates for reversible changes. First
read the current and supported values. Change one value on explicit request,
read it back and restore the saved value during validation. Confirm what each
mode does across sleep, profile switches, unplug and power cycles. Leave
onboard profile mode and memory alone. Sector writes can overwrite saved
bindings and profiles. Pairing, resets, firmware and lighting writes stay out.

An open G HUB may hold the collection or share it. If it shares access, it
can also apply its active profile after Rigsy changes a value. Check both
cases on the test PC. Rigsy should default to reads and show permission or
busy errors plainly. If settings drift, show the value read back and stop
writing. Require explicit control before any live change. Leave G HUB and
its services alone and avoid periodic writes or a contest over settings.

## Integration design

- `catalog.rs` currently defines Kingston and HP IDs (lines 8–9). `MODELS`
  and `by_usb` (67, 276) map each USB ID to a static model. Add Logitech
  VID `046D` and describe cable and receiver endpoints separately. `Iface`
  and its rules (14–25) can carry vendor usage pages `FF00` and `FF43` after
  checking their report descriptors. `Model::has_pointer_settings` (58)
  assumes Dart, and `has_lights` (53) uses a static LED layout. Expose separate
  capabilities for battery, live DPI, rate, bindings, lighting and onboard
  storage, informed by the target's feature set and supported layouts.
- `manager.rs` reports unknown devices from the `hyperx` name match in
  `scan_usb` (695), and `Unrecognised` (487) describes a HyperX device. Use
  known vendor/product identities. `speaks` and `pick` (636, 654) look for
  one command report and pick paths per model. `scan_usb` (679) and `add`
  (605) tie one HID path to one device worker. Keep one owner of each open
  receiver transport and enumerate logical devices by endpoint and slot.
  Prefer a verified peripheral identity for profile keys across cable and
  wireless. Invalidate slot caches on replacement or disconnect.
- `Worker::serve`, `act`, `pointer_reports`, `configure`, `resend`, `light`
  and `listen` (211, 276, 306, 336, 366, 379, 397) use Dart, headset or
  HyperX lighting paths and group pointer writes with onboard handling.
  Route operations through the chosen protocol and the specific capability.
- `transport.rs` has a vendor-neutral `Transport` (18). `Hid::send` (37)
  can switch Windows output to feature reports, and also handles priming.
  Select the HID++ collection by descriptor and confirm the input/output
  report sizes, then use an explicit HID++ output path. Route replies and
  events centrally so two slots cannot drain each other's input.

## Validation order

1. Record candidate interfaces, usage pages, report IDs and padding in cable mode.
2. Use the read-only `logitech_probe` example on the first responsive target.
   It prints each request before sending, tries both cable addresses or
   receiver slots 1–6, and prints the feature list, name, battery, DPI and rate.
   A failed exchange ends the probe of that device. Absent features are reported.
3. Repeat on the receiver with the mouse awake, asleep and awake again. Check
   slot identity and routing with more than one paired peripheral if available.
4. Compare reads and access with G HUB open and closed on the hardware PC.
   Capture useful replies as new test fixtures.
5. During live write validation, test one reversible DPI change and one rate
   change with read-back and restoration, then integrate discovery and reads.
   Add live controls only after their matching hardware checks pass.
