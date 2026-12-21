//! The four styles (`platform/windows/weather/weather_styles.cpp`) and
//! the flat weather icons (`weather_view.cpp`). Every style is laid out
//! for 320 × 152 and grows with the panel up to 2.4 times; past the
//! reference proportions the content stays a centred block.

use std::f32::consts::PI;

use lume_geometry::{Point, Rect, Size};
use lume_platform::Host;
use lume_scene::{Align, Color, Op, PathEl, Scene, TextStyle};

use crate::met::{Hour, Snapshot, degrees};
use crate::worker::{Miss, Reading};

const LIGHT: u16 = 300;
const NORMAL: u16 = 400;
const MEDIUM: u16 = 500;
const SEMIBOLD: u16 = 600;
const CITY: f32 = 13.0;
const NOTE: f32 = 11.0;
const HOUR_LABEL: f32 = 10.5;
const HOUR_VALUE: f32 = 12.5;
const HOUR_ICON: f32 = 22.0;
const HOURS: f32 = 56.0;
const NOTE_ALPHA: f32 = 0.8;
const LABEL_ALPHA: f32 = 0.76;
const SUN: Color = Color::rgb(0xff, 0xc8, 0x3c);
const MOON: Color = Color::rgb(0xff, 0xe7, 0xa3);
const CLOUD: Color = Color::WHITE;
const GREY_CLOUD: Color = Color::rgb(0xc9, 0xd2, 0xdd);
const STORM: Color = Color::rgb(0xd3, 0xda, 0xe3);
const RAIN: Color = Color::rgb(0x6c, 0xcb, 0xff);
const SNOW: Color = Color::rgb(0xe3, 0xf3, 0xff);
const MIST: Color = Color::rgb(0xe4, 0xe9, 0xee);
const STATUS: Color = Color::rgb(0xff, 0xd5, 0xae);

/// What an icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Sun,
    Moon,
    SunCloud,
    MoonCloud,
    Clouds,
    Fog,
    Rain,
    Snow,
    Storm,
    Unknown,
}

/// The original's mapping of WMO codes to its eight icons.
pub fn glyph(code: u16, day: bool) -> Glyph {
    match code {
        0 if day => Glyph::Sun,
        0 => Glyph::Moon,
        1 | 2 if day => Glyph::SunCloud,
        1 | 2 => Glyph::MoonCloud,
        3 => Glyph::Clouds,
        4..=48 => Glyph::Fog,
        49..=67 | 80..=82 => Glyph::Rain,
        68..=77 | 85 | 86 => Glyph::Snow,
        95..=99 => Glyph::Storm,
        _ => Glyph::Unknown,
    }
}

fn white(a: f32) -> Color {
    Color::WHITE.with_alpha(a)
}

struct Ink<'a> {
    scene: &'a mut Scene,
    host: &'a dyn Host,
}

impl Ink<'_> {
    fn style(size: f32, color: Color, weight: u16, align: Align) -> TextStyle {
        TextStyle {
            size,
            weight,
            color,
            align,
            ..TextStyle::default()
        }
    }

    fn text(&mut self, s: &str, r: Rect, size: f32, color: Color, weight: u16, align: Align) {
        self.scene.push(Op::Text {
            rect: r,
            text: s.to_owned(),
            style: Self::style(size, color, weight, align),
        });
    }

    fn width(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.host
            .text_ink(s, &Self::style(size, Color::WHITE, weight, Align::Start))
            .width
    }

    fn round(&mut self, r: Rect, radius: f32, fill: Color) {
        self.scene.push(Op::RoundedRect {
            rect: r,
            radius,
            fill,
        });
    }

    fn disc(&mut self, c: Point, r: f32, fill: Color) {
        self.scene.push(Op::Ellipse {
            rect: Rect::new(c.x - r, c.y - r, 2.0 * r, 2.0 * r),
            fill,
        });
    }

    fn line(&mut self, from: Point, to: Point, width: f32, color: Color, round: bool) {
        self.scene.push(Op::Line {
            from,
            to,
            width,
            color,
            round,
        });
    }

    fn polygon(&mut self, points: &[Point], fill: Color) {
        let mut path: Vec<PathEl> = Vec::with_capacity(points.len() + 1);
        for (i, p) in points.iter().enumerate() {
            path.push(if i == 0 {
                PathEl::MoveTo(*p)
            } else {
                PathEl::LineTo(*p)
            });
        }
        path.push(PathEl::Close);
        self.scene.push(Op::Path { path, fill });
    }
}

