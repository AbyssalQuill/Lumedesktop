//! The performance widget, 性能 (`platform/windows/performance`,
//! `apps/shell/performance_session.cpp`): CPU, memory, GPU and the
//! network, read about once a second while it is on the desktop.
//!
//! - 样式一: four meters in two columns (the strip, or larger).
//! - 样式二: three ring gauges open at the bottom, the rates below.
//! - 样式三: three nested rings and the readings in a column (square).
//!
//! The style and its colour are kept beside the panel file, in
//! `performance-preferences.json.look`, as the original did.

use std::path::{Path, PathBuf};

use lume_geometry::{Point, Rect, Size};
use lume_platform::Host;
use lume_platform::performance::Snapshot;
use lume_scene::{Align, Color, Op, Scene, TextStyle};
use lume_widget::look::ring;
use lume_widget::panel::{self, Content, Panel};
use serde_json::{Value, json};

const STYLES: [&str; 3] = ["样式一", "样式二", "样式三"];
const CPU: Color = Color::rgb(0x58, 0xb3, 0xff);
const GPU: Color = Color::rgb(0xff, 0xb4, 0x88);
const MEMORY: Color = Color::rgb(0x79, 0xe6, 0xb3);
const DOWN: Color = Color::rgb(0x8b, 0xca, 0xff);
const UP: Color = Color::rgb(0x9b, 0xe5, 0xcb);
const LIVE: Color = Color::rgb(0x79, 0xe6, 0xb3);
const FAILED: Color = Color::rgb(0xff, 0xb8, 0x75);
/// Ticks without a reading before it says 暂不可用.
const PATIENCE: u32 = 3;

/// The style (1–3) and the colour the gauges and rings are drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub style: u8,
    pub color: u32,
    pub alpha: u8,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            style: 1,
            color: 0x00ff_ffff,
            alpha: 255,
        }
    }
}

impl Look {
    fn ink(self, opacity: f32) -> Color {
        let c = self.color;
        Color::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
            .with_alpha(opacity * f32::from(self.alpha) / 255.0)
    }
}

/// "37%", or "--" without a reading.
pub fn percent(v: Option<f64>) -> String {
    v.filter(|v| v.is_finite()).map_or_else(
        || "--".into(),
        |v| format!("{}%", v.clamp(0.0, 100.0).round() as i32),
    )
}

/// "1.5 MB/s": one decimal under 10 (bytes aside), whole numbers above.
pub fn speed(v: Option<f64>) -> String {
    let Some(mut amount) = v.filter(|v| v.is_finite()).map(|v| v.max(0.0)) else {
        return "--".into();
    };
    let mut unit = 0;
    while amount >= 1024.0 && unit < 3 {
        amount /= 1024.0;
        unit += 1;
    }
    let digits = usize::from(amount < 10.0 && unit > 0);
    format!(
        "{amount:.digits$} {}",
        ["B/s", "KB/s", "MB/s", "GB/s"][unit]
    )
}

/// "7.9 / 16.0 GB".
pub fn memory(s: &Snapshot) -> String {
    if s.total_memory == 0 {
        return "--".into();
    }
    let gib = 1024.0 * 1024.0 * 1024.0;
    format!(
        "{:.1} / {:.1} GB",
        s.used_memory as f64 / gib,
        s.total_memory as f64 / gib
    )
}

#[derive(Debug)]
pub struct Performance {
    file: PathBuf,
    pub look: Look,
    pub sample: Option<Snapshot>,
    /// Ticks since the last reading.
    misses: u32,
}

impl Performance {
    fn file_for(panel: &Path) -> PathBuf {
        let mut f = panel.as_os_str().to_owned();
        f.push(".look");
        PathBuf::from(f)
    }

    fn read(file: PathBuf) -> Self {
        let v = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .unwrap_or(Value::Null);
        let int = |k: &str, lo: i64, hi: i64| {
            v.get(k)
                .and_then(Value::as_i64)
                .filter(|n| (lo..=hi).contains(n))
        };
        let d = Look::default();
        let look = Look {
            style: int("style", 1, 3).map_or(d.style, |s| s as u8),
            color: int("color", 0, 0x00ff_ffff).map_or(d.color, |c| c as u32),
            alpha: int("alpha", 0, 255).map_or(d.alpha, |a| a as u8),
        };
        Self {
            file,
            look,
            sample: None,
            misses: 0,
        }
    }

