//! The to-do board, 样式三 (`DrawBoard`, `DrawTimeGrid`, `DrawBoardMonth`
//! in `calendar_renderer.cpp`), and the to-do previews the month themes
//! put in their day cells. Every item it draws is reported in an
//! [`Agenda`] so clicks can tick it off or open it in the editor.

use lume_calendar::{Date, lunar};
use lume_geometry::{Point, Rect};
use lume_scene::{Align, Color};
use lume_todo::view::Days;
use lume_todo::{Clock, LocalDateTime, Millis, Task};

use crate::draw::DAYS;
use crate::layout::Layout;
use crate::model::Model;
use crate::paint::{BOLD, MEDIUM, NORMAL, Paint, SEMI};
use crate::prefs::Look;
use crate::theme::{BoardView, Theme};

const DONE: Color = Color::rgb(0x34, 0xc7, 0x59);
const NOW_LINE: Color = Color::rgb(0xff, 0x45, 0x3a);
const FESTIVAL: Color = Color::rgb(0x40, 0x9c, 0xff);
const STATUS: Color = Color::rgb(0xff, 0xb4, 0xaa);
/// How far ahead 下一项 and 近期安排 look, in days.
pub const AHEAD: i32 = 14;

/// The to-do list as the calendar shows it.
#[derive(Debug, Clone, Default)]
pub struct Todos {
    /// The days shown, repeats included.
    pub days: Days,
    pub now: Millis,
    /// The list can be read and changed.
    pub usable: bool,
    /// Why not, when it can't.
    pub status: String,
}

/// Where the board's scrolling parts are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrolls {
    /// The hour grid; `None` starts just above the day's first item.
    pub grid: Option<f32>,
    /// Hour height, times the view's own (Ctrl+wheel).
    pub zoom: f32,
    pub day: f32,
    pub upcoming: f32,
    /// Each month cell's items.
    pub cells: [f32; 42],
}

impl Default for Scrolls {
    fn default() -> Self {
        Self {
            grid: None,
            zoom: 1.0,
            day: 0.0,
            upcoming: 0.0,
            cells: [0.0; 42],
        }
    }
}

/// An item drawn on the board: its row in [`Todos::days`], where it is,
/// and its ring when it can be ticked here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    pub row: usize,
    pub rect: Rect,
    pub check: Option<Rect>,
}

/// What the board drew that takes clicks and the wheel.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Agenda {
    pub rows: Vec<Row>,
    /// The hour grid, its scroll as drawn and its limits.
    pub grid: Rect,
    pub scroll: f32,
    pub max_scroll: f32,
    pub min_zoom: f32,
    pub day_max: f32,
    pub upcoming_max: f32,
    pub cell_max: Vec<f32>,
}

/// The days the board needs listed: the grid, the coming two weeks and
/// the chosen week.
pub fn dates(model: &Model) -> Vec<Date> {
    let mut v: Vec<Date> = model
        .grid()
        .iter()
        .filter(|c| c.selectable)
        .map(|c| c.date)
        .collect();
    let today = model.today();
    v.extend((0..AHEAD).filter_map(|k| today.add_days(k)));
    let first = week_start(model.selected());
    v.extend((0..7).filter_map(|k| first.add_days(k)));
    v.sort_unstable();
    v.dedup();
    v
}

fn week_start(day: Date) -> Date {
    let wd = day.weekday().unwrap_or(0);
    let starts = Theme::Todo.week_starts_on();
    day.add_days(-((wd - starts + 7) % 7)).unwrap_or(day)
}

/// The title over the hour grid in 周 ("12月20日 – 26日").
pub fn week_label(selected: Date) -> String {
    let first = week_start(selected);
    let last = first.add_days(6);
    let month = match last {
        Some(l) if l.month != first.month => format!("{}月", l.month),
        _ => String::new(),
    };
    let day = last.map_or(String::new(), |l| format!("{}日", l.day));
    format!("{}月{}日 – {month}{day}", first.month, first.day)
}

/// A colour label's tint; none is transparent.
fn mark(t: &Task, alpha: f32) -> Color {
    t.color.rgb().map_or(Color::rgba(0, 0, 0, 0), |v| {
        Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8).with_alpha(alpha)
    })
}

/// Items without a label stay neutral rather than taking the accent.
fn tint(t: &Task, alpha: f32) -> Color {
    if t.color.rgb().is_some() {
        mark(t, alpha)
    } else {
        Color::WHITE.with_alpha(alpha * 0.35)
    }
}

fn clipped(r: Rect, bounds: Rect) -> Rect {
    let x = r.x().max(bounds.x());
    let y = r.y().max(bounds.y());
    Rect::new(
        x,
        y,
        (r.right().min(bounds.right()) - x).max(0.0),
        (r.bottom().min(bounds.bottom()) - y).max(0.0),
    )
}