/// An icon in the square of side `u` at the centre of `area`.
fn icon(ink: &mut Ink, g: Glyph, area: Rect) {
    let u = area.width().min(area.height());
    let o = Point::new(
        area.x() + (area.width() - u) / 2.0,
        area.y() + (area.height() - u) / 2.0,
    );
    let at = |x: f32, y: f32| Point::new(o.x + x * u, o.y + y * u);
    let disc = |ink: &mut Ink, x: f32, y: f32, r: f32, c: Color| ink.disc(at(x, y), r * u, c);
    let capsule = |ink: &mut Ink, a: (f32, f32), b: (f32, f32), t: f32, c: Color| {
        ink.line(at(a.0, a.1), at(b.0, b.1), t * u, c, true);
    };
    let sun = |ink: &mut Ink, x: f32, y: f32, r: f32| {
        disc(ink, x, y, r, SUN);
        for i in 0..8 {
            let a = PI / 4.0 * i as f32;
            let (dx, dy) = (a.cos(), a.sin());
            capsule(
                ink,
                (x + dx * r * 1.5, y + dy * r * 1.5),
                (x + dx * r * 1.92, y + dy * r * 1.92),
                r * 0.32,
                SUN,
            );
        }
    };
    // The disc of radius r minus a smaller one up and to the right.
    let moon = |ink: &mut Ink, x: f32, y: f32, r: f32| {
        let (ox, oy, small) = (0.42 * r, -0.32 * r, 0.84 * r);
        let d = ox.hypot(oy);
        let base = oy.atan2(ox);
        let outer = ((d * d + r * r - small * small) / (2.0 * d * r)).acos();
        let inner = ((d * d + small * small - r * r) / (2.0 * d * small)).acos();
        let mut points = Vec::with_capacity(42);
        for i in 0..=28 {
            let a = base + outer + (2.0 * PI - 2.0 * outer) * i as f32 / 28.0;
            points.push(at(x + r * a.cos(), y + r * a.sin()));
        }
        for i in 1..14 {
            let a = base + PI + inner - 2.0 * inner * i as f32 / 14.0;
            points.push(at(x + ox + small * a.cos(), y + oy + small * a.sin()));
        }
        ink.polygon(&points, MOON);
    };
    // A cloud c wide whose top-left corner is (x, y).
    let cloud = |ink: &mut Ink, x: f32, y: f32, c: f32, color: Color| {
        let p = at(x, y + 0.34 * c);
        ink.round(
            Rect::new(p.x, p.y, c * u, 0.30 * c * u),
            0.15 * c * u,
            color,
        );
        disc(ink, x + 0.30 * c, y + 0.37 * c, 0.19 * c, color);
        disc(ink, x + 0.57 * c, y + 0.27 * c, 0.27 * c, color);
    };
    match g {
        Glyph::Sun => sun(ink, 0.5, 0.5, 0.2),
        Glyph::Moon => moon(ink, 0.55, 0.46, 0.37),
        Glyph::SunCloud => {
            sun(ink, 0.37, 0.36, 0.15);
            cloud(ink, 0.22, 0.40, 0.74, CLOUD);
        }
        Glyph::MoonCloud => {
            moon(ink, 0.43, 0.33, 0.25);
            cloud(ink, 0.22, 0.40, 0.74, CLOUD);
        }
        Glyph::Clouds => {
            cloud(ink, 0.36, 0.15, 0.60, GREY_CLOUD);
            cloud(ink, 0.05, 0.33, 0.80, CLOUD);
        }
        Glyph::Fog => {
            cloud(ink, 0.12, 0.07, 0.76, CLOUD);
            for (x, y, w, a) in [(0.12, 0.66, 0.76, 0.95), (0.24, 0.81, 0.52, 0.8)] {
                let p = at(x, y);
                ink.round(
                    Rect::new(p.x, p.y, w * u, 0.075 * u),
                    0.0375 * u,
                    MIST.with_alpha(a),
                );
            }
        }
        Glyph::Rain => {
            cloud(ink, 0.10, 0.06, 0.80, CLOUD);
            for x in [0.37, 0.56, 0.75] {
                capsule(ink, (x, 0.68), (x - 0.07, 0.87), 0.075, RAIN);
            }
        }
        Glyph::Snow => {
            cloud(ink, 0.10, 0.06, 0.80, CLOUD);
            for (x, y) in [
                (0.32, 0.70),
                (0.50, 0.70),
                (0.68, 0.70),
                (0.41, 0.86),
                (0.59, 0.86),
            ] {
                disc(ink, x, y, 0.048, SNOW);
            }
        }
        Glyph::Storm => {
            cloud(ink, 0.10, 0.05, 0.80, STORM);
            let bolt = [
                (0.56, 0.47),
                (0.37, 0.74),
                (0.50, 0.74),
                (0.44, 0.97),
                (0.67, 0.67),
                (0.54, 0.67),
                (0.63, 0.47),
            ];
            let points: Vec<Point> = bolt.iter().map(|(x, y)| at(*x, *y)).collect();
            ink.polygon(&points, SUN);
        }
        Glyph::Unknown => {
            // An unknown condition keeps its own label; no invented icon.
            let p = at(0.14, 0.14);
            ink.round(
                Rect::new(p.x, p.y, 0.72 * u, 0.72 * u),
                0.2 * u,
                white(0.14),
            );
            let t = at(0.0, 0.16);
            ink.text(
                "?",
                Rect::new(t.x, t.y, u, 0.7 * u),
                0.5 * u,
                white(0.9),
                MEDIUM,
                Align::Center,
            );
        }
    }
}

