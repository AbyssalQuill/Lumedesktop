//! The right-click items widgets share. Every widget's menu ends the same
//! way: 打开设置, 锁定位置, then 关闭组件; most offer 材质设置.

use lume_platform::MenuItem;

use crate::look::WidgetMaterial;

pub const CREATE: u32 = 1460;
pub const SETTINGS: u32 = 11;
pub const LOCK: u32 = 4109;
pub const CLOSE: u32 = 4000;
/// 无材质, 液态玻璃 and 磨砂玻璃 are 7–9; 亚克力材质 came later.
const MATERIAL: u32 = 7;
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

/// 材质设置: 无材质, 液态玻璃, 磨砂玻璃 and, where offered, 亚克力材质.
pub fn materials(current: WidgetMaterial, acrylic: bool) -> MenuItem {
    let mut items = vec![
        action(MATERIAL, "无材质", current == WidgetMaterial::None),
        action(MATERIAL + 1, "液态玻璃", current == WidgetMaterial::Liquid),
        action(MATERIAL + 2, "磨砂玻璃", current == WidgetMaterial::Frosted),
    ];
    if acrylic {
        items.push(action(
            MATERIAL + 3,
            "亚克力材质",
            current == WidgetMaterial::Acrylic,
        ));
    }
    MenuItem::Submenu {
        label: "材质设置".into(),
        items,
    }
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
        let MenuItem::Submenu { items, .. } = materials(WidgetMaterial::Liquid, false) else {
            panic!("submenu");
        };
        assert_eq!(items.len(), 3);
        assert!(matches!(items[1], MenuItem::Action { checked: true, .. }));
    }
}