fn clock(t: &LocalDateTime) -> String {
    format!("{:02}:{:02}", t.hour, t.minute)
}

/// A one-line title, struck through when done.
fn title(p: &mut Paint, s: &str, r: Rect, size: f32, color: Color, weight: u16, strike: bool) {
    p.text(s, r, size, color, weight, Align::Start);
    if strike && r.width() > 0.0 {
        let w = r.width().min(p.measure(s, size, weight));
        let y = r.y() + r.height() / 2.0 + 0.5;
        p.line(Point::new(r.x(), y), Point::new(r.x() + w, y), color, 1.0);
    }
}

fn thumb(p: &mut Paint, area: Rect, x: f32, scroll: f32, max: f32, min: f32, alpha: f32) {
    let total = area.height() + max;
    let h = (area.height() * area.height() / total).max(min);
    let y = area.y() + (area.height() - h) * scroll / max;
    p.rounded(Rect::new(x, y, 3.0, h), 1.5, Color::WHITE.with_alpha(alpha));
}

struct Ctx<'a> {
    l: &'a Layout,
    model: &'a Model,
    look: &'a Look,
    todos: Option<&'a Todos>,
    clock: &'a dyn Clock,
}

impl Ctx<'_> {
    fn usable(&self) -> bool {
        self.todos.is_some_and(|t| t.usable)
    }

    fn on(&self, d: Date) -> Vec<usize> {
        self.todos.map_or_else(Vec::new, |t| t.days.sorted(d))
    }

    fn task(&self, row: usize) -> &Task {
        &self.todos.expect("rows come from the list").days.rows[row]
    }

    fn now(&self) -> Millis {
        self.todos.map_or(0, |t| t.now)
    }

    fn day_name(&self, d: Date) -> String {
        let today = self.model.today();
        if d == today {
            "今天".into()
        } else if today.add_days(1) == Some(d) {
            "明天".into()
        } else {
            format!("周{}", DAYS[d.weekday().unwrap_or(0) as usize])
        }
    }

    fn when(&self, t: &Task, d: Date) -> String {
        match t.schedule.and_then(|s| self.clock.local(s.start)) {
            Some(s) => format!("{} {}", self.day_name(s.date), clock(&s)),
            None => self.day_name(d),
        }
    }
}

/// Draws the board for `view`; fills `l.agenda`.
pub(crate) fn draw(
    p: &mut Paint,
    l: &mut Layout,
    model: &Model,
    look: &Look,
    view: BoardView,
    todos: Option<&Todos>,
    s: &Scrolls,
    clock: &dyn Clock,
) {
    let mut a = Agenda {
        cell_max: vec![0.0; 42],
        ..Agenda::default()
    };
    let snapshot = l.clone();
    let c = Ctx {
        l: &snapshot,
        model,
        look,
        todos,
        clock,
    };
    let text = look.text.color(1.0);
    let dim = look.text.color(0.6);
    let accent = look.highlight.color(1.0);
    let selected = model.selected();
    // The chosen day, with a way back to today.
    let h = c.l.board_heading;
    let wd = selected.weekday().unwrap_or(0) as usize;
    p.text(
        &format!("星期{}", DAYS[wd]),
        Rect::new(h.x(), h.y(), h.width() - 60.0, 30.0),
        24.0,
        text,
        BOLD,
        Align::Start,
    );
    p.text(
        &format!("{}年{}月{}日", selected.year, selected.month, selected.day),
        Rect::new(h.x(), h.y() + 32.0, h.width(), 20.0),
        14.0,
        dim,
        NORMAL,
        Align::Start,
    );
    p.text("今天", c.l.board_today, 13.0, accent, SEMI, Align::Center);
    let v = c.l.board_views;
    p.rounded(
        Rect::new(v[0].x(), v[0].y(), v[3].right() - v[0].x(), v[0].height()),
        8.0,
        Color::WHITE.with_alpha(0.08),
    );
    for (i, r) in v.iter().enumerate() {
        let on = BoardView::ALL[i] == view;
        if on {
            p.rounded(
                Rect::new(r.x() + 2.0, r.y() + 2.0, r.width() - 4.0, r.height() - 4.0),
                6.0,
                accent,
            );
        }
        let color = if on { Color::WHITE } else { dim };
        p.text(
            BoardView::ALL[i].label(),
            *r,
            12.0,
            color,
            SEMI,
            Align::Center,
        );
    }
    match view {
        BoardView::All => overview(p, &c, s, &mut a),
        BoardView::Month => {
            a.grid = c.l.board_body;
            month(p, &c, s, &mut a);
        }
        BoardView::Day | BoardView::Week => {
            a.grid = c.l.board_body;
            time_grid(p, &c, view == BoardView::Week, s, &mut a);
        }
    }
    // New to-do, beside 今天.
    let plus = look.highlight.color(if c.usable() { 1.0 } else { 0.3 });
    let pc = c.l.create.center();
    p.line(
        Point::new(pc.x - 8.0, pc.y),
        Point::new(pc.x + 8.0, pc.y),
        plus,
        2.0,
    );
    p.line(
        Point::new(pc.x, pc.y - 8.0),
        Point::new(pc.x, pc.y + 8.0),
        plus,
        2.0,
    );
    if let Some(t) = todos.filter(|t| !t.usable && !t.status.is_empty()) {
        let under = if view == BoardView::All {
            c.l.board_day
        } else {
            c.l.board_body
        };
        p.text(
            &t.status,
            Rect::new(under.x(), under.bottom() - 16.0, under.width(), 16.0),
            11.0,
            STATUS,
            NORMAL,
            Align::Start,
        );
    }
    l.agenda = a;
}

