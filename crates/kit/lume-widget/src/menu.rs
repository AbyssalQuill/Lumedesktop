//! The right-click items widgets share. Every widget's menu ends the same
//! way: 打开设置, 锁定位置, then 关闭组件; most offer 材质设置.

use lume_platform::MenuItem;

use crate::look::WidgetMaterial;

pub const CREATE: u32 = 1460;
pub const SETTINGS: u32 = 11;
pub const LOCK: u32 = 4109;
pub const CLOSE: u32 = 4000;
/// 无材质, 液态玻璃 and 磨砂玻璃 are 7–9; 普通 (the calendar's solid
/// panel) is 20; 亚克力材质 came later.
const MATERIAL: u32 = 7;
const SOLID: u32 = 20;
const ACRYLIC: u32 = 1461;

/// A shared item that was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Common {
    Create,
    Material(WidgetMaterial),
    Settings,
    Lock,
    Close,
}

pub fn decode(id: u32) -> Option<Common> {
    Some(match id {
        CREATE => Common::Create,
        SETTINGS => Common::Settings,
        LOCK => Common::Lock,
        CLOSE => Common::Close,
        ACRYLIC => Common::Material(WidgetMaterial::Acrylic),
        SOLID => Common::Material(WidgetMaterial::Solid),
        id if (MATERIAL..MATERIAL + 3).contains(&id) => {
            Common::Material(WidgetMaterial::from_code(i64::from(id - MATERIAL))?)
        }
        _ => return None,
    })
}

fn action(id: u32, label: &str, checked: bool) -> MenuItem {
    MenuItem::Action {
        id,
        label: label.into(),
        checked,
    }
}

/// 新建… at the top of a widget that can be added again.
pub fn create(label: &str) -> MenuItem {
    action(CREATE, label, false)
}

fn material_menu(items: Vec<MenuItem>) -> MenuItem {
    MenuItem::Submenu {
        label: "材质设置".into(),
        items,
    }
}

/// The time widget's 材质设置: 无材质 first (`clockMaterial`).
pub fn clock_materials(current: WidgetMaterial) -> MenuItem {
    let m = |id, label, material| action(id, label, current == material);
    material_menu(vec![
        m(MATERIAL, "无材质", WidgetMaterial::None),
        m(MATERIAL + 1, "液态玻璃", WidgetMaterial::Liquid),
        m(MATERIAL + 2, "磨砂玻璃", WidgetMaterial::Frosted),
        m(ACRYLIC, "亚克力材质", WidgetMaterial::Acrylic),
    ])
}

/// Every other widget's 材质设置 (`MaterialMenu`): 普通 where offered (the
/// calendar), the glasses, then 无材质.
pub fn materials(current: WidgetMaterial, solid: bool) -> MenuItem {
    let m = |id, label, material| action(id, label, current == material);
    let mut items = Vec::new();
    if solid {
        items.push(m(SOLID, "普通", WidgetMaterial::Solid));
    }
    items.extend([
        m(MATERIAL + 1, "液态玻璃", WidgetMaterial::Liquid),
        m(MATERIAL + 2, "磨砂玻璃", WidgetMaterial::Frosted),
        m(ACRYLIC, "亚克力材质", WidgetMaterial::Acrylic),
        m(MATERIAL, "无材质", WidgetMaterial::None),
    ]);
    material_menu(items)
}

/// 打开设置, 锁定位置 and 关闭组件, after a separator.
pub fn tail(locked: bool) -> Vec<MenuItem> {
    vec![
        MenuItem::Separator,
        action(SETTINGS, "打开设置", false),
        action(LOCK, "锁定位置", locked),
        MenuItem::Separator,
        action(CLOSE, "关闭组件", false),
    ]
}

/// A panel widget's ending: no separator before 关闭组件 (`ShowPanel`).
pub fn panel_tail(locked: bool) -> Vec<MenuItem> {
    vec![
        MenuItem::Separator,
        action(SETTINGS, "打开设置", false),
        action(LOCK, "锁定位置", locked),
        action(CLOSE, "关闭组件", false),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_decode_back() {
        assert_eq!(decode(CLOSE), Some(Common::Close));
        assert_eq!(
            decode(MATERIAL + 2),
            Some(Common::Material(WidgetMaterial::Frosted))
        );
        assert_eq!(decode(MATERIAL + 3), None);
        assert_eq!(
            decode(ACRYLIC),
            Some(Common::Material(WidgetMaterial::Acrylic))
        );
        assert_eq!(decode(SOLID), Some(Common::Material(WidgetMaterial::Solid)));
        // Every material item decodes back to its material.
        for (menu, current) in [
            (
                clock_materials(WidgetMaterial::Liquid),
                WidgetMaterial::Liquid,
            ),
            (
                materials(WidgetMaterial::Solid, true),
                WidgetMaterial::Solid,
            ),
        ] {
            let MenuItem::Submenu { items, .. } = menu else {
                panic!("submenu");
            };
            for item in items {
                let MenuItem::Action { id, checked, label } = item else {
                    panic!("action");
                };
                let Some(Common::Material(m)) = decode(id) else {
                    panic!("{label}");
                };
                assert_eq!(checked, m == current, "{label}");
            }
        }
    }
}
