//! Light-mode native Settings & Widget Configuration window.
//!
//! Replaces the missing manager window with a fast, zero-WebView2 light-mode
//! settings UI covering:
//! - Desktop Widgets (all 8 kinds: toggle, copy, material, style/face/theme,
//!   lock, clock scale, pomodoro focus minutes)
//! - Dock (toggle, macOS work-area reservation, on-top, edge summon, material,
//!   edge, icon scale/spacing/offset, launchpad scales)
//! - Dynamic Island (toggle, multi-monitor, auto-hide, hover-expand, QQ/WeChat
//!   notices, material, size, shape)
//! - Taskbar & Wallpaper (auto-hide, full-hide, Win10 transparent, choose/clear
//!   wallpaper)

use lume_dock::{PlateMaterial, Preferences, SummonMode, TaskbarChoice};
use lume_geometry::{Point, Rect, Vector};
use lume_island::prefs::Size as IslandSize;
use lume_island::{IslandMaterial, Shape as IslandShape};
use lume_platform::{
    Button, Event, Host, Key, Layer, PointerEvent, SurfaceId, SurfaceSpec,
};
use lume_scene::{Align, Color, Op, Scene, TextStyle};
use lume_widget::{WidgetInfo, WidgetMaterial};

const WIN_W: f32 = 760.0;
const WIN_H: f32 = 560.0;
const SIDEBAR_W: f32 = 166.0;
const HEADER_H: f32 = 52.0;
const RADIUS: f32 = 18.0;

// ---- Light palette ----------------------------------------------------------
const BG_MAIN: Color = Color::rgb(0xf6, 0xf8, 0xfb);
const BG_SIDEBAR: Color = Color::rgb(0xec, 0xf0, 0xf6);
const CARD_BG: Color = Color::rgb(0xff, 0xff, 0xff);
const CARD_HOVER: Color = Color::rgb(0xf2, 0xf6, 0xfc);
const CHIP_BG: Color = Color::rgb(0xeb, 0xef, 0xf6);
const BORDER: Color = Color::rgba(0x16, 0x1d, 0x2a, 22);
const INK: Color = Color::rgb(0x16, 0x1c, 0x26);
const INK_SUB: Color = Color::rgb(0x5b, 0x66, 0x77);
const ACCENT: Color = Color::rgb(0x00, 0x7a, 0xff);
const TRACK_OFF: Color = Color::rgb(0xd4, 0xdc, 0xe8);
const DANGER: Color = Color::rgb(0xe5, 0x39, 0x35);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Widgets,
    Dock,
    Island,
    System,
}

impl Tab {
    const ALL: [(Self, &'static str); 4] = [
        (Self::Widgets, "桌面组件"),
        (Self::Dock, "Dock 栏"),
        (Self::Island, "灵动岛"),
        (Self::System, "任务栏与壁纸"),
    ];
}

/// Snapshot passed into the settings renderer on every draw.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub dock: Preferences,
    pub widgets: Vec<(String, bool, WidgetInfo)>,
    pub island_on: bool,
    pub island_display: lume_island::Display,
    pub island_messages: lume_island::Messages,
    pub taskbar: [bool; 3],
}

/// Actions emitted when the user interacts with settings controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    // Dock
    ToggleDockEnabled,
    ToggleReserveWorkArea,
    ToggleDockOnTop,
    ToggleEdgeSummon,
    ToggleDockAnimation,
    ToggleShowRunning,
    ToggleRunningPreview,
    ToggleStartMenu,
    ToggleTray,
    ToggleControlCenter,
    ToggleReflection,
    SetDockMaterial(PlateMaterial),
    SetDockEdge(u8),
    StepDockScale(i32),
    StepDockSpacing(i32),
    StepDockOffset(i32),
    StepLaunchpadScale(i32),
    StepLaunchpadIconScale(i32),
    // Widgets
    ToggleWidget(usize),
    CreateWidgetCopy(usize),
    CycleWidgetMaterial(usize),
    StepWidgetStyle(usize, i32),
    ToggleWidgetLock(usize),
    AdjustWidgetExtra(usize, i32),
    // Island
    ToggleIsland,
    ToggleIslandAllScreens,
    ToggleIslandAutoHide,
    ToggleIslandHoverExpand,
    ToggleIslandTopmost,
    ToggleIslandQq,
    ToggleIslandWechat,
    ToggleIslandPreview,
    SetIslandMaterial(IslandMaterial),
    SetIslandSize(IslandSize),
    SetIslandShape(IslandShape),
    // Taskbar & Wallpaper
    Taskbar(TaskbarChoice),
    ChooseWallpaper,
    ClearWallpaper,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Hit {
    Close,
    Tab(Tab),
    Action(SettingsAction),
}

