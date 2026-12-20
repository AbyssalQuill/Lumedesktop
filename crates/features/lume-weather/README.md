# lume-weather

The weather widget, 天气 (D64), ported from `core/weather`,
`platform/windows/weather` and `apps/shell/weather_session.cpp`. A panel
widget (`lume_widget::panel`) with the shared widget file
`weather-preferences.json`; its style and place are in
`weather-preferences.json.look`, MET's answers and the trusted automatic
place in `weather-preferences.json.cache`.

| File | What |
|---|---|
| `met.rs` | MET Norway's answer as a forecast: now, six hours, three days; WMO names |
| `places.rs` | the 手动定位 list (provinces › cities › districts), naming found places |
| `locate.rs` | 自动定位: system fix, two address lookups checked against the computer |
| `forecast.rs` | asking MET as its terms ask; kept answers |
| `worker.rs` | the widget's thread: place, forecast, cache file, about every ten minutes |
| `draw.rs` | the four styles and the flat icons |
| `data/places.txt` | GeoNames places (CC BY 4.0), made by `tools/places-data.py` |

The network comes from `Host::net` (`lume_platform::net`); on Windows
that is WinHTTP and the location service
(`lume-platform-windows/src/net.rs`). The first weather widget's reading
goes on the board for the calendar's 样式四 line.

![The four styles](../../../docs/images/weather.png)
