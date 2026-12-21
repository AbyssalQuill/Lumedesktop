//! The composition root: owns the features, forwards events to them and
//! routes what they ask of each other. Platform-independent, so it is
//! tested on the headless host like the features.

use std::path::PathBuf;

use crate::islands::Islands;
use crate::settings::{SettingsAction, SettingsWindow, Snapshot as SettingsSnapshot, Tab as SettingsTab};
use crate::tray_popup::TrayPopup;
use crate::widgets::Widgets;
use lume_config::Loaded;
use lume_control_center::{ControlCenter, ControlCenterConfig};
use lume_dock::{Dock, DockConfig, DockRequest, PlateMaterial, Preferences, SummonMode, TaskbarChoice};
use lume_geometry::Rect;
use lume_launchpad::{Anchor, Launchpad, LaunchpadConfig, LaunchpadRequest};
use lume_platform::{App, Event, Host, HotkeyId, Menu, MenuItem, Monitor, MonitorId};
use lume_scene::{Acrylic, Material};
use lume_taskbar::{HideBehavior, TaskbarControl};
use lume_wallpaper::Wallpaper;

/// Token for the wallpaper file picker.
const WALLPAPER_PICK: u32 = 0x3A11;
/// Token for the notification-area icon's menu, and its items.
const APP_ICON: u32 = 0x1C0;
const OPEN_SETTINGS: u32 = 1;
const QUIT: u32 = 2;

/// Lume's notification-area menu.
fn app_icon_menu() -> Menu {
    Menu {
        shell_item: None,
        items: vec![
            MenuItem::Action {
                id: OPEN_SETTINGS,
                label: "打开 Lume 设置".into(),
                checked: false,
            },
            MenuItem::Separator,
            MenuItem::Action {
                id: QUIT,
                label: "退出 Lume".into(),
                checked: false,
            },
        ],
    }
}

/// Where settings live: `%LOCALAPPDATA%\Lume`, the original's data root, so
/// an existing install keeps its dock.
pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map_or_else(|| PathBuf::from("."), PathBuf::from)
        .join("Lume")
}

/// The original's wallpaper library: `Wallpapers` next to the program
/// when an install keeps it there, else under the data folder.
pub fn wallpaper_root(data_dir: &std::path::Path, lume_exe: &std::path::Path) -> PathBuf {
    let beside = lume_exe.parent().map(|d| d.join("Wallpapers"));
    match beside {
        Some(dir) if dir.join("library.json").is_file() => dir,
        _ => data_dir.join("Wallpapers"),
    }
}

/// The monitors that get a dock (`screen`: −1 primary, 0 every monitor,
/// n > 0 the one in `screenIdentity`, else the primary).
pub fn dock_monitors(prefs: &Preferences, monitors: &[Monitor]) -> Vec<String> {
    let primary = || {
        monitors
            .iter()
            .find(|m| m.primary)
            .or(monitors.first())
            .map(|m| m.identity.clone())
    };
    match prefs.screen {
        0 => monitors.iter().map(|m| m.identity.clone()).collect(),
        n if n > 0 => monitors
            .iter()
            .find(|m| m.identity == prefs.screen_identity)
            .map(|m| m.identity.clone())
            .or_else(primary)
            .into_iter()
            .collect(),
        _ => primary().into_iter().collect(),
    }
}

/// The launchpad follows the dock's material and its own size settings.
/// The dock's plate material, which its popups share.
fn material(prefs: &Preferences) -> Material {
    match prefs.material() {
        PlateMaterial::LiquidGlass => Material::LiquidGlass,
        PlateMaterial::Frosted => Material::Frosted,
        PlateMaterial::Acrylic => Material::Acrylic(Acrylic::default()),
        PlateMaterial::None => Material::None,
    }
}

fn launchpad_config(prefs: &Preferences) -> LaunchpadConfig {
    LaunchpadConfig {
        material: material(prefs),
        scale: prefs.launchpad_scale,
        icon_scale: prefs.launchpad_icon_scale,
        pinned: prefs.pinned.clone(),
        docked: prefs.dock_collections.clone(),
    }
}

#[derive(Debug)]
pub struct Shell {
    prefs: Preferences,
    /// One dock per monitor, all sharing `prefs`.
    docks: Vec<Dock>,
    launchpad: Launchpad,
    /// The dock's collection popup (the same feature, compact).
    collections: Launchpad,
    control_center: ControlCenter,
    tray_popup: TrayPopup,
    settings: SettingsWindow,
    islands: Islands,
    widgets: Widgets,
    wallpaper: Wallpaper,
    taskbar: TaskbarControl,
    /// The monitor a wallpaper is being picked for.
    wallpaper_for: Option<String>,
    summon: Option<HotkeyId>,
    prefs_path: PathBuf,
    lume_exe: PathBuf,
}

impl Shell {
    pub fn new(data_dir: &std::path::Path, lume_exe: PathBuf) -> Self {
        Self {
            prefs: Preferences::default(),
            docks: Vec::new(),
            launchpad: Launchpad::new(
                LaunchpadConfig::default(),
                lume_dock::prefs::Shelf::default(),
            ),
            collections: Launchpad::popup(
                LaunchpadConfig::default(),
                lume_dock::prefs::Shelf::default(),
            ),
            control_center: ControlCenter::new(ControlCenterConfig::default()),
            tray_popup: TrayPopup::default(),
            settings: SettingsWindow::default(),
            islands: Islands::new(data_dir),
            widgets: Widgets::new(data_dir),
            wallpaper: Wallpaper::new(wallpaper_root(data_dir, &lume_exe)),
            wallpaper_for: None,
            taskbar: TaskbarControl::new(data_dir),
            summon: None,
            prefs_path: data_dir.join("dock-preferences.json"),
            lume_exe,
        }
    }

    #[cfg(test)]
    pub fn docks(&self) -> &[Dock] {
        &self.docks
    }

    /// The first launchpad item's centre on its surface.
    #[cfg(test)]
    fn launchpad_item_center() -> lume_geometry::Point {
        let c = lume_launchpad::layout::Layout::new(lume_launchpad::layout::PANEL, 100)
            .cell(0)
            .center();
        lume_geometry::Point::new(c.x + lume_launchpad::MARGIN, c.y + lume_launchpad::MARGIN)
    }