/// The strip under the content when the reading is not current.
pub fn status(reading: &Reading) -> &'static str {
    let kept = reading.snapshot.is_some();
    match reading.miss {
        Some(Miss::Location) if kept => "IP 定位失败 · 显示上次天气",
        Some(Miss::Location) => "IP 定位失败，可重试或右键手动定位",
        Some(Miss::Weather) if kept => "更新失败 · 显示上次天气",
        Some(Miss::Weather) => "定位或天气不可用，可右键手动定位",
        None if reading.loading && kept => "正在更新 · 显示上次天气",
        None if reading.snapshot.as_ref().is_some_and(|s| s.approximate) => {
            "IP 估算 · 可右键手动定位"
        }
        None => "",
    }
}

/// The content block: scale, edges, and the lower edge of it all.
#[derive(Debug, Clone, Copy)]
struct Frame {
    s: f32,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    floor: f32,
}

fn frame(size: Size, status: bool) -> Frame {
    let (w, h) = (size.width, size.height);
    let s = (w / 320.0).min(h / 152.0).clamp(1.0, 2.4);
    let block = h.min(152.0 * s * 1.3);
    let span = w.min(320.0 * s * 1.6);
    Frame {
        s,
        left: (w - span) / 2.0 + 16.0 * s,
        right: f32::midpoint(w, span) - 16.0 * s,
        top: (h - block) / 2.0 + 14.0 * s,
        bottom: f32::midpoint(h, block) - 14.0 * s - if status { 9.0 * s } else { 0.0 },
        floor: f32::midpoint(h, block),
    }
}

struct Facts<'a> {
    data: Option<&'a Snapshot>,
    city: String,
    located: bool,
    temp: String,
    condition: String,
    high: String,
    low: String,
    glyph: Glyph,
}

fn facts<'a>(reading: &'a Reading, title: &str, auto: bool) -> Facts<'a> {
    let data = reading.snapshot.as_ref();
    let today = data.and_then(|d| d.days.first());
    let deg = |v: Option<f64>| format!("{}°", v.map_or_else(|| "--".into(), degrees));
    Facts {
        data,
        city: data.map_or_else(|| title.to_owned(), |d| d.location.name.clone()),
        located: data.map_or(auto, |d| d.city == "auto"),
        temp: deg(data.map(|d| d.temperature)),
        condition: match (data, reading.miss) {
            (Some(d), _) => d.condition.label.into(),
            (None, None) => "正在获取".into(),
            (None, Some(_)) => "暂不可用".into(),
        },
        high: deg(today.map(|d| d.high)),
        low: deg(today.map(|d| d.low)),
        glyph: data.map_or(Glyph::Unknown, |d| glyph(d.condition.code, d.day)),
    }
}

