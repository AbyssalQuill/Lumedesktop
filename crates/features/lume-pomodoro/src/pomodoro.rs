//! The widget: its file beside the panel's (`<panel file>.timer`), its two
//! styles (`platform/windows/pomodoro/pomodoro_view.cpp`) and its buttons
//! (`apps/shell/pomodoro_session.cpp`).

use std::path::{Path, PathBuf};

use lume_geometry::{Point, Rect, Size};
use lume_platform::Host;
use lume_scene::{Align, Color, Op, Scene, TextStyle};
use lume_widget::look::{polygon, ring};
use lume_widget::panel::{self, Content};
use serde_json::{Value, json};

use crate::timer::{Phase, Settings, Snapshot, Timer, clock};

const STYLES: [&str; 2] = ["样式一", "样式二"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// 1 a 320 × 152 strip, 2 a 152 square.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Toggle,
    Reset,
}

#[derive(Debug)]
pub struct Pomodoro {
    file: PathBuf,
    pub look: Look,
    pub timer: Timer,
    /// The day's finished sessions were counted on this day (epoch days).
    day: i32,
    hover: Option<Control>,
    pressed: Option<Control>,
}

fn today(host: &dyn Host) -> i32 {
    let t = host.local_time();
    lume_calendar::Date::new(i32::from(t.year), i32::from(t.month), i32::from(t.day))
        .days_since_epoch()
        .unwrap_or(0)
}

fn now_ms(host: &dyn Host) -> i64 {
    (host.now() * 1000.0) as i64
}

/// The design box of a style, scaled into the panel and centred.
fn fit(size: Size, style: u8) -> (f32, f32, f32) {
    let w = if style == 2 { 152.0 } else { 320.0 };
    let k = (size.width / w).min(size.height / 152.0).clamp(0.45, 4.0);
    (
        k,
        (size.width - w * k) / 2.0,
        (size.height - 152.0 * k) / 2.0,
    )
}

/// Where the buttons are for this style and size.
pub fn buttons(size: Size, style: u8) -> [(Control, Rect); 2] {
    let (k, left, top) = fit(size, style);
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::new(left + x * k, top + y * k, w * k, h * k);
    if style == 2 {
        [
            (Control::Toggle, at(12.0, 112.0, 28.0, 28.0)),
            (Control::Reset, at(112.0, 112.0, 28.0, 28.0)),
        ]
    } else {
        [
            (Control::Toggle, at(92.0, 116.0, 64.0, 24.0)),
            (Control::Reset, at(164.0, 116.0, 64.0, 24.0)),
        ]
    }
}

fn control_at(size: Size, style: u8, at: Point) -> Option<Control> {
    buttons(size, style)
        .into_iter()
        .find(|(_, r)| r.contains(at))
        .map(|(c, _)| c)
}

impl Pomodoro {
    fn file_for(panel: &Path) -> PathBuf {
        let mut f = panel.as_os_str().to_owned();
        f.push(".timer");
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
        let flag = |k: &str| v.get(k).and_then(Value::as_bool);
        let d = Settings::default();
        let settings = Settings {
            focus: int("focus", 1, 120).unwrap_or(d.focus),
            short_break: int("shortBreak", 1, 60).unwrap_or(d.short_break),
            long_break: int("longBreak", 1, 60).unwrap_or(d.long_break),
            rounds: int("rounds", 2, 8).unwrap_or(d.rounds),
            auto_start: flag("autoStart").unwrap_or(d.auto_start),
            sound: flag("sound").unwrap_or(d.sound),
        };
        let mut look = Look::default();
        if let Some(style) = int("style", 1, 3) {
            // Version 1 had a flip clock as style 2 and the square as 3.
            let style = if int("version", 1, 2).unwrap_or(1) < 2 {
                if style == 3 { 2 } else { 1 }
            } else {
                style
            };
            if style <= 2 {
                look.style = style as u8;
            }
        }
        look.color = int("color", 0, 0x00ff_ffff).map_or(look.color, |c| c as u32);
        look.alpha = int("alpha", 0, 255).map_or(look.alpha, |a| a as u8);
        let mut timer = Timer::new(settings);
        timer.set_completed(int("completed", 0, 10_000).unwrap_or(0));
        Self {
            file,
            look,
            timer,
            day: int("day", 0, 3_000_000).unwrap_or(0) as i32,
            hover: None,
            pressed: None,
        }
    }