    /// Saves the settings and hands them to every dock except `except`
    /// and to the launchpad.
    fn share_prefs(&mut self, host: &mut dyn Host, except: Option<usize>) {
        if let Err(e) = lume_config::save(&self.prefs_path, &self.prefs) {
            eprintln!("[lume] saving dock settings failed: {e}");
        }
        for (n, other) in self.docks.iter_mut().enumerate() {
            if Some(n) != except {
                other.set_prefs(host, self.prefs.clone());
            }
        }
        let config = launchpad_config(&self.prefs);
        self.launchpad
            .set_config(host, config.clone(), self.prefs.shelf.clone());
        self.collections
            .set_config(host, config, self.prefs.shelf.clone());
        self.control_center.set_config(
            host,
            ControlCenterConfig {
                material: material(&self.prefs),
            },
        );
    }

    /// An anchor for a launchpad or popup opened from dock `from`.
    fn anchor(&self, from: usize, dock: Rect) -> Option<Anchor> {
        let monitor = self.docks.get(from)?.monitor()?;
        Some(Anchor {
            work_area: monitor.work_area,
            dock: Some(dock),
            edge: self.prefs.edge(),
        })
    }

    /// Applies what the launchpad asked for to the shared settings, then
    /// saves and shares them once.
    fn launchpad_requests(&mut self, host: &mut dyn Host, popup: bool) {
        let from = if popup {
            &mut self.collections
        } else {
            &mut self.launchpad
        };
        let requests = from.take_requests();
        if requests.is_empty() {
            return;
        }
        self.prefs.shelf = from.shelf().clone();
        for request in requests {
            match request {
                LaunchpadRequest::ShelfChanged => {}
                LaunchpadRequest::Pin { path, first } => {
                    let slot = if first { 0 } else { self.prefs.pinned.len() };
                    self.prefs.pin_at(&path, slot);
                }
                LaunchpadRequest::Unpin(path) => {
                    self.prefs.unpin(&path);
                }
                LaunchpadRequest::DockCollection { id, on } => {
                    self.prefs.dock_collections.retain(|d| *d != id);
                    if on {
                        // Its members leave the dock's pinned list
                        // (`dock_model.cpp:875`).
                        self.prefs.dock_collections.insert(0, id.clone());
                        let members = self
                            .prefs
                            .collection(&id)
                            .map(|c| c.paths.clone())
                            .unwrap_or_default();
                        for path in &members {
                            self.prefs.unpin(path);
                        }
                    }
                }
                LaunchpadRequest::CollectionDeleted { id, members } => {
                    // A collection that was on the dock hands its members
                    // to the dock (`dock_session.cpp:1794`).
                    if self.prefs.dock_collections.contains(&id) {
                        for (slot, path) in members.iter().enumerate() {
                            self.prefs.pin_at(path, slot);
                        }
                    }
                }
            }
        }
        self.share_prefs(host, None);
    }

    /// Makes the set of docks match the monitors and settings: keeps docks
    /// that stay, closes the rest, starts new ones.
    fn arrange(&mut self, host: &mut dyn Host) {
        let wanted = if self.prefs.enabled {
            dock_monitors(&self.prefs, &host.monitors())
        } else {
            Vec::new()
        };
        let mut kept = Vec::with_capacity(wanted.len());
        for mut dock in self.docks.drain(..) {
            let on = dock.monitor().map(|m| m.identity.clone());
            if on.as_ref().is_some_and(|id| wanted.contains(id)) {
                kept.push(dock);
            } else {
                dock.close(host);
            }
        }
        for identity in wanted {
            if kept
                .iter()
                .any(|d| d.monitor().is_some_and(|m| m.identity == identity))
            {
                continue;
            }
            let mut dock = Dock::new(
                self.prefs.clone(),
                DockConfig {
                    lume_exe: self.lume_exe.clone(),
                    monitor: Some(identity),
                },
            );
            dock.start(host);
            kept.push(dock);
        }
        self.docks = kept;
        self.share_marks();
    }

    fn taskbar_marks(&self) -> [bool; 3] {
        let t = &self.taskbar.state;
        let hidden = t.enabled && t.auto_hide_taskbar;
        let fully = hidden && t.hide_behavior == HideBehavior::FullyHidden;
        [
            hidden && !fully,
            fully,
            t.enabled && t.transparent_taskbar && !fully,
        ]
    }

    fn settings_snapshot(&self) -> SettingsSnapshot {
        SettingsSnapshot {
            dock: self.prefs.clone(),
            widgets: self.widgets.summaries(),
            island_on: self.islands.is_on(),
            island_display: self.islands.display().clone(),
            island_messages: self.islands.messages().clone(),
            taskbar: self.taskbar_marks(),
        }
    }

    fn open_settings(&mut self, host: &mut dyn Host, tab: SettingsTab) {
        self.launchpad.close(host);
        self.collections.close(host);
        self.control_center.close(host);
        self.tray_popup.close(host);
        let snap = self.settings_snapshot();
        self.settings.open(host, tab, &snap);
        for dock in &mut self.docks {
            dock.set_lume_open(host, true);
        }
    }

    fn refresh_settings(&mut self, host: &mut dyn Host) {
        if self.settings.is_open() {
            let snap = self.settings_snapshot();
            self.settings.draw(host, &snap);
        }
    }

