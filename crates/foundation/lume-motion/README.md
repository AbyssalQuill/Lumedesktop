# lume-motion

Animation primitives shared by every feature.

- `Spring`: damped spring solved in closed form, frame-rate independent,
  retargetable without losing velocity. Presets `MAGNIFY`, `SLIDE` and `GAP`
  are the original shell's constants (`dock_window.cpp:731-742`), including
  their settle thresholds.
- `Tween` + `Curve`: fixed-duration transitions (cubic bezier).
- `smoothstep`, `ease_out_cubic`: the original's timed easings.
- `Motion::Reduced` snaps everything (Windows "show animations" off).

Time is passed in, so tests are deterministic.
