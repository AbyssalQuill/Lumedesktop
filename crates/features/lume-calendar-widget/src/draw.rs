//! The themes as scenes (`platform/windows/calendar/calendar_renderer.cpp`).

use lume_calendar::{Date, lunar};
use lume_geometry::{Point, Rect, Size};
use lume_platform::time::with_clock;
use lume_platform::{Host, LocalTime};
use lume_scene::{Align, Color, Scene};
use lume_widget::WidgetMaterial;

use crate::board::{self, Scrolls, Todos};
use crate::layout::{Hit, Layout};
use crate::model::Model;
use crate::paint::{BOLD, MEDIUM, NORMAL, Paint, SEMI};
use crate::prefs::{Look, Prefs};
use crate::theme::{BoardView, Theme};

pub const DAYS: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];
const MONTHS: [&str; 12] = [
    "一月",
    "二月",
    "三月",
    "四月",
    "五月",
    "六月",
    "七月",
    "八月",
    "九月",
    "十月",
    "十一月",
    "十二月",
];
/// 休 and 班 badges.
const HOLIDAY_OFF: Color = Color::rgb(0x34, 0x88, 0xff);
const HOLIDAY_WORK: Color = Color::rgb(0xff, 0x79, 0x00);

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w.max(0.0), h.max(0.0))
}

fn weekday(d: Date) -> usize {
    d.weekday().unwrap_or(0) as usize
}

/// What the pointer is doing to the calendar.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    pub hover: Option<Hit>,
    /// A ‹ or › held down.
    pub pressed: Option<Hit>,
    /// The month picker, when open, in the calendar's coordinates: what it
    /// covers is left out, since its glass would show it blurred.
    pub picker: Option<Rect>,
    /// Where the to-do board's lists and hours are scrolled to.
    pub board: Scrolls,
    /// The weather widget's reading, for 样式四's line.
    pub weather: Option<lume_widget::Weather>,
}

impl View {
    fn covered(&self, r: Rect) -> bool {
        self.picker.is_some_and(|p| p.intersects(r))
    }
}

/// Draws the calendar into `size` and returns where everything went.
pub fn draw(
    host: &dyn Host,
    scene: &mut Scene,
    prefs: &Prefs,
    model: &Model,
    size: Size,
    view: &View,
    now: &LocalTime,
    todos: Option<&Todos>,
) -> Layout {
    let theme = prefs.theme;
    let look = *prefs.look();
    let mut p = Paint { scene, host };
    let rows = model.rows();
    let mut l = Layout::new(theme, size.width, size.height, 0.0, rows);
    let body = rect(0.0, 0.0, size.width, size.height);
    let radius = l.corner_radius.min(size.width.min(size.height) / 2.0);
    match look.material {
        WidgetMaterial::Solid => {
            p.rounded(body, radius, look.panel.color(1.0));
            if !theme.is_square() && theme != Theme::Island {
                p.stroke(
                    rect(0.5, 0.5, size.width - 1.0, size.height - 1.0),
                    radius - 0.5,
                    Color::WHITE.with_alpha(0.08),
                    1.0,
                );
            }
        }
        m => lume_widget::look::backdrop(p.scene, size, m, radius),
    }
    if theme.is_square() {
        square(&mut p, size, theme, model, &look, now);
        return l;
    }
    if theme == Theme::Island {
        let today = model.today();
        let anchor = model.anchor();
        if model.selected() == today && anchor.year == today.year && anchor.month == today.month {
            l.island_today = Rect::ZERO;
        }
        island(&mut p, &mut l, model, &look, view);
        return l;
    }
    let split = theme != Theme::Spacious;
    let anchor = model.anchor();
    let (month, year) = (format!("{}月", anchor.month), format!("{}年", anchor.year));
    let label = if theme == Theme::Todo && prefs.board_view == BoardView::Week {
        board::week_label(model.selected())
    } else {
        format!("{year}{month}")
    };
    if theme == Theme::Todo {
        let title_width = p.measure(&label, 15.0, SEMI);
        l = Layout::board(prefs.board_view, size.width, size.height, title_width, rows);
        header(
            &mut p,
            &l,
            model,
            &look,
            view,
            true,
            (&month, &year, &label),
        );
        with_clock(host, |clock| {
            board::draw(
                &mut p,
                &mut l,
                model,
                &look,
                prefs.board_view,
                todos,
                &view.board,
                clock,
            );
        });
        return l;
    }
    let month_width = p.measure(&month, l.month_font, SEMI);
    let year_width = p.measure(&year, l.year_font, SEMI);
    let title_width = if split {
        p.measure(&label, l.month_font, SEMI)
    } else {
        month_width + l.title_gap + year_width
    };
    l = Layout::new(theme, size.width, size.height, title_width, rows);
    month_theme(
        &mut p,
        &l,
        model,
        &look,
        view,
        split,
        (&month, &year, &label),
        todos,
    );
    l
}