#[derive(Debug, Default)]
pub struct SettingsWindow {
    surface: Option<SurfaceId>,
    bounds: Rect,
    tab: Tab,
    scroll: f32,
    max_scroll: f32,
    hits: Vec<(Rect, Hit)>,
    hover: Option<usize>,
    pressed: Option<usize>,
    /// Dragging the titlebar: pointer offset inside the window (logical DIPs).
    drag_grab: Option<Point>,
    pending: Vec<SettingsAction>,
}

impl SettingsWindow {
    pub fn is_open(&self) -> bool {
        self.surface.is_some()
    }

    pub fn open(&mut self, host: &mut dyn Host, tab: Tab, snap: &Snapshot) {
        self.tab = tab;
        self.scroll = 0.0;
        if let Some(s) = self.surface {
            host.set_visible(s, true);
            host.focus(s);
            self.draw(host, snap);
            return;
        }
        let work = host
            .monitors()
            .into_iter()
            .find(|m| m.primary)
            .or_else(|| host.monitors().into_iter().next())
            .map_or(Rect::new(0.0, 0.0, 1440.0, 900.0), |m| m.work_area);
        let w = WIN_W.min((work.width() - 32.0).max(480.0));
        let h = WIN_H.min((work.height() - 32.0).max(380.0));
        let bounds = Rect::new(
            work.x() + (work.width() - w) / 2.0,
            work.y() + (work.height() - h) / 2.0,
            w,
            h,
        );
        let Ok(surface) = host.create_surface(SurfaceSpec {
            name: "settings",
            layer: Layer::Overlay,
            bounds,
            input: true,
            accepts_drops: false,
            keyboard: true,
        }) else {
            return;
        };
        self.bounds = bounds;
        self.surface = Some(surface);
        host.set_visible(surface, true);
        host.focus(surface);
        self.draw(host, snap);
    }

    pub fn close(&mut self, host: &mut dyn Host) {
        if let Some(s) = self.surface.take() {
            host.destroy_surface(s);
        }
        self.hits.clear();
        self.hover = None;
        self.pressed = None;
        self.drag_grab = None;
    }

    pub fn take_actions(&mut self) -> Vec<SettingsAction> {
        std::mem::take(&mut self.pending)
    }

