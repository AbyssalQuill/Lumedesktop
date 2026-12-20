//! Drawing the sheet (`TodoSheetWindow::Draw`, `DrawButton`).

use lume_geometry::{Point, Rect, Size};
use lume_platform::Host;
use lume_scene::{Align, Color, Op, Scene};
use lume_todo::Color as Label;
use lume_todo::sheet::{Quick, lead_text, repeat_choice};

use crate::editor::{Focus, Sheet};
use crate::layout::Part;
use crate::paint::{
    self, ACCENT, BORDER, DIM, FAINT, FOOTER, Glyph, INPUT, PAPER, RED, RULE, TEXT, boxed, glyph,
    icon, round, text,
};
use crate::text::{Look, draw_line, draw_lines};

const SEGMENT: Color = Color::rgb(0x3a, 0x3a, 0x42);
const BUTTON: Color = Color::rgb(0x2a, 0x2a, 0x2f);
const BUTTON_DOWN: Color = Color::rgb(0x36, 0x36, 0x3c);
const CHIP: Color = Color::rgb(0x2c, 0x2c, 0x30);
const CHIP_DOWN: Color = Color::rgb(0x38, 0x38, 0x3d);
const HINT: Color = Color::rgb(0x21, 0x23, 0x30);
const HINT_TEXT: Color = Color::rgb(0xb7, 0xc6, 0xff);
const SAVE_OFF: Color = Color::rgb(0x37, 0x45, 0x79);

fn color_name(c: Label) -> &'static str {
    match c {
        Label::None => "无",
        Label::Red => "红",
        Label::Orange => "橙",
        Label::Yellow => "黄",
        Label::Green => "绿",
        Label::Blue => "蓝",
    }
}