/// The place with the small arrow of 自动定位, from `x` (or ending there,
/// `right`).
fn city(
    ink: &mut Ink,
    f: &Facts,
    x: f32,
    y: f32,
    size: f32,
    limit: f32,
    alpha: f32,
    weight: u16,
    right: bool,
) {
    let arrow = if f.located { size * 0.95 } else { 0.0 };
    let width = (ink.width(&f.city, size, weight) + 1.0).min((limit - arrow).max(0.0));
    let x = if right { x - width - arrow } else { x };
    ink.text(
        &f.city,
        Rect::new(x, y, width, size * 1.4),
        size,
        white(alpha),
        weight,
        Align::Start,
    );
    if f.located {
        let (a, ax, ay) = (size * 0.62, x + width + size * 0.22, y + size * 0.42);
        ink.polygon(
            &[
                Point::new(ax + a, ay),
                Point::new(ax, ay + a * 0.42),
                Point::new(ax + a * 0.5, ay + a * 0.5),
                Point::new(ax + a * 0.58, ay + a),
            ],
            white(alpha),
        );
    }
}

/// "现在", "14时", or "14:30".
pub fn hour_label(i: usize, h: &Hour) -> String {
    if i == 0 {
        "现在".into()
    } else if h.at.minute == 0 {
        format!("{}时", h.at.hour)
    } else {
        format!("{}:{:02}", h.at.hour, h.at.minute)
    }
}

fn hour_glyph(h: &Hour) -> Glyph {
    glyph(h.condition.code, h.day)
}

/// Six hours along the bottom: time, icon, temperature.
fn hours(ink: &mut Ink, f: &Facts, m: &Frame) {
    let s = m.s;
    let column = (m.right - m.left) / 6.0;
    let top = m.bottom - HOURS * s;
    for i in 0..6 {
        let hour = f.data.and_then(|d| d.hours.get(i));
        let x = m.left + column * i as f32;
        let label = hour.map_or_else(|| "--".into(), |h| hour_label(i, h));
        ink.text(
            &label,
            Rect::new(x, top, column, 14.0 * s),
            HOUR_LABEL * s,
            white(LABEL_ALPHA),
            NORMAL,
            Align::Center,
        );
        if let Some(h) = hour {
            icon(
                ink,
                hour_glyph(h),
                Rect::new(
                    x + (column - HOUR_ICON * s) / 2.0,
                    top + 15.5 * s,
                    HOUR_ICON * s,
                    HOUR_ICON * s,
                ),
            );
        }
        let value = hour.map_or_else(|| "--".into(), |h| format!("{}°", degrees(h.temperature)));
        ink.text(
            &value,
            Rect::new(x, top + 39.5 * s, column, 16.5 * s),
            HOUR_VALUE * s,
            Color::WHITE,
            MEDIUM,
            Align::Center,
        );
    }
}

/// 样式一: the icon leads a bold temperature with today's range; the
/// place and condition on the right; six hours below.
fn one(ink: &mut Ink, f: &Facts, m: &Frame) {
    let s = m.s;
    icon(
        ink,
        f.glyph,
        Rect::new(m.left - 3.0 * s, m.top - 3.0 * s, 44.0 * s, 44.0 * s),
    );
    let mut x = m.left + 46.0 * s;
    let tw = ink.width(&f.temp, 38.0 * s, SEMIBOLD) + 1.0;
    ink.text(
        &f.temp,
        Rect::new(x, m.top - 8.0 * s, tw, 52.0 * s),
        38.0 * s,
        Color::WHITE,
        SEMIBOLD,
        Align::Start,
    );
    x += tw + 7.0 * s;
    let (high, low) = (format!("最高 {}", f.high), format!("最低 {}", f.low));
    let range = ink
        .width(&high, NOTE * s, NORMAL)
        .max(ink.width(&low, NOTE * s, NORMAL))
        + 1.0;
    ink.text(
        &high,
        Rect::new(x, m.top + 3.0 * s, range, 15.0 * s),
        NOTE * s,
        white(NOTE_ALPHA),
        NORMAL,
        Align::Start,
    );
    ink.text(
        &low,
        Rect::new(x, m.top + 19.0 * s, range, 15.0 * s),
        NOTE * s,
        white(NOTE_ALPHA),
        NORMAL,
        Align::Start,
    );
    let limit = (m.right - (x + range + 10.0 * s)).max(0.0);
    city(
        ink,
        f,
        m.right,
        m.top + s,
        CITY * s,
        limit,
        1.0,
        SEMIBOLD,
        true,
    );
    ink.text(
        &f.condition,
        Rect::new(m.right - limit, m.top + 19.0 * s, limit, 15.0 * s),
        NOTE * s,
        white(NOTE_ALPHA),
        NORMAL,
        Align::End,
    );
    hours(ink, f, m);
}