    pub fn draw(&mut self, host: &mut dyn Host, snap: &Snapshot) {
        let Some(surface) = self.surface else { return };
        let size = self.bounds.size;
        let mut scene = Scene::new(size);
        let mut hits = Vec::new();
        let frame = Rect::new(0.0, 0.0, size.width, size.height);

        // Window frame
        scene.push(Op::Shadow {
            rect: frame,
            radius: RADIUS,
            blur: 24.0,
            offset: Vector::new(0.0, 8.0),
            color: Color::BLACK.with_alpha(0.18),
        });
        scene.push(Op::RoundedRect {
            rect: frame,
            radius: RADIUS,
            fill: BG_MAIN,
        });
        // Sidebar background (left)
        scene.push(Op::PushClip(frame));
        scene.push(Op::RoundedRect {
            rect: Rect::new(0.0, 0.0, SIDEBAR_W, size.height),
            radius: 0.0,
            fill: BG_SIDEBAR,
        });
        scene.push(Op::Line {
            from: Point::new(SIDEBAR_W, 0.0),
            to: Point::new(SIDEBAR_W, size.height),
            width: 1.0,
            color: BORDER,
            round: false,
        });

        // Brand title in sidebar
        text(
            &mut scene,
            "Lume 设置",
            Rect::new(18.0, 16.0, SIDEBAR_W - 24.0, 26.0),
            16.0,
            INK,
            true,
            Align::Start,
        );
        text(
            &mut scene,
            "浅色外观 · Rust 原生",
            Rect::new(18.0, 40.0, SIDEBAR_W - 24.0, 18.0),
            11.0,
            INK_SUB,
            false,
            Align::Start,
        );

        // Sidebar tabs
        for (i, (tab, label)) in Tab::ALL.iter().enumerate() {
            let rect = Rect::new(12.0, 72.0 + i as f32 * 42.0, SIDEBAR_W - 24.0, 36.0);
            let idx = hits.len();
            hits.push((rect, Hit::Tab(*tab)));
            let active = self.tab == *tab;
            let hovered = self.hover == Some(idx);
            if active || hovered {
                scene.push(Op::RoundedRect {
                    rect,
                    radius: 10.0,
                    fill: if active {
                        ACCENT
                    } else {
                        Color::WHITE.with_alpha(0.7)
                    },
                });
            }
            text(
                &mut scene,
                label,
                Rect::new(rect.x() + 14.0, rect.y(), rect.width() - 20.0, rect.height()),
                13.5,
                if active { Color::WHITE } else { INK },
                active,
                Align::Start,
            );
        }

        // Right header bar
        let content_x = SIDEBAR_W;
        let content_w = size.width - SIDEBAR_W;
        let header_title = Tab::ALL
            .iter()
            .find(|(t, _)| *t == self.tab)
            .map_or("设置", |(_, l)| *l);
        text(
            &mut scene,
            header_title,
            Rect::new(content_x + 22.0, 12.0, content_w - 80.0, 30.0),
            17.0,
            INK,
            true,
            Align::Start,
        );
        // Close button
        let close_rect = Rect::new(size.width - 42.0, 12.0, 28.0, 28.0);
        let close_idx = hits.len();
        hits.push((close_rect, Hit::Close));
        let close_hover = self.hover == Some(close_idx);
        scene.push(Op::RoundedRect {
            rect: close_rect,
            radius: 14.0,
            fill: if close_hover { DANGER } else { CHIP_BG },
        });
        let cc = close_rect.center();
        let d = 5.0;
        let xcol = if close_hover { Color::WHITE } else { INK_SUB };
        for (a, b) in [
            (Point::new(cc.x - d, cc.y - d), Point::new(cc.x + d, cc.y + d)),
            (Point::new(cc.x + d, cc.y - d), Point::new(cc.x - d, cc.y + d)),
        ] {
            scene.push(Op::Line {
                from: a,
                to: b,
                width: 1.6,
                color: xcol,
                round: true,
            });
        }
        scene.push(Op::Line {
            from: Point::new(content_x, HEADER_H),
            to: Point::new(size.width, HEADER_H),
            width: 1.0,
            color: BORDER,
            round: false,
        });

        // Scrollable content area
        let viewport = Rect::new(content_x, HEADER_H + 1.0, content_w, size.height - HEADER_H - 1.0);
        scene.push(Op::PushClip(viewport));
        let mut y = HEADER_H + 16.0 - self.scroll;
        let x = content_x + 20.0;
        let w = content_w - 40.0;
        let mut ctx = Ui {
            scene: &mut scene,
            hits: &mut hits,
            viewport,
            hover: self.hover,
        };
        match self.tab {
            Tab::Widgets => draw_widgets_tab(&mut ctx, snap, x, &mut y, w),
            Tab::Dock => draw_dock_tab(&mut ctx, &snap.dock, x, &mut y, w),
            Tab::Island => draw_island_tab(&mut ctx, snap, x, &mut y, w),
            Tab::System => draw_system_tab(&mut ctx, snap, x, &mut y, w),
        }
        let content_h = (y + self.scroll) - HEADER_H + 12.0;
        self.max_scroll = (content_h - viewport.height()).max(0.0);
        self.scroll = self.scroll.clamp(0.0, self.max_scroll);

        // Scrollbar thumb when scrollable
        if self.max_scroll > 1.0 {
            let ratio = viewport.height() / content_h;
            let bar_h = (viewport.height() * ratio).max(28.0);
            let bar_y = viewport.y() + 4.0
                + (viewport.height() - bar_h - 8.0) * (self.scroll / self.max_scroll);
            scene.push(Op::RoundedRect {
                rect: Rect::new(size.width - 7.0, bar_y, 4.0, bar_h),
                radius: 2.0,
                fill: INK_SUB.with_alpha(0.32),
            });
        }
        scene.push(Op::PopClip);
        scene.push(Op::PopClip);

        // Crisp outer border on top
        scene.push(Op::Stroke {
            rect: frame.outset(-0.5),
            radius: RADIUS - 0.5,
            width: 1.0,
            color: BORDER,
            dashed: false,
        });

        self.hits = hits;
        host.set_hit_region(surface, &[frame]);
        host.present(surface, &scene);
    }

