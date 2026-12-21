//! The almanac widget, 黄历 (`core/almanac`, `platform/windows/almanac`,
//! `apps/shell/almanac_session.cpp`): a panel with today's lunar date, its
//! year, month and day cycles, and two rows, 宜 and 忌, that scroll
//! sideways with the wheel when they run long. It turns the page at
//! midnight.

use std::path::{Path, PathBuf};

use lume_calendar::{Date, almanac};
use lume_geometry::{Point, Rect, Size};
use lume_platform::{Host, LocalTime};
use lume_scene::{Align, Color, Op, Scene, TextStyle};
use lume_widget::WidgetMaterial;
use lume_widget::panel::{Content, Panel, write_json};
use serde_json::{Value, json};

const SEAL: Color = Color::rgb(0xd5, 0xac, 0x25);
const YI: Color = Color::rgb(0x68, 0x78, 0x42);
const JI: Color = Color::rgb(0x9f, 0x51, 0x47);
/// The original's #almanac-lunar weight.
const LUNAR_WEIGHT: u16 = 650;
const STYLES: [&str; 2] = ["横排（左右分栏）", "竖排（农历在上）"];

fn today(t: &LocalTime) -> Date {
    Date::new(i32::from(t.year), i32::from(t.month), i32::from(t.day))
}

/// What the panel shows for one day.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub date: Option<Date>,
    pub lunar: String,
    pub year: String,
    pub cycle: String,
    /// 宜 and 忌, joined with 、.
    pub rows: [String; 2],
}

impl Page {
    pub fn for_date(date: Date) -> Self {
        match almanac::lookup(date) {
            Some(day) => Self {
                date: Some(date),
                lunar: day.lunar_date.into(),
                year: day.year.into(),
                cycle: day.cycle,
                rows: [day.yi.join("、"), day.ji.join("、")],
            },
            None => Self {
                date: Some(date),
                lunar: "日期超出范围".into(),
                year: "支持 1900—2100 年".into(),
                cycle: String::new(),
                rows: ["--".into(), "--".into()],
            },
        }
    }
}

/// Where the two rows go (`AlmanacView::Panels`, horizontal split).
pub fn rows(size: Size) -> [Rect; 2] {
    rows_for(size, false)
}

/// Where the two rows go: horizontal split (`stacked == false`) or vertical
/// layout with lunar date on top and full-width 宜/忌 rows underneath.
pub fn rows_for(size: Size, stacked: bool) -> [Rect; 2] {
    if stacked {
        let pad_x = 18.0;
        let width = (size.width - pad_x * 2.0).max(1.0);
        let top = (size.height * 0.54).clamp(112.0, (size.height - 84.0).max(80.0));
        let row_gap = 10.0;
        let height = ((size.height - 14.0 - top - row_gap) / 2.0).clamp(32.0, 56.0);
        return [
            Rect::new(pad_x, top, width, height),
            Rect::new(pad_x, top + height + row_gap, width, height),
        ];
    }
    let small = size.width - 34.0 <= 340.0;
    let gap = if small { 14.0 } else { 22.0 };
    let column = (size.width - 34.0 - gap) / 2.08;
    let x = 17.0 + column + gap;
    let y = 18.0 + if small { 26.0 } else { 22.0 };
    let row_gap = if small { 8.0 } else { 12.0 };
    let height = ((size.height - 14.0 - y - row_gap) / 2.0).max(1.0);
    [
        Rect::new(x, y, column * 1.08, height),
        Rect::new(x, y + height + row_gap, column * 1.08, height),
    ]
}

fn look_file(panel: &Path) -> PathBuf {
    let mut f = panel.as_os_str().to_owned();
    f.push(".look");
    PathBuf::from(f)
}

#[derive(Debug, Default)]
pub struct Almanac {
    file: PathBuf,
    /// `0` = horizontal split, `1` = stacked (lunar on top, 宜/忌 below).
    pub style: usize,
    pub page: Page,
    /// How far each row is scrolled, and how far it can go.
    offsets: [f32; 2],
}

