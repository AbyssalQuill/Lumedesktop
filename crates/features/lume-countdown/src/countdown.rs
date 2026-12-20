//! The widget: its own file beside the panel's (`<panel file>.event`), its
//! three styles (`platform/windows/countdown/countdown_view.cpp`) and the
//! panel around them.

use std::path::{Path, PathBuf};

use lume_calendar::Date;
use lume_geometry::{Rect, Size};
use lume_platform::Host;
use lume_scene::{Align, Color, Op, Scene, TextStyle};
use lume_widget::panel::{self, Content, Panel};
use serde_json::{Value, json};

use crate::event::{self, Event, Preset, Reading};

const WEEKDAYS: [&str; 7] = [
    "星期日",
    "星期一",
    "星期二",
    "星期三",
    "星期四",
    "星期五",
    "星期六",
];
const STYLES: [&str; 3] = ["样式一", "样式二", "样式三"];

/// Colours: the text, and the third style's number (both white by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// 1 a 320 × 152 strip, 2 and 3 squares.
    pub style: u8,
    pub color: u32,
    pub alpha: u8,
    pub accent: u32,
    pub accent_alpha: u8,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            style: 1,
            color: 0x00ff_ffff,
            alpha: 255,
            accent: 0x00ff_ffff,
            accent_alpha: 255,
        }
    }
}

#[derive(Debug)]
pub struct Countdown {
    file: PathBuf,
    pub event: Event,
    pub look: Look,
}

fn read(v: &Value) -> (Event, Look) {
    let mut event = Event::default();
    let mut look = Look::default();
    let Some(o) = v.as_object() else {
        return (event, look);
    };
    let int = |k: &str, lo: i64, hi: i64| {
        o.get(k)
            .and_then(Value::as_i64)
            .filter(|n| (lo..=hi).contains(n))
    };
    if let Some(p) = o
        .get("preset")
        .and_then(Value::as_str)
        .and_then(Preset::parse)
    {
        event.preset = p;
    }
    if let Some(t) = o
        .get("title")
        .and_then(Value::as_str)
        .filter(|t| t.len() <= event::TITLE_LIMIT)
    {
        t.clone_into(&mut event.title);
    }
    if let Some(d) = int("date", 0, i64::from(event::LATEST)) {
        event.date = d as i32;
    }
    if let Some(b) = o.get("yearly").and_then(Value::as_bool) {
        event.yearly = b;
    }
    if let Some(b) = o.get("countUp").and_then(Value::as_bool) {
        event.count_up = b;
    }
    if let Some(n) = int("style", 1, 3) {
        look.style = n as u8;
    }
    if let Some(n) = int("color", 0, 0x00ff_ffff) {
        look.color = n as u32;
    }
    if let Some(n) = int("alpha", 0, 255) {
        look.alpha = n as u8;
    }
    if let Some(n) = int("accent", 0, 0x00ff_ffff) {
        look.accent = n as u32;
    }
    if let Some(n) = int("accentAlpha", 0, 255) {
        look.accent_alpha = n as u8;
    }
    (event, look)
}

impl Countdown {
    /// The settings kept beside the panel file `panel`.
    pub fn open(panel: &Path) -> Self {
        let mut file = panel.as_os_str().to_owned();
        file.push(".event");
        let file = PathBuf::from(file);
        let (event, look) = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| read(&v))
            .unwrap_or_default();
        Self { file, event, look }
    }

    pub fn save(&self) {
        let v = json!({
            "version": 1, "preset": self.event.preset.name(), "title": self.event.title,
            "date": self.event.date, "yearly": self.event.yearly, "countUp": self.event.count_up,
            "style": self.look.style, "color": self.look.color, "alpha": self.look.alpha,
            "accent": self.look.accent, "accentAlpha": self.look.accent_alpha,
        });
        if let Err(e) = panel::write_json(&self.file, &v) {
            eprintln!("[lume] countdown not saved: {e}");
        }
    }

    pub fn reading(&self, host: &dyn Host) -> Reading {
        event::read(&self.event, today(host))
    }
}

fn today(host: &dyn Host) -> Date {
    let t = host.local_time();
    Date::new(i32::from(t.year), i32::from(t.month), i32::from(t.day))
}

