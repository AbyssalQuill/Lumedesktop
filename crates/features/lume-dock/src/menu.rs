//! Context menus (`apps/shell/dock_session.cpp:1534-1713`,
//! `platform/windows/organizer/dock_shell_menu.h`).
//!
//! App icons get Explorer's own menu followed by a `LumeDesktop` submenu;
//! the background and the system items get Lume's menu. Labels are unified
//! on the Lume menu's wording ("收纳", "亚克力材质", "无材质"), where the
//! original mixed two sets.

use lume_geometry::Point;
use lume_platform::{Host, Menu, MenuItem, Modifiers, ShellCommand};

use crate::dock::{Dock, DockRequest, TaskbarChoice};
use crate::items::Kind;
use crate::prefs::{PlateMaterial, SummonMode};

/// Token for [`Host::show_menu`].
pub(crate) const TOKEN: u32 = 0xD0C;

const OPEN: u32 = 1;
const NEW_WINDOW: u32 = 2;
const PIN: u32 = 3;
const UNPIN: u32 = 4;
const CLOSE_WINDOWS: u32 = 5;
const NEW_COLLECTION: u32 = 6;
const ADD_START: u32 = 7;
const SETTINGS: u32 = 8;
const DISABLE: u32 = 9;
const RENAME_COLLECTION: u32 = 10;
const DELETE_COLLECTION: u32 = 11;
const ISLAND: u32 = 12;
const WALLPAPER: u32 = 13;
const SYSTEM_WALLPAPER: u32 = 14;
const TASKBAR: u32 = 15; // + 0..=2
const RESERVE_WORK_AREA: u32 = 18;
const EDGE_AUTO_HIDE: u32 = 19;
const MATERIAL: u32 = 20; // + 0..=3
const WIDGET: u32 = 40; // + the widget kind's index

const MATERIALS: [(PlateMaterial, &str); 4] = [
    (PlateMaterial::LiquidGlass, "液态玻璃"),
    (PlateMaterial::Frosted, "磨砂玻璃"),
    (PlateMaterial::Acrylic, "亚克力材质"),
    (PlateMaterial::None, "无材质"),
];

fn action(id: u32, label: &str) -> MenuItem {
    MenuItem::Action {
        id,
        label: label.to_owned(),
        checked: false,
    }
}

impl Dock {
    fn material_menu(&self, label: &str) -> MenuItem {
        let current = self.prefs.material();
        MenuItem::Submenu {
            label: label.to_owned(),
            items: MATERIALS
                .iter()
                .enumerate()
                .map(|(n, (mat, name))| MenuItem::Action {
                    id: MATERIAL + n as u32,
                    label: (*name).to_owned(),
                    checked: *mat == current,
                })
                .collect(),
        }
    }

    /// The tail every Lume menu ends with.
    fn common(&self, out: &mut Vec<MenuItem>, material_label: &str) {
        out.push(action(NEW_COLLECTION, "新建收纳"));
        out.push(self.material_menu(material_label));
        // Until the settings page exists, the island is switched here.
        out.push(MenuItem::Action {
            id: ISLAND,
            label: "灵动岛".into(),
            checked: self.island,
        });
        // And the desktop widgets, a kind at a time.
        if !self.widgets.is_empty() {
            out.push(MenuItem::Submenu {
                label: "桌面组件".into(),
                items: self
                    .widgets
                    .iter()
                    .enumerate()
                    .map(|(n, (label, checked))| MenuItem::Action {
                        id: WIDGET + n as u32,
                        label: label.clone(),
                        checked: *checked,
                    })
                    .collect(),
            });
        }
        if !self.prefs.show_start_menu {
            out.push(action(ADD_START, "添加开始菜单"));
        }
        out.push(MenuItem::Action {
            id: EDGE_AUTO_HIDE,
            label: "边缘呼出（自动收回）".into(),
            checked: self.prefs.summon_enabled && self.prefs.summon_mode == SummonMode::Edge,
        });
        out.push(MenuItem::Action {
            id: RESERVE_WORK_AREA,
            label: "保留工作区（常驻不挡窗口）".into(),
            checked: self.prefs.reserve_work_area,
        });
        out.push(MenuItem::Separator);
    }