    fn save(&self) {
        let s = self.timer.settings();
        let v = json!({
            "version": 2, "focus": s.focus, "shortBreak": s.short_break, "longBreak": s.long_break,
            "rounds": s.rounds, "autoStart": s.auto_start, "sound": s.sound,
            "style": self.look.style, "color": self.look.color, "alpha": self.look.alpha,
            "completed": self.timer.state().completed, "day": self.day,
        });
        if let Err(e) = panel::write_json(&self.file, &v) {
            eprintln!("[lume] tomato timer not saved: {e}");
        }
    }

    /// Keeps the day's count, starting again on a new day.
    fn keep_count(&mut self, host: &dyn Host) {
        let day = today(host);
        if day != self.day {
            self.day = day;
            self.timer.new_day();
            self.save();
        }
    }
}

fn rgb(c: u32) -> Color {
    Color::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn text(
    scene: &mut Scene,
    value: &str,
    rect: Rect,
    size: f32,
    color: Color,
    weight: u16,
    align: Align,
) {
    scene.push(Op::Text {
        rect,
        text: value.to_owned(),
        style: TextStyle {
            size,
            weight,
            color,
            align,
            ..TextStyle::default()
        },
    });
}

fn fitted(host: &dyn Host, value: &str, size: f32, width: f32, weight: u16) -> f32 {
    let style = TextStyle {
        size,
        weight,
        ..TextStyle::default()
    };
    let measured = host.text_ink(value, &style).width;
    if measured > width && measured > 0.0 {
        size * width / measured
    } else {
        size
    }
}

/// Play, pause and reset glyphs, centred in a button.
fn glyph(scene: &mut Scene, control: Control, running: bool, r: Rect, color: Color) {
    let c = r.center();
    let u = r.width().min(r.height()) / 24.0;
    let p = |x: f32, y: f32| Point::new(c.x + x * u, c.y + y * u);
    match control {
        Control::Toggle if running => {
            for x in [-4.4, 1.2] {
                scene.push(Op::RoundedRect {
                    rect: Rect::new(c.x + x * u, c.y - 5.0 * u, 3.2 * u, 10.0 * u),
                    radius: u,
                    fill: color,
                });
            }
        }
        Control::Toggle => scene.push(Op::Path {
            path: polygon(&[p(-3.2, -5.2), p(5.2, 0.0), p(-3.2, 5.2)]),
            fill: color,
        }),
        Control::Reset => {
            scene.push(Op::Path {
                path: ring(c, 3.9 * u, 5.5 * u, 45.0, 285.0),
                fill: color,
            });
            let a = 45f32.to_radians();
            let (ax, ay) = (c.x + a.sin() * 4.7 * u, c.y - a.cos() * 4.7 * u);
            let q = |x: f32, y: f32| Point::new(ax + x * u, ay + y * u);
            scene.push(Op::Path {
                path: polygon(&[q(-3.6, -2.8), q(2.4, -1.0), q(-1.4, 3.2)]),
                fill: color,
            });
        }
    }
}

/// Draws a timer's state into a `size` panel (`DrawPomodoro`).
pub fn draw(
    host: &dyn Host,
    scene: &mut Scene,
    size: Size,
    s: &Snapshot,
    look: &Look,
    hover: Option<Control>,
    pressed: Option<Control>,
) {
    let style = look.style.clamp(1, 2);
    let (k, left, top) = fit(size, style);
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::new(left + x * k, top + y * k, w * k, h * k);
    let color = rgb(look.color);
    let a = f32::from(look.alpha) / 255.0;
    let tint = |alpha: f32| color.with_alpha(alpha * a);
    let time = clock(s.remaining);
    let state = |c: Control| {
        if pressed == Some(c) {
            2.0
        } else if hover == Some(c) {
            1.0
        } else {
            0.0
        }
    };
    let toggle_word = if s.running {
        "暂停"
    } else if s.fresh() {
        "开始"
    } else {
        "继续"
    };
    if style == 1 {
        // The time as large as the strip allows, two small buttons under it.
        let heading = format!("{} · 第 {} / {} 轮", s.phase.name(), s.round, s.rounds);
        text(
            scene,
            &heading,
            at(20.0, 8.0, 280.0, 16.0),
            10.5 * k,
            tint(0.6),
            600,
            Align::Center,
        );
        let size_t = fitted(host, &time, 84.0 * k, 292.0 * k, 700);
        text(
            scene,
            &time,
            at(10.0, 14.0, 300.0, 104.0),
            size_t,
            tint(1.0),
            700,
            Align::Center,
        );
        for (control, r) in buttons(size, style) {
            let primary = control == Control::Toggle;
            scene.push(Op::RoundedRect {
                rect: r,
                radius: r.height() / 2.0,
                fill: tint(if primary { 0.22 } else { 0.1 } + state(control) * 0.08),
            });
            let label = if primary { toggle_word } else { "重置" };
            let inner = Rect::new(r.x(), r.y() + 3.0 * k, r.width(), r.height() - 6.0 * k);
            text(
                scene,
                label,
                inner,
                11.0 * k,
                tint(if primary { 1.0 } else { 0.8 }),
                600,
                Align::Center,
            );
        }
        return;
    }
    // The square: what to do, the time, and a row of start, rounds, reset.
    let focus = s.phase == Phase::Focus;
    let title = if s.running {
        format!("{}中", s.phase.name())
    } else if s.fresh() {
        format!("开始{}", if focus { "专注" } else { "休息" })
    } else {
        "已暂停".to_owned()
    };
    text(
        scene,
        &title,
        at(8.0, 18.0, 136.0, 18.0),
        12.0 * k,
        tint(0.92),
        400,
        Align::Center,
    );
    let size_t = fitted(host, &time, 40.0 * k, 126.0 * k, 700);
    text(
        scene,
        &time,
        at(8.0, 38.0, 136.0, 60.0),
        size_t,
        tint(1.0),
        700,
        Align::Center,
    );
    // A circle per round, filled once its focus session is done.
    let (dot, gap) = (7.0 * k, 4.5 * k);
    let total = s.rounds as f32 * dot + (s.rounds - 1) as f32 * gap;
    for i in 0..s.rounds {
        let cx = left + 76.0 * k - total / 2.0 + i as f32 * (dot + gap) + dot / 2.0;
        let c = Point::new(cx, top + 126.0 * k);
        let done = i < s.round - 1 || (!focus && i < s.round);
        if done {
            scene.push(Op::Ellipse {
                rect: Rect::from_center(c, Size::square(dot)),
                fill: tint(0.9),
            });
        } else {
            let alpha = if i == s.round - 1 { 0.95 } else { 0.6 };
            scene.push(Op::Path {
                path: ring(c, dot / 2.0 - 1.1 * k, dot / 2.0, 0.0, 360.0),
                fill: tint(alpha),
            });
        }
    }
    for (control, r) in buttons(size, style) {
        let st = state(control);
        if st > 0.0 {
            scene.push(Op::Ellipse {
                rect: r,
                fill: tint(if st == 2.0 { 0.24 } else { 0.13 }),
            });
        }
        let alpha = if control == Control::Toggle {
            0.95
        } else {
            0.75
        };
        glyph(scene, control, s.running, r, tint(alpha));
    }
}

impl Content for Pomodoro {
    const NAME: &'static str = "pomodoro";
    const CREATE: Option<&'static str> = Some("新建番茄钟");

    fn styles(&self) -> (&'static str, &'static [&'static str]) {
        ("番茄钟样式", &STYLES)
    }

    fn style(&self) -> usize {
        usize::from(self.look.style.clamp(1, 2) - 1)
    }

    fn set_style(&mut self, style: usize) {
        self.look.style = (style.min(1) + 1) as u8;
        self.save();
    }

    fn square(&self) -> bool {
        self.look.style == 2
    }

    fn draw(&self, host: &dyn Host, scene: &mut Scene, size: Size) {
        draw(
            host,
            scene,
            size,
            &self.timer.state(),
            &self.look,
            self.hover,
            self.pressed,
        );
    }

    /// While it runs, a tick each quarter second (the digits change once a
    /// second); stopped, once at midnight for the day's count.
    fn next_tick(&self, host: &dyn Host) -> Option<f64> {
        if self.timer.state().running {
            return Some(0.25);
        }
        let t = host.local_time();
        let gone = f64::from(t.hour) * 3600.0 + f64::from(t.minute) * 60.0 + f64::from(t.second);
        Some(86_400.0 - gone + 1.0)
    }

    fn interactive_at(&self, at: Point, size: Size) -> bool {
        control_at(size, self.look.style, at).is_some()
    }

    fn hover(&mut self, at: Option<Point>, size: Size) -> bool {
        let over = at.and_then(|p| control_at(size, self.look.style, p));
        std::mem::replace(&mut self.hover, over) != over
    }

    fn press(&mut self, at: Option<Point>, size: Size) -> bool {
        let on = at.and_then(|p| control_at(size, self.look.style, p));
        std::mem::replace(&mut self.pressed, on) != on
    }

    fn click(&mut self, host: &mut dyn Host, at: Point, size: Size) -> bool {
        let released = control_at(size, self.look.style, at);
        if released.is_none() || released != self.pressed {
            return false;
        }
        let now = now_ms(host);
        match released {
            Some(Control::Toggle) => self.timer.toggle(now),
            Some(Control::Reset) => {
                self.timer.reset(false);
                self.save();
            }
            None => {}
        }
        true
    }

    fn tick(&mut self, host: &mut dyn Host) -> bool {
        self.keep_count(host);
        let before = self.timer.state();
        if self.timer.advance(now_ms(host)) {
            if self.timer.settings().sound {
                host.chime();
            }
            self.save();
            return true;
        }
        before.running || before != self.timer.state()
    }

    /// Hidden, the timer stops where it is rather than running unseen.
    fn shown(&mut self, host: &mut dyn Host, on: bool) {
        if !on && self.timer.state().running {
            self.timer.pause(now_ms(host));
        }
        if on {
            self.keep_count(host);
        }
    }

    fn reset(&mut self) {
        let style = self.look.style;
        self.look = Look {
            style,
            ..Look::default()
        };
        self.timer = Timer::new(Settings::default());
        self.save();
    }

    fn extra_param(&self) -> Option<(&'static str, i32, &'static str)> {
        Some(("专注时长", self.timer.settings().focus as i32, " 分钟"))
    }

    fn adjust_extra(&mut self, delta: i32) -> bool {
        let mut s = *self.timer.settings();
        let next = (s.focus + i64::from(delta) * 5).clamp(5, 120);
        if next == s.focus {
            return false;
        }
        s.focus = next;
        let completed = self.timer.completed();
        let mut t = Timer::new(s);
        t.set_completed(completed);
        self.timer = t;
        self.save();
        true
    }

    fn open(panel: &Path) -> Self {
        Self::read(Self::file_for(panel))
    }

    fn fresh(panel: &Path) -> Self {
        let p = Self {
            file: Self::file_for(panel),
            look: Look::default(),
            timer: Timer::new(Settings::default()),
            day: 0,
            hover: None,
            pressed: None,
        };
        p.save();
        p
    }
}

/// A tomato timer on the desktop, kept at `path` and `path.timer`.
pub type PomodoroWidget = panel::Panel<Pomodoro>;