    fn apply_settings_action(&mut self, host: &mut dyn Host, action: SettingsAction) {
        let mut dock_changed = false;
        match action {
            SettingsAction::ToggleDockEnabled => {
                self.prefs.enabled = !self.prefs.enabled;
                if !self.prefs.enabled {
                    self.end_summon(host);
                }
                dock_changed = true;
            }
            SettingsAction::ToggleReserveWorkArea => {
                self.prefs.reserve_work_area = !self.prefs.reserve_work_area;
                if self.prefs.reserve_work_area {
                    self.prefs.summon_enabled = false;
                }
                self.register_summon(host);
                dock_changed = true;
            }
            SettingsAction::ToggleDockOnTop => {
                self.prefs.on_top = !self.prefs.on_top;
                dock_changed = true;
            }
            SettingsAction::ToggleEdgeSummon => {
                let on = !(self.prefs.summon_enabled && self.prefs.summon_mode == SummonMode::Edge);
                self.prefs.summon_enabled = on;
                self.prefs.summon_mode = if on {
                    SummonMode::Edge
                } else {
                    SummonMode::Shortcut
                };
                if on {
                    self.prefs.reserve_work_area = false;
                    self.prefs.on_top = false;
                } else {
                    self.end_summon(host);
                }
                self.register_summon(host);
                dock_changed = true;
            }
            SettingsAction::ToggleDockAnimation => {
                self.prefs.animation = !self.prefs.animation;
                dock_changed = true;
            }
            SettingsAction::ToggleShowRunning => {
                self.prefs.show_running = !self.prefs.show_running;
                dock_changed = true;
            }
            SettingsAction::ToggleRunningPreview => {
                self.prefs.running_preview = !self.prefs.running_preview;
                dock_changed = true;
            }
            SettingsAction::ToggleStartMenu => {
                self.prefs.show_start_menu = !self.prefs.show_start_menu;
                dock_changed = true;
            }
            SettingsAction::ToggleTray => {
                self.prefs.show_notification_area = !self.prefs.show_notification_area;
                dock_changed = true;
            }
            SettingsAction::ToggleControlCenter => {
                self.prefs.control_center = !self.prefs.control_center;
                dock_changed = true;
            }
            SettingsAction::ToggleReflection => {
                self.prefs.reflection = !self.prefs.reflection;
                dock_changed = true;
            }
            SettingsAction::SetDockMaterial(m) => {
                self.prefs.set_material(m);
                dock_changed = true;
            }
            SettingsAction::SetDockEdge(e) => {
                self.prefs.edge = e;
                dock_changed = true;
            }
            SettingsAction::StepDockScale(d) => {
                self.prefs.icon_scale =
                    (self.prefs.icon_scale as i32 + d).clamp(50, 120) as u32;
                dock_changed = true;
            }
            SettingsAction::StepDockSpacing(d) => {
                self.prefs.icon_spacing =
                    (self.prefs.icon_spacing as i32 + d).clamp(4, 24) as u32;
                dock_changed = true;
            }
            SettingsAction::StepDockOffset(d) => {
                self.prefs.bottom_offset =
                    (self.prefs.bottom_offset as i32 + d).clamp(0, 160) as u32;
                dock_changed = true;
            }
            SettingsAction::StepLaunchpadScale(d) => {
                self.prefs.launchpad_scale =
                    (self.prefs.launchpad_scale as i32 + d).clamp(60, 130) as u32;
                dock_changed = true;
            }
            SettingsAction::StepLaunchpadIconScale(d) => {
                self.prefs.launchpad_icon_scale =
                    (self.prefs.launchpad_icon_scale as i32 + d).clamp(70, 130) as u32;
                dock_changed = true;
            }
            SettingsAction::ToggleWidget(idx) => {
                self.widgets.toggle(host, idx);
                self.share_marks();
            }
            SettingsAction::CreateWidgetCopy(idx) => {
                self.widgets.create_copy(host, idx);
            }
            SettingsAction::CycleWidgetMaterial(idx) => {
                let cur = self
                    .widgets
                    .summaries()
                    .get(idx)
                    .map_or(lume_widget::WidgetMaterial::None, |(_, _, i)| i.material);
                let mut next = crate::settings::next_material(cur);
                // Some widgets don't support Solid; skip straight to None if unchanged.
                self.widgets.set_material(host, idx, next);
                let after = self
                    .widgets
                    .summaries()
                    .get(idx)
                    .map_or(cur, |(_, _, i)| i.material);
                if after == cur {
                    next = crate::settings::next_material(next);
                    self.widgets.set_material(host, idx, next);
                }
            }
            SettingsAction::StepWidgetStyle(idx, delta) => {
                if let Some((_, _, info)) = self.widgets.summaries().get(idx)
                    && !info.styles.is_empty()
                {
                    let len = info.styles.len() as isize;
                    let next = (info.style_index as isize + delta as isize).rem_euclid(len) as usize;
                    self.widgets.set_style_index(host, idx, next);
                }
            }
            SettingsAction::ToggleWidgetLock(idx) => {
                let locked = self
                    .widgets
                    .summaries()
                    .get(idx)
                    .is_some_and(|(_, _, i)| i.locked);
                self.widgets.set_locked(idx, !locked);
            }
            SettingsAction::AdjustWidgetExtra(idx, delta) => {
                self.widgets.adjust_extra(host, idx, delta);
            }
            SettingsAction::ToggleIsland => {
                self.islands.toggle(host);
                self.share_marks();
            }
            SettingsAction::ToggleIslandAllScreens => {
                self.islands.update_display(host, |d| {
                    d.screen = if d.screen == 0 { -1 } else { 0 };
                });
            }
            SettingsAction::ToggleIslandAutoHide => {
                self.islands.update_display(host, |d| d.auto_hide = !d.auto_hide);
            }
            SettingsAction::ToggleIslandHoverExpand => {
                self.islands
                    .update_display(host, |d| d.hover_expand = !d.hover_expand);
            }
            SettingsAction::ToggleIslandTopmost => {
                self.islands.update_display(host, |d| d.topmost = !d.topmost);
            }
            SettingsAction::ToggleIslandQq => {
                self.islands
                    .update_messages(host, |m| m.preferences.messages_qq = !m.preferences.messages_qq);
            }
            SettingsAction::ToggleIslandWechat => {
                self.islands.update_messages(host, |m| {
                    m.preferences.messages_wechat = !m.preferences.messages_wechat;
                });
            }
            SettingsAction::ToggleIslandPreview => {
                self.islands.update_messages(host, |m| {
                    m.preferences.message_preview = !m.preferences.message_preview;
                });
            }
            SettingsAction::SetIslandMaterial(m) => {
                self.islands.update_display(host, |d| d.material = m);
            }
            SettingsAction::SetIslandSize(s) => {
                self.islands.update_display(host, |d| d.size = s);
            }
            SettingsAction::SetIslandShape(s) => {
                self.islands.update_display(host, |d| d.shape = s);
            }
            SettingsAction::Taskbar(choice) => self.taskbar_choice(host, choice),
            SettingsAction::ChooseWallpaper => {
                let primary = host
                    .monitors()
                    .into_iter()
                    .find(|m| m.primary)
                    .or_else(|| host.monitors().into_iter().next());
                if let Some(mon) = primary {
                    let owner = self
                        .docks
                        .first()
                        .and_then(Dock::surface)
                        .unwrap_or(lume_platform::SurfaceId(1));
                    self.wallpaper_for = Some(mon.identity);
                    host.pick_files(owner, false, "选择壁纸（图片或视频）", WALLPAPER_PICK);
                }
            }
            SettingsAction::ClearWallpaper => {
                if let Some(mon) = host
                    .monitors()
                    .into_iter()
                    .find(|m| m.primary)
                    .or_else(|| host.monitors().into_iter().next())
                {
                    self.wallpaper.set(host, &mon.identity, None);
                }
            }
        }
        if dock_changed {
            self.prefs = self.prefs.clone().normalized();
            self.share_prefs(host, None);
            self.register_summon(host);
            self.arrange(host);
        }
        self.refresh_settings(host);
    }