    /// Opens the menu for item `index` (or the background) at `at`, in scene
    /// units.
    pub(crate) fn context_menu(&mut self, host: &mut dyn Host, index: Option<usize>, at: Point) {
        let Some(surface) = self.surface else { return };
        let item = index.map(|i| self.items[i].clone());
        self.menu_target = item.as_ref().map(crate::items::Item::key);
        let menu = match item.as_ref().map(|i| i.kind) {
            Some(Kind::StartMenu) => {
                host.shell(ShellCommand::StartContextMenu);
                return;
            }
            Some(Kind::Pinned | Kind::Running) => {
                let item = item.as_ref().expect("matched");
                let mut sub = Vec::new();
                if item.running {
                    sub.push(action(NEW_WINDOW, "新建窗口"));
                }
                if item.kind == Kind::Running {
                    sub.push(action(PIN, "固定到 Dock"));
                } else {
                    sub.push(action(UNPIN, "从 Dock 移除"));
                }
                if !item.windows.is_empty() {
                    sub.push(action(CLOSE_WINDOWS, "关闭窗口"));
                }
                self.common(&mut sub, "材质");
                sub.push(action(SETTINGS, "Dock 设置"));
                sub.push(action(DISABLE, "关闭 Dock"));
                Menu {
                    shell_item: Some(item.path.clone()),
                    items: vec![MenuItem::Submenu {
                        label: "LumeDesktop".into(),
                        items: sub,
                    }],
                }
            }
            Some(Kind::Lume) => {
                let mut items = vec![action(OPEN, "打开"), action(UNPIN, "从 Dock 移除")];
                self.common(&mut items, "材质");
                items.push(action(SETTINGS, "Dock 设置"));
                items.push(action(DISABLE, "关闭 Dock"));
                Menu {
                    shell_item: None,
                    items,
                }
            }
            Some(Kind::Collection) => Menu {
                shell_item: None,
                items: vec![
                    action(OPEN, "打开"),
                    action(RENAME_COLLECTION, "重命名收纳"),
                    action(DELETE_COLLECTION, "删除收纳"),
                ],
            },
            _ => {
                let mut items = Vec::new();
                self.common(&mut items, "材质设置");
                // Until the settings page exists, wallpapers are set here.
                items.push(action(WALLPAPER, "更换壁纸…"));
                items.push(action(SYSTEM_WALLPAPER, "恢复系统壁纸"));
                let [auto, fully, clear] = self.taskbar;
                items.push(MenuItem::Submenu {
                    label: "任务栏".into(),
                    items: [("自动隐藏", auto), ("完全隐藏", fully), ("透明", clear)]
                        .into_iter()
                        .enumerate()
                        .map(|(n, (label, checked))| MenuItem::Action {
                            id: TASKBAR + n as u32,
                            label: label.into(),
                            checked,
                        })
                        .collect(),
                });
                items.push(MenuItem::Separator);
                items.push(action(SETTINGS, "打开设置"));
                items.push(action(DISABLE, "关闭 Dock"));
                Menu {
                    shell_item: None,
                    items,
                }
            }
        };
        self.menu_open = true;
        host.show_menu(surface, at, &menu, TOKEN);
    }