fn month_theme(
    p: &mut Paint,
    l: &Layout,
    model: &Model,
    look: &Look,
    view: &View,
    split: bool,
    titles: (&str, &str, &str),
    todos: Option<&Todos>,
) {
    header(p, l, model, look, view, split, titles);
    let starts = usize::from(!split);
    for i in 0..7 {
        let w = l.weekdays.width() / 7.0;
        let r = rect(
            l.weekdays.x() + i as f32 * w,
            l.weekdays.y(),
            w,
            l.weekdays.height(),
        );
        if !view.covered(r) {
            let day = DAYS[(i + starts) % 7];
            p.text(
                day,
                r,
                l.weekday_font,
                look.text.color(0.64),
                MEDIUM,
                Align::Center,
            );
        }
    }
    let width = p.scene.size.width;
    for (i, cell) in model.grid().iter().enumerate() {
        let r = l.cells[i];
        if r.width() <= 0.0 || view.covered(r) || (split && !cell.current_month) {
            continue;
        }
        day_cell(p, l, look, model, i, r, split, todos, width);
    }
    if split {
        summary(p, l, model, look, view);
    }
}

/// ‹ title ›, shared by the month themes and the board.
fn header(
    p: &mut Paint,
    l: &Layout,
    model: &Model,
    look: &Look,
    view: &View,
    split: bool,
    (month, year, label): (&str, &str, &str),
) {
    let text = look.text.color(1.0);
    let anchor = model.anchor();
    if view.hover == Some(Hit::Title) && !view.covered(l.title) {
        p.rounded(l.title, 5.0, Color::WHITE.with_alpha(0.07));
    }
    for (r, hit, disabled) in [
        (
            l.previous,
            Hit::Previous,
            anchor.year == 1 && anchor.month == 1,
        ),
        (l.next, Hit::Next, anchor.year == 9999 && anchor.month == 12),
    ] {
        if view.covered(r) || r.width() <= 0.0 {
            continue;
        }
        let active = !disabled && view.pressed == Some(hit);
        if active || (!disabled && view.hover == Some(hit)) {
            let fill = if active {
                Color::BLACK.with_alpha(0.12)
            } else {
                Color::WHITE.with_alpha(0.08)
            };
            p.rounded(r, r.width() / 2.0, fill);
            let ring = Color::WHITE.with_alpha(if active { 0.3 } else { 0.4 });
            p.stroke(r, r.width() / 2.0, ring, 1.0);
        }
        let color = look.text.color(if disabled { 0.3 } else { 1.0 });
        p.chevron(r, hit == Hit::Next, color, l.nav_scale);
    }
    if !view.covered(l.title) {
        if split {
            p.text(label, l.title, l.month_font, text, SEMI, Align::Start);
        } else {
            let mw = p.measure(month, l.month_font, SEMI);
            let yw = p.measure(year, l.year_font, SEMI);
            let t = l.title;
            p.text(
                month,
                rect(t.x(), t.y(), mw + 1.0, t.height()),
                l.month_font,
                text,
                SEMI,
                Align::Start,
            );
            let drop = l.month_font * 0.19;
            p.text(
                year,
                rect(
                    t.x() + mw + l.title_gap,
                    t.y() + drop,
                    yw + 1.0,
                    t.height() - drop,
                ),
                l.year_font,
                look.text.color(0.78),
                SEMI,
                Align::Start,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn day_cell(
    p: &mut Paint,
    l: &Layout,
    look: &Look,
    model: &Model,
    i: usize,
    r: Rect,
    split: bool,
    todos: Option<&Todos>,
    width: f32,
) {
    let cell = model.grid()[i];
    let info = lunar::lookup(cell.date);
    let highlight = look.highlight.color(1.0);
    let captioned = l.lunar_height >= 6.0;
    let rows = todos.map_or(&[][..], |t| t.days.day(cell.date));
    let has_todos = captioned && !rows.is_empty();
    let wd = weekday(cell.date);
    let weekend = wd == 0 || wd == 6;
    let fade = if cell.current_month { 1.0 } else { 0.38 };
    let opacity = fade * if cell.today || !weekend { 1.0 } else { 0.78 };
    // The number with its caption, centred in the cell.
    let group = l.number_diameter + l.day_gap + l.lunar_height;
    let top = r.y() + (r.height() - group) / 2.0;
    let cx = r.x() + r.width() / 2.0;
    // Spacious frames the number with its caption; split rings the number.
    let mut hi = l.highlight(i);
    if has_todos {
        // A day with items marks its top strip.
        let strip = r.width().min(52.0);
        hi = rect(cx - strip / 2.0, r.y(), strip, r.height().min(30.0));
    } else if split {
        let side = hi.width();
        hi = rect(
            cx - side / 2.0,
            top + l.number_diameter / 2.0 - side / 2.0,
            side,
            side,
        );
    }
    let corner = if has_todos {
        8.0
    } else if split {
        hi.width() / 2.0
    } else {
        hi.width() * 0.16
    };
    if cell.today {
        p.rounded(hi, corner, highlight);
        let inset = rect(
            hi.x() + 0.5,
            hi.y() + 0.5,
            hi.width() - 1.0,
            hi.height() - 1.0,
        );
        p.stroke(inset, corner - 0.5, Color::WHITE.with_alpha(0.22), 1.0);
    } else if cell.selectable && cell.date == model.selected() {
        let ring = rect(
            hi.x() + 1.0,
            hi.y() + 1.0,
            hi.width() - 2.0,
            hi.height() - 2.0,
        );
        p.stroke(ring, corner - 1.0, highlight, 2.0);
    }
    p.clip(r);
    let festival = !info.festivals.is_empty() || !info.solar_term.is_empty();
    let number = rect(r.x(), top, r.width(), l.number_diameter);
    let weight = if split { 560 } else { SEMI };
    if !has_todos {
        p.text(
            &cell.date.day.to_string(),
            number,
            l.day_font,
            look.text.color(opacity),
            weight,
            Align::Center,
        );
    }
    let caption_color = if cell.today && !split {
        look.text.color(0.92)
    } else {
        look.text.color(opacity * if festival { 0.95 } else { 0.6 })
    };
    let caption = rect(
        r.x() + 2.0,
        top + l.number_diameter + l.day_gap,
        r.width() - 4.0,
        l.lunar_height,
    );
    if let Some(t) = todos.filter(|_| has_todos) {
        let (_, size) = board::cell_items(p, r, rows, t, look, l.days.height(), width);
        let at = rect(r.x(), r.y() + 1.0, r.width(), 1.3 * size);
        p.text(
            &cell.date.day.to_string(),
            at,
            size,
            look.text.color(opacity),
            SEMI,
            Align::Center,
        );
    } else if !captioned {
        // A strip's row holds the number alone: a festival or a day with
        // items keeps a dot.
        if festival || !rows.is_empty() {
            let dot = 2.5;
            let fill = if cell.today {
                Color::WHITE
            } else if !rows.is_empty() {
                look.highlight.color(1.0)
            } else {
                caption_color
            };
            p.ellipse(rect(cx - dot / 2.0, r.bottom() - dot - 0.5, dot, dot), fill);
        }
    } else if !split {
        p.text(
            info.label,
            caption,
            l.lunar_font,
            caption_color,
            NORMAL,
            Align::Center,
        );
    } else if festival {
        // Split captions festivals only; one that does not fit becomes a dot.
        if p.measure(info.label, l.lunar_font, NORMAL) <= caption.width() {
            p.text(
                info.label,
                caption,
                l.lunar_font,
                caption_color,
                NORMAL,
                Align::Center,
            );
        } else {
            let dot = (l.lunar_height * 0.36).clamp(3.0, 5.0);
            let at = rect(
                cx - dot / 2.0,
                caption.y() + (caption.height() - dot) / 2.0,
                dot,
                dot,
            );
            p.ellipse(at, caption_color);
        }
    }
    if let Some(holiday) = info.holiday {
        // 休/班 on the number's top right; too small to read, a dot.
        let size = if l.badge >= 12.0 {
            l.badge
        } else {
            (l.badge * 0.5).max(4.5)
        };
        let tint = if holiday.work {
            HOLIDAY_WORK
        } else {
            HOLIDAY_OFF
        }
        .with_alpha(fade);
        let mut x = (r.right() - size - 1.0).min(cx + l.number_diameter / 2.0 + 1.0);
        if l.badge < 12.0 {
            x = (r.right() - size).min(cx + l.number_diameter / 2.0 - size * 0.25);
        }
        let badge = if has_todos {
            rect(r.right() - size - 1.0, r.y(), size, size)
        } else {
            rect(x, r.y().max(top - size * 0.25), size, size)
        };
        p.ellipse(badge, tint);
        if l.badge >= 12.0 {
            let mark = if holiday.work { "班" } else { "休" };
            p.text(
                mark,
                badge,
                size * 0.625,
                Color::WHITE.with_alpha(fade),
                NORMAL,
                Align::Center,
            );
        }
    }
    p.unclip();
}

/// The split theme's day summary: a big number, the lunar date and how
/// much of the year is left.
fn summary(p: &mut Paint, l: &Layout, model: &Model, look: &Look, view: &View) {
    let day = model.summary_date();
    let elapsed = day.day_of_year().unwrap_or(1);
    let total = if lume_calendar::date::is_leap_year(day.year) {
        366
    } else {
        365
    };
    let rf = l.summary_remaining_font;
    let group = l.summary_font * 0.9
        + l.summary_gap
        + l.summary_lunar_font * 1.3
        + l.summary_line_gap
        + rf * 1.3;
    let s = l.summary;
    let top = s.y() + (s.height() - l.summary_bottom_padding - group) / 2.0;
    let number = rect(s.x(), top, s.width(), l.summary_font * 0.9);
    if !view.covered(number) {
        p.text(
            &day.day.to_string(),
            number,
            l.summary_font,
            look.text.color(1.0),
            650,
            Align::Center,
        );
    }
    let info = lunar::lookup(day);
    let line = format!("{} 周{}", info.date, DAYS[weekday(day)]);
    let lunar_rect = rect(
        s.x(),
        number.bottom() + l.summary_gap,
        s.width(),
        l.summary_lunar_font * 1.5,
    );
    p.text(
        &line,
        lunar_rect,
        l.summary_lunar_font,
        look.text.color(0.88),
        NORMAL,
        Align::Center,
    );
    let remaining = rect(s.x(), top + group - rf * 1.3, s.width(), rf * 1.3);
    if !view.covered(remaining) {
        let text = format!("{elapsed}/{total} 今年剩余{}天", total - elapsed);
        p.text(
            &text,
            remaining,
            rf,
            look.text.color(0.58),
            NORMAL,
            Align::Center,
        );
    }
}

/// A festival (accent) or else a solar term to mark a day with.
fn date_mark(day: Date) -> Option<(&'static str, bool)> {
    let info = lunar::lookup(day);
    info.festivals
        .first()
        .map(|f| (*f, true))
        .or_else(|| (!info.solar_term.is_empty()).then_some((info.solar_term, false)))
}

/// The small weather mark beside the temperature
/// (`calendar_renderer.cpp`, `DrawIslandWeather`): sun or moon, a cloud,
/// rain or snow below.
fn weather_glyph(
    p: &mut Paint,
    w: &lume_widget::Weather,
    x: f32,
    y: f32,
    s: f32,
    cloud: Color,
    ink: Color,
) {
    let r = |xx: f32, yy: f32, ww: f32, hh: f32| rect(x + xx * s, y + yy * s, ww * s, hh * s);
    let code = w.code;
    let clear = code <= 1;
    let rain = (51..=67).contains(&code) || (80..=82).contains(&code) || code >= 95;
    let snow = (71..=77).contains(&code) || code == 85 || code == 86;
    if code <= 2 {
        let fill = if w.day {
            Color::rgb(0xff, 0xd6, 0x0a)
        } else {
            ink
        };
        let disc = if clear {
            r(3.0, 0.0, 15.0, 15.0)
        } else {
            r(10.0, -1.0, 10.0, 10.0)
        };
        p.ellipse(disc, fill);
        if clear {
            return;
        }
    }
    p.ellipse(r(2.0, 4.0, 10.0, 10.0), cloud);
    p.ellipse(r(7.0, 1.0, 12.0, 12.0), cloud);
    p.rounded(r(0.0, 8.0, 22.0, 7.0), 3.5 * s, cloud);
    for i in 0..3 {
        let fi = i as f32;
        if rain {
            p.line(
                Point::new(x + (5.0 + fi * 5.0) * s, y + 17.0 * s),
                Point::new(x + (3.0 + fi * 5.0) * s, y + 21.0 * s),
                Color::rgb(0x64, 0xd2, 0xff),
                1.5 * s,
            );
        }
        if snow {
            p.ellipse(r(4.0 + fi * 5.0, 17.0, 3.0, 3.0), ink);
        }
    }
}

fn island(p: &mut Paint, l: &mut Layout, model: &Model, look: &Look, view: &View) {
    let strip = l.strip;
    let s = if strip {
        l.summary_font / 38.0
    } else {
        l.summary_font / 58.0
    };
    let pick = |a: f32, b: f32| if strip { a } else { b };
    let week_font = pick(11.0, 16.0) * s;
    let week_height = pick(15.0, 23.0) * s;
    let number_top = pick(13.0, 22.0) * s;
    let number_height = pick(44.0, 65.0) * s;
    let lunar_top = pick(57.0, 87.0) * s;
    let lunar_font = pick(10.0, 13.0) * s;
    let lunar_height = pick(14.0, 20.0) * s;
    let weather_top = pick(76.0, 124.0) * s;
    let ws = if strip { 0.72 * s } else { s };
    let tag_height = pick(18.0, 24.0) * s;
    let tag_font = pick(9.5, 12.0) * s;
    let text = look.text.color(1.0);
    let dim = look.text.color(0.8);
    let accent = look.highlight.color(1.0);
    let (day, today, anchor) = (model.selected(), model.today(), model.anchor());
    let is_today = day == today;
    let sm = l.summary;
    let (x, y, w) = (sm.x(), sm.y(), sm.width());
    p.clip(sm);
    let mut heading = format!("星期{}", DAYS[weekday(day)]);
    if is_today {
        heading = format!("今天 · {heading}");
    }
    let tint = if is_today { accent } else { dim };
    p.text(
        &heading,
        rect(x, y, w, week_height),
        week_font,
        tint,
        SEMI,
        Align::Start,
    );
    let number = rect(x - 1.0, y + number_top, w + 1.0, number_height);
    p.text(
        &day.day.to_string(),
        number,
        l.summary_font,
        text,
        BOLD,
        Align::Start,
    );
    let iso = match weekday(day) {
        0 => 7,
        d => d as i32,
    };
    let thursday = day.add_days(4 - iso).unwrap_or(day);
    let week = (thursday.day_of_year().unwrap_or(1) - 1) / 7 + 1;
    let line = format!("{} · 第{week}周", lunar::lookup(day).date);
    p.text(
        &line,
        rect(x, y + lunar_top, w, lunar_height),
        lunar_font,
        dim,
        NORMAL,
        Align::Start,
    );
    if is_today {
        let wy = y + weather_top;
        if let Some(weather) = view.weather.as_ref().filter(|w| !w.failed) {
            weather_glyph(
                p,
                weather,
                x,
                wy + 5.0 * ws,
                ws,
                look.text.color(0.9),
                look.text.color(1.0),
            );
            let temperature = format!("{}°", weather.temperature);
            let tw = p.measure(&temperature, 19.0 * ws, SEMI);
            p.text(
                &temperature,
                rect(x + 30.0 * ws, wy, tw + 2.0, 29.0 * ws),
                19.0 * ws,
                text,
                SEMI,
                Align::Start,
            );
            let dx = x + 30.0 * ws + tw + 8.0 * ws;
            let room = (sm.right() - dx).max(0.0);
            let ranged = weather.range.is_some();
            // The strip's column only has room for the range.
            if !strip || !ranged {
                let top =
                    wy - if ranged { 3.0 * ws } else { 0.0 } + if strip { 7.0 * ws } else { 0.0 };
                p.text(
                    &weather.condition,
                    rect(dx, top, room, 16.0 * ws),
                    11.0 * ws,
                    dim,
                    NORMAL,
                    Align::Start,
                );
            }
            if let Some((low, high)) = weather.range {
                let top = wy + pick(7.0, 12.0) * ws;
                p.text(
                    &format!("{low}° / {high}°"),
                    rect(dx, top, room, 16.0 * ws),
                    11.0 * ws,
                    dim,
                    NORMAL,
                    Align::Start,
                );
            }
        } else {
            let r = rect(x, wy, w, 22.0 * ws);
            p.text("天气暂不可用", r, 12.0 * ws, dim, NORMAL, Align::Start);
        }
    }
    let mut tag = date_mark(day).map_or(String::new(), |(t, _)| t.to_owned());
    let mut suffix = String::new();
    if is_today && tag.is_empty() {
        for offset in 1..=60 {
            let Some(next) = day.add_days(offset) else {
                break;
            };
            if let Some((mark, _)) = date_mark(next) {
                mark.clone_into(&mut tag);
                suffix = if offset == 1 {
                    "明天".into()
                } else {
                    format!("{offset} 天后")
                };
                break;
            }
        }
    }
    if !is_today {
        let days = today.days_until(day).unwrap_or(0);
        suffix = format!("{} {}", days.abs(), if days > 0 { "天后" } else { "天前" });
    }
    let tag_text = match (tag.is_empty(), suffix.is_empty()) {
        (false, false) => format!("{tag}  {suffix}"),
        _ => format!("{tag}{suffix}"),
    };
    if !tag_text.is_empty() {
        let pad = pick(7.0, 9.0) * s;
        let tag_width = w.min(p.measure(&tag_text, tag_font, NORMAL) + 2.0 * pad);
        let badge = rect(x, sm.bottom() - tag_height, tag_width, tag_height);
        p.rounded(badge, tag_height / 2.0, look.text.color(0.08));
        let inner = rect(
            badge.x() + pad,
            badge.y(),
            badge.width() - 2.0 * pad,
            badge.height(),
        );
        p.text(&tag_text, inner, tag_font, dim, NORMAL, Align::Start);
    }
    p.unclip();
    // The month's title, stacked when the column is too narrow.
    let month = MONTHS[(anchor.month - 1).clamp(0, 11) as usize];
    let year = anchor.year.to_string();
    let mw = p.measure(month, l.month_font, SEMI);
    let yw = p.measure(&year, l.year_font, MEDIUM);
    let (gap, padding) = (7.0 * s, 4.0 * s);
    let stacked = mw + yw + gap + 2.0 * padding > l.title.width();
    let label_width = if stacked {
        p.measure(month, 16.0 * s, SEMI)
            .max(p.measure(&year, 10.0 * s, MEDIUM))
    } else {
        mw + yw + gap
    };
    let text_x = l.title.x();
    let t = l.title;
    l.title = rect(
        t.x() - padding,
        t.y(),
        (t.width() + padding).min(label_width + 2.0 * padding),
        t.height(),
    );
    if !view.covered(l.title) {
        if view.hover == Some(Hit::Title) {
            p.rounded(l.title, 6.0 * s, look.text.color(0.08));
        }
        let tw = l.title.right() - text_x;
        let year_color = look.text.color(0.8);
        if stacked {
            p.text(
                month,
                rect(text_x, l.title.y(), tw, 18.0 * s),
                16.0 * s,
                text,
                SEMI,
                Align::Start,
            );
            let r = rect(text_x, l.title.y() + 17.0 * s, tw, 11.0 * s);
            p.text(&year, r, 10.0 * s, year_color, MEDIUM, Align::Start);
        } else {
            p.text(
                month,
                rect(text_x, l.title.y(), tw, l.title.height()),
                l.month_font,
                text,
                SEMI,
                Align::Start,
            );
            let r = rect(
                text_x + mw + gap,
                l.title.y() + 2.0 * s,
                yw + 1.0,
                l.title.height() - 2.0 * s,
            );
            p.text(&year, r, l.year_font, year_color, MEDIUM, Align::Start);
        }
    }
    let r = l.island_today;
    if r.width() > 0.0 && !view.covered(r) {
        let fill = if view.hover == Some(Hit::Today) {
            0.25
        } else {
            0.14
        };
        p.rounded(r, r.height() / 2.0, look.highlight.color(fill));
        p.text("今天", r, pick(9.5, 12.0) * s, accent, SEMI, Align::Center);
    }
    for (r, hit, disabled) in [
        (
            l.previous,
            Hit::Previous,
            anchor.year == 1 && anchor.month == 1,
        ),
        (l.next, Hit::Next, anchor.year == 9999 && anchor.month == 12),
    ] {
        if view.covered(r) {
            continue;
        }
        let pressed = view.pressed == Some(hit);
        if !disabled && (view.hover == Some(hit) || pressed) {
            p.rounded(
                r,
                6.0 * s,
                look.text.color(if pressed { 0.16 } else { 0.08 }),
            );
        }
        let color = look.text.color(if disabled { 0.35 } else { 0.8 });
        p.chevron(r, hit == Hit::Next, color, r.width() / 24.0);
    }
    for i in 0..7 {
        let w = l.weekdays.width() / 7.0;
        let r = rect(
            l.weekdays.x() + i as f32 * w,
            l.weekdays.y(),
            w,
            l.weekdays.height(),
        );
        if !view.covered(r) {
            p.text(
                DAYS[(i + 1) % 7],
                r,
                l.weekday_font,
                look.text.color(0.68),
                NORMAL,
                Align::Center,
            );
        }
    }
    for (i, cell) in model.grid().iter().enumerate() {
        let r = l.cells[i];
        if !cell.current_month || r.width() <= 0.0 || view.covered(r) {
            continue;
        }
        let d = l.number_diameter;
        let c = r.center();
        let circle = rect(c.x - d / 2.0, c.y - d / 2.0, d, d);
        let chosen = cell.date == day;
        if cell.today {
            p.ellipse(circle, accent);
        } else if chosen || view.hover == Some(Hit::Day(i)) {
            p.ellipse(circle, look.text.color(if chosen { 0.16 } else { 0.08 }));
        }
        let past = cell.date < today;
        let weekend = i % 7 >= 5;
        let (color, weight) = if cell.today {
            (Color::WHITE, BOLD)
        } else {
            let alpha = if past {
                0.68
            } else if weekend {
                0.82
            } else {
                0.96
            };
            (look.text.color(alpha), MEDIUM)
        };
        p.text(
            &cell.date.day.to_string(),
            r,
            l.day_font,
            color,
            weight,
            Align::Center,
        );
        if let Some((_, festival)) = date_mark(cell.date) {
            let dot = pick(2.5, 3.0) * s;
            let top = if strip {
                r.bottom() - dot - 0.5
            } else {
                c.y + 8.0 * s
            };
            let fill = if cell.today {
                Color::WHITE
            } else if festival {
                accent
            } else {
                dim
            };
            p.ellipse(rect(c.x - dot / 2.0, top, dot, dot), fill);
        }
    }
}

/// Days until the next 正月初一 (0 on the day), within 400 days.
pub fn days_to_spring_festival(today: Date) -> Option<i32> {
    (0..400).find(|&i| {
        today
            .add_days(i)
            .is_some_and(|d| lunar::lookup(d).date == "正月初一")
    })
}

/// The square themes, laid out on 152 × 152 and enlarged, centred.
fn square(p: &mut Paint, size: Size, theme: Theme, model: &Model, look: &Look, now: &LocalTime) {
    let k = (size.width.min(size.height) / 152.0).max(0.5);
    let (ox, oy) = (
        (size.width - 152.0 * k) / 2.0,
        (size.height - 152.0 * k) / 2.0,
    );
    let at = |x: f32, y: f32, w: f32, h: f32| rect(ox + x * k, oy + y * k, w * k, h * k);
    let text = look.text.color(1.0);
    let dim = look.text.color(0.62);
    let accent = look.highlight.color(1.0);
    let today = model.today();
    let info = lunar::lookup(today);
    let lunar_line = if info.date.is_empty() || info.date.starts_with("农历") {
        info.date.to_owned()
    } else {
        format!("农历{}", info.date)
    };
    let year_month = format!("{}年{:02}月", today.year, today.month);
    let day = today.day.to_string();
    let wd = weekday(today);
    match theme {
        Theme::Tile => {
            let week = format!("周{}", DAYS[wd]);
            let month = format!("{}月", today.month);
            let (size, gap) = (17.0 * k, 5.0 * k);
            let (ww, mw) = (p.measure(&week, size, BOLD), p.measure(&month, size, SEMI));
            let left = ox + 76.0 * k - (ww + gap + mw) / 2.0;
            p.text(
                &week,
                rect(left, oy + 17.0 * k, ww + 2.0, 24.0 * k),
                size,
                accent,
                BOLD,
                Align::Start,
            );
            let r = rect(left + ww + gap, oy + 17.0 * k, mw + 2.0, 24.0 * k);
            p.text(&month, r, size, dim, SEMI, Align::Start);
            p.text(
                &day,
                at(0.0, 42.0, 152.0, 98.0),
                82.0 * k,
                text,
                BOLD,
                Align::Center,
            );
        }
        Theme::Grid => {
            let year = format!("{}年", today.year);
            p.text(
                &year,
                at(12.0, 9.0, 70.0, 18.0),
                13.0 * k,
                accent,
                BOLD,
                Align::Start,
            );
            let lw = p.measure(&lunar_line, 8.5 * k, NORMAL);
            let r = rect(ox + 140.0 * k - lw, oy + 11.0 * k, lw + 2.0, 16.0 * k);
            p.text(&lunar_line, r, 8.5 * k, dim, NORMAL, Align::Start);
            let column = (152.0 - 16.0) / 7.0;
            let row = (152.0 - 46.0 - 8.0) / 6.0;
            for (i, name) in DAYS.iter().enumerate() {
                let color = if i == 0 || i == 6 { dim } else { text };
                p.text(
                    name,
                    at(8.0 + i as f32 * column, 31.0, column, 13.0),
                    8.0 * k,
                    color,
                    SEMI,
                    Align::Center,
                );
            }
            for (i, cell) in model.grid().iter().enumerate() {
                let r = at(
                    8.0 + (i % 7) as f32 * column,
                    46.0 + (i / 7) as f32 * row,
                    column,
                    row,
                );
                let d = r.width().min(r.height()) - k;
                if cell.today {
                    p.ellipse(
                        rect(
                            r.x() + (r.width() - d) / 2.0,
                            r.y() + (r.height() - d) / 2.0,
                            d,
                            d,
                        ),
                        accent,
                    );
                }
                let color = if cell.today {
                    Color::WHITE
                } else {
                    look.text.color(if cell.current_month { 1.0 } else { 0.34 })
                };
                p.text(
                    &cell.date.day.to_string(),
                    r,
                    9.0 * k,
                    color,
                    SEMI,
                    Align::Center,
                );
            }
        }
        Theme::Countdown => {
            p.text(
                &year_month,
                at(0.0, 15.0, 152.0, 16.0),
                10.5 * k,
                text,
                BOLD,
                Align::Center,
            );
            p.text(
                &day,
                at(0.0, 30.0, 152.0, 74.0),
                66.0 * k,
                accent,
                BOLD,
                Align::Center,
            );
            p.text(
                &lunar_line,
                at(0.0, 106.0, 152.0, 15.0),
                9.5 * k,
                text,
                SEMI,
                Align::Center,
            );
            let line = match days_to_spring_festival(today) {
                Some(0) => "今天过年".to_owned(),
                Some(n) => format!("距离过年还有 {n}天"),
                None => String::new(),
            };
            p.text(
                &line,
                at(0.0, 122.0, 152.0, 15.0),
                9.5 * k,
                text,
                SEMI,
                Align::Center,
            );
        }
        _ => {
            let seconds =
                u32::from(now.hour) * 3600 + u32::from(now.minute) * 60 + u32::from(now.second);
            let left = 1.0 - seconds as f32 / 86_400.0;
            p.text(
                &day,
                at(15.0, 8.0, 122.0, 62.0),
                54.0 * k,
                accent,
                BOLD,
                Align::Start,
            );
            let line = format!("{year_month}   星期{}", DAYS[wd]);
            p.text(
                &line,
                at(16.0, 72.0, 130.0, 15.0),
                9.5 * k,
                text,
                BOLD,
                Align::Start,
            );
            p.text(
                &lunar_line,
                at(16.0, 88.0, 130.0, 15.0),
                9.5 * k,
                dim,
                NORMAL,
                Align::Start,
            );
            let percent = format!("今日剩余    {}%", (left * 100.0).round() as i32);
            p.text(
                &percent,
                at(16.0, 108.0, 130.0, 15.0),
                9.5 * k,
                text,
                BOLD,
                Align::Start,
            );
            let bar = at(16.0, 128.0, 120.0, 8.0);
            p.stroke(bar, bar.height() / 2.0, text, 1.3 * k);
            let inset = 2.2 * k;
            let inner = bar.height() - 2.0 * inset;
            let fill = (bar.width() - 2.0 * inset) * left.clamp(0.0, 1.0);
            if fill > inner {
                p.rounded(
                    rect(bar.x() + inset, bar.y() + inset, fill, inner),
                    inner / 2.0,
                    text,
                );
            }
        }
    }
}

/// The day tooltip's text (`calendar_day_tooltip.h`): the date, its lunar
/// date, festivals, solar term and holiday.
pub fn describe(date: Date) -> String {
    let info = lunar::lookup(date);
    let mut out = format!("{}年{}月{}日", date.year, date.month, date.day);
    let mut add = |s: &str| {
        if !s.is_empty() {
            out.push('，');
            out.push_str(s);
        }
    };
    add(info.date);
    for f in &info.festivals {
        add(f);
    }
    add(info.solar_term);
    if let Some(h) = info.holiday {
        add(&format!(
            "{}{}",
            h.name,
            if h.work { "补班" } else { "放假" }
        ));
    }
    out
}

/// Whether the tooltip may show for a cell: a real day the theme shows.
pub fn tooltip_cell(theme: Theme, model: &Model, index: usize) -> bool {
    let cell = model.grid()[index];
    cell.selectable && (theme == Theme::Spacious || cell.current_month)
}