impl Almanac {
    fn read(file: PathBuf) -> Self {
        let style = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.get("style").and_then(Value::as_u64))
            .map_or(0, |s| (s as usize).min(1));
        Self {
            file,
            style,
            page: Page::default(),
            offsets: [0.0; 2],
        }
    }

    fn save(&self) {
        if self.file.as_os_str().is_empty() {
            return;
        }
        let _ = write_json(&self.file, &json!({ "version": 1, "style": self.style }));
    }

    fn stacked(&self) -> bool {
        self.style == 1
    }

    fn turn(&mut self, date: Date) -> bool {
        if self.page.date == Some(date) {
            return false;
        }
        self.page = Page::for_date(date);
        self.offsets = [0.0; 2];
        true
    }

    /// The text area of each row.
    fn viewports(size: Size, stacked: bool) -> [Rect; 2] {
        let small = !stacked && size.width - 34.0 <= 340.0;
        let (pad, seal, badge_gap) = if stacked {
            (0.0, 26.0, 12.0)
        } else if small {
            (10.0, 22.0, 8.0)
        } else {
            (16.0, 26.0, 12.0)
        };
        rows_for(size, stacked).map(|r| {
            let x = r.x() + pad + seal + badge_gap;
            Rect::new(
                x,
                r.y() + 2.0,
                (r.width() - pad * 2.0 - seal - badge_gap).max(0.0),
                (r.height() - 4.0).max(0.0),
            )
        })
    }
}

