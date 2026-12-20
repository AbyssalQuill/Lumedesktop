# lume-control-center

The control center: Wi-Fi, Bluetooth, mobile hotspot and airplane mode
tiles, volume and brightness sliders, the audio output and display pickers,
and list pages for Wi-Fi networks (with joining) and paired Bluetooth
devices. Ported from the original's native panel
(`control_center_window.cpp`, 372 × 380 DIPs); see D44.

| File | What |
|---|---|
| `control_center.rs` | state, input (pointer, keys, wheel), the open spring, held values |
| `draw.rs` | the panel in the original's coordinates, and the password sheet |
| `tests.rs` | behavior on the headless host |

Entry points: `ControlCenter::new`, `toggle` with an `Anchor` (the dock
item and work area), `close`, `event`. Everything it reads or changes goes
through `lume_platform::System`; the Windows backend reads only while the
panel is open.

![control center](../../../docs/images/control-center.png)