    pub fn event(&mut self, host: &mut dyn Host, event: &Event, snap: &Snapshot) -> bool {
        let Some(surface) = self.surface else {
            return false;
        };
        match event {
            Event::Key {
                surface: s,
                key: Key::Escape,
                ..
            } if *s == surface => {
                self.close(host);
                true
            }
            Event::Pointer {
                surface: s,
                position,
                event,
                ..
            } if *s == surface => {
                if let Some(grab) = self.drag_grab {
                    match event {
                        PointerEvent::Move => {
                            if let Some(cursor) = host.cursor() {
                                self.bounds.origin = Point::new(cursor.x - grab.x, cursor.y - grab.y);
                                host.set_bounds(surface, self.bounds);
                            }
                            return false;
                        }
                        PointerEvent::Up(_) | PointerEvent::Cancel => {
                            self.drag_grab = None;
                            return false;
                        }
                        _ => {}
                    }
                }
                let hit = self
                    .hits
                    .iter()
                    .rposition(|(r, _)| r.contains(*position));
                match event {
                    PointerEvent::Move => {
                        if self.hover != hit {
                            self.hover = hit;
                            self.draw(host, snap);
                        }
                    }
                    PointerEvent::Leave | PointerEvent::Cancel => {
                        self.pressed = None;
                        if self.hover.take().is_some() {
                            self.draw(host, snap);
                        }
                    }
                    PointerEvent::Down(Button::Primary) => {
                        if hit.is_none() && position.y <= HEADER_H {
                            self.drag_grab = Some(*position);
                        } else {
                            self.pressed = hit;
                        }
                    }
                    PointerEvent::Up(Button::Primary) => {
                        let p = self.pressed.take();
                        if let Some(i) = hit.filter(|&i| p == Some(i))
                            && let Some((_, target)) = self.hits.get(i).cloned()
                        {
                            match target {
                                Hit::Close => {
                                    self.close(host);
                                    return true;
                                }
                                Hit::Tab(tab) => {
                                    if self.tab != tab {
                                        self.tab = tab;
                                        self.scroll = 0.0;
                                        self.hover = None;
                                        self.draw(host, snap);
                                    }
                                }
                                Hit::Action(act) => {
                                    self.pending.push(act);
                                    return true;
                                }
                            }
                        }
                    }
                    PointerEvent::Scroll { dy, .. } if *dy != 0.0 && position.x >= SIDEBAR_W => {
                        let next = (self.scroll - dy * 42.0).clamp(0.0, self.max_scroll);
                        if (next - self.scroll).abs() > 0.5 {
                            self.scroll = next;
                            self.draw(host, snap);
                        }
                    }
                    _ => {}
                }
                false
            }
            _ => false,
        }
    }
}

// ---- Reusable light-mode UI primitives --------------------------------------

struct Ui<'a> {
    scene: &'a mut Scene,
    hits: &'a mut Vec<(Rect, Hit)>,
    viewport: Rect,
    hover: Option<usize>,
}

impl Ui<'_> {
    fn push_hit(&mut self, rect: Rect, action: SettingsAction) -> (usize, bool) {
        if rect.bottom() < self.viewport.y() || rect.y() > self.viewport.bottom() {
            return (usize::MAX, false);
        }
        let idx = self.hits.len();
        self.hits.push((rect, Hit::Action(action)));
        (idx, self.hover == Some(idx))
    }

    fn card_bg(&mut self, rect: Rect) {
        self.scene.push(Op::RoundedRect {
            rect,
            radius: 14.0,
            fill: CARD_BG,
        });
        self.scene.push(Op::Stroke {
            rect: rect.outset(-0.5),
            radius: 13.5,
            width: 1.0,
            color: BORDER,
            dashed: false,
        });
    }

    fn toggle_row(
        &mut self,
        x: f32,
        y: &mut f32,
        w: f32,
        title: &str,
        sub: &str,
        on: bool,
        action: SettingsAction,
    ) {
        let h = if sub.is_empty() { 46.0 } else { 58.0 };
        let rect = Rect::new(x, *y, w, h);
        self.card_bg(rect);
        if sub.is_empty() {
            text(
                self.scene,
                title,
                Rect::new(x + 16.0, *y, w - 84.0, h),
                13.5,
                INK,
                true,
                Align::Start,
            );
        } else {
            text(
                self.scene,
                title,
                Rect::new(x + 16.0, *y + 9.0, w - 84.0, 22.0),
                13.5,
                INK,
                true,
                Align::Start,
            );
            text(
                self.scene,
                sub,
                Rect::new(x + 16.0, *y + 31.0, w - 84.0, 18.0),
                11.5,
                INK_SUB,
                false,
                Align::Start,
            );
        }
        let sw = Rect::new(x + w - 58.0, *y + (h - 24.0) / 2.0, 42.0, 24.0);
        let (_, _) = self.push_hit(sw, action);
        draw_switch(self.scene, sw, on);
        *y += h + 10.0;
    }

    fn segmented(
        &mut self,
        x: f32,
        y: &mut f32,
        w: f32,
        title: &str,
        items: &[(&str, bool, SettingsAction)],
    ) {
        let h = 68.0;
        let rect = Rect::new(x, *y, w, h);
        self.card_bg(rect);
        text(
            self.scene,
            title,
            Rect::new(x + 16.0, *y + 8.0, w - 32.0, 20.0),
            12.5,
            INK_SUB,
            true,
            Align::Start,
        );
        let seg_bg = Rect::new(x + 14.0, *y + 32.0, w - 28.0, 28.0);
        self.scene.push(Op::RoundedRect {
            rect: seg_bg,
            radius: 9.0,
            fill: CHIP_BG,
        });
        let each = (seg_bg.width() - 4.0) / items.len().max(1) as f32;
        for (i, (label, active, act)) in items.iter().enumerate() {
            let r = Rect::new(seg_bg.x() + 2.0 + i as f32 * each, seg_bg.y() + 2.0, each, 24.0);
            let (_, hovered) = self.push_hit(r, *act);
            if *active || hovered {
                self.scene.push(Op::RoundedRect {
                    rect: r,
                    radius: 7.0,
                    fill: if *active {
                        CARD_BG
                    } else {
                        CARD_BG.with_alpha(0.6)
                    },
                });
            }
            text(
                self.scene,
                label,
                r,
                12.0,
                if *active { ACCENT } else { INK },
                *active,
                Align::Center,
            );
        }
        *y += h + 10.0;
    }

    fn stepper(
        &mut self,
        x: f32,
        y: &mut f32,
        w: f32,
        title: &str,
        value_text: &str,
        minus: SettingsAction,
        plus: SettingsAction,
    ) {
        let h = 46.0;
        let rect = Rect::new(x, *y, w, h);
        self.card_bg(rect);
        text(
            self.scene,
            title,
            Rect::new(x + 16.0, *y, w - 160.0, h),
            13.5,
            INK,
            true,
            Align::Start,
        );
        let m_rect = Rect::new(x + w - 124.0, *y + 9.0, 28.0, 28.0);
        let p_rect = Rect::new(x + w - 42.0, *y + 9.0, 28.0, 28.0);
        let (_, mh) = self.push_hit(m_rect, minus);
        let (_, ph) = self.push_hit(p_rect, plus);
        draw_mini_btn(self.scene, m_rect, "−", mh, false);
        text(
            self.scene,
            value_text,
            Rect::new(x + w - 94.0, *y, 50.0, h),
            12.5,
            INK,
            true,
            Align::Center,
        );
        draw_mini_btn(self.scene, p_rect, "+", ph, false);
        *y += h + 10.0;
    }

    fn action_btn(
        &mut self,
        rect: Rect,
        label: &str,
        action: SettingsAction,
        primary: bool,
    ) {
        let (_, hovered) = self.push_hit(rect, action);
        let fill = if primary {
            if hovered {
                ACCENT.with_alpha(0.88)
            } else {
                ACCENT
            }
        } else if hovered {
            CARD_HOVER
        } else {
            CHIP_BG
        };
        self.scene.push(Op::RoundedRect {
            rect,
            radius: 8.0,
            fill,
        });
        text(
            self.scene,
            label,
            rect,
            12.0,
            if primary { Color::WHITE } else { INK },
            primary,
            Align::Center,
        );
    }
}

