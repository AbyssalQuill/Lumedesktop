# lume-countdown

The countdown widget, 倒数日 (D58): the next 元旦, 春节, 劳动节, 端午节,
中秋节, 国庆节 or 圣诞节, or a date of your own, counted down, every year,
or up from it as an anniversary. Three styles, in a panel
(`lume_widget::panel`).

![The countdown's three styles and the tomato timer](../../../docs/images/panel-widgets.png)

| File | What it does |
|---|---|
| `event.rs` | the target day and the reading (days, progress, next round hundred) |
| `countdown.rs` | `countdown-preferences.json.event`, the three styles, the panel content |