fn text(scene: &mut Scene, s: &str, r: Rect, size: f32, color: Color, weight: u16, align: Align) {
    scene.push(Op::Text {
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

fn measure(host: &dyn Host, s: &str, size: f32, weight: u16) -> f32 {
    host.text_ink(
        s,
        &TextStyle {
            size,
            weight,
            ..TextStyle::default()
        },
    )
    .width
}

fn row_font(size: Size, stacked: bool) -> f32 {
    if stacked {
        15.0
    } else if size.width - 34.0 <= 340.0 {
        12.0
    } else {
        15.0
    }
}

/// Draws the page into a panel of `size`, its rows scrolled by `offsets`.
pub fn draw(host: &dyn Host, scene: &mut Scene, size: Size, page: &Page, offsets: [f32; 2]) {
    draw_with_cards(host, scene, size, page, offsets, true, false);
}

fn draw_with_cards(
    host: &dyn Host,
    scene: &mut Scene,
    size: Size,
    page: &Page,
    offsets: [f32; 2],
    row_cards: bool,
    stacked: bool,
) {
    let white = Color::WHITE;
    let dim = white.with_alpha(0.76);
    if stacked {
        let pad_x = 18.0;
        let content_w = (size.width - pad_x * 2.0).max(1.0);
        let seal = 24.0;
        let seal_rect = Rect::new(pad_x, 16.0, seal, seal);
        scene.push(Op::RoundedRect {
            rect: seal_rect,
            radius: 6.0,
            fill: SEAL.with_alpha(0.88),
        });
        text(
            scene,
            "历",
            seal_rect,
            14.5,
            white.with_alpha(0.9),
            400,
            Align::Center,
        );
        text(
            scene,
            "黄历",
            Rect::new(pad_x + seal + 9.0, 16.0, content_w - seal - 9.0, seal),
            14.0,
            white.with_alpha(0.88),
            400,
            Align::Start,
        );
        let natural = measure(host, &page.lunar, 36.0, LUNAR_WEIGHT).max(1.0);
        let lunar_size = 36.0_f32.min(content_w * 36.0 / natural);
        let lunar_h = lunar_size * 1.32;
        text(
            scene,
            &page.lunar,
            Rect::new(pad_x, 46.0, content_w, lunar_h),
            lunar_size,
            white,
            LUNAR_WEIGHT,
            Align::Start,
        );
        let sub = if page.cycle.is_empty() {
            page.year.clone()
        } else {
            format!("{} · {}", page.year, page.cycle)
        };
        text(
            scene,
            &sub,
            Rect::new(pad_x, 46.0 + lunar_h + 2.0, content_w, 22.0),
            13.5,
            dim,
            400,
            Align::Start,
        );
        let font = row_font(size, true);
        let badge_size = 26.0;
        for (i, (row, view)) in rows_for(size, true)
            .into_iter()
            .zip(Almanac::viewports(size, true))
            .enumerate()
        {
            if row_cards {
                scene.push(Op::GlassPanel {
                    rect: row,
                    radius: Some(8.0),
                });
                scene.push(Op::RoundedRect {
                    rect: row,
                    radius: 8.0,
                    fill: white.with_alpha(0.05),
                });
            }
            let badge = Rect::new(
                row.x(),
                row.y() + (row.height() - badge_size) / 2.0,
                badge_size,
                badge_size,
            );
            scene.push(Op::RoundedRect {
                rect: badge,
                radius: badge_size / 2.0,
                fill: if i == 0 { YI } else { JI },
            });
            text(
                scene,
                if i == 0 { "宜" } else { "忌" },
                badge,
                15.0,
                white,
                400,
                Align::Center,
            );
            let full = measure(host, &page.rows[i], font, 400);
            let max = (full - view.width()).max(0.0);
            let offset = offsets[i].clamp(0.0, max);
            scene.push(Op::PushClip(view));
            let r = Rect::new(
                view.x() - offset,
                view.y(),
                full.max(view.width()) + 2.0,
                view.height(),
            );
            text(scene, &page.rows[i], r, font, white, 400, Align::Start);
            scene.push(Op::PopClip);
            if max > 0.0 && offset > 0.0 {
                let thumb = (view.width() * view.width() / (view.width() + max)).max(6.0);
                scene.push(Op::RoundedRect {
                    rect: Rect::new(
                        view.x() + (view.width() - thumb) * offset / max,
                        view.bottom() - 3.0,
                        thumb,
                        2.0,
                    ),
                    radius: 1.0,
                    fill: white.with_alpha(0.3),
                });
            }
        }
        return;
    }
    let small = size.width - 34.0 <= 340.0;
    let pick = |a: f32, b: f32| if small { a } else { b };
    let gap = pick(14.0, 22.0);
    let column = (size.width - 34.0 - gap) / 2.08;
    let seal = pick(22.0, 26.0);
    let seal_rect = Rect::new(17.0, 18.0, seal, seal);
    scene.push(Op::RoundedRect {
        rect: seal_rect,
        radius: 6.0,
        fill: SEAL.with_alpha(0.85),
    });
    text(
        scene,
        "历",
        seal_rect,
        pick(14.0, 16.0),
        white.with_alpha(0.85),
        400,
        Align::Center,
    );
    let heading_x = 17.0 + seal + pick(8.0, 10.0);
    let heading = Rect::new(heading_x, 18.0, (column - heading_x + 17.0).max(0.0), seal);
    text(
        scene,
        "黄历",
        heading,
        pick(12.0, 14.0),
        white.with_alpha(0.85),
        400,
        Align::Start,
    );
    let natural = measure(host, &page.lunar, 32.0, LUNAR_WEIGHT).max(1.0);
    let lunar_size = 32.0_f32.min(column * 32.0 / natural);
    let cycle_size = pick(11.0, 14.0);
    let lunar_height = lunar_size * 1.4;
    let cycle_height = cycle_size * 2.8 + 2.0;
    let date_gap =
        pick(6.0, 12.0).max((size.height - 32.0 - seal - lunar_height - cycle_height) / 2.0);
    let lunar = Rect::new(17.0, 18.0 + seal + date_gap, column, lunar_height);
    text(
        scene,
        &page.lunar,
        lunar,
        lunar_size,
        white,
        LUNAR_WEIGHT,
        Align::Start,
    );
    let cycle_y = lunar.bottom() + date_gap;
    let line = cycle_size * 1.4;
    let dim = white.with_alpha(0.72);
    text(
        scene,
        &page.year,
        Rect::new(17.0, cycle_y, column, line),
        cycle_size,
        dim,
        400,
        Align::Start,
    );
    let r = Rect::new(17.0, cycle_y + line + 2.0, column, line);
    text(scene, &page.cycle, r, cycle_size, dim, 400, Align::Start);
    let font = row_font(size, false);
    let pad = pick(10.0, 16.0);
    for (i, (row, view)) in rows_for(size, false)
        .into_iter()
        .zip(Almanac::viewports(size, false))
        .enumerate()
    {
        if row_cards {
            scene.push(Op::GlassPanel {
                rect: row,
                radius: Some(8.0),
            });
            scene.push(Op::RoundedRect {
                rect: row,
                radius: 8.0,
                fill: white.with_alpha(0.05),
            });
        }
        let badge = Rect::new(
            row.x() + pad,
            row.y() + (row.height() - seal) / 2.0,
            seal,
            seal,
        );
        scene.push(Op::RoundedRect {
            rect: badge,
            radius: seal / 2.0,
            fill: if i == 0 { YI } else { JI },
        });
        text(
            scene,
            if i == 0 { "宜" } else { "忌" },
            badge,
            pick(14.0, 16.0),
            white,
            400,
            Align::Center,
        );
        let full = measure(host, &page.rows[i], font, 400);
        let max = (full - view.width()).max(0.0);
        let offset = offsets[i].clamp(0.0, max);
        scene.push(Op::PushClip(view));
        let r = Rect::new(
            view.x() - offset,
            view.y(),
            full.max(view.width()) + 2.0,
            view.height(),
        );
        text(scene, &page.rows[i], r, font, white, 400, Align::Start);
        scene.push(Op::PopClip);
        // The original's overlay scrollbar shows once a row is scrolled.
        if max > 0.0 && offset > 0.0 {
            let thumb = (view.width() * view.width() / (view.width() + max)).max(6.0);
            scene.push(Op::RoundedRect {
                rect: Rect::new(
                    view.x() + (view.width() - thumb) * offset / max,
                    view.bottom() - 3.0,
                    thumb,
                    2.0,
                ),
                radius: 1.0,
                fill: white.with_alpha(0.3),
            });
        }
    }
}

impl Content for Almanac {
    const NAME: &'static str = "almanac";
    const CREATE: Option<&'static str> = Some("新建黄历");
    const MIN: Size = Size {
        width: 320.0,
        height: 152.0,
    };

    fn styles(&self) -> (&'static str, &'static [&'static str]) {
        ("布局样式", &STYLES)
    }

    fn style(&self) -> usize {
        self.style
    }

    fn set_style(&mut self, style: usize) {
        let next = style.min(1);
        if next != self.style {
            self.style = next;
            self.offsets = [0.0; 2];
            self.save();
        }
    }

    fn square(&self) -> bool {
        false
    }

    fn draw(&self, host: &dyn Host, scene: &mut Scene, size: Size) {
        draw_with_cards(host, scene, size, &self.page, self.offsets, true, self.stacked());
    }

    fn draw_with_material(
        &self,
        host: &dyn Host,
        scene: &mut Scene,
        size: Size,
        material: WidgetMaterial,
    ) {
        draw_with_cards(
            host,
            scene,
            size,
            &self.page,
            self.offsets,
            material != WidgetMaterial::None,
            self.stacked(),
        );
    }

    /// Wakes at midnight to turn the page.
    fn next_tick(&self, host: &dyn Host) -> Option<f64> {
        let t = host.local_time();
        let seconds = f64::from(t.hour) * 3600.0
            + f64::from(t.minute) * 60.0
            + f64::from(t.second)
            + f64::from(t.millis) / 1000.0;
        Some((86_400.0 - seconds).clamp(0.1, 3600.0))
    }

    fn interactive_at(&self, at: Point, size: Size) -> bool {
        rows_for(size, self.stacked()).iter().any(|r| r.contains(at))
    }

    /// The wheel scrolls the row under it sideways, 40 DIP a notch.
    fn scroll(&mut self, host: &dyn Host, at: Point, dx: f32, dy: f32, size: Size) -> bool {
        let stacked = self.stacked();
        let Some(i) = rows_for(size, stacked).iter().position(|r| r.contains(at)) else {
            return false;
        };
        let full = measure(host, &self.page.rows[i], row_font(size, stacked), 400);
        let max = (full - Self::viewports(size, stacked)[i].width()).max(0.0);
        let next = (self.offsets[i] + (dx - dy) * 40.0).clamp(0.0, max);
        let moved = next != self.offsets[i];
        self.offsets[i] = next;
        moved
    }

    fn tick(&mut self, host: &mut dyn Host) -> bool {
        self.turn(today(&host.local_time()))
    }

    fn shown(&mut self, host: &mut dyn Host, on: bool) {
        if on {
            self.turn(today(&host.local_time()));
        }
    }

    fn reset(&mut self) {
        self.style = 0;
        self.offsets = [0.0; 2];
        self.save();
    }

    fn open(panel: &Path) -> Self {
        Self::read(look_file(panel))
    }

    fn fresh(panel: &Path) -> Self {
        let a = Self {
            file: look_file(panel),
            ..Self::default()
        };
        a.save();
        a
    }
}

pub type AlmanacWidget = Panel<Almanac>;

#[cfg(test)]
mod tests;