fn draw_widgets_tab(ui: &mut Ui<'_>, snap: &Snapshot, x: f32, y: &mut f32, w: f32) {
    text(
        ui.scene,
        "开关与自定义所有桌面组件（右键桌面组件也可快速调整）",
        Rect::new(x + 2.0, *y, w, 20.0),
        12.0,
        INK_SUB,
        false,
        Align::Start,
    );
    *y += 28.0;

    for (idx, (label, on, info)) in snap.widgets.iter().enumerate() {
        let has_controls = *on;
        let has_extra = info.extra_label.is_some();
        let h = if !has_controls {
            54.0
        } else if has_extra {
            132.0
        } else {
            98.0
        };
        let rect = Rect::new(x, *y, w, h);
        ui.card_bg(rect);

        // Title + status badge
        text(
            ui.scene,
            label,
            Rect::new(x + 16.0, *y + 12.0, 120.0, 26.0),
            14.5,
            INK,
            true,
            Align::Start,
        );
        let status = if *on {
            format!("已开启 · {}", material_label(info.material))
        } else {
            "已关闭".into()
        };
        text(
            ui.scene,
            &status,
            Rect::new(x + 104.0, *y + 13.0, 200.0, 24.0),
            12.0,
            if *on { ACCENT } else { INK_SUB },
            false,
            Align::Start,
        );

        // Copy button (when enabled and supported)
        if *on && info.can_create {
            let copy_r = Rect::new(x + w - 138.0, *y + 13.0, 68.0, 26.0);
            ui.action_btn(copy_r, "+ 副本", SettingsAction::CreateWidgetCopy(idx), false);
        }

        // Toggle switch
        let sw = Rect::new(x + w - 58.0, *y + 14.0, 42.0, 24.0);
        ui.push_hit(sw, SettingsAction::ToggleWidget(idx));
        draw_switch(ui.scene, sw, *on);

        if *on {
            let row2_y = *y + 52.0;
            // Material cycle chip
            let mat_r = Rect::new(x + 16.0, row2_y, 134.0, 30.0);
            ui.action_btn(
                mat_r,
                &format!("材质: {}", material_label(info.material)),
                SettingsAction::CycleWidgetMaterial(idx),
                false,
            );
            // Lock toggle chip
            let lock_r = Rect::new(x + 158.0, row2_y, 92.0, 30.0);
            ui.action_btn(
                lock_r,
                if info.locked { "位置: 已锁定" } else { "位置: 可拖动" },
                SettingsAction::ToggleWidgetLock(idx),
                info.locked,
            );
            // Style switcher when styles exist
            if !info.styles.is_empty() {
                let style_name = info
                    .styles
                    .get(info.style_index)
                    .copied()
                    .unwrap_or("默认");
                let sx = x + 260.0;
                let sw_box = (w - 276.0).max(150.0);
                let prev_r = Rect::new(sx, row2_y, 28.0, 30.0);
                let next_r = Rect::new(sx + sw_box - 28.0, row2_y, 28.0, 30.0);
                let (_, ph) = ui.push_hit(prev_r, SettingsAction::StepWidgetStyle(idx, -1));
                let (_, nh) = ui.push_hit(next_r, SettingsAction::StepWidgetStyle(idx, 1));
                draw_mini_btn(ui.scene, prev_r, "‹", ph, false);
                text(
                    ui.scene,
                    style_name,
                    Rect::new(sx + 30.0, row2_y, sw_box - 60.0, 30.0),
                    12.0,
                    INK,
                    true,
                    Align::Center,
                );
                draw_mini_btn(ui.scene, next_r, "›", nh, false);
            }
            // Extra numeric parameter (e.g. Pomodoro focus minutes / Clock scale %)
            if let (Some(elabel), Some(eval)) = (info.extra_label, info.extra_value) {
                let row3_y = *y + 92.0;
                text(
                    ui.scene,
                    elabel,
                    Rect::new(x + 16.0, row3_y, 120.0, 28.0),
                    12.5,
                    INK_SUB,
                    true,
                    Align::Start,
                );
                let m_r = Rect::new(x + 136.0, row3_y, 30.0, 28.0);
                let p_r = Rect::new(x + 242.0, row3_y, 30.0, 28.0);
                let (_, mh) = ui.push_hit(m_r, SettingsAction::AdjustWidgetExtra(idx, -1));
                let (_, ph) = ui.push_hit(p_r, SettingsAction::AdjustWidgetExtra(idx, 1));
                draw_mini_btn(ui.scene, m_r, "−", mh, false);
                text(
                    ui.scene,
                    &format!("{eval}{}", info.extra_unit),
                    Rect::new(x + 168.0, row3_y, 72.0, 28.0),
                    12.5,
                    INK,
                    true,
                    Align::Center,
                );
                draw_mini_btn(ui.scene, p_r, "+", ph, false);
            }
        }
        *y += h + 10.0;
    }
}