    /// The menu marks the docks show for the island and the taskbar.
    fn share_marks(&mut self) {
        let island = self.islands.is_on();
        let marks = self.taskbar_marks();
        let widgets = self.widgets.marks();
        for dock in &mut self.docks {
            dock.set_island(island);
            dock.set_taskbar(marks);
            dock.set_widgets(widgets.clone());
        }
    }

    /// One of the dock menu's taskbar choices.
    fn taskbar_choice(&mut self, host: &mut dyn Host, choice: TaskbarChoice) {
        self.taskbar.set(host, |s| {
            let hidden = s.enabled && s.auto_hide_taskbar;
            match choice {
                TaskbarChoice::Transparent => {
                    let on = !(s.enabled && s.transparent_taskbar);
                    s.transparent_taskbar = on;
                    s.enabled = on || hidden;
                }
                TaskbarChoice::AutoHide | TaskbarChoice::FullyHidden => {
                    let behavior = if choice == TaskbarChoice::AutoHide {
                        HideBehavior::AutoHide
                    } else {
                        HideBehavior::FullyHidden
                    };
                    let on = !(hidden && s.hide_behavior == behavior);
                    s.auto_hide_taskbar = on;
                    if on {
                        s.hide_behavior = behavior;
                    }
                    s.enabled = on || (s.enabled && s.transparent_taskbar);
                }
            }
        });
        self.share_marks();
    }

    /// Registers the summon shortcut from the settings (or drops it).
    fn register_summon(&mut self, host: &mut dyn Host) {
        if let Some(id) = self.summon.take() {
            host.unregister_hotkey(id);
        }
        host.watch_screen_edge(self.prefs.summon_edge());
        if let Some(hotkey) = self.prefs.summon_hotkey() {
            match host.register_hotkey(hotkey) {
                Ok(id) => self.summon = Some(id),
                Err(e) => eprintln!("[lume] summon shortcut unavailable: {e}"),
            }
        }
    }

    /// The summon shortcut: raise the dock under the pointer, or put a
    /// raised dock back.
    fn toggle_summon(&mut self, host: &mut dyn Host) {
        if self.docks.iter().any(Dock::is_summoned) {
            self.end_summon(host);
            return;
        }
        let cursor = host.cursor();
        let index = cursor
            .and_then(|p| {
                self.docks
                    .iter()
                    .position(|d| d.monitor().is_some_and(|m| m.bounds.contains(p)))
            })
            .unwrap_or(0);
        if let Some(dock) = self.docks.get_mut(index) {
            dock.set_summoned(host, true);
            host.watch_outside_clicks(true);
        }
    }

    /// The pointer was pushed against the dock's edge of `monitor`: raise
    /// that monitor's dock, unless a fullscreen app has it (#127).
    fn edge_summon(&mut self, host: &mut dyn Host, monitor: MonitorId) {
        if self.prefs.summon_edge().is_none() || self.docks.iter().any(Dock::is_summoned) {
            return;
        }
        if let Some(dock) = self
            .docks
            .iter_mut()
            .find(|d| d.monitor().is_some_and(|m| m.id == monitor) && !d.is_under_fullscreen())
        {
            dock.set_summoned(host, true);
            host.watch_outside_clicks(true);
        }
    }

    fn end_summon(&mut self, host: &mut dyn Host) {
        if !self.docks.iter().any(Dock::is_summoned) {
            return;
        }
        for dock in &mut self.docks {
            dock.retract(host);
        }
        if !self.tray_popup.is_open() {
            host.watch_outside_clicks(false);
        }
    }

    fn handle(&mut self, host: &mut dyn Host, from: usize, requests: Vec<DockRequest>) {
        for request in requests {
            match request {
                DockRequest::PrefsChanged => {
                    let Some(dock) = self.docks.get(from) else {
                        continue;
                    };
                    self.prefs = dock.prefs().clone();
                    self.share_prefs(host, Some(from));
                    self.register_summon(host);
                    if !self.prefs.enabled {
                        self.end_summon(host);
                    }
                    self.arrange(host);
                }
                DockRequest::ToggleLaunchpad { plate } => {
                    if let Some(anchor) = self.anchor(from, plate) {
                        self.collections.close(host);
                        self.tray_popup.close(host);
                        self.launchpad.toggle(host, anchor);
                    }
                }
                DockRequest::ToggleCollection { id, anchor } => {
                    if let Some(at) = self.anchor(from, anchor) {
                        self.launchpad.close(host);
                        self.tray_popup.close(host);
                        self.collections.toggle_collection(host, at, &id);
                    }
                }
                DockRequest::RenameCollection { id, anchor } => {
                    if let Some(at) = self.anchor(from, anchor) {
                        self.launchpad.close(host);
                        self.tray_popup.close(host);
                        self.collections.rename_in_popup(host, at, &id);
                    }
                }
                DockRequest::ToggleControlCenter { anchor } => {
                    if let Some(at) = self.anchor(from, anchor) {
                        self.launchpad.close(host);
                        self.collections.close(host);
                        self.tray_popup.close(host);
                        self.control_center.toggle(
                            host,
                            lume_control_center::Anchor {
                                work_area: at.work_area,
                                item: anchor,
                                edge: at.edge,
                            },
                        );
                    }
                }
                DockRequest::ToggleTray { anchor, toward } => {
                    if let Some(at) = self.anchor(from, anchor) {
                        self.launchpad.close(host);
                        self.collections.close(host);
                        self.control_center.close(host);
                        self.tray_popup.toggle(host, at.work_area, anchor, toward);
                    }
                }
                DockRequest::HideOverlays => {
                    self.end_summon(host);
                    self.launchpad.close(host);
                    self.collections.close(host);
                    self.control_center.close(host);
                    self.tray_popup.close(host);
                }
                DockRequest::EndSummon => {
                    if !self.launchpad.is_open()
                        && !self.collections.is_open()
                        && !self.control_center.is_open()
                        && !self.settings.is_open()
                        && !self.tray_popup.is_open()
                    {
                        self.end_summon(host);
                    }
                }
                DockRequest::OpenManager => self.open_settings(host, SettingsTab::Widgets),
                DockRequest::OpenSettings => self.open_settings(host, SettingsTab::Dock),
                DockRequest::ChooseWallpaper => {
                    let dock = &self.docks[from];
                    if let (Some(surface), Some(monitor)) = (dock.surface(), dock.monitor()) {
                        self.wallpaper_for = Some(monitor.identity.clone());
                        host.pick_files(surface, false, "选择壁纸（图片或视频）", WALLPAPER_PICK);
                    }
                }
                DockRequest::ClearWallpaper => {
                    if let Some(id) = self.docks[from].monitor().map(|m| m.identity.clone()) {
                        self.wallpaper.set(host, &id, None);
                    }
                }
                DockRequest::ToggleWidget(kind) => {
                    self.widgets.toggle(host, kind);
                    self.share_marks();
                }
                DockRequest::ToggleIsland => {
                    self.islands.toggle(host);
                    self.share_marks();
                }
                DockRequest::Taskbar(choice) => self.taskbar_choice(host, choice),
            }
        }
    }
}