/// 样式二: the place and a large thin temperature on the left, today on
/// the right, six hours below.
fn two(ink: &mut Ink, f: &Facts, m: &Frame) {
    let (s, width) = (m.s, m.right - m.left);
    city(
        ink,
        f,
        m.left,
        m.top - 2.0 * s,
        CITY * s,
        width * 0.55,
        1.0,
        SEMIBOLD,
        false,
    );
    ink.text(
        &f.temp,
        Rect::new(m.left - 2.0 * s, m.top + 5.0 * s, width * 0.6, 58.0 * s),
        43.0 * s,
        Color::WHITE,
        LIGHT,
        Align::Start,
    );
    icon(
        ink,
        f.glyph,
        Rect::new(m.right - 26.0 * s, m.top - 4.0 * s, 26.0 * s, 26.0 * s),
    );
    ink.text(
        &f.condition,
        Rect::new(
            m.right - width * 0.42,
            m.top + 25.0 * s,
            width * 0.42,
            16.0 * s,
        ),
        12.0 * s,
        Color::WHITE,
        MEDIUM,
        Align::End,
    );
    ink.text(
        &format!("最高 {}  最低 {}", f.high, f.low),
        Rect::new(
            m.right - width * 0.5,
            m.top + 41.0 * s,
            width * 0.5,
            15.0 * s,
        ),
        NOTE * s,
        white(NOTE_ALPHA),
        NORMAL,
        Align::End,
    );
    hours(ink, f, m);
}