fn draw_dock_tab(ui: &mut Ui<'_>, d: &Preferences, x: f32, y: &mut f32, w: f32) {
    ui.toggle_row(
        x,
        y,
        w,
        "启用 Dock 栏",
        "关闭后托盘图标与桌面组件仍会继续运行",
        d.enabled,
        SettingsAction::ToggleDockEnabled,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "边缘呼出与自动收回（macOS 自动隐藏）",
        "窗口可铺满全屏，鼠标移到屏幕底边丝滑滑出 Dock，移开自动收回",
        d.summon_enabled && d.summon_mode == SummonMode::Edge,
        SettingsAction::ToggleEdgeSummon,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "常驻并保留工作区（不遮挡最大化窗口）",
        "通过 Windows AppBar 预留 Dock 高度，常驻显示且应用最大化停在 Dock 上方",
        d.reserve_work_area,
        SettingsAction::ToggleReserveWorkArea,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "窗口最小化 / 恢复神奇效果动画",
        "点击 Dock 应用时启用 GPU 丝滑缩放过渡动画",
        d.animation,
        SettingsAction::ToggleDockAnimation,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "Dock 始终置顶",
        "悬浮在普通窗口上方（全屏游戏/视频时仍会自动隐藏）",
        d.on_top,
        SettingsAction::ToggleDockOnTop,
    );
    let mat = d.material();
    ui.segmented(
        x,
        y,
        w,
        "Dock 材质",
        &[
            (
                "液态玻璃",
                mat == PlateMaterial::LiquidGlass,
                SettingsAction::SetDockMaterial(PlateMaterial::LiquidGlass),
            ),
            (
                "磨砂玻璃",
                mat == PlateMaterial::Frosted,
                SettingsAction::SetDockMaterial(PlateMaterial::Frosted),
            ),
            (
                "亚克力",
                mat == PlateMaterial::Acrylic,
                SettingsAction::SetDockMaterial(PlateMaterial::Acrylic),
            ),
            (
                "无材质",
                mat == PlateMaterial::None,
                SettingsAction::SetDockMaterial(PlateMaterial::None),
            ),
        ],
    );
    ui.segmented(
        x,
        y,
        w,
        "停靠位置",
        &[
            ("底部", d.edge == 0, SettingsAction::SetDockEdge(0)),
            ("顶部", d.edge == 1, SettingsAction::SetDockEdge(1)),
            ("左侧", d.edge == 2, SettingsAction::SetDockEdge(2)),
            ("右侧", d.edge == 3, SettingsAction::SetDockEdge(3)),
        ],
    );
    ui.stepper(
        x,
        y,
        w,
        "图标缩放比例",
        &format!("{}%", d.icon_scale),
        SettingsAction::StepDockScale(-5),
        SettingsAction::StepDockScale(5),
    );
    ui.stepper(
        x,
        y,
        w,
        "图标间距",
        &format!("{} px", d.icon_spacing),
        SettingsAction::StepDockSpacing(-2),
        SettingsAction::StepDockSpacing(2),
    );
    ui.stepper(
        x,
        y,
        w,
        "距屏幕边缘距离",
        &format!("{} px", d.bottom_offset),
        SettingsAction::StepDockOffset(-2),
        SettingsAction::StepDockOffset(2),
    );
    ui.stepper(
        x,
        y,
        w,
        "启动台面板大小",
        &format!("{}%", d.launchpad_scale),
        SettingsAction::StepLaunchpadScale(-5),
        SettingsAction::StepLaunchpadScale(5),
    );
    ui.stepper(
        x,
        y,
        w,
        "启动台图标大小",
        &format!("{}%", d.launchpad_icon_scale),
        SettingsAction::StepLaunchpadIconScale(-5),
        SettingsAction::StepLaunchpadIconScale(5),
    );
    ui.toggle_row(
        x,
        y,
        w,
        "显示运行中的应用",
        "",
        d.show_running,
        SettingsAction::ToggleShowRunning,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "悬停显示窗口预览（支持点叉或右键关闭）",
        "",
        d.running_preview,
        SettingsAction::ToggleRunningPreview,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "显示开始菜单图标",
        "",
        d.show_start_menu,
        SettingsAction::ToggleStartMenu,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "显示系统托盘按钮",
        "",
        d.show_notification_area,
        SettingsAction::ToggleTray,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "显示控制中心按钮",
        "",
        d.control_center,
        SettingsAction::ToggleControlCenter,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "图标倒影",
        "",
        d.reflection,
        SettingsAction::ToggleReflection,
    );
}