/// 全: the next item, the chosen day's list, the month and what is coming.
fn overview(p: &mut Paint, c: &Ctx, s: &Scrolls, a: &mut Agenda) {
    let text = c.look.text.color(1.0);
    let dim = c.look.text.color(0.6);
    let accent = c.look.highlight.color(1.0);
    let today = c.model.today();
    let selected = c.model.selected();
    let now = c.now();
    // The earliest open scheduled item that has not ended, up to two weeks out.
    let mut next: Option<usize> = None;
    for k in 0..AHEAD {
        let Some(d) = today.add_days(k) else { break };
        if !c.usable() {
            break;
        }
        for i in c.on(d) {
            let t = c.task(i);
            let Some(sch) = t.schedule.filter(|sc| !t.completed && sc.end > now) else {
                continue;
            };
            if next.is_none_or(|n| c.task(n).schedule.is_some_and(|ns| sch.start < ns.start)) {
                next = Some(i);
            }
        }
        if next.is_some() {
            break;
        }
    }
    let card = c.l.board_next;
    if card.height() > 0.0 {
        let fill = if next.is_some() {
            c.look.highlight.color(0.2)
        } else {
            Color::WHITE.with_alpha(0.06)
        };
        p.rounded(card, 12.0, fill);
        p.text(
            "下一项",
            Rect::new(card.x() + 14.0, card.y() + 10.0, card.width() - 28.0, 18.0),
            12.0,
            if next.is_some() { accent } else { dim },
            SEMI,
            Align::Start,
        );
        let line = Rect::new(
            card.x() + 14.0,
            card.bottom() - 36.0,
            card.width() - 28.0,
            26.0,
        );
        if let Some(i) = next {
            let t = c.task(i);
            let start = t.schedule.map_or(now, |sc| sc.start);
            let status = if start <= now {
                "进行中".to_owned()
            } else {
                let minutes = (start - now + 59_999) / 60_000;
                if minutes < 60 {
                    format!("{minutes} 分钟后开始")
                } else if minutes < 24 * 60 {
                    let rest = if minutes % 60 > 0 {
                        format!(" {} 分钟", minutes % 60)
                    } else {
                        String::new()
                    };
                    format!("{} 小时{rest}后开始", minutes / 60)
                } else {
                    c.when(t, today)
                }
            };
            let sw = p.measure(&status, 13.0, NORMAL) + 2.0;
            p.text(
                &t.title,
                Rect::new(
                    line.x(),
                    line.y(),
                    (line.width() - sw - 10.0).max(0.0),
                    line.height(),
                ),
                16.0,
                text,
                SEMI,
                Align::Start,
            );
            p.text(
                &status,
                Rect::new(line.right() - sw, line.y(), sw, line.height()),
                13.0,
                dim,
                NORMAL,
                Align::Start,
            );
            a.rows.push(Row {
                row: i,
                rect: card,
                check: None,
            });
        } else {
            let words = if c.usable() {
                "近期没有安排"
            } else {
                "日程暂不可用"
            };
            p.text(words, line, 14.0, dim, NORMAL, Align::Start);
        }
    }
    // The chosen day: open first, then by start.
    let day = c.l.board_day;
    if day.height() > 24.0 {
        let list = c.on(selected);
        let head = if list.is_empty() {
            "日程".to_owned()
        } else {
            format!("日程  {}", list.len())
        };
        p.text(
            &head,
            Rect::new(day.x(), day.y(), day.width() - 36.0, 18.0),
            12.0,
            dim,
            SEMI,
            Align::Start,
        );
        if list.is_empty() {
            let words = if c.usable() {
                "这一天没有安排。"
            } else {
                "日程暂不可用"
            };
            p.text(
                words,
                Rect::new(day.x(), day.y() + 26.0, day.width(), 20.0),
                13.0,
                dim,
                NORMAL,
                Align::Start,
            );
        }
        let row_h = 30.0;
        let area = Rect::new(
            day.x(),
            day.y() + 24.0,
            day.width(),
            (day.height() - 24.0).max(0.0),
        );
        a.day_max = (list.len() as f32 * (row_h + 4.0) - 4.0 - area.height()).max(0.0);
        let scroll = s.day.clamp(0.0, a.day_max);
        p.clip(area);
        let mut y = area.y() + 2.0 - scroll;
        for i in list {
            let r = Rect::new(day.x(), y, day.width(), row_h);
            y += row_h + 4.0;
            if !r.intersects(area) {
                continue;
            }
            let t = c.task(i);
            let labelled = t.color.rgb().is_some();
            let fill = if labelled {
                mark(t, if t.completed { 0.2 } else { 0.34 })
            } else {
                Color::WHITE.with_alpha(0.06)
            };
            p.rounded(r, 8.0, fill);
            if labelled {
                p.rounded(
                    Rect::new(r.x(), r.y() + 5.0, 3.0, r.height() - 10.0),
                    1.5,
                    mark(t, if t.completed { 0.55 } else { 1.0 }),
                );
            }
            let check = Rect::new(r.x() + 10.0, r.y() + (row_h - 16.0) / 2.0, 16.0, 16.0);
            ring(p, check, t, c.look);
            let start = t.schedule.and_then(|sc| c.clock.local(sc.start));
            let time = start.map(|st| clock(&st)).unwrap_or_default();
            let tw = if time.is_empty() {
                0.0
            } else {
                p.measure(&time, 12.0, NORMAL) + 2.0
            };
            title(
                p,
                &t.title,
                Rect::new(
                    check.right() + 10.0,
                    r.y(),
                    (r.right() - check.right() - 20.0 - tw).max(0.0),
                    row_h,
                ),
                13.0,
                c.look.text.color(if t.completed { 0.55 } else { 1.0 }),
                MEDIUM,
                t.completed,
            );
            if tw > 0.0 {
                p.text(
                    &time,
                    Rect::new(r.right() - 8.0 - tw, r.y(), tw, row_h),
                    12.0,
                    dim,
                    NORMAL,
                    Align::Start,
                );
            }
            // A later occurrence is ticked off through its series, not ahead of time.
            let check = (!t.projected).then(|| clipped(check.outset(4.0), area));
            a.rows.push(Row {
                row: i,
                rect: clipped(r, area),
                check,
            });
        }
        p.unclip();
        if a.day_max > 0.0 {
            thumb(p, area, area.right() + 4.0, scroll, a.day_max, 16.0, 0.3);
        }
    }
    // The month on the right: today filled, the chosen day ringed, a dot
    // under days with items.
    let l = c.l;
    for i in 0..7 {
        let w = l.weekdays.width() / 7.0;
        let r = Rect::new(
            l.weekdays.x() + i as f32 * w,
            l.weekdays.y(),
            w,
            l.weekdays.height(),
        );
        p.text(
            DAYS[(i + Theme::Todo.week_starts_on() as usize) % 7],
            r,
            l.weekday_font,
            dim,
            NORMAL,
            Align::Center,
        );
    }
    for (i, cell) in c.model.grid().iter().enumerate() {
        let r = l.cells[i];
        if !cell.current_month || r.width() <= 0.0 {
            continue;
        }
        let d = r
            .width()
            .min(r.height() - 6.0)
            .min(l.number_diameter)
            .max(0.0);
        let circle = Rect::new(
            r.x() + (r.width() - d) / 2.0,
            r.y() + (r.height() - d) / 2.0 - 2.0,
            d,
            d,
        );
        if cell.today {
            p.rounded(circle, d / 2.0, accent);
        } else if cell.date == selected {
            p.stroke(circle, d / 2.0, accent, 1.6);
        }
        let wd = cell.date.weekday().unwrap_or(1);
        let color = if cell.today {
            Color::WHITE
        } else {
            c.look
                .text
                .color(if wd == 0 || wd == 6 { 0.72 } else { 1.0 })
        };
        p.text(
            &cell.date.day.to_string(),
            circle,
            l.day_font,
            color,
            SEMI,
            Align::Center,
        );
        if !c.on(cell.date).is_empty() {
            let y = (circle.bottom() + 2.0).min(r.bottom() - 4.0);
            p.rounded(
                Rect::new(r.x() + r.width() / 2.0 - 2.0, y, 4.0, 4.0),
                2.0,
                accent,
            );
        }
    }
    // What is coming: two weeks, in two columns when there is room.
    let up = l.board_upcoming;
    if up.height() > 0.0 {
        p.line(
            Point::new(up.x(), up.y()),
            Point::new(up.right(), up.y()),
            Color::WHITE.with_alpha(0.14),
            1.0,
        );
        p.text(
            "近期安排",
            Rect::new(up.x(), up.y() + 10.0, up.width() - 40.0, 28.0),
            12.0,
            dim,
            SEMI,
            Align::Start,
        );
        let mut items = Vec::new();
        for k in 0..AHEAD {
            let Some(d) = today.add_days(k) else { break };
            if !c.usable() {
                break;
            }
            let mut list = c.on(d);
            list.sort_by_key(|&i| c.task(i).schedule.map_or(Millis::MAX, |sc| sc.start));
            for i in list {
                let t = c.task(i);
                if !t.completed && t.schedule.is_none_or(|sc| sc.end > now) {
                    items.push((i, d));
                }
            }
        }
        let columns = if up.width() >= 520.0 { 2 } else { 1 };
        let (item_h, gap, col_gap) = (42.0, 8.0, 16.0);
        let col_w = (up.width() - col_gap * (columns - 1) as f32) / columns as f32;
        let area = Rect::new(
            up.x(),
            up.y() + 42.0,
            up.width(),
            (up.height() - 42.0).max(0.0),
        );
        let lines = items.len().div_ceil(columns);
        a.upcoming_max = (lines as f32 * (item_h + gap) - gap - area.height() + 2.0).max(0.0);
        let scroll = s.upcoming.clamp(0.0, a.upcoming_max);
        if items.is_empty() {
            let words = if c.usable() {
                "未来两周没有安排"
            } else {
                "日程暂不可用"
            };
            p.text(
                words,
                Rect::new(up.x(), up.y() + 44.0, up.width(), 20.0),
                13.0,
                dim,
                NORMAL,
                Align::Start,
            );
        }
        p.clip(area);
        for (n, (i, d)) in items.into_iter().enumerate() {
            let t = c.task(i);
            let r = Rect::new(
                up.x() + (n % columns) as f32 * (col_w + col_gap),
                area.y() + 2.0 + (n / columns) as f32 * (item_h + gap) - scroll,
                col_w,
                item_h,
            );
            if !r.intersects(area) {
                continue;
            }
            let bar = if t.color.rgb().is_some() {
                mark(t, 1.0)
            } else {
                Color::WHITE.with_alpha(0.35)
            };
            p.rounded(
                Rect::new(r.x(), r.y() + 2.0, 3.0, r.height() - 4.0),
                1.5,
                bar,
            );
            p.text(
                &c.when(t, d),
                Rect::new(r.x() + 12.0, r.y(), r.width() - 12.0, 16.0),
                11.0,
                dim,
                NORMAL,
                Align::Start,
            );
            p.text(
                &t.title,
                Rect::new(r.x() + 12.0, r.y() + 17.0, r.width() - 12.0, 22.0),
                14.0,
                text,
                SEMI,
                Align::Start,
            );
            a.rows.push(Row {
                row: i,
                rect: clipped(r, area),
                check: None,
            });
        }
        p.unclip();
        if a.upcoming_max > 0.0 {
            thumb(
                p,
                area,
                area.right() + 4.0,
                scroll,
                a.upcoming_max,
                16.0,
                0.3,
            );
        }
    }
}

