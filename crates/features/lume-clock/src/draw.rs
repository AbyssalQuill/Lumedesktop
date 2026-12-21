//! Drawing the faces (`platform/windows/clock/clock_renderer.cpp`).
//!
//! The text faces are laid out on their own design box, fitted into the
//! strip, then centred on the strip by their ink, so a script swash on one
//! side does not push the block off centre. Faces with seconds are
//! measured with every digit a zero, so the block does not wander as the
//! digits change. Cards draw on a 170-unit square centred in the card.

use lume_geometry::{Point, Rect, Size};
use lume_platform::{Host, LocalTime};
use lume_scene::{Align, Color, Font, Op, Scene, TextInk, TextStyle};
use lume_widget::look;

use crate::prefs::Appearance;
use crate::style::Style;

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const WEEKDAYS: [&str; 7] = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const YAHEI: Font = Font::Family("Microsoft YaHei UI");
const W: u32 = 0x00ff_ffff;
/// The card design: a 170-unit square, the dial centred at 85.
const CENTER: f32 = 85.0;
const RADIUS: f32 = 71.0;
const SEGOE: Font = Font::Family("Segoe UI");

/// What one face looks like right now.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub size: Size,
    /// The body's corner radius (its panel, and where it takes clicks).
    pub radius: f32,
    /// Clicks land anywhere on the rounded body. Without a panel and with
    /// a fully transparent colour there is nothing to click.
    pub solid: bool,
    pub scene: Scene,
}

/// The strip's or card's size in DIP.
pub fn size(style: Style, look: &Appearance) -> Size {
    // Multiplied before dividing, so 400 at 120 % is exactly 480.
    let scaled = |base: f32| base * look.scale as f32 / 100.0;
    if style.is_card() {
        let side = scaled(if look.legacy_size { 152.0 } else { 190.0 });
        let pick = |v: i64| if v > 0 { v as f32 } else { side };
        Size::new(pick(look.width), pick(look.height))
    } else if look.legacy_size {
        Size::new(scaled(320.0), scaled(152.0))
    } else {
        Size::new(scaled(400.0), scaled(190.0))
    }
}

fn two(v: u8) -> String {
    format!("{v:02}")
}