    fn save(&self) {
        let v = json!({ "version": 1, "style": self.look.style, "color": self.look.color, "alpha": self.look.alpha });
        if let Err(e) = panel::write_json(&self.file, &v) {
            eprintln!("[lume] performance style not saved: {e}");
        }
    }

    fn failed(&self) -> bool {
        self.sample.is_none() && self.misses >= PATIENCE
    }
}

struct Ink<'a> {
    scene: &'a mut Scene,
}

impl Ink<'_> {
    fn text(&mut self, s: &str, r: Rect, size: f32, color: Color, weight: u16, align: Align) {
        self.scene.push(Op::Text {
            rect: r,
            text: s.to_owned(),
            style: TextStyle {
                size,
                weight,
                color,
                align,
                ..TextStyle::default()
            },
        });
    }

    fn round(&mut self, r: Rect, radius: f32, fill: Color) {
        self.scene.push(Op::RoundedRect {
            rect: r,
            radius,
            fill,
        });
    }

    fn sector(&mut self, c: Point, inner: f32, outer: f32, from: f32, sweep: f32, fill: Color) {
        self.scene.push(Op::Path {
            path: ring(c, inner, outer, from, from + sweep),
            fill,
        });
    }

    fn dot(&mut self, c: Point, r: f32, degrees: f32, d: f32, fill: Color) {
        let a = degrees.to_radians();
        let at = Point::new(c.x + a.sin() * r - d / 2.0, c.y - a.cos() * r - d / 2.0);
        self.scene.push(Op::Ellipse {
            rect: Rect::new(at.x, at.y, d, d),
            fill,
        });
    }
}

fn white(a: f32) -> Color {
    Color::WHITE.with_alpha(a)
}

fn part(v: Option<f64>) -> Option<f32> {
    v.filter(|v| v.is_finite())
        .map(|v| (v.clamp(0.0, 100.0) / 100.0) as f32)
}

/// 样式一: four readings in two columns, each a label, its value, a meter
/// and a caption; the strip's own sizes below 196 high.
fn meters(ink: &mut Ink, size: Size, s: &Snapshot, sampled: bool, failed: bool) {
    let (w, h) = (size.width, size.height);
    let strip = h < 196.0;
    let (pad, gap, title_y, title_h) = if strip {
        (18.0, 22.0, 13.0, 18.0)
    } else {
        (21.0, 30.0, 19.0, 20.0)
    };
    let column = (w - 2.0 * pad - gap) / 2.0;
    ink.text(
        "性能",
        Rect::new(pad, title_y, column, title_h),
        if strip { 12.0 } else { 13.0 },
        white(1.0),
        600,
        Align::Start,
    );
    let state = if failed {
        "暂不可用"
    } else if sampled {
        "实时"
    } else {
        "采样中"
    };
    ink.text(
        state,
        Rect::new(w - pad - 84.0, title_y, 84.0, title_h),
        10.0,
        white(0.64),
        400,
        Align::End,
    );
    let status_w = if failed {
        40.0
    } else if sampled {
        20.0
    } else {
        30.0
    };
    let dot_y = title_y + if strip { 7.0 } else { 8.0 };
    ink.round(
        Rect::new(w - pad - status_w - 9.0, dot_y, 4.0, 4.0),
        2.0,
        if failed { FAILED } else { LIVE },
    );
    // The strip's rows, or the larger layout's (CSS: a 23.1 px value line,
    // 7 px gaps, a 4 px meter and a 12 px caption).
    let (first, row, block, value_h, value_size, label_size, meter_y, caption_y, caption_size) =
        if strip {
            let first = title_y + title_h + 7.0;
            (
                first,
                (h - first - 12.0 - 8.0) / 2.0,
                42.0,
                20.0,
                17.0,
                11.0,
                24.0,
                31.0,
                9.0,
            )
        } else {
            (
                55.0,
                (h - 38.0 - 20.0 - 16.0 - 16.0) / 2.0,
                53.1,
                23.1,
                21.0,
                12.0,
                30.1,
                41.1,
                10.0,
            )
        };
    let x2 = pad + column + gap;
    let y2 = first + row + if strip { 8.0 } else { 16.0 };
    let mut metric = |label: &str, v: Option<f64>, detail: &str, x: f32, y: f32, color: Color| {
        let y = y + ((row - block) / 2.0).max(0.0);
        let label_y = if strip { 4.0 } else { 6.1 };
        ink.text(
            label,
            Rect::new(x, y + label_y, column, if strip { 15.0 } else { 16.0 }),
            label_size,
            white(0.82),
            400,
            Align::Start,
        );
        ink.text(
            &percent(v),
            Rect::new(x, y, column, value_h),
            value_size,
            white(1.0),
            600,
            Align::End,
        );
        let p = part(v);
        ink.round(
            Rect::new(x, y + meter_y, column, 4.0),
            2.0,
            white(if p.is_some() { 0.16 } else { 0.064 }),
        );
        if let Some(p) = p {
            ink.round(Rect::new(x, y + meter_y, column * p, 4.0), 2.0, color);
        }
        let ch = if strip { 11.0 } else { 12.0 };
        ink.text(
            detail,
            Rect::new(x, y + caption_y, column, ch),
            caption_size,
            white(0.65),
            400,
            Align::Start,
        );
    };
    metric("CPU", s.cpu, "处理器使用率", pad, first, CPU);
    metric("GPU", s.gpu, "显卡使用率", x2, first, GPU);
    metric("内存", s.memory, &memory(s), pad, y2, MEMORY);
    // 网络: ↓ and ↑ with their rates.
    let (net_block, net_label_h, line1, line2, line_h, arrow, rate) = if strip {
        (42.0, 14.0, 15.0, 29.0, 13.0, 10.0, 11.0)
    } else {
        (55.8, 16.0, 22.0, 41.4, 14.4, 11.0, 12.0)
    };
    let ny = y2 + ((row - net_block) / 2.0).max(0.0);
    ink.text(
        "网络",
        Rect::new(x2, ny, column, net_label_h),
        label_size,
        white(0.82),
        400,
        Align::Start,
    );
    for (dy, mark, color, v) in [(line1, "↓", DOWN, s.download), (line2, "↑", UP, s.upload)] {
        ink.text(
            mark,
            Rect::new(x2, ny + dy, column, line_h),
            arrow,
            color,
            400,
            Align::Start,
        );
        ink.text(
            &speed(v),
            Rect::new(x2 + 12.0, ny + dy, column - 12.0, line_h),
            rate,
            white(1.0),
            550,
            Align::End,
        );
    }
}

