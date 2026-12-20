# lume-almanac

The almanac widget (黄历), ported from `platform/windows/almanac` and
`apps/shell/almanac_session.cpp`. A panel widget (`lume_widget::panel`)
with the shared widget file `almanac-preferences.json`.

| Part | What it is |
|---|---|
| `Page` | What one day shows: lunar date, year, cycles, 宜 and 忌 |
| `rows`, `draw` | The layout and drawing (`AlmanacView`) |
| `Almanac` | The panel's content: the wheel scrolls a long row, midnight turns the page |

The day's data comes from `lume_calendar::almanac` (the original's tables).

![The almanac, bottom right](../../../docs/images/calendar-themes.png)