/// 样式三: now on the left; the coming days with their ranges on the
/// right.
fn three(ink: &mut Ink, f: &Facts, m: &Frame) {
    let s = m.s;
    let split = m.left + 122.0 * s;
    city(
        ink,
        f,
        m.left,
        m.top - 2.0 * s,
        CITY * s,
        split - m.left - 10.0 * s,
        1.0,
        SEMIBOLD,
        false,
    );
    ink.text(
        &f.temp,
        Rect::new(m.left - 2.0 * s, m.top + 6.0 * s, split - m.left, 52.0 * s),
        38.0 * s,
        Color::WHITE,
        LIGHT,
        Align::Start,
    );
    icon(
        ink,
        f.glyph,
        Rect::new(m.left - s, m.top + 57.0 * s, 22.0 * s, 22.0 * s),
    );
    ink.text(
        &f.condition,
        Rect::new(
            m.left + 26.0 * s,
            m.top + 60.0 * s,
            split - m.left - 36.0 * s,
            16.0 * s,
        ),
        12.0 * s,
        Color::WHITE,
        MEDIUM,
        Align::Start,
    );
    if let Some(d) = f.data {
        ink.text(
            &format!("湿度 {}%", degrees(d.humidity)),
            Rect::new(
                m.left,
                m.bottom - 15.0 * s,
                split - m.left - 6.0 * s,
                14.0 * s,
            ),
            HOUR_LABEL * s,
            white(LABEL_ALPHA),
            NORMAL,
            Align::Start,
        );
    }
    ink.round(
        Rect::new(split - s, m.top + 2.0 * s, s, m.bottom - m.top - 4.0 * s),
        0.5 * s,
        white(0.16),
    );
    let x = split + 11.0 * s;
    let row = (m.bottom - m.top) / 3.0;
    let days = f.data.map_or(&[][..], |d| &d.days[..d.days.len().min(3)]);
    let (mut low, mut high) = days.iter().fold((1000.0_f64, -1000.0_f64), |(l, h), d| {
        (l.min(d.low), h.max(d.high))
    });
    if let Some(d) = f
        .data
        .filter(|d| !days.is_empty() && d.temperature >= low - 30.0 && d.temperature <= high + 30.0)
    {
        low = low.min(d.temperature);
        high = high.max(d.temperature);
    }
    let span = (high - low).max(1.0);
    for (i, name) in ["今天", "明天", "后天"].iter().enumerate() {
        let day = days.get(i);
        let middle = m.top + row * i as f32 + row / 2.0;
        let (alpha, weight) = if i == 0 {
            (1.0, MEDIUM)
        } else {
            (0.82, NORMAL)
        };
        ink.text(
            name,
            Rect::new(x, middle - 8.0 * s, 30.0 * s, 16.0 * s),
            12.0 * s,
            white(alpha),
            weight,
            Align::Start,
        );
        if let Some(d) = day {
            icon(
                ink,
                glyph(d.condition.code, true),
                Rect::new(
                    x + 31.0 * s,
                    middle - 11.0 * s,
                    HOUR_ICON * s,
                    HOUR_ICON * s,
                ),
            );
        }
        let lo = day.map_or_else(|| "--".into(), |d| format!("{}°", degrees(d.low)));
        ink.text(
            &lo,
            Rect::new(x + 54.0 * s, middle - 8.0 * s, 27.0 * s, 16.0 * s),
            12.0 * s,
            white(0.72),
            NORMAL,
            Align::End,
        );
        let (bar_left, bar_right) = (x + 87.0 * s, m.right - 31.0 * s);
        let bar = bar_right - bar_left;
        ink.round(
            Rect::new(bar_left, middle - 2.5 * s, bar.max(0.0), 5.0 * s),
            2.5 * s,
            white(0.2),
        );
        if let (Some(d), true) = (day, bar > 0.0) {
            let from = ((d.low - low) / span) as f32;
            let to = ((d.high - low) / span) as f32;
            ink.round(
                Rect::new(
                    bar_left + bar * from,
                    middle - 2.5 * s,
                    (5.0 * s).max(bar * (to - from)),
                    5.0 * s,
                ),
                2.5 * s,
                SUN,
            );
            if let (0, Some(now)) = (i, f.data) {
                let at = bar_left + bar * ((now.temperature - low) / span).clamp(0.0, 1.0) as f32;
                ink.disc(
                    Point::new(at, middle),
                    4.0 * s,
                    Color::rgb(0x20, 0x30, 0x4a).with_alpha(0.55),
                );
                ink.disc(Point::new(at, middle), 2.6 * s, Color::WHITE);
            }
        }
        let hi = day.map_or_else(|| "--".into(), |d| format!("{}°", degrees(d.high)));
        ink.text(
            &hi,
            Rect::new(m.right - 28.0 * s, middle - 8.5 * s, 28.0 * s, 17.0 * s),
            HOUR_VALUE * s,
            Color::WHITE,
            MEDIUM,
            Align::End,
        );
    }
}