fn draw_island_tab(ui: &mut Ui<'_>, snap: &Snapshot, x: f32, y: &mut f32, w: f32) {
    let d = &snap.island_display;
    let m = &snap.island_messages.preferences;
    ui.toggle_row(
        x,
        y,
        w,
        "启用灵动岛",
        "顶部媒体播放控制与 QQ / 微信消息提醒胶囊",
        snap.island_on,
        SettingsAction::ToggleIsland,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "在所有显示器显示",
        "关闭则仅在主显示器顶部显示",
        d.screen == 0,
        SettingsAction::ToggleIslandAllScreens,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "空闲自动收起",
        "",
        d.auto_hide,
        SettingsAction::ToggleIslandAutoHide,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "悬停自动展开",
        "",
        d.hover_expand,
        SettingsAction::ToggleIslandHoverExpand,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "灵动岛始终置顶",
        "",
        d.topmost,
        SettingsAction::ToggleIslandTopmost,
    );
    ui.segmented(
        x,
        y,
        w,
        "灵动岛尺寸",
        &[
            ("小", d.size == IslandSize::Small, SettingsAction::SetIslandSize(IslandSize::Small)),
            ("标准", d.size == IslandSize::Standard, SettingsAction::SetIslandSize(IslandSize::Standard)),
            ("大", d.size == IslandSize::Large, SettingsAction::SetIslandSize(IslandSize::Large)),
        ],
    );
    ui.segmented(
        x,
        y,
        w,
        "灵动岛形态",
        &[
            ("悬浮胶囊", d.shape == IslandShape::Capsule, SettingsAction::SetIslandShape(IslandShape::Capsule)),
            ("顶部悬挂", d.shape == IslandShape::Standard, SettingsAction::SetIslandShape(IslandShape::Standard)),
        ],
    );
    ui.segmented(
        x,
        y,
        w,
        "灵动岛材质",
        &[
            ("经典黑", d.material == IslandMaterial::None, SettingsAction::SetIslandMaterial(IslandMaterial::None)),
            ("液态玻璃", d.material == IslandMaterial::LiquidGlass, SettingsAction::SetIslandMaterial(IslandMaterial::LiquidGlass)),
            ("磨砂玻璃", d.material == IslandMaterial::Frosted, SettingsAction::SetIslandMaterial(IslandMaterial::Frosted)),
            ("亚克力", d.material == IslandMaterial::Acrylic, SettingsAction::SetIslandMaterial(IslandMaterial::Acrylic)),
        ],
    );
    ui.toggle_row(
        x,
        y,
        w,
        "QQ 消息提醒",
        "",
        m.messages_qq,
        SettingsAction::ToggleIslandQq,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "微信消息提醒",
        "",
        m.messages_wechat,
        SettingsAction::ToggleIslandWechat,
    );
    ui.toggle_row(
        x,
        y,
        w,
        "显示消息内容预览",
        "",
        m.message_preview,
        SettingsAction::ToggleIslandPreview,
    );
}