impl App for Shell {
    fn start(&mut self, host: &mut dyn Host) {
        let prefs = match lume_config::load::<Preferences>(&self.prefs_path) {
            // First run: the dock is what this build is for, so turn it on.
            Loaded::Fresh => Preferences {
                enabled: true,
                ..Preferences::default()
            },
            Loaded::Failed(e) => {
                eprintln!("[lume] dock settings unreadable, starting fresh: {e}");
                Preferences {
                    enabled: true,
                    ..Preferences::default()
                }
            }
            loaded => loaded.value(),
        };
        self.prefs = prefs.normalized();
        host.show_app_icon(&app_icon_menu(), APP_ICON);
        self.launchpad = Launchpad::new(launchpad_config(&self.prefs), self.prefs.shelf.clone());
        self.collections =
            Launchpad::popup(launchpad_config(&self.prefs), self.prefs.shelf.clone());
        self.control_center = ControlCenter::new(ControlCenterConfig {
            material: material(&self.prefs),
        });
        self.islands.start(host);
        self.widgets.start(host);
        self.wallpaper.start(host);
        self.taskbar.start(host);
        self.arrange(host);
        self.register_summon(host);
    }

    fn event(&mut self, host: &mut dyn Host, event: &Event) {
        match event {
            Event::Hotkey(id) if Some(*id) == self.summon => {
                self.toggle_summon(host);
                return;
            }
            Event::OutsideClick => {
                self.end_summon(host);
            }
            Event::EdgeTouched { monitor } => {
                self.edge_summon(host, *monitor);
                return;
            }
            Event::MonitorsChanged => self.arrange(host),
            Event::AppIconOpened => {
                self.open_settings(host, SettingsTab::Widgets);
                return;
            }
            Event::Menu {
                token: APP_ICON,
                item,
            } => {
                if *item == Some(OPEN_SETTINGS) {
                    self.open_settings(host, SettingsTab::Widgets);
                } else if *item == Some(QUIT) {
                    host.quit();
                }
                return;
            }
            Event::Picked { token, paths } if *token == WALLPAPER_PICK => {
                if let (Some(id), Some(file)) = (self.wallpaper_for.take(), paths.first()) {
                    if let Err(e) = self.wallpaper.import_and_set(host, &id, file) {
                        eprintln!("[lume] wallpaper: {e}");
                    }
                }
                return;
            }
            _ => {}
        }
        self.wallpaper.event(host, event);
        self.taskbar.event(host, event);
        let mut n = 0;
        while n < self.docks.len() {
            self.docks[n].event(host, event);
            let requests = self.docks[n].take_requests();
            if !requests.is_empty() {
                self.handle(host, n, requests);
            }
            n += 1;
        }
        self.launchpad.event(host, event);
        self.launchpad_requests(host, false);
        self.collections.event(host, event);
        self.launchpad_requests(host, true);
        self.control_center.event(host, event);
        self.tray_popup.event(host, event);
        if self.settings.is_open() {
            let snap = self.settings_snapshot();
            let changed = self.settings.event(host, event, &snap);
            if changed && !self.settings.is_open() {
                for dock in &mut self.docks {
                    dock.set_lume_open(host, false);
                }
            }
            let actions = self.settings.take_actions();
            for act in actions {
                self.apply_settings_action(host, act);
            }
        }
        if self.islands.event(host, event) {
            self.open_settings(host, SettingsTab::Island);
        }
        let (marks_changed, widget_settings) = self.widgets.event(host, event);
        if marks_changed {
            self.share_marks();
            self.refresh_settings(host);
        }
        if widget_settings {
            self.open_settings(host, SettingsTab::Widgets);
        }
        if *event == Event::Exit && self.prefs.enabled {
            let _ = lume_config::save(&self.prefs_path, &self.prefs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lume_geometry::{Point, Scale};
    use lume_platform::headless::HeadlessHost;
    use lume_platform::{Layer, MonitorId};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lume-shell-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn two_monitors() -> HeadlessHost {
        let mut host = HeadlessHost::new();
        host.monitors.push(Monitor {
            id: MonitorId(2),
            identity: "headless-2".into(),
            bounds: Rect::new(1920.0, 0.0, 1280.0, 1024.0),
            work_area: Rect::new(1920.0, 0.0, 1280.0, 1024.0),
            scale: Scale(1.25),
            primary: false,
        });
        host
    }

    fn write(dir: &std::path::Path, prefs: &Preferences) {
        std::fs::create_dir_all(dir).unwrap();
        lume_config::save(&dir.join("dock-preferences.json"), prefs).unwrap();
    }

    fn docks_on_screen(host: &HeadlessHost) -> usize {
        host.surfaces
            .values()
            .filter(|s| s.spec.name == "dock")
            .count()
    }

    #[test]
    fn first_run_shows_the_dock() {
        let dir = temp("first");
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        assert!(host.surface("dock").is_some_and(|(_, s)| s.visible));
        assert!(!host.quit);
    }

    #[test]
    fn every_monitor_gets_a_dock_and_follows_unplugging() {
        let dir = temp("monitors");
        write(
            &dir,
            &Preferences {
                enabled: true,
                screen: 0,
                ..Preferences::default()
            },
        );
        let mut host = two_monitors();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        assert_eq!((shell.docks().len(), docks_on_screen(&host)), (2, 2));
        host.monitors.pop();
        shell.event(&mut host, &Event::MonitorsChanged);
        assert_eq!((shell.docks().len(), docks_on_screen(&host)), (1, 1));
    }

    #[test]
    fn a_chosen_monitor_falls_back_to_the_primary() {
        let monitors = two_monitors().monitors;
        let mut prefs = Preferences {
            screen: 2,
            screen_identity: "headless-2".into(),
            ..Preferences::default()
        };
        assert_eq!(dock_monitors(&prefs, &monitors), ["headless-2"]);
        prefs.screen_identity = "unplugged".into();
        assert_eq!(dock_monitors(&prefs, &monitors), ["headless-1"]);
        prefs.screen = -1;
        assert_eq!(dock_monitors(&prefs, &monitors), ["headless-1"]);
    }

    #[test]
    fn the_shortcut_summons_the_dock_under_the_pointer() {
        let dir = temp("summon");
        write(
            &dir,
            &Preferences {
                enabled: true,
                screen: 0,
                summon_enabled: true,
                ..Preferences::default()
            },
        );
        let mut host = two_monitors();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        assert_eq!(host.hotkeys.len(), 1, "Win+Insert registered");
        assert!(host.hotkeys[0].modifiers.win && host.hotkeys[0].key == 45);

        host.cursor = Some(Point::new(2500.0, 500.0));
        let id = shell.summon.unwrap();
        shell.event(&mut host, &Event::Hotkey(id));
        assert!(!shell.docks()[0].is_summoned() && shell.docks()[1].is_summoned());
        assert!(host.watching_outside_clicks);
        let raised = host
            .surfaces
            .values()
            .filter(|s| s.spec.layer == Layer::Overlay)
            .count();
        assert_eq!(raised, 1);

        shell.event(&mut host, &Event::OutsideClick);
        assert!(shell.docks().iter().all(|d| !d.is_summoned()));
        assert!(!host.watching_outside_clicks);
    }

    #[test]
    fn the_control_center_opens_from_the_dock_and_closes_with_overlays() {
        let dir = temp("control-center");
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        let anchor = Rect::new(1200.0, 960.0, 56.0, 62.0);
        shell.handle(
            &mut host,
            0,
            vec![DockRequest::ToggleControlCenter { anchor }],
        );
        assert!(shell.control_center.is_open());
        assert!(
            host.surface("control-center")
                .is_some_and(|(_, s)| s.visible && s.spec.layer == Layer::Overlay)
        );
        shell.handle(&mut host, 0, vec![DockRequest::HideOverlays]);
        assert!(!shell.control_center.is_open());
    }

    #[test]
    fn the_dock_menu_switches_time_widgets_and_their_copies() {
        let dir = temp("widgets");
        std::fs::create_dir_all(&dir).unwrap();
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        let marks = |shell: &Shell| -> Vec<bool> {
            shell.docks[0]
                .widget_marks()
                .iter()
                .map(|(_, on)| *on)
                .collect()
        };
        let labels: Vec<String> = shell.docks[0]
            .widget_marks()
            .iter()
            .map(|(l, _)| l.clone())
            .collect();
        assert_eq!(
            labels,
            [
                "时间",
                "日历",
                "天气",
                "待办清单",
                "黄历",
                "性能",
                "番茄钟",
                "倒数日"
            ]
        );
        assert_eq!(marks(&shell), [false; 8]);
        shell.handle(&mut host, 0, vec![DockRequest::ToggleWidget(0)]);
        assert_eq!(
            marks(&shell),
            [true, false, false, false, false, false, false, false]
        );
        let first = *host.surfaces.keys().last().unwrap();
        // 新建时间 in the widget's own menu: a copy in slot 1, on.
        shell.event(
            &mut host,
            &Event::Menu {
                token: 0x0C00_0100,
                item: Some(lume_widget::menu::CREATE),
            },
        );
        assert_eq!(shell.widgets.count(0), 2);
        assert!(dir.join("ui-preferences.json.instance-1.json").is_file());
        // The kind's switch pauses the copy and brings it back.
        shell.handle(&mut host, 0, vec![DockRequest::ToggleWidget(0)]);
        assert_eq!(shell.widgets.count(0), 1);
        assert!(!host.surfaces.contains_key(&first));
        assert_eq!(
            std::fs::read_to_string(dir.join("ui-preferences.json.paused")).unwrap(),
            "1\n"
        );
        shell.handle(&mut host, 0, vec![DockRequest::ToggleWidget(0)]);
        assert_eq!(shell.widgets.count(0), 2);
        assert!(!dir.join("ui-preferences.json.paused").exists());
        // 关闭组件 on the copy closes just that one; on the first, the kind
        // shows as off in the dock.
        shell.event(
            &mut host,
            &Event::Menu {
                token: 0x0C00_0101,
                item: Some(lume_widget::menu::CLOSE),
            },
        );
        assert_eq!(shell.widgets.count(0), 1);
        shell.event(
            &mut host,
            &Event::Menu {
                token: 0x0C00_0100,
                item: Some(lume_widget::menu::CLOSE),
            },
        );
        assert_eq!(marks(&shell), [false; 8]);
        // The other kinds switch the same way, and come back after a restart.
        shell.handle(
            &mut host,
            0,
            vec![
                DockRequest::ToggleWidget(1),
                DockRequest::ToggleWidget(2),
                DockRequest::ToggleWidget(3),
                DockRequest::ToggleWidget(4),
                DockRequest::ToggleWidget(5),
                DockRequest::ToggleWidget(6),
                DockRequest::ToggleWidget(7),
            ],
        );
        assert_eq!(
            marks(&shell),
            [false, true, true, true, true, true, true, true]
        );
        assert!(dir.join("performance-preferences.json").is_file());
        assert!(dir.join("weather-preferences.json").is_file());
        assert!(dir.join("almanac-preferences.json").is_file());
        assert!(dir.join("pomodoro-preferences.json").is_file());
        assert!(dir.join("calendar-preferences.json").is_file());
        let surfaces = host.surfaces.len();
        let mut again = Shell::new(&dir, "lume.exe".into());
        let mut fresh = HeadlessHost::new();
        again.start(&mut fresh);
        assert_eq!(
            again.docks[0]
                .widget_marks()
                .iter()
                .map(|(_, on)| *on)
                .collect::<Vec<_>>(),
            [false, true, true, true, true, true, true, true]
        );
        assert!(surfaces > 7);
    }

    #[test]
    fn the_dock_menu_switches_the_island_and_notices_reach_every_screen() {
        let dir = temp("island");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("dynamic-island-preferences-display.json"),
            r#"{"version":1,"screen":0,"countdownTitle":"考试"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("dynamic-island-preferences-notifications.json"),
            r#"{"version":1,"preferences":{"messagesWeChat":true}}"#,
        )
        .unwrap();
        let mut host = two_monitors();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        assert!(shell.islands.islands().is_empty(), "off by default");
        shell.handle(&mut host, 0, vec![DockRequest::ToggleIsland]);
        assert_eq!(shell.islands.islands().len(), 2, "one per screen");
        assert!(host.media.watching);
        assert_eq!(host.notices.sources[0].key, "wechat");
        let saved = std::fs::read_to_string(dir.join("dynamic-island-preferences.json")).unwrap();
        assert!(saved.contains("\"enabled\": true"), "{saved}");
        host.notices.queue.push(lume_platform::Notice {
            source: "wechat".into(),
            app: "微信".into(),
            title: String::new(),
            body: String::new(),
            icon: None,
            token: 4,
        });
        shell.event(&mut host, &Event::NoticesArrived);
        let shown = host
            .surfaces
            .values()
            .filter(|s| s.spec.name == "island" && s.spec.layer == Layer::Overlay)
            .count();
        assert_eq!(shown, 2);
        shell.handle(&mut host, 0, vec![DockRequest::ToggleIsland]);
        assert!(shell.islands.islands().is_empty());
        assert!(!host.media.watching && host.notices.sources.is_empty());
        // The keys this build does not use survive.
        let display =
            std::fs::read_to_string(dir.join("dynamic-island-preferences-display.json")).unwrap();
        assert!(display.contains("考试"));
    }

    #[test]
    fn the_dock_menu_sets_a_wallpaper_on_its_own_screen() {
        let dir = temp("wallpaper");
        std::fs::create_dir_all(&dir).unwrap();
        let video = dir.join("海浪.mp4");
        std::fs::write(&video, b"mp4").unwrap();
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, dir.join("lume.exe"));
        shell.start(&mut host);
        shell.handle(&mut host, 0, vec![DockRequest::ChooseWallpaper]);
        assert_eq!(host.pickers.len(), 1);
        let token = host.pickers[0].2;
        shell.event(
            &mut host,
            &Event::Picked {
                token,
                paths: vec![video],
            },
        );
        let shown = &host.wallpapers.shown["headless-1"];
        assert_eq!(shown.kind, lume_platform::WallpaperKind::Moving);
        assert!(shown.path.starts_with(dir.join("Wallpapers").join("media")));
        shell.handle(&mut host, 0, vec![DockRequest::ClearWallpaper]);
        assert!(host.wallpapers.shown.is_empty());
    }

    #[test]
    fn the_notification_area_icon_quits_lume() {
        let dir = temp("app-icon");
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        let (menu, token) = host.app_icon.clone().expect("icon shown");
        assert_eq!(menu, app_icon_menu());
        shell.event(&mut host, &Event::Menu { token, item: None });
        assert!(!host.quit);
        shell.event(
            &mut host,
            &Event::Menu {
                token,
                item: Some(QUIT),
            },
        );
        assert!(host.quit);
    }

    #[test]
    fn the_dock_menu_hides_the_taskbar_and_exit_puts_it_back() {
        let dir = temp("taskbar");
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        shell.handle(
            &mut host,
            0,
            vec![DockRequest::Taskbar(TaskbarChoice::FullyHidden)],
        );
        assert!(host.taskbar.hidden && host.taskbar.auto_hide);
        assert_eq!(shell.docks[0].taskbar_marks(), [false, true, false]);
        shell.handle(
            &mut host,
            0,
            vec![DockRequest::Taskbar(TaskbarChoice::AutoHide)],
        );
        assert!(!host.taskbar.hidden && host.taskbar.auto_hide);
        shell.event(&mut host, &Event::Exit);
        assert!(!host.taskbar.auto_hide, "put back on exit");
        // The next start hides it again.
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        assert!(host.taskbar.auto_hide);
    }

    #[test]
    fn the_screen_edge_summons_and_on_top_keeps_the_dock_up() {
        let dir = temp("edge");
        write(
            &dir,
            &Preferences {
                enabled: true,
                screen: 0,
                summon_enabled: true,
                summon_mode: SummonMode::Edge,
                ..Preferences::default()
            },
        );
        let mut host = two_monitors();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        assert!(host.hotkeys.is_empty(), "no shortcut in edge mode");
        assert_eq!(host.edge_watch, Some(lume_geometry::Edge::Bottom));
        let second = host.monitors[1].id;
        // Not over a fullscreen app.
        shell.event(
            &mut host,
            &Event::Fullscreen {
                monitor: second,
                active: true,
            },
        );
        shell.event(&mut host, &Event::EdgeTouched { monitor: second });
        assert!(shell.docks().iter().all(|d| !d.is_summoned()));
        shell.event(
            &mut host,
            &Event::Fullscreen {
                monitor: second,
                active: false,
            },
        );
        shell.event(&mut host, &Event::EdgeTouched { monitor: second });
        assert!(shell.docks()[1].is_summoned() && host.watching_outside_clicks);
        shell.event(&mut host, &Event::OutsideClick);
        assert!(shell.docks().iter().all(|d| !d.is_summoned()));

        // Kept on top: both docks stay above windows, summoned or not.
        let dir = temp("on-top");
        write(
            &dir,
            &Preferences {
                enabled: true,
                screen: 0,
                on_top: true,
                ..Preferences::default()
            },
        );
        let mut host = two_monitors();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        assert_eq!(host.edge_watch, None);
        let raised = host
            .surfaces
            .values()
            .filter(|s| s.spec.name == "dock" && s.spec.layer == Layer::Overlay)
            .count();
        assert_eq!(raised, 2);
    }

    #[test]
    fn the_launchpad_opens_from_the_dock_and_its_arrangement_is_saved() {
        let dir = temp("launchpad");
        let mut host = HeadlessHost::new();
        host.apps.desktop = ["a", "b"]
            .iter()
            .map(|n| lume_platform::DesktopItem {
                path: format!("C:\\Desk\\{n}.lnk").into(),
                folder: false,
            })
            .collect();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        let plate = Rect::new(700.0, 960.0, 520.0, 62.0);
        shell.handle(&mut host, 0, vec![DockRequest::ToggleLaunchpad { plate }]);
        let (id, pad) = host.surface("launchpad").unwrap();
        assert!(pad.visible);
        assert!(pad.spec.bounds.bottom() < 960.0 + lume_launchpad::MARGIN);

        // Files dropped on it are added and saved with the dock's settings.
        shell.event(
            &mut host,
            &Event::Drop {
                surface: id,
                event: lume_platform::DropEvent::Drop {
                    position: Point::new(400.0, 400.0),
                    paths: vec!["D:\\zed.exe".into()],
                    modifiers: lume_platform::Modifiers::default(),
                },
            },
        );
        let saved: Preferences = lume_config::load(&dir.join("dock-preferences.json")).value();
        assert_eq!(saved.shelf.added, [PathBuf::from("D:\\zed.exe")]);
        assert_eq!(shell.docks()[0].prefs().shelf.added.len(), 1);

        // Pinning from the launchpad reaches the dock.
        let pad = host.surface("launchpad").unwrap().0;
        let item = Shell::launchpad_item_center();
        shell.event(
            &mut host,
            &Event::Pointer {
                surface: pad,
                position: item,
                event: lume_platform::PointerEvent::Down(lume_platform::Button::Secondary),
                modifiers: lume_platform::Modifiers::default(),
            },
        );
        let token = host.menus.last().unwrap().token;
        shell.event(
            &mut host,
            &Event::Menu {
                token,
                item: Some(20),
            },
        );
        assert_eq!(shell.docks()[0].prefs().pinned.len(), 1);

        // A docked collection opens in its popup, and the launchpad yields.
        let mut prefs = shell.prefs.clone();
        prefs.shelf.create_collection("g", "游戏");
        prefs.dock_collections.push("g".into());
        shell.prefs = prefs;
        shell.share_prefs(&mut host, None);
        let anchor = Rect::new(900.0, 960.0, 56.0, 62.0);
        shell.handle(
            &mut host,
            0,
            vec![DockRequest::ToggleCollection {
                id: "g".into(),
                anchor,
            }],
        );
        assert!(shell.collections.is_open() && !shell.launchpad.is_open());

        shell.handle(&mut host, 0, vec![DockRequest::HideOverlays]);
        assert!(!shell.launchpad.is_open() && !shell.collections.is_open());
    }

    #[test]
    fn shell_stays_running_when_dock_is_disabled() {
        let dir = temp("dock-off");
        write(
            &dir,
            &Preferences {
                enabled: false,
                ..Preferences::default()
            },
        );
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        assert!(!host.quit, "tray icon and other modules stay alive");
        assert!(host.app_icon.is_some());
        assert_eq!(docks_on_screen(&host), 0);
    }

    #[test]
    fn outside_click_reaches_widgets_while_ending_summon() {
        let dir = temp("outside-click-widgets");
        std::fs::create_dir_all(&dir).unwrap();
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);
        // Enable calendar (index 1) and open its month picker by clicking the title.
        shell.handle(&mut host, 0, vec![DockRequest::ToggleWidget(1)]);
        let cal_id = host.surface("calendar").expect("calendar surface").0;
        shell.event(
            &mut host,
            &Event::Pointer {
                surface: cal_id,
                position: Point::new(80.0, 20.0),
                event: lume_platform::PointerEvent::Down(lume_platform::Button::Primary),
                modifiers: lume_platform::Modifiers::default(),
            },
        );
        shell.event(
            &mut host,
            &Event::Pointer {
                surface: cal_id,
                position: Point::new(80.0, 20.0),
                event: lume_platform::PointerEvent::Up(lume_platform::Button::Primary),
                modifiers: lume_platform::Modifiers::default(),
            },
        );
        if host.surface("calendar-picker").is_some_and(|(_, s)| s.visible) {
            shell.event(&mut host, &Event::OutsideClick);
            assert!(
                host.surface("calendar-picker")
                    .is_none_or(|(_, s)| !s.visible),
                "OutsideClick must reach widgets to close calendar picker"
            );
        }
    }

