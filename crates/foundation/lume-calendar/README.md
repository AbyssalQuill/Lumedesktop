# lume-calendar

Dates for the calendar, countdown and almanac widgets (D57).

| File | What it does |
|---|---|
| `date.rs` | Gregorian dates in years 1–9999, weekdays, day counts, the 42-cell month grid |
| `lunar.rs` | the lunar date, festivals, solar term and published holiday schedule of every day, 1900–2100 |
| `data/lunar.bin` | the original's tables (lunar-javascript 1.7.7, MIT, 6tail), packed by `tools/lunar-data.py` |

To rebuild the data from the original's generated table:

```sh
python3 tools/lunar-data.py native-rebuild/core/calendar/lunar_data.inc crates/foundation/lume-calendar/data/lunar.bin
```