/// The round tick box: green with a check when done, a ring otherwise
/// (fainter on a later occurrence, which can't be ticked here).
fn ring(p: &mut Paint, r: Rect, t: &Task, look: &Look) {
    if t.completed {
        p.rounded(r, 8.0, DONE);
        p.line(
            Point::new(r.x() + 4.0, r.y() + 8.5),
            Point::new(r.x() + 7.0, r.y() + 11.5),
            Color::WHITE,
            1.6,
        );
        p.line(
            Point::new(r.x() + 7.0, r.y() + 11.5),
            Point::new(r.x() + 12.5, r.y() + 5.0),
            Color::WHITE,
            1.6,
        );
    } else {
        p.stroke(
            r,
            8.0,
            look.text.color(if t.projected { 0.35 } else { 0.7 }),
            1.4,
        );
    }
}

/// 月: the whole month with item titles as bars, no times.
fn month(p: &mut Paint, c: &Ctx, s: &Scrolls, a: &mut Agenda) {
    let l = c.l;
    let text = c.look.text.color(1.0);
    let accent = c.look.highlight.color(1.0);
    let grid = Color::WHITE.with_alpha(0.08);
    for i in 0..7 {
        let w = l.weekdays.width() / 7.0;
        let r = Rect::new(
            l.weekdays.x() + i as f32 * w,
            l.weekdays.y(),
            w,
            l.weekdays.height(),
        );
        let name = format!(
            "星期{}",
            DAYS[(i + Theme::Todo.week_starts_on() as usize) % 7]
        );
        p.text(&name, r, l.weekday_font, text, SEMI, Align::Center);
    }
    for (i, cell) in c.model.grid().iter().enumerate() {
        let r = l.cells[i];
        if r.width() <= 0.0 {
            continue;
        }
        p.line(
            Point::new(r.x(), r.y()),
            Point::new(r.right(), r.y()),
            grid,
            1.0,
        );
        if i % 7 != 0 {
            p.line(
                Point::new(r.x(), r.y()),
                Point::new(r.x(), r.bottom()),
                grid,
                1.0,
            );
        }
        if !cell.current_month {
            continue;
        }
        if cell.date == c.model.selected() {
            p.stroke(
                Rect::new(r.x() + 1.0, r.y() + 1.0, r.width() - 2.0, r.height() - 2.0),
                4.0,
                accent,
                1.5,
            );
        }
        let info = lunar::lookup(cell.date);
        let number = cell.date.day.to_string();
        let nw = (p.measure(&number, 13.0, SEMI) + 6.0).max(18.0);
        let badge = Rect::new(r.x() + 3.0, r.y() + 3.0, nw, 18.0);
        if cell.today {
            p.rounded(badge, 9.0, accent);
        }
        p.text(
            &number,
            badge,
            13.0,
            if cell.today { Color::WHITE } else { text },
            SEMI,
            Align::Center,
        );
        let festival = !info.festivals.is_empty() || !info.solar_term.is_empty();
        if r.width() > 70.0 {
            let color = if festival {
                FESTIVAL
            } else {
                c.look.text.color(0.55)
            };
            p.text(
                info.label,
                Rect::new(
                    badge.right() + 4.0,
                    r.y() + 3.0,
                    (r.right() - badge.right() - 8.0).max(0.0),
                    18.0,
                ),
                10.0,
                color,
                NORMAL,
                Align::Start,
            );
        }
        if !c.usable() {
            continue;
        }
        let list = c.on(cell.date);
        let (bar_h, bar_gap) = (17.0, 2.0);
        let area = Rect::new(r.x(), r.y() + 24.0, r.width(), (r.height() - 26.0).max(0.0));
        a.cell_max[i] = (list.len() as f32 * (bar_h + bar_gap) - bar_gap - area.height()).max(0.0);
        let scroll = s.cells[i].clamp(0.0, a.cell_max[i]);
        if area.height() <= 0.0 {
            continue;
        }
        p.clip(area);
        let room = if a.cell_max[i] > 0.0 { 9.0 } else { 4.0 };
        for (j, &row) in list.iter().enumerate() {
            let t = c.task(row);
            let bar = Rect::new(
                r.x() + 2.0,
                area.y() + j as f32 * (bar_h + bar_gap) - scroll,
                r.width() - room,
                bar_h,
            );
            if !bar.intersects(area) {
                continue;
            }
            p.rounded(bar, 3.0, tint(t, if t.completed { 0.28 } else { 0.62 }));
            p.clip(bar);
            title(
                p,
                &t.title,
                Rect::new(bar.x() + 5.0, bar.y(), bar.width() - 7.0, bar.height()),
                11.0,
                c.look.text.color(if t.completed { 0.6 } else { 1.0 }),
                NORMAL,
                t.completed,
            );
            p.unclip();
            a.rows.push(Row {
                row,
                rect: clipped(bar, area),
                check: None,
            });
        }
        p.unclip();
        if a.cell_max[i] > 0.0 {
            thumb(p, area, r.right() - 5.0, scroll, a.cell_max[i], 10.0, 0.35);
        }
    }
}

