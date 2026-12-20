# lume-calendar-widget

The calendar widget, ported from the original's `core/calendar` and
`platform/windows/calendar` (the to-do parts excepted).

| File | What it is | Original |
|---|---|---|
| `theme.rs` | The eight themes, their order in the file, limits | `calendar_types.h`, `calendar_settings.h` |
| `prefs.rs` | `calendar-preferences.json`, versions 1–6 | `calendar_preferences_codec.cpp`, `calendar_settings.cpp` |
| `model.rs` | The month shown, the day chosen | `calendar_model.cpp` |
| `layout.rs` | Where everything goes, at every size | `calendar_layout.cpp` |
| `draw.rs` | The themes as scenes; the tooltip's text | `calendar_renderer.cpp`, `calendar_day_tooltip.h` |
| `picker.rs` | The month picker | `calendar_month_picker.cpp` |
| `calendar.rs` | One calendar on the desktop | `native_calendar_window.cpp`, `calendar_controller.cpp` |

Themes in the menu (日历样式): 样式一 spacious (Monday first, every day
captioned), 样式二 split (Sunday first, beside the day's summary), 样式三
the to-do board (drawn as split until the to-do module), 样式四 island
(the day on the left; the wheel browses months), 样式五–八 the squares:
tile, grid, Spring Festival countdown, today remaining.

![The themes](../../../docs/images/calendar-themes.png)