fn draw_system_tab(ui: &mut Ui<'_>, snap: &Snapshot, x: f32, y: &mut f32, w: f32) {
    let [auto, fully, clear] = snap.taskbar;
    ui.toggle_row(
        x,
        y,
        w,
        "任务栏自动隐藏",
        "调用系统自动隐藏，退出 Lume 时自动恢复",
        auto,
        SettingsAction::Taskbar(TaskbarChoice::AutoHide),
    );
    ui.toggle_row(
        x,
        y,
        w,
        "任务栏完全隐藏",
        "彻底隐藏 Windows 任务栏并释放底部区域，退出自动恢复",
        fully,
        SettingsAction::Taskbar(TaskbarChoice::FullyHidden),
    );
    ui.toggle_row(
        x,
        y,
        w,
        "任务栏透明（Windows 10）",
        "Windows 11 需第三方注入核心，本版默认不注入",
        clear,
        SettingsAction::Taskbar(TaskbarChoice::Transparent),
    );

    let card = Rect::new(x, *y, w, 92.0);
    ui.card_bg(card);
    text(
        ui.scene,
        "桌面壁纸",
        Rect::new(x + 16.0, *y + 12.0, w - 32.0, 22.0),
        14.0,
        INK,
        true,
        Align::Start,
    );
    text(
        ui.scene,
        "静态图设为系统壁纸（锁屏一致）；视频通过 mpv 在桌面底层播放",
        Rect::new(x + 16.0, *y + 34.0, w - 32.0, 18.0),
        11.5,
        INK_SUB,
        false,
        Align::Start,
    );
    ui.action_btn(
        Rect::new(x + 16.0, *y + 56.0, 150.0, 28.0),
        "选择图片或视频…",
        SettingsAction::ChooseWallpaper,
        true,
    );
    ui.action_btn(
        Rect::new(x + 178.0, *y + 56.0, 130.0, 28.0),
        "恢复系统壁纸",
        SettingsAction::ClearWallpaper,
        false,
    );
    *y += 102.0;
}

fn material_label(m: WidgetMaterial) -> &'static str {
    match m {
        WidgetMaterial::None => "无材质",
        WidgetMaterial::Liquid => "液态玻璃",
        WidgetMaterial::Frosted => "磨砂",
        WidgetMaterial::Acrylic => "亚克力",
        WidgetMaterial::Solid => "普通",
    }
}

pub fn next_material(m: WidgetMaterial) -> WidgetMaterial {
    match m {
        WidgetMaterial::None => WidgetMaterial::Liquid,
        WidgetMaterial::Liquid => WidgetMaterial::Frosted,
        WidgetMaterial::Frosted => WidgetMaterial::Acrylic,
        WidgetMaterial::Acrylic => WidgetMaterial::Solid,
        WidgetMaterial::Solid => WidgetMaterial::None,
    }
}

fn draw_switch(scene: &mut Scene, rect: Rect, on: bool) {
    scene.push(Op::RoundedRect {
        rect,
        radius: rect.height() / 2.0,
        fill: if on { ACCENT } else { TRACK_OFF },
    });
    let knob = rect.height() - 4.0;
    let kx = if on {
        rect.right() - knob - 2.0
    } else {
        rect.x() + 2.0
    };
    scene.push(Op::Ellipse {
        rect: Rect::new(kx, rect.y() + 2.0, knob, knob),
        fill: Color::WHITE,
    });
}

fn draw_mini_btn(scene: &mut Scene, rect: Rect, label: &str, hovered: bool, accent: bool) {
    scene.push(Op::RoundedRect {
        rect,
        radius: 8.0,
        fill: if accent {
            ACCENT
        } else if hovered {
            CARD_HOVER
        } else {
            CHIP_BG
        },
    });
    text(
        scene,
        label,
        rect,
        14.0,
        if accent { Color::WHITE } else { INK },
        true,
        Align::Center,
    );
}

fn text(
    scene: &mut Scene,
    s: &str,
    rect: Rect,
    size: f32,
    color: Color,
    bold: bool,
    align: Align,
) {
    scene.push(Op::Text {
        rect,
        text: s.to_owned(),
        style: TextStyle {
            size,
            weight: if bold { 600 } else { 400 },
            color,
            align,
            ..TextStyle::default()
        },
    });
}