/// "还有", "已过去", "就是今天"…
pub fn lead(r: &Reading) -> &'static str {
    match (r.target, r.days) {
        (None, _) => "未设置",
        (_, d) if d > 0 => "还有",
        (_, d) if d < 0 => "已过去",
        _ if r.count_up => "第一天",
        _ => "就是今天",
    }
}

pub fn long_date(d: Date) -> String {
    let weekday = d
        .weekday()
        .map_or(String::new(), |w| format!(" {}", WEEKDAYS[w as usize]));
    format!("{}年{}月{}日{weekday}", d.year, d.month, d.day)
}

fn rgb(c: u32) -> Color {
    Color::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

struct Pen<'a> {
    host: &'a dyn Host,
    scene: &'a mut Scene,
}

impl Pen<'_> {
    fn width(&self, text: &str, size: f32, weight: u16) -> f32 {
        let style = TextStyle {
            size,
            weight,
            ..TextStyle::default()
        };
        self.host.text_ink(text, &style).width
    }

    /// The largest size up to `size` at which `text` fits `width`.
    fn fitted(&self, text: &str, size: f32, width: f32, weight: u16) -> f32 {
        let measured = self.width(text, size, weight);
        if measured > width && measured > 0.0 {
            size * width / measured
        } else {
            size
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        text: &str,
        rect: Rect,
        size: f32,
        color: Color,
        alpha: f32,
        weight: u16,
        align: Align,
    ) {
        self.scene.push(Op::Text {
            rect,
            text: text.to_owned(),
            style: TextStyle {
                size,
                weight,
                color: color.with_alpha(alpha),
                align,
                ..TextStyle::default()
            },
        });
    }
}

/// Draws a reading into a `size` panel (`DrawCountdown`).
pub fn draw(host: &dyn Host, scene: &mut Scene, size: Size, r: &Reading, look: &Look) {
    let (width, height) = (size.width, size.height);
    let style = look.style.clamp(1, 3);
    let design = if style == 1 { 320.0 } else { 152.0 };
    let k = (width / design).min(height / 152.0).clamp(0.45, 4.0);
    let (left, top) = ((width - design * k) / 2.0, (height - 152.0 * k) / 2.0);
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::new(left + x * k, top + y * k, w * k, h * k);
    let (color, accent) = (rgb(look.color), rgb(look.accent));
    let (a, aa) = (
        f32::from(look.alpha) / 255.0,
        f32::from(look.accent_alpha) / 255.0,
    );
    let lead = lead(r);
    let today = r.target.is_some() && r.days == 0 && !r.count_up;
    let days = match r.target {
        None => "--".to_owned(),
        Some(_) if today => "0".to_owned(),
        Some(_) => r.days.abs().to_string(),
    };
    let date = r
        .target
        .map_or_else(|| "在设置中选择日期".to_owned(), long_date);
    let mut pen = Pen { host, scene };
    // The title in bold with what is counted after it, as one centred line;
    // a long title is set smaller rather than cut.
    let heading = |pen: &mut Pen, y: f32, size: f32, maximum: f32| {
        let gap = size * 0.36;
        let lead_w = pen.width(lead, size, 400);
        let mut title_size = size;
        let mut title_w = pen.width(&r.title, title_size, 700);
        if title_w + gap + lead_w > maximum && title_w > 0.0 {
            title_size *= ((maximum - gap - lead_w) / title_w).max(0.6);
            title_w = pen.width(&r.title, title_size, 700);
        }
        let x = (width - (title_w + gap + lead_w)) / 2.0;
        let row = size * 1.5;
        pen.text(
            &r.title,
            Rect::new(x, y, title_w + 2.0, row),
            title_size,
            color,
            a,
            700,
            Align::Start,
        );
        pen.text(
            lead,
            Rect::new(x + title_w + gap, y, lead_w + 2.0, row),
            size,
            color,
            0.92 * a,
            400,
            Align::Start,
        );
    };
    match style {
        1 => {
            heading(&mut pen, top + 15.0 * k, 15.5 * k, 280.0 * k);
            let s = pen.fitted(&days, 62.0 * k, 270.0 * k, 700);
            pen.text(
                &days,
                at(20.0, 36.0, 280.0, 78.0),
                s,
                color,
                a,
                700,
                Align::Center,
            );
            let s = pen.fitted(&date, 13.0 * k, 280.0 * k, 400);
            pen.text(
                &date,
                at(20.0, 116.0, 280.0, 20.0),
                s,
                color,
                0.9 * a,
                400,
                Align::Center,
            );
        }
        2 => {
            heading(&mut pen, top + 17.0 * k, 12.5 * k, 132.0 * k);
            let s = pen.fitted(&days, 54.0 * k, 130.0 * k, 700);
            pen.text(
                &days,
                at(8.0, 38.0, 136.0, 72.0),
                s,
                color,
                a,
                700,
                Align::Center,
            );
            let s = pen.fitted(&date, 10.5 * k, 136.0 * k, 400);
            pen.text(
                &date,
                at(8.0, 116.0, 136.0, 18.0),
                s,
                color,
                0.9 * a,
                400,
                Align::Center,
            );
        }
        _ => {
            // Set to the left: the title, the number in the accent colour,
            // what it counts and the date beneath.
            pen.scene.push(Op::RoundedRect {
                rect: at(16.0, 20.0, 6.0, 6.0),
                radius: 3.0 * k,
                fill: accent.with_alpha(aa),
            });
            let s = pen.fitted(&r.title, 12.5 * k, 108.0 * k, 700);
            pen.text(
                &r.title,
                at(28.0, 13.0, 110.0, 20.0),
                s,
                color,
                a,
                700,
                Align::Start,
            );
            let s = pen.fitted(&days, 46.0 * k, 104.0 * k, 600);
            let number_w = pen.width(&days, s, 600);
            pen.text(
                &days,
                at(14.0, 40.0, 124.0, 60.0),
                s,
                accent,
                aa,
                600,
                Align::Start,
            );
            pen.text(
                "天",
                Rect::new(
                    left + 14.0 * k + number_w + 5.0 * k,
                    top + 72.0 * k,
                    20.0 * k,
                    18.0 * k,
                ),
                11.0 * k,
                accent,
                aa,
                600,
                Align::Start,
            );
            pen.text(
                lead,
                at(16.0, 102.0, 120.0, 14.0),
                10.0 * k,
                accent,
                0.92 * aa,
                600,
                Align::Start,
            );
            let short = r.target.map_or(date.clone(), |t| {
                format!("{}/{}/{}", t.year, t.month, t.day)
            });
            let s = pen.fitted(&short, 10.0 * k, 122.0 * k, 400);
            pen.text(
                &short,
                at(16.0, 120.0, 124.0, 14.0),
                s,
                color,
                0.6 * a,
                400,
                Align::Start,
            );
        }
    }
}

