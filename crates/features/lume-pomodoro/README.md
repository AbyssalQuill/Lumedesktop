# lume-pomodoro

The tomato timer widget, 番茄钟 (D58): focus, short breaks and a long break
after the last round, in a panel (`lume_widget::panel`). The strip shows
the time large with 开始/暂停 and 重置; the square shows what comes next,
the time, a dot per round and two round buttons. A phase that ends plays
the system's information sound; the timer pauses when the widget is
hidden; the day's finished sessions are counted.

| File | What it does |
|---|---|
| `timer.rs` | the timer, pure, on a monotonic millisecond clock |
| `pomodoro.rs` | `pomodoro-preferences.json.timer` (version 2), the two styles, the buttons |