/// 样式四: a compact header and the next six hours as a curve.
fn four(ink: &mut Ink, f: &Facts, m: &Frame) {
    let (s, width) = (m.s, m.right - m.left);
    let tw = ink.width(&f.temp, 40.0 * s, LIGHT) + 1.0;
    ink.text(
        &f.temp,
        Rect::new(m.left - 2.0 * s, m.top - 13.0 * s, tw, 54.0 * s),
        40.0 * s,
        Color::WHITE,
        LIGHT,
        Align::Start,
    );
    let text_left = m.left + tw + 6.0 * s;
    let text_width = (m.right - 96.0 * s - text_left).max(0.0);
    ink.text(
        &f.condition,
        Rect::new(text_left, m.top, text_width, 17.0 * s),
        CITY * s,
        Color::WHITE,
        SEMIBOLD,
        Align::Start,
    );
    city(
        ink,
        f,
        text_left,
        m.top + 18.0 * s,
        NOTE * s,
        text_width,
        NOTE_ALPHA,
        NORMAL,
        false,
    );
    icon(
        ink,
        f.glyph,
        Rect::new(m.right - 28.0 * s, m.top - 4.0 * s, 28.0 * s, 28.0 * s),
    );
    ink.text(
        &format!("{} / {}", f.high, f.low),
        Rect::new(m.right - 90.0 * s, m.top + 27.0 * s, 90.0 * s, 14.0 * s),
        HOUR_LABEL * s,
        white(NOTE_ALPHA),
        NORMAL,
        Align::End,
    );
    let hours = f.data.map_or(&[][..], |d| &d.hours[..d.hours.len().min(6)]);
    let column = width / 6.0;
    let label_top = m.bottom - 13.0 * s;
    let (plot_top, plot_bottom) = (m.top + 62.0 * s, label_top - 7.0 * s);
    if hours.len() < 2 {
        let note = if f.data.is_some() {
            "暂无逐小时预报"
        } else {
            &f.condition
        };
        ink.text(
            note,
            Rect::new(
                m.left,
                f32::midpoint(plot_top, plot_bottom) - 8.0 * s,
                width,
                16.0 * s,
            ),
            NOTE * s,
            white(0.7),
            NORMAL,
            Align::Center,
        );
        return;
    }
    let (low, high) = hours.iter().fold((1000.0_f64, -1000.0_f64), |(l, h), x| {
        (l.min(x.temperature), h.max(x.temperature))
    });
    let span = (high - low).max(2.0);
    let middle = f64::midpoint(high, low);
    let px = |i: f32| m.left + column * (i + 0.5);
    let py = |v: f64| {
        f32::midpoint(plot_top, plot_bottom)
            - ((v - middle) / span) as f32 * (plot_bottom - plot_top)
    };
    let n = hours.len() as i32;
    let value = |i: i32| hours[i.clamp(0, n - 1) as usize].temperature;
    // A Catmull-Rom curve through the points, in short segments.
    let mut curve = Vec::new();
    let steps = 10;
    for i in 0..n - 1 {
        let last = if i + 2 == n { steps } else { steps - 1 };
        for step in 0..=last {
            let t = f64::from(step) / f64::from(steps);
            let (a, b, c, d) = (value(i - 1), value(i), value(i + 1), value(i + 2));
            let v = 0.5
                * ((2.0 * b)
                    + (-a + c) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t
                    + (-a + 3.0 * b - 3.0 * c + d) * t * t * t);
            curve.push(Point::new(
                px(i as f32 + t as f32),
                py(v.clamp(low - span * 0.15, high + span * 0.15)),
            ));
        }
    }
    let mut area = curve.clone();
    area.push(Point::new(px((n - 1) as f32), label_top - s));
    area.push(Point::new(px(0.0), label_top - s));
    ink.polygon(&area, white(0.1));
    for pair in curve.windows(2) {
        ink.line(pair[0], pair[1], 1.8 * s, white(0.92), true);
    }
    for (i, h) in hours.iter().enumerate() {
        let (x, y) = (px(i as f32), py(h.temperature));
        let dot = if i == 0 { 3.6 * s } else { 2.6 * s };
        if i == 0 {
            ink.disc(Point::new(x, y), dot + 2.0 * s, white(0.28));
        }
        ink.disc(Point::new(x, y), dot, Color::WHITE);
        ink.text(
            &format!("{}°", degrees(h.temperature)),
            Rect::new(x - column / 2.0, y - 19.0 * s, column, 14.0 * s),
            HOUR_LABEL * s,
            Color::WHITE,
            MEDIUM,
            Align::Center,
        );
        ink.text(
            &hour_label(i, h),
            Rect::new(x - column / 2.0, label_top, column, 13.0 * s),
            10.0 * s,
            white(LABEL_ALPHA),
            NORMAL,
            Align::Center,
        );
    }
}

/// Draws `reading` in `style` (1–4). `title` names the place when no
/// reading has come; `auto`: it is 自动定位.
pub fn draw(
    host: &dyn Host,
    scene: &mut Scene,
    size: Size,
    reading: &Reading,
    title: &str,
    auto: bool,
    style: u8,
) {
    let note = status(reading);
    let m = frame(size, !note.is_empty());
    let f = facts(reading, title, auto);
    let mut ink = Ink { scene, host };
    match style {
        2 => two(&mut ink, &f, &m),
        3 => three(&mut ink, &f, &m),
        4 => four(&mut ink, &f, &m),
        _ => one(&mut ink, &f, &m),
    }
    if !note.is_empty() {
        ink.text(
            note,
            Rect::new(m.left, m.floor - 13.0 * m.s, m.right - m.left, 11.0 * m.s),
            8.0 * m.s,
            STATUS,
            NORMAL,
            Align::Center,
        );
    }
}