    pub(crate) fn command(&mut self, host: &mut dyn Host, id: u32) {
        let index = self
            .menu_target
            .as_ref()
            .and_then(|key| self.items.iter().position(|i| i.key() == *key));
        let item = index.map(|i| self.items[i].clone());
        let mut changed = true;
        match (id, index, item) {
            (OPEN, Some(i), _) => {
                self.activate(host, i, Modifiers::default());
                changed = false;
            }
            (NEW_WINDOW, Some(i), _) => {
                self.new_instance(host, i);
                changed = false;
            }
            (PIN, _, Some(item)) => {
                let end = self.prefs.pinned.len();
                changed = self.prefs.pin_at(&item.path, end);
            }
            (UNPIN, _, Some(item)) => {
                self.remove_item(host, &item);
                changed = false;
            }
            (CLOSE_WINDOWS, _, Some(item)) => {
                for &w in &item.windows {
                    host.apps().close(w);
                }
                changed = false;
            }
            (NEW_COLLECTION, ..) => self.new_collection(),
            (ADD_START, ..) => self.prefs.show_start_menu = true,
            (SETTINGS, ..) => {
                self.requests.push(DockRequest::OpenSettings);
                changed = false;
            }
            (EDGE_AUTO_HIDE, ..) => {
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
                }
                self.place(host);
                if let Some(s) = self.surface {
                    host.set_layer(s, self.layer());
                }
            }
            (RESERVE_WORK_AREA, ..) => {
                self.prefs.reserve_work_area = !self.prefs.reserve_work_area;
                if self.prefs.reserve_work_area {
                    self.prefs.summon_enabled = false;
                }
                self.place(host);
                if let Some(s) = self.surface {
                    host.set_layer(s, self.layer());
                }
            }
            (DISABLE, ..) => self.prefs.enabled = false,
            (WALLPAPER, ..) => {
                self.requests.push(DockRequest::ChooseWallpaper);
                changed = false;
            }
            (SYSTEM_WALLPAPER, ..) => {
                self.requests.push(DockRequest::ClearWallpaper);
                changed = false;
            }
            (n, ..) if (TASKBAR..TASKBAR + 3).contains(&n) => {
                let choice = [
                    TaskbarChoice::AutoHide,
                    TaskbarChoice::FullyHidden,
                    TaskbarChoice::Transparent,
                ][(n - TASKBAR) as usize];
                self.requests.push(DockRequest::Taskbar(choice));
                changed = false;
            }
            (ISLAND, ..) => {
                self.requests.push(DockRequest::ToggleIsland);
                changed = false;
            }
            (n, ..) if (WIDGET..WIDGET + self.widgets.len() as u32).contains(&n) => {
                self.requests
                    .push(DockRequest::ToggleWidget((n - WIDGET) as usize));
                changed = false;
            }
            (RENAME_COLLECTION, Some(i), Some(item)) => {
                self.requests.push(DockRequest::RenameCollection {
                    id: item.path.to_string_lossy().into_owned(),
                    anchor: self.anchor_of(i),
                });
                changed = false;
            }
            (DELETE_COLLECTION, _, Some(item)) => {
                self.delete_collection(&item.path.to_string_lossy());
            }
            (n, ..) if (MATERIAL..MATERIAL + 4).contains(&n) => {
                self.prefs
                    .set_material(MATERIALS[(n - MATERIAL) as usize].0);
            }
            _ => changed = false,
        }
        if changed {
            self.requests.push(DockRequest::PrefsChanged);
            self.refresh(host);
        }
    }

    fn new_collection(&mut self) {
        let mut n = 0u32;
        let stamp = (self.now.max(0.0) * 1000.0) as u64;
        let id = loop {
            let id = format!("c{stamp}_{n}");
            if self.prefs.collection(&id).is_none() {
                break id;
            }
            n += 1;
        };
        self.prefs.shelf.collections.push(lume_shelf::Collection {
            id: id.clone(),
            title: "新建收纳".into(),
            paths: Vec::new(),
        });
        self.prefs.dock_collections.insert(0, id);
    }

    /// Deletes a docked collection and pins its members back, in order, at
    /// the front of the pinned list.
    fn delete_collection(&mut self, id: &str) {
        let Some(pos) = self.prefs.shelf.collections.iter().position(|c| c.id == id) else {
            return;
        };
        let c = self.prefs.shelf.collections.remove(pos);
        self.prefs.dock_collections.retain(|d| d != id);
        for (slot, path) in c.paths.iter().enumerate() {
            self.prefs.pin_at(path, slot);
        }
    }
}