fn rgb(c: u32) -> Color {
    Color::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// One line of a text face, in design units before fitting.
struct Line {
    text: String,
    font: Font,
    points: f32,
    y: f32,
    spacing: f32,
    color: u32,
    alpha: f32,
    weight: u16,
}

#[allow(clippy::too_many_arguments)]
fn line(
    text: String,
    font: &'static str,
    points: f32,
    y: f32,
    spacing: f32,
    color: u32,
    alpha: u8,
    weight: u16,
) -> Line {
    Line {
        text,
        font: Font::Family(font),
        points,
        y,
        spacing,
        color,
        alpha: f32::from(alpha) / 255.0,
        weight,
    }
}

fn compose(style: Style, t: &LocalTime, seconds_as_zero: bool) -> Vec<Line> {
    let wd = usize::from(t.weekday());
    let day = DAYS[wd];
    let month = MONTHS[usize::from(t.month.clamp(1, 12)) - 1];
    let hm = format!("{}:{}", two(t.hour), two(t.minute));
    let seconds = if seconds_as_zero {
        "00:00:00".to_owned()
    } else {
        format!("{hm}:{}", two(t.second))
    };
    match style {
        Style::Welfare => vec![
            line(hm, "GeosansLight", 40.0, 50.0, 1.0, W, 255, 400),
            line(
                format!("{} {month}", two(t.day)),
                "GeosansLight",
                20.0,
                105.0,
                1.0,
                W,
                255,
                400,
            ),
            line(day.to_owned(), "Ruthligos", 70.0, 0.0, 1.0, W, 90, 400),
        ],
        Style::Mond => vec![
            line(
                day.to_uppercase(),
                "Anurati",
                40.0 * 1.06,
                0.0,
                5.0,
                W,
                255,
                400,
            ),
            line(
                format!("{}  {month},  {}.", two(t.day), t.year).to_uppercase(),
                "Quicksand",
                19.0 * 1.06,
                72.0 * 1.06,
                0.0,
                W,
                255,
                400,
            ),
            line(
                format!("- {hm} -"),
                "Quicksand",
                21.0 * 1.06,
                116.0 * 1.06,
                0.0,
                W,
                255,
                400,
            ),
        ],
        Style::InsideDream => {
            let h12 = match t.hour % 12 {
                0 => 12,
                h => h,
            };
            let half = if t.hour < 12 { "AM" } else { "PM" };
            vec![
                line(day.to_owned(), "Allura", 480.0 * 0.2, 0.0, 0.0, W, 255, 400),
                line(
                    format!("{} {month},{}.", two(t.day), t.year).to_uppercase(),
                    "Futurist Fixed-width",
                    60.0 * 0.2,
                    800.0 * 0.2,
                    -1.0,
                    0x00a8_b5db,
                    255,
                    400,
                ),
                line(
                    format!("{}:{}|{half}", two(h12), two(t.minute)),
                    "Futurist Fixed-width",
                    80.0 * 0.2,
                    910.0 * 0.2,
                    0.0,
                    W,
                    255,
                    400,
                ),
            ]
        }
        Style::LargeDate => vec![
            line(seconds, "Segoe UI", 66.0, 0.0, 0.0, W, 255, 700),
            line(
                format!("{}.{}.{}", t.year, two(t.month), two(t.day)),
                "Segoe UI",
                18.0,
                116.0,
                0.0,
                W,
                255,
                700,
            ),
        ],
        // Simple, and the retired faces that show it.
        _ => vec![
            line(
                format!("{}月{}日 {}", t.month, t.day, WEEKDAYS[wd]),
                "Microsoft YaHei UI",
                14.0,
                8.0,
                0.0,
                W,
                195,
                600,
            ),
            line(seconds, "Segoe UI", 60.0, 36.0, 0.0, W, 255, 700),
        ],
    }
}

/// How far the ink reaches past each side of the design box.
#[derive(Debug, Clone, Copy)]
struct Reach {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

struct Set {
    ink: TextInk,
    style: TextStyle,
    text: String,
    y: f32,
}

fn set(
    host: &dyn Host,
    lines: &[Line],
    look: &Appearance,
    unit: f32,
    width: f32,
    height: f32,
    modern: bool,
) -> (Vec<Set>, Reach) {
    let mut reach = Reach {
        left: f32::MIN,
        top: f32::MIN,
        right: f32::MIN,
        bottom: f32::MIN,
    };
    let sets = lines
        .iter()
        .map(|l| {
            let (rgb_, opacity) = if look.custom_color {
                (look.color, l.alpha * f32::from(look.alpha) / 255.0)
            } else {
                (l.color, l.alpha)
            };
            let style = TextStyle {
                size: l.points * 4.0 / 3.0 * unit,
                weight: l.weight,
                color: rgb(rgb_).with_alpha(opacity),
                align: Align::Center,
                font: l.font,
                spacing: l.spacing * unit,
                tabular: modern,
            };
            let ink = host.text_ink(&l.text, &style);
            let y = l.y * unit;
            // The line is centred across the design box's width and set
            // from `y` down.
            let x0 = (width - ink.width) / 2.0;
            reach.left = reach.left.max(-(x0 + ink.ink.x()));
            reach.right = reach.right.max(x0 + ink.ink.right() - width);
            reach.top = reach.top.max(-ink.ink.y() - y);
            reach.bottom = reach.bottom.max(ink.ink.bottom() + y - height);
            Set {
                ink,
                style,
                text: l.text.clone(),
                y,
            }
        })
        .collect();
    (sets, reach)
}

fn text_face(
    host: &dyn Host,
    style: Style,
    look: &Appearance,
    t: &LocalTime,
    full: Size,
    pixel: f32,
    scene: &mut Scene,
) {
    let scale = look.scale as f32 / 100.0;
    let modern = matches!(style, Style::Simple | Style::LargeDate);
    let (dw, dh) = match style {
        Style::Welfare => (360.0f32, 150.0f32),
        Style::Mond => (430.0, 165.0),
        Style::InsideDream => (520.0, 225.0),
        _ => (440.0, 152.0),
    };
    let (bw, bh) = if look.legacy_size {
        (320.0, 152.0)
    } else {
        (400.0, 190.0)
    };
    let mut unit = scale * ((bw - 32.0) / dw).min((bh - 28.0) / dh);
    let reference = compose(style, t, modern);
    let (_, mut reach) = set(host, &reference, look, unit, dw * unit, dh * unit, modern);
    // Script faces have long swashes: the whole block is set so its ink
    // fills the strip less an even margin, whatever the weekday's length.
    let need_w = dw * unit + reach.left + reach.right;
    let need_h = dh * unit + reach.top + reach.bottom;
    let fit = ((full.width - 64.0 * scale) / need_w)
        .min((full.height - 52.0 * scale) / need_h)
        .clamp(0.4, 1.6);
    if (fit - 1.0).abs() > 0.01 {
        unit *= fit;
        reach = set(host, &reference, look, unit, dw * unit, dh * unit, modern).1;
    }
    let (width, height) = (dw * unit, dh * unit);
    // The real digits in the reference's boxes; its reach stays.
    let (sets, _) = set(
        host,
        &compose(style, t, false),
        look,
        unit,
        width,
        height,
        modern,
    );
    let snap = |v: f32| (v * pixel).round() / pixel;
    let x = snap((full.width - width) / 2.0 + (reach.left - reach.right) / 2.0);
    let y = snap((full.height - height) / 2.0 + (reach.top - reach.bottom) / 2.0);
    for s in sets {
        scene.push(Op::Text {
            rect: Rect::new(x, y + s.y, width, s.ink.height),
            text: s.text,
            style: s.style,
        });
    }
}

fn card(
    style: Style,
    look: &Appearance,
    t: &LocalTime,
    city: &str,
    side: f32,
    offset: Point,
    scene: &mut Scene,
) {
    let unit = side / 170.0;
    let base = if look.custom_color {
        rgb(look.color)
    } else {
        Color::WHITE
    };
    let opacity = if look.custom_color {
        f32::from(look.alpha) / 255.0
    } else {
        1.0
    };
    let tint = |a: f32| base.with_alpha(a * opacity);
    let p = |x: f32, y: f32| Point::new(offset.x + x * unit, offset.y + y * unit);
    let text = |value: String,
                points: f32,
                weight: u16,
                cx: f32,
                cy: f32,
                box_w: f32,
                alpha: f32,
                font: Font,
                leading: bool| {
        let box_h = points * unit * 2.0;
        let left = if leading { cx } else { cx - box_w / 2.0 };
        let at = p(left, 0.0);
        Op::Text {
            rect: Rect::new(
                at.x,
                offset.y + cy * unit - box_h / 2.0,
                box_w * unit,
                box_h,
            ),
            text: value,
            style: TextStyle {
                size: points * unit,
                weight,
                color: tint(alpha),
                align: if leading { Align::Start } else { Align::Center },
                font,
                spacing: 0.0,
                tabular: true,
            },
        }
    };
    let wd = WEEKDAYS[usize::from(t.weekday())];
    let date = format!("{}月{}日 {wd}", t.month, t.day);
    match style {
        Style::DigitalCard => {
            scene.push(text(date, 13.0, 600, 85.0, 50.0, 170.0, 0.72, YAHEI, false));
            scene.push(text(
                format!("{}:{}", t.hour, two(t.minute)),
                54.0,
                600,
                85.0,
                96.0,
                170.0,
                1.0,
                SEGOE,
                false,
            ));
            return;
        }
        Style::CityCard => {
            let city = if city.is_empty() {
                "本地时间"
            } else {
                city
            };
            scene.push(text(
                format!("{}:{}", two(t.hour), two(t.minute)),
                47.0,
                300,
                20.0,
                70.0,
                150.0,
                1.0,
                SEGOE,
                true,
            ));
            scene.push(text(
                city.to_owned(),
                14.5,
                700,
                22.0,
                118.0,
                140.0,
                1.0,
                YAHEI,
                true,
            ));
            scene.push(text(date, 11.5, 400, 22.0, 139.0, 140.0, 0.74, YAHEI, true));
            return;
        }
        _ => {}
    }
    let at = |degrees: f32, distance: f32| {
        let a = degrees.to_radians();
        p(CENTER + a.sin() * distance, CENTER - a.cos() * distance)
    };
    if style == Style::AnalogSquare {
        // Numerals stand on a square track, like a square watch face.
        const HALF: f32 = 62.0;
        for hour in 1..=12 {
            let a = (hour as f32 * 30.0).to_radians();
            let (x, y) = (a.sin(), -a.cos());
            let reach = HALF / x.abs().max(y.abs());
            let alpha = if hour % 3 == 0 { 1.0 } else { 0.78 };
            scene.push(text(
                hour.to_string(),
                15.0,
                600,
                CENTER + x * reach,
                CENTER + y * reach,
                34.0,
                alpha,
                SEGOE,
                false,
            ));
        }
    } else {
        let numerals = style == Style::AnalogClassic;
        for tick in 0..60 {
            let (hour, quarter) = (tick % 5 == 0, tick % 15 == 0);
            if !numerals && !hour {
                continue;
            }
            let alpha = match (numerals, hour, quarter) {
                (true, true, _) => 0.95,
                (true, false, _) => 0.42,
                (false, _, true) => 1.0,
                (false, _, false) => 0.6,
            };
            let inner = match (numerals, hour, quarter) {
                (true, true, _) => RADIUS - 6.0,
                (true, false, _) => RADIUS - 3.5,
                (false, _, true) => RADIUS - 13.0,
                (false, _, false) => RADIUS - 10.0,
            };
            let width = match (numerals, hour, quarter) {
                (true, true, _) => 2.0,
                (true, false, _) => 1.0,
                (false, _, true) => 3.2,
                (false, _, false) => 2.4,
            };
            let deg = tick as f32 * 6.0;
            scene.push(Op::Line {
                from: at(deg, inner),
                to: at(deg, RADIUS),
                width: width * unit,
                color: tint(alpha),
                round: true,
            });
        }
        if numerals {
            for hour in 1..=12 {
                let a = (hour as f32 * 30.0).to_radians();
                let (x, y) = (
                    CENTER + a.sin() * (RADIUS - 19.0),
                    CENTER - a.cos() * (RADIUS - 19.0),
                );
                scene.push(text(
                    hour.to_string(),
                    14.0,
                    600,
                    x,
                    y,
                    34.0,
                    1.0,
                    SEGOE,
                    false,
                ));
            }
        }
    }
    let seconds = f32::from(t.second);
    let minutes = f32::from(t.minute) + seconds / 60.0;
    let hours = f32::from(t.hour % 12) + minutes / 60.0;
    let mut hand = |degrees: f32, length: f32, tail: f32, width: f32, color: Color| {
        let (from, to) = (at(degrees + 180.0, tail), at(degrees, length));
        let drop = 1.2 * unit;
        // A soft shadow 1.2 units below, then the hand.
        scene.push(Op::Line {
            from: Point::new(from.x, from.y + drop),
            to: Point::new(to.x, to.y + drop),
            width: width * unit,
            color: Color::BLACK.with_alpha(0.16 * color.alpha()),
            round: true,
        });
        scene.push(Op::Line {
            from,
            to,
            width: width * unit,
            color,
            round: true,
        });
    };
    let reach = match style {
        Style::AnalogSquare => 50.0,
        Style::AnalogClassic => 46.0,
        _ => 56.0,
    };
    // Hour and minute hands: a slim stem from the hub, then a rounded blade.
    for (degrees, length, width) in [
        (hours * 30.0, reach * 0.62, 6.4),
        (minutes * 6.0, reach, 5.0),
    ] {
        hand(degrees, 15.0, 0.0, 2.2, tint(1.0));
        hand(degrees, length, -13.0, width, tint(1.0));
    }
    let red = Color::rgb(255, 69, 59).with_alpha(opacity);
    hand(seconds * 6.0, reach + 5.0, 13.0, 1.5, red);
    let hub = |r: f32, fill: Color| Op::Ellipse {
        rect: Rect::from_center(p(CENTER, CENTER), Size::square(r * 2.0 * unit)),
        fill,
    };
    scene.push(hub(4.2, tint(1.0)));
    scene.push(hub(2.6, red));
}

/// The face at `t`, with its panel. `pixel` is physical pixels per DIP on
/// its monitor, for crisp text placement.
pub fn draw(
    host: &dyn Host,
    style: Style,
    look: &Appearance,
    t: &LocalTime,
    city: &str,
    pixel: f32,
) -> Drawn {
    let style = style.shown();
    let full = size(style, look);
    let scale = look.scale as f32 / 100.0;
    let solid =
        look.material != lume_widget::WidgetMaterial::None || !look.custom_color || look.alpha != 0;
    let radius = if style.is_card() {
        look::panel_radius(full)
    } else {
        look::scaled_radius(scale, full)
    };
    let mut scene = Scene::new(full);
    look::backdrop(&mut scene, full, look.material, radius);
    if style.is_card() {
        let side = full.width.min(full.height);
        let offset = Point::new((full.width - side) / 2.0, (full.height - side) / 2.0);
        card(style, look, t, city, side, offset, &mut scene);
    } else {
        text_face(host, style, look, t, full, pixel.max(1.0), &mut scene);
    }
    Drawn {
        size: full,
        radius,
        solid,
        scene,
    }
}