/// 样式二: three gauges opening at the bottom (from half past seven round
/// to half past four), laid out on 320 × 152 and enlarged, centred.
fn gauges(ink: &mut Ink, size: Size, s: &Snapshot, look: Look) {
    let k = (size.width / 320.0)
        .min(size.height / 152.0)
        .clamp(0.45, 3.0);
    let (left, top) = (
        (size.width - 320.0 * k) / 2.0,
        (size.height - 152.0 * k) / 2.0,
    );
    let (radius, stroke) = (36.0 * k, 5.0 * k);
    let (inner, middle) = (radius - stroke, radius - stroke / 2.0);
    let (start, sweep) = (225.0, 270.0);
    let gauges: [(&str, Option<f64>, String); 3] = [
        ("CPU", s.cpu, String::new()),
        ("内存", s.memory, memory(s)),
        ("GPU", s.gpu, String::new()),
    ];
    for (i, (label, v, caption)) in gauges.into_iter().enumerate() {
        let c = Point::new(left + (58.0 + i as f32 * 102.0) * k, top + 56.0 * k);
        ink.sector(c, inner, radius, start, sweep, look.ink(0.18));
        if let Some(p) = part(v).filter(|p| *p > 0.004) {
            ink.sector(c, inner, radius, start, sweep * p, look.ink(1.0));
            ink.dot(c, middle, start, stroke, look.ink(1.0));
            ink.dot(c, middle, start + sweep * p, stroke, look.ink(1.0));
        }
        let wide = 2.0 * radius;
        ink.text(
            &percent(v),
            Rect::new(c.x - radius, c.y - 13.0 * k, wide, 22.0 * k),
            17.0 * k,
            white(1.0),
            600,
            Align::Center,
        );
        ink.text(
            label,
            Rect::new(c.x - radius, c.y + 9.0 * k, wide, 13.0 * k),
            9.5 * k,
            white(0.86),
            600,
            Align::Center,
        );
        if !caption.is_empty() {
            let r = Rect::new(c.x - 50.0 * k, c.y + radius + 3.0 * k, 100.0 * k, 13.0 * k);
            ink.text(&caption, r, 9.0 * k, white(0.62), 400, Align::Center);
        }
    }
    let rates = format!("↓ {}    ↑ {}", speed(s.download), speed(s.upload));
    let r = Rect::new(left + 16.0 * k, top + 125.0 * k, 288.0 * k, 15.0 * k);
    ink.text(&rates, r, 10.5 * k, white(0.82), 400, Align::Center);
}