/// 日 / 周: an hour grid with each scheduled item as a block, like a planner.
fn time_grid(p: &mut Paint, c: &Ctx, week: bool, s: &Scrolls, a: &mut Agenda) {
    let body = c.l.board_body;
    if body.width() <= 60.0 || body.height() <= 60.0 {
        return;
    }
    let text = c.look.text.color(1.0);
    let dim = c.look.text.color(0.6);
    let accent = c.look.highlight.color(1.0);
    let (selected, today) = (c.model.selected(), c.model.today());
    let first = if week { week_start(selected) } else { selected };
    let dates: Vec<Date> = (0..if week { 7 } else { 1 })
        .filter_map(|k| first.add_days(k))
        .collect();
    let (gutter, head_h) = (46.0, 44.0);
    let col_w = (body.width() - gutter) / dates.len().max(1) as f32;
    let column = |k: usize| body.x() + gutter + k as f32 * col_w;
    for (k, &d) in dates.iter().enumerate() {
        let x = column(k);
        let wd = d.weekday().unwrap_or(0) as usize;
        p.text(
            &format!("周{}", DAYS[wd]),
            Rect::new(x + 8.0, body.y(), col_w - 8.0, 16.0),
            11.0,
            dim,
            NORMAL,
            Align::Start,
        );
        let color = if d == today { accent } else { text };
        p.text(
            &d.day.to_string(),
            Rect::new(x + 8.0, body.y() + 16.0, col_w - 8.0, 26.0),
            20.0,
            color,
            SEMI,
            Align::Start,
        );
        if week && d == selected {
            p.rounded(
                Rect::new(x + 6.0, body.y() + head_h - 3.0, col_w - 12.0, 2.0),
                1.0,
                accent,
            );
        }
    }
    // Items with no time: one line per day above the hours.
    let mut timed: Vec<Vec<usize>> = vec![Vec::new(); dates.len()];
    let mut untimed: Vec<Vec<usize>> = vec![Vec::new(); dates.len()];
    if c.usable() {
        for (k, &d) in dates.iter().enumerate() {
            for i in c.on(d) {
                if c.task(i).schedule.is_some() {
                    timed[k].push(i);
                } else {
                    untimed[k].push(i);
                }
            }
        }
    }
    let strip = untimed.iter().any(|v| !v.is_empty());
    let strip_h = if strip { 24.0 } else { 0.0 };
    if strip {
        p.text(
            "全天",
            Rect::new(body.x(), body.y() + head_h, gutter - 6.0, strip_h),
            10.0,
            dim,
            NORMAL,
            Align::Center,
        );
        for (k, list) in untimed.iter().enumerate() {
            let Some(&i) = list.first() else { continue };
            let t = c.task(i);
            let more = list.len() > 1;
            let chip = Rect::new(
                column(k) + 2.0,
                body.y() + head_h + 3.0,
                col_w - 4.0 - if more { 22.0 } else { 0.0 },
                18.0,
            );
            p.rounded(chip, 4.0, tint(t, if t.completed { 0.2 } else { 0.34 }));
            p.clip(chip);
            title(
                p,
                &t.title,
                Rect::new(chip.x() + 6.0, chip.y(), chip.width() - 8.0, chip.height()),
                11.0,
                c.look.text.color(if t.completed { 0.55 } else { 1.0 }),
                NORMAL,
                t.completed,
            );
            p.unclip();
            if more {
                p.text(
                    &format!("+{}", list.len() - 1),
                    Rect::new(chip.right() + 2.0, chip.y(), 20.0, chip.height()),
                    10.0,
                    dim,
                    NORMAL,
                    Align::Start,
                );
            }
            a.rows.push(Row {
                row: i,
                rect: chip,
                check: None,
            });
        }
    }
    let top = body.y() + head_h + strip_h + if strip { 4.0 } else { 0.0 };
    let grid = Rect::new(body.x(), top, body.width(), (body.bottom() - top).max(0.0));
    let base = if week { 44.0 } else { 52.0 };
    // Ctrl+wheel zooms; at the smallest the whole day fits.
    a.min_zoom = (grid.height() / 24.0 / base).min(1.0);
    a.grid = grid;
    let hour_h = base * s.zoom.clamp(a.min_zoom, 3.0);
    a.max_scroll = (24.0 * hour_h - grid.height()).max(0.0);
    let scroll = s.grid.unwrap_or_else(|| {
        // Just above the earliest item (or the hour now, today), 08:00 otherwise.
        let mut hour: f32 = 8.0;
        for list in &timed {
            for &i in list {
                if let Some(st) = c.task(i).schedule.and_then(|sc| c.clock.local(sc.start)) {
                    hour = hour.min(st.hour as f32);
                }
            }
        }
        if dates.contains(&today)
            && let Some(n) = c.clock.local(c.now())
        {
            hour = hour.min(n.hour as f32);
        }
        (hour - 0.5) * hour_h
    });
    let scroll = scroll.clamp(0.0, a.max_scroll);
    a.scroll = scroll;
    p.line(
        Point::new(body.x(), grid.y()),
        Point::new(body.right(), grid.y()),
        Color::WHITE.with_alpha(0.12),
        1.0,
    );
    p.clip(grid);
    let every = if hour_h >= 24.0 {
        1
    } else if hour_h >= 13.0 {
        2
    } else {
        3
    };
    for hour in 0..=24 {
        let y = grid.y() + hour as f32 * hour_h - scroll;
        if y < grid.y() - hour_h || y > grid.bottom() + hour_h {
            continue;
        }
        if hour > 0 && hour < 24 && hour % every == 0 {
            p.text(
                &format!("{hour:02}:00"),
                Rect::new(body.x(), y - 8.0, gutter - 8.0, 16.0),
                10.0,
                dim,
                NORMAL,
                Align::Start,
            );
        }
        p.line(
            Point::new(body.x() + gutter, y),
            Point::new(body.right(), y),
            Color::WHITE.with_alpha(0.07),
            1.0,
        );
    }
    for k in 0..dates.len() {
        p.line(
            Point::new(column(k), grid.y()),
            Point::new(column(k), grid.bottom()),
            Color::WHITE.with_alpha(0.06),
            1.0,
        );
    }
    for (k, &d) in dates.iter().enumerate() {
        let blocks = match c.todos {
            Some(t) if t.usable => t.days.blocks(d, c.clock),
            _ => Vec::new(),
        };
        for b in blocks {
            let t = c.task(b.row);
            let lane_w = (col_w - 4.0) / b.lanes as f32;
            let r = Rect::new(
                column(k) + 2.0 + b.lane as f32 * lane_w,
                grid.y() + b.start / 60.0 * hour_h - scroll + 1.0,
                lane_w - 2.0,
                ((b.end - b.start) / 60.0 * hour_h - 2.0).max(10.0),
            );
            if !r.intersects(grid) {
                continue;
            }
            p.rounded(r, 6.0, tint(t, if t.completed { 0.2 } else { 0.34 }));
            p.rounded(
                Rect::new(r.x(), r.y() + 2.0, 3.0, r.height() - 4.0),
                1.5,
                tint(t, if t.completed { 0.55 } else { 1.0 }),
            );
            let fg = c.look.text.color(if t.completed { 0.55 } else { 1.0 });
            let sch = t.schedule;
            let start = sch.and_then(|sc| c.clock.local(sc.start));
            let end = sch.and_then(|sc| c.clock.local(sc.end));
            p.clip(clipped(r, grid));
            let at = start.map(|st| clock(&st)).unwrap_or_default();
            if r.height() >= 14.0 {
                let label = if at.is_empty() || r.width() < 90.0 {
                    t.title.clone()
                } else {
                    format!("{at} {}", t.title)
                };
                title(
                    p,
                    &label,
                    Rect::new(r.x() + 8.0, r.y() + 2.0, r.width() - 10.0, 16.0),
                    12.0,
                    fg,
                    SEMI,
                    t.completed,
                );
            }
            if r.height() >= 38.0
                && let (Some(_), Some(e)) = (start, end)
            {
                p.text(
                    &format!("{at} - {}", clock(&e)),
                    Rect::new(r.x() + 8.0, r.y() + 19.0, r.width() - 10.0, 15.0),
                    11.0,
                    c.look.text.color(0.65),
                    NORMAL,
                    Align::Start,
                );
            }
            p.unclip();
            a.rows.push(Row {
                row: b.row,
                rect: clipped(r, grid),
                check: None,
            });
        }
        // The time now, on today's column.
        if d == today
            && let Some(n) = c.clock.local(c.now())
        {
            let y = grid.y() + (n.hour * 60 + n.minute) as f32 / 60.0 * hour_h - scroll;
            p.line(
                Point::new(column(k), y),
                Point::new(column(k) + col_w, y),
                NOW_LINE,
                1.5,
            );
            p.rounded(Rect::new(column(k) - 3.0, y - 3.0, 6.0, 6.0), 3.0, NOW_LINE);
        }
    }
    p.unclip();
    if !c.usable() {
        p.text(
            "日程暂不可用",
            Rect::new(grid.x(), grid.y() + 12.0, grid.width(), 20.0),
            13.0,
            dim,
            NORMAL,
            Align::Start,
        );
    }
}

