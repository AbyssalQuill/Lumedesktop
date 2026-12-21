# lume-performance

The performance widget, 性能 (D63), ported from `core/performance`,
`platform/windows/performance` and `apps/shell/performance_session.cpp`.
A panel widget (`lume_widget::panel`) with the shared widget file
`performance-preferences.json`; its style and colour are in
`performance-preferences.json.look`.

| Style | What it shows |
|---|---|
| 样式一 | CPU, GPU, memory and the network as four meters in two columns |
| 样式二 | three ring gauges open at the bottom, the rates below |
| 样式三 | three nested rings and the readings in a column (square) |

The readings come from `Host::performance`, which the Windows backend
answers from a thread of its own, sampling once a second while asked
(`lume-platform-windows/src/performance.rs`); the math is
`lume_platform::performance`.

![Performance, bottom row](../../../docs/images/panel-widgets.png)