/// 样式三: three nested rings filling clockwise from the top, and the
/// readings in a column below, all in the chosen colour; laid out on a
/// 152 square and enlarged, centred.
fn rings(ink: &mut Ink, size: Size, s: &Snapshot, look: Look) {
    let k = (size.width.min(size.height) / 152.0).clamp(0.5, 4.0);
    let (left, top) = (
        (size.width - 152.0 * k) / 2.0,
        (size.height - 152.0 * k) / 2.0,
    );
    let c = Point::new(left + 76.0 * k, top + 50.0 * k);
    let stroke = 6.5 * k;
    let readings = [("CPU", s.cpu), ("内存", s.memory), ("GPU", s.gpu)];
    for (i, (label, v)) in readings.into_iter().enumerate() {
        let outer = (38.0 - i as f32 * 9.5) * k;
        let (inner, middle) = (outer - stroke, outer - stroke / 2.0);
        ink.sector(c, inner, outer, 0.0, 360.0, look.ink(0.16));
        if let Some(p) = part(v).filter(|p| *p > 0.004) {
            ink.sector(c, inner, outer, 0.0, 360.0 * p, look.ink(1.0));
            if p < 0.996 {
                ink.dot(c, middle, 0.0, stroke, look.ink(1.0));
                ink.dot(c, middle, 360.0 * p, stroke, look.ink(1.0));
            }
        }
        let y = top + (97.0 + i as f32 * 15.5) * k;
        ink.text(
            &percent(v),
            Rect::new(left + 18.0 * k, y, 40.0 * k, 15.0 * k),
            11.5 * k,
            look.ink(1.0),
            600,
            Align::End,
        );
        ink.text(
            label,
            Rect::new(left + 68.0 * k, y + 1.5 * k, 70.0 * k, 13.0 * k),
            9.5 * k,
            look.ink(0.72),
            400,
            Align::Start,
        );
    }
}

/// Draws the widget in `size`.
pub fn draw(scene: &mut Scene, size: Size, sample: Option<&Snapshot>, failed: bool, look: Look) {
    let s = sample.copied().unwrap_or_default();
    let mut ink = Ink { scene };
    match look.style {
        2 => gauges(&mut ink, size, &s, look),
        3 => rings(&mut ink, size, &s, look),
        _ => meters(&mut ink, size, &s, sample.is_some(), failed),
    }
}

impl Content for Performance {
    const NAME: &'static str = "performance";
    const CREATE: Option<&'static str> = Some("新建性能");

    fn styles(&self) -> (&'static str, &'static [&'static str]) {
        ("性能样式", &STYLES)
    }

    fn style(&self) -> usize {
        usize::from(self.look.style.clamp(1, 3) - 1)
    }

    fn set_style(&mut self, style: usize) {
        self.look.style = (style.min(2) + 1) as u8;
        self.save();
    }

    fn square(&self) -> bool {
        self.look.style == 3
    }

    fn draw(&self, _host: &dyn Host, scene: &mut Scene, size: Size) {
        draw(scene, size, self.sample.as_ref(), self.failed(), self.look);
    }

    fn next_tick(&self, _host: &dyn Host) -> Option<f64> {
        Some(1.0)
    }

    fn tick(&mut self, host: &mut dyn Host) -> bool {
        let next = host.performance();
        self.misses = if next.is_some() { 0 } else { self.misses + 1 };
        let changed = next != self.sample || self.failed();
        self.sample = next.or(self.sample.filter(|_| self.misses < PATIENCE));
        changed
    }

    fn shown(&mut self, host: &mut dyn Host, on: bool) {
        if on {
            self.sample = host.performance();
        }
    }

    fn reset(&mut self) {
        self.look = Look {
            style: self.look.style,
            ..Look::default()
        };
        self.save();
    }

    fn open(panel: &Path) -> Self {
        Self::read(Self::file_for(panel))
    }

    fn fresh(panel: &Path) -> Self {
        let p = Self::read(PathBuf::new());
        let p = Self {
            file: Self::file_for(panel),
            ..p
        };
        p.save();
        p
    }
}

/// The performance widget on the desktop.
pub type PerformanceWidget = Panel<Performance>;

#[cfg(test)]
mod tests;