/// A month theme's day cell with items (`hasTodos`): up to three items as
/// tinted bars under the number, and +N for the rest when there is room.
/// Returns where the number goes.
pub(crate) fn cell_items(
    p: &mut Paint,
    r: Rect,
    rows: &[usize],
    todos: &Todos,
    look: &Look,
    days_height: f32,
    width: f32,
) -> (Rect, f32) {
    let size = (5.0 + width * 0.0395)
        .min((days_height / 6.0 - 15.0) / 1.3)
        .clamp(14.0, 24.0);
    let number = 1.3 * size;
    let capacity = (((r.height() - number - 4.0) / 16.0) as usize).clamp(1, 3);
    for (j, &row) in rows.iter().take(capacity).enumerate() {
        let t = &todos.days.rows[row];
        let bar = Rect::new(
            r.x() + 2.0,
            r.y() + 1.0 + number + 2.0 + j as f32 * 16.0,
            r.width() - 4.0,
            14.0,
        );
        p.rounded(bar, 3.0, mark(t, if t.completed { 0.2 } else { 0.34 }));
        p.line(
            Point::new(bar.x(), bar.y()),
            Point::new(bar.x(), bar.bottom()),
            mark(t, if t.completed { 0.55 } else { 1.0 }),
            2.0,
        );
        p.clip(bar);
        title(
            p,
            &t.title,
            Rect::new(bar.x() + 5.0, bar.y() - 1.0, bar.width() - 7.0, 14.0),
            11.0,
            look.text.color(if t.completed { 0.55 } else { 1.0 }),
            NORMAL,
            t.completed,
        );
        p.unclip();
    }
    if rows.len() > capacity && width > 440.0 {
        p.text(
            &format!("+{}", rows.len() - capacity),
            Rect::new(r.right() - 22.0, r.y() + 1.0, 20.0, 12.0),
            9.0,
            look.text.color(0.7),
            NORMAL,
            Align::Center,
        );
    }
    (Rect::new(r.x(), r.y() + 1.0, r.width(), number), size)
}