    #[test]
    fn settings_window_opens_and_widget_surfaces_become_visible() {
        let dir = temp("settings-and-widgets");
        std::fs::create_dir_all(&dir).unwrap();
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);

        // Enabling widgets creates visible surfaces (regression check for missing set_visible).
        shell.handle(&mut host, 0, vec![DockRequest::ToggleWidget(0)]); // clock
        shell.handle(&mut host, 0, vec![DockRequest::ToggleWidget(1)]); // calendar
        shell.handle(&mut host, 0, vec![DockRequest::ToggleWidget(4)]); // almanac
        assert!(host.surface("clock").is_some_and(|(_, s)| s.visible));
        assert!(host.surface("calendar").is_some_and(|(_, s)| s.visible));
        assert!(host.surface("almanac").is_some_and(|(_, s)| s.visible));

        // Open native light-mode settings window via DockRequest::OpenManager.
        shell.handle(&mut host, 0, vec![DockRequest::OpenManager]);
        assert!(shell.settings.is_open());
        assert!(host.surface("settings").is_some_and(|(_, s)| s.visible));

        // Escape closes settings cleanly.
        let sid = host.surface("settings").unwrap().0;
        shell.event(
            &mut host,
            &Event::Key {
                surface: sid,
                key: lume_platform::Key::Escape,
                modifiers: lume_platform::Modifiers::default(),
            },
        );
        assert!(!shell.settings.is_open());
    }

    #[test]
    fn tray_popup_toggles_and_closes_on_hide_overlays() {
        let dir = temp("tray-popup");
        std::fs::create_dir_all(&dir).unwrap();
        let mut host = HeadlessHost::new();
        let mut shell = Shell::new(&dir, "lume.exe".into());
        shell.start(&mut host);

        let anchor = Rect::new(900.0, 990.0, 48.0, 48.0);
        shell.handle(
            &mut host,
            0,
            vec![DockRequest::ToggleTray {
                anchor,
                toward: lume_platform::Side::Above,
            }],
        );
        assert!(shell.tray_popup.is_open());
        assert!(host.surface("tray-popup").is_some_and(|(_, s)| s.visible));

        shell.handle(&mut host, 0, vec![DockRequest::HideOverlays]);
        assert!(!shell.tray_popup.is_open());
    }
}