fn label_color(c: Label) -> Option<Color> {
    c.rgb()
        .map(|v| Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

impl Sheet {
    /// Draws the sheet; returns the caret's rect (for the IME).
    pub(crate) fn paint(&mut self, host: &dyn Host, scene: &mut Scene) -> Option<Rect> {
        let l = self.layout.clone();
        let (w, h) = (l.width, l.height);
        round(scene, Rect::new(0.0, 0.0, w, h), 24.0, PAPER);

        // Header.
        let editing = self.id.is_some();
        text(
            scene,
            if editing {
                "编辑任务"
            } else {
                "添加任务"
            },
            Rect::new(24.0, 22.0, w - 100.0, 26.0),
            19.0,
            TEXT,
            700,
            Align::Start,
        );
        text(
            scene,
            if editing {
                "保存后，日历、桌面清单和灵动岛会一起更新。"
            } else {
                "把想做的事，安排进每一天。"
            },
            Rect::new(24.0, 52.0, w - 88.0, 16.0),
            12.0,
            DIM,
            400,
            Align::Start,
        );
        paint::dashed(scene, 84.0, 0.0, w);

        // Body.
        scene.push(Op::PushClip(l.viewport));
        let caret = self.body(host, scene);
        scene.push(Op::PopClip);

        // Footer.
        scene.push(Op::PushClip(Rect::new(0.0, h - 73.0, w, 73.0)));
        round(scene, Rect::new(0.0, h - 97.0, w, 97.0), 24.0, FOOTER);
        scene.push(Op::PopClip);
        scene.push(Op::Line {
            from: Point::new(0.0, h - 72.5),
            to: Point::new(w, h - 72.5),
            width: 1.0,
            color: RULE,
            round: false,
        });
        if !self.feedback.is_empty() {
            text(
                scene,
                &self.feedback,
                Rect::new(24.0, h - 101.0, w - 48.0, 20.0),
                11.0,
                RED.lerp(Color::WHITE, 0.15),
                400,
                Align::Start,
            );
        }
        for (part, r) in &l.chrome {
            self.button(scene, *part, *r);
        }
        if let Some((_, pop)) = &self.pop {
            pop.draw(scene);
        }
        caret
    }

    fn body(&mut self, host: &dyn Host, scene: &mut Scene) -> Option<Rect> {
        let l = self.layout.clone();
        let scroll = self.scroll;
        let at = |r: Rect| l.to_sheet(r, scroll);
        for (s, r) in &l.labels {
            text(scene, s, at(*r), 12.0, DIM, 600, Align::Start);
        }
        text(
            scene,
            color_name(self.draft.color),
            at(l.color_name),
            12.0,
            FAINT,
            400,
            Align::Start,
        );
        if let Some(r) = l.status {
            boxed(scene, at(r), 13.0, INPUT, BORDER);
        }
        boxed(scene, at(l.schedule), 13.0, INPUT, BORDER);
        let d = at(l.duration);
        boxed(scene, d, 12.0, INPUT, BORDER);
        text(
            scene,
            "天",
            Rect::new(d.right() - 65.0, d.y(), 27.0, d.height()),
            12.0,
            FAINT,
            400,
            Align::Center,
        );
        let hint = at(l.hint);
        round(scene, hint, 11.0, HINT);
        glyph(
            scene,
            Glyph::Clock,
            Rect::new(hint.x() + 12.0, hint.y() + 10.0, 14.0, 14.0),
            HINT_TEXT,
        );
        text(
            scene,
            &self.draft.hint(self.today),
            Rect::new(
                hint.x() + 33.0,
                hint.y(),
                hint.width() - 44.0,
                hint.height(),
            ),
            12.0,
            HINT_TEXT,
            400,
            Align::Start,
        );
        paint::dashed(
            scene,
            at(Rect::new(0.0, l.more_line, 0.0, 0.0)).y(),
            l.viewport.x(),
            l.viewport.right(),
        );

        let mut caret = None;
        for (part, r) in &l.body {
            let r = at(*r);
            if r.bottom() < l.viewport.y() || r.y() > l.viewport.bottom() {
                continue;
            }
            if part.is_input() {
                if let Some(c) = self.field(host, scene, *part, r) {
                    caret = Some(c);
                }
            } else {
                self.button(scene, *part, r);
            }
        }
        caret
    }

    /// A text box; its caret's rect when it has the focus.
    fn field(
        &mut self,
        host: &dyn Host,
        scene: &mut Scene,
        part: Part,
        frame: Rect,
    ) -> Option<Rect> {
        let focused = self.focus.map(Focus::part) == Some(part);
        if part != Part::Days {
            let edge = if focused {
                ACCENT.with_alpha(0.7)
            } else {
                BORDER
            };
            boxed(scene, frame, 12.0, INPUT, edge);
        }
        let look = Look {
            size: if part == Part::Title { 16.0 } else { 13.0 },
            color: TEXT,
            placeholder: match part {
                Part::Title => Some("输入任务名称"),
                Part::StepInput => Some("添加子任务，按回车确认"),
                _ => None,
            },
            faint: FAINT,
            focused: focused && self.focused,
            caret: self.caret_on,
            center: part == Part::Days,
        };
        let r = part.text_rect(frame);
        let input = self.input(Focus::of(part))?;
        let c = if part == Part::Notes {
            draw_lines(host, scene, input, r, &look)
        } else {
            draw_line(host, scene, input, r, &look)
        };
        focused.then_some(c)
    }

    fn button(&self, scene: &mut Scene, part: Part, r: Rect) {
        let down = self.press == Some(part);
        let d = &self.draft;
        let center = |scene: &mut Scene, s: &str, size: f32, color: Color| {
            text(scene, s, r, size, color, 400, Align::Center);
        };
        match part {
            Part::Close => glyph(
                scene,
                Glyph::Close,
                Rect::new(r.x() + 6.0, r.y() + 6.0, 16.0, 16.0),
                DIM,
            ),
            Part::Save => {
                let on = self.can_save();
                round(scene, r, 12.0, if on { ACCENT } else { SAVE_OFF });
                let label = if self.id.is_some() {
                    "保存"
                } else {
                    "添加任务"
                };
                let words = Rect::new(r.x() + 18.0, r.y(), r.width() - 72.0, r.height());
                text(
                    scene,
                    label,
                    words,
                    13.0,
                    if on {
                        Color::WHITE
                    } else {
                        Color::rgb(0x80, 0x80, 0x83)
                    },
                    400,
                    Align::Start,
                );
                let badge = Rect::new(r.right() - 61.0, r.center().y - 8.0, 45.0, 16.0);
                round(
                    scene,
                    badge,
                    6.0,
                    if on {
                        Color::rgb(0x79, 0x93, 0xee)
                    } else {
                        Color::rgb(0x41, 0x4e, 0x7f)
                    },
                );
                text(
                    scene,
                    "Ctrl ↵",
                    badge,
                    10.0,
                    if on {
                        Color::rgb(0xe8, 0xed, 0xff)
                    } else {
                        Color::rgb(0x7e, 0x85, 0xa2)
                    },
                    400,
                    Align::Center,
                );
            }
            Part::Cancel | Part::AddStep => {
                round(scene, r, 12.0, if down { BUTTON_DOWN } else { BUTTON });
                center(
                    scene,
                    if part == Part::Cancel {
                        "取消"
                    } else {
                        "添加"
                    },
                    13.0,
                    TEXT,
                );
            }
            Part::Delete => center(scene, "删除", 13.0, RED),
            Part::Pending | Part::Complete | Part::AllDay | Part::Timed => {
                let on = match part {
                    Part::Pending => !d.completed,
                    Part::Complete => d.completed,
                    Part::AllDay => d.all_day,
                    _ => !d.all_day,
                };
                let status = matches!(part, Part::Pending | Part::Complete);
                if on {
                    round(scene, r, 9.0, if status { SEGMENT } else { ACCENT });
                }
                let color = if on { Color::WHITE } else { DIM };
                let label = match part {
                    Part::Pending => "待办",
                    Part::Complete => "已完成",
                    Part::AllDay => "全天",
                    _ => "指定时间",
                };
                if status {
                    center(scene, label, 13.0, color);
                } else {
                    let content = label.chars().count() as f32 * 13.0;
                    let left = r.x() + (r.width() - content - 21.0) / 2.0;
                    let mark = Rect::new(left, r.center().y - 7.5, 15.0, 15.0);
                    if part == Part::AllDay {
                        icon(scene, "sun", mark, color);
                    } else {
                        glyph(scene, Glyph::Clock, mark, color);
                    }
                    text(
                        scene,
                        label,
                        Rect::new(left + 21.0, r.y(), content + 3.0, r.height()),
                        13.0,
                        color,
                        400,
                        Align::Start,
                    );
                }
            }
            Part::Swatch(i) => {
                let c = Label::ALL[i.min(5)];
                let dot = Rect::from_center(r.center(), Size::square(26.0));
                if let Some(fill) = label_color(c) {
                    scene.push(Op::Ellipse { rect: dot, fill });
                } else {
                    scene.push(Op::Ellipse {
                        rect: dot,
                        fill: Color::rgb(0x43, 0x43, 0x47),
                    });
                    paint::line(
                        scene,
                        Point::new(dot.x() + 7.0, dot.bottom() - 7.0),
                        Point::new(dot.right() - 7.0, dot.y() + 7.0),
                        PAPER,
                        2.0,
                    );
                }
                scene.push(Op::Stroke {
                    rect: dot,
                    radius: 13.0,
                    width: 1.5,
                    color: Color::WHITE.with_alpha(0.18),
                    dashed: false,
                });
                if d.color == c {
                    scene.push(Op::Stroke {
                        rect: Rect::from_center(r.center(), Size::square(34.0)),
                        radius: 17.0,
                        width: 2.0,
                        color: Color::WHITE.with_alpha(0.9),
                        dashed: false,
                    });
                }
            }
            Part::Date | Part::Start | Part::End => {
                let open = self.pop.as_ref().is_some_and(|(p, _)| *p == part);
                boxed(
                    scene,
                    r,
                    12.0,
                    INPUT,
                    if open { ACCENT.with_alpha(0.7) } else { BORDER },
                );
                let words = match part {
                    Part::Date => {
                        format!("{:04}/{:02}/{:02}", d.date.year, d.date.month, d.date.day)
                    }
                    Part::Start => format!("{:02}:{:02}", d.start.0, d.start.1),
                    _ => format!("{:02}:{:02}", d.end.0, d.end.1),
                };
                text(
                    scene,
                    &words,
                    Rect::new(r.x() + 14.0, r.y(), r.width() - 48.0, r.height()),
                    13.0,
                    TEXT,
                    400,
                    Align::Start,
                );
                let g = if part == Part::Date {
                    Glyph::Calendar
                } else {
                    Glyph::Clock
                };
                glyph(
                    scene,
                    g,
                    Rect::new(r.right() - 28.0, r.center().y - 7.0, 14.0, 14.0),
                    FAINT,
                );
            }
            Part::Reminder | Part::Repeat => {
                let open = self.pop.as_ref().is_some_and(|(p, _)| *p == part);
                boxed(
                    scene,
                    r,
                    12.0,
                    INPUT,
                    if open { ACCENT.with_alpha(0.7) } else { BORDER },
                );
                let (id, words) = if part == Part::Reminder {
                    ("bell", lead_text(d.lead))
                } else {
                    ("refresh", repeat_choice(d.repeat).to_owned())
                };
                icon(
                    scene,
                    id,
                    Rect::new(r.x() + 13.0, r.center().y - 8.0, 16.0, 16.0),
                    FAINT,
                );
                text(
                    scene,
                    &words,
                    Rect::new(r.x() + 38.0, r.y(), r.width() - 72.0, r.height()),
                    13.0,
                    TEXT,
                    400,
                    Align::Start,
                );
                icon(
                    scene,
                    "chevron-down",
                    Rect::new(r.right() - 26.0, r.center().y - 6.0, 12.0, 12.0),
                    FAINT,
                );
            }
            Part::Less | Part::More => center(
                scene,
                if part == Part::Less { "−" } else { "+" },
                15.0,
                if down { TEXT } else { DIM },
            ),
            Part::Quick(i) => {
                round(scene, r, 15.0, if down { CHIP_DOWN } else { CHIP });
                center(scene, Quick::ALL[i.min(3)].label(), 12.0, DIM);
            }
            Part::Expand => {
                icon(
                    scene,
                    "gear",
                    Rect::new(r.x() + 8.0, r.center().y - 8.0, 16.0, 16.0),
                    DIM,
                );
                text(
                    scene,
                    "更多选项",
                    Rect::new(r.x() + 32.0, r.y(), r.width() - 180.0, r.height()),
                    13.0,
                    TEXT,
                    600,
                    Align::Start,
                );
                text(
                    scene,
                    "子任务与备注",
                    Rect::new(r.right() - 176.0, r.y(), 148.0, r.height()),
                    12.0,
                    FAINT,
                    400,
                    Align::End,
                );
                let chevron = Rect::new(r.right() - 22.0, r.center().y - 6.0, 12.0, 12.0);
                if self.more {
                    paint::line(
                        scene,
                        Point::new(chevron.x() + 2.0, chevron.bottom() - 3.0),
                        Point::new(chevron.center().x, chevron.y() + 3.0),
                        FAINT,
                        1.4,
                    );
                    paint::line(
                        scene,
                        Point::new(chevron.center().x, chevron.y() + 3.0),
                        Point::new(chevron.right() - 2.0, chevron.bottom() - 3.0),
                        FAINT,
                        1.4,
                    );
                } else {
                    icon(scene, "chevron-down", chevron, FAINT);
                }
            }
            Part::StepCheck(i) => {
                let done = self.steps.get(i).is_some_and(|s| s.done);
                center(
                    scene,
                    if done { "✓" } else { "○" },
                    13.0,
                    if done { ACCENT } else { DIM },
                );
            }
            Part::StepRemove(_) => center(scene, "×", 15.0, if down { TEXT } else { DIM }),
            Part::Title | Part::Days | Part::Step(_) | Part::StepInput | Part::Notes => {}
        }
    }
}