impl Content for Countdown {
    const NAME: &'static str = "countdown";
    const CREATE: Option<&'static str> = Some("新建倒数日");

    fn styles(&self) -> (&'static str, &'static [&'static str]) {
        ("倒数日样式", &STYLES)
    }

    fn style(&self) -> usize {
        usize::from(self.look.style.clamp(1, 3) - 1)
    }

    fn set_style(&mut self, style: usize) {
        self.look.style = (style.min(2) + 1) as u8;
        self.save();
    }

    fn square(&self) -> bool {
        self.look.style != 1
    }

    fn draw(&self, host: &dyn Host, scene: &mut Scene, size: Size) {
        draw(host, scene, size, &self.reading(host), &self.look);
    }

    /// The count is of days: draw again just after midnight.
    fn next_tick(&self, host: &dyn Host) -> Option<f64> {
        let t = host.local_time();
        let gone = f64::from(t.hour) * 3600.0
            + f64::from(t.minute) * 60.0
            + f64::from(t.second)
            + f64::from(t.millis) / 1000.0;
        Some(86_400.0 - gone + 1.0)
    }

    fn reset(&mut self) {
        let style = self.look.style;
        self.look = Look {
            style,
            ..Look::default()
        };
        self.save();
    }

    fn open(panel: &Path) -> Self {
        Countdown::open(panel)
    }

    fn fresh(panel: &Path) -> Self {
        let mut c = Countdown::open(panel);
        c.event = Event::default();
        c.look = Look::default();
        c.save();
        c
    }
}

/// A countdown on the desktop, kept at `path` (the panel) and `path.event`.
pub type CountdownWidget = Panel<Countdown>;
