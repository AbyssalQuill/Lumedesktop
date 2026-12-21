//! The weather widget, 天气 (`core/weather`, `platform/windows/weather`,
//! `apps/shell/weather_session.cpp`): MET Norway's forecast for a chosen
//! place or for where the computer is, in the original's four styles.
//!
//! - [`met`] reads MET's answer as a forecast, with the WMO names.
//! - [`places`] lists the places 手动定位 offers.
//! - [`locate`] finds the place for 自动定位.
//! - [`forecast`] asks MET as its terms ask, and keeps the answers.
//! - [`worker`] is the thread that does all of that.
//! - [`draw`] has the four styles and the icons.
//!
//! The style and the place are kept beside the panel file, in
//! `weather-preferences.json.look` (`{version, style, city}`); MET's
//! answers and the trusted automatic place in `….cache`.

pub mod draw;
pub mod forecast;
pub mod locate;
pub mod met;
pub mod places;
pub mod worker;

use std::path::{Path, PathBuf};

use lume_geometry::Size;
use lume_platform::{Host, MenuItem};
use lume_scene::Scene;
use lume_widget::panel::{self, Content, Panel};
use lume_widget::{Request, Weather as Brief};
use serde_json::{Value, json};

use crate::places::{Level, catalog};
use crate::worker::{Miss, Reading, Worker};

const STYLES: [&str; 4] = ["样式一", "样式二", "样式三", "样式四"];
const REFRESH: u32 = 1470;
const AUTO: u32 = 1471;
/// 手动定位's places: this + the place's index in the list.
const PLACE_FIRST: u32 = 30_000;

/// The style (1–4) and the place (`auto`, or `geo-<id>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub style: u8,
    pub city: String,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            style: 1,
            city: "auto".into(),
        }
    }
}

#[derive(Debug)]
pub struct WeatherContent {
    file: PathBuf,
    pub look: Look,
    pub reading: Reading,
    worker: Option<Worker>,
    requests: Vec<Request>,
    /// What was last put on the board.
    offered: Option<Brief>,
}

fn with_suffix(panel: &Path, suffix: &str) -> PathBuf {
    let mut f = panel.as_os_str().to_owned();
    f.push(suffix);
    PathBuf::from(f)
}

/// The board's brief of a reading (`island_adapter.cpp`, `IslandWeather`).
pub fn brief(reading: &Reading) -> Option<Brief> {
    let s = reading.snapshot.as_ref()?;
    let round = |v: f64| (v + 0.5).floor() as i32;
    Some(Brief {
        city: s.location.name.clone(),
        condition: s.condition.label.into(),
        temperature: round(s.temperature),
        range: s.days.first().map(|d| (round(d.low), round(d.high))),
        code: s.condition.code,
        day: s.day,
        failed: reading.miss.is_some(),
    })
}

impl WeatherContent {
    fn read(file: PathBuf) -> Self {
        let v = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .unwrap_or(Value::Null);
        let d = Look::default();
        let style = v
            .get("style")
            .and_then(Value::as_i64)
            .filter(|s| (1..=4).contains(s))
            .map_or(d.style, |s| s as u8);
        let city = v
            .get("city")
            .and_then(Value::as_str)
            .filter(|c| *c == "auto" || catalog().find(c).is_some())
            .map_or(d.city, |c| {
                // The original nine names are saved as their places now.
                catalog()
                    .find(c)
                    .and_then(|i| catalog().choice(i))
                    .unwrap_or_else(|| c.to_owned())
            });
        Self {
            file,
            look: Look { style, city },
            reading: Reading::default(),
            worker: None,
            requests: Vec::new(),
            offered: None,
        }
    }

    fn save(&self) {
        let v = json!({ "version": 1, "style": self.look.style, "city": self.look.city });
        if let Err(e) = panel::write_json(&self.file, &v) {
            eprintln!("[lume] weather choice not saved: {e}");
        }
    }

    fn cache(&self) -> PathBuf {
        let name = self.file.to_string_lossy();
        PathBuf::from(name.strip_suffix(".look").unwrap_or(&name).to_owned() + ".cache")
    }

    /// The place's name before any reading.
    pub fn title(&self) -> String {
        if self.look.city == "auto" {
            return "当前位置".into();
        }
        let c = catalog();
        c.find(&self.look.city)
            .map_or_else(|| "当前位置".into(), |i| c.title(i))
    }

    fn set_city(&mut self, city: String) {
        if city == self.look.city {
            return;
        }
        self.look.city = city;
        self.save();
        self.reading = Reading {
            loading: true,
            ..Reading::default()
        };
        if let Some(w) = &self.worker {
            w.set_city(&self.look.city);
        }
        self.offer();
    }

    /// Tells the board when what it shows changed.
    fn offer(&mut self) {
        let next = brief(&self.reading);
        if next != self.offered {
            self.offered.clone_from(&next);
            self.requests.push(Request::Weather(next));
        }
    }

    /// 手动定位: 自动定位, then province › city › district, the choice
    /// ticked (`LumeWidgetMenu::ShowWeather`).
    fn places_menu(&self) -> MenuItem {
        let c = catalog();
        let chosen = c.find(&self.look.city);
        let pick = |i: usize, label: &str| MenuItem::Action {
            id: PLACE_FIRST + i as u32,
            label: label.into(),
            checked: chosen == Some(i),
        };
        let mut items = vec![
            MenuItem::Action {
                id: AUTO,
                label: "自动定位".into(),
                checked: self.look.city == "auto",
            },
            MenuItem::Separator,
        ];
        // The list is a tree in order: each province's cities follow it,
        // each city's districts follow the city.
        let mut provinces: Vec<(usize, Vec<MenuItem>)> = Vec::new();
        let mut cities: Vec<(usize, Vec<MenuItem>)> = Vec::new();
        let close_city = |cities: &mut Vec<(usize, Vec<MenuItem>)>, into: &mut Vec<MenuItem>| {
            if let Some((i, districts)) = cities.pop() {
                let p = &c.places[i];
                if districts.is_empty() {
                    if p.id != 0 {
                        into.push(pick(i, p.name));
                    }
                } else {
                    let mut all = Vec::new();
                    if p.id != 0 {
                        all.push(pick(i, "全市"));
                    }
                    all.extend(districts);
                    into.push(MenuItem::Submenu {
                        label: p.name.into(),
                        items: all,
                    });
                }
            }
        };
        let close_province = |provinces: &mut Vec<(usize, Vec<MenuItem>)>,
                              cities: &mut Vec<(usize, Vec<MenuItem>)>,
                              into: &mut Vec<MenuItem>| {
            if let Some((i, mut children)) = provinces.pop() {
                close_city(cities, &mut children);
                let p = &c.places[i];
                if children.is_empty() {
                    if p.id != 0 {
                        into.push(pick(i, p.name));
                    }
                } else {
                    let mut all = Vec::new();
                    if p.id != 0 {
                        all.push(pick(i, "全省"));
                    }
                    all.extend(children);
                    into.push(MenuItem::Submenu {
                        label: p.name.into(),
                        items: all,
                    });
                }
            }
        };
        for (i, p) in c.places.iter().enumerate() {
            match p.level {
                Level::Province => {
                    close_province(&mut provinces, &mut cities, &mut items);
                    provinces.push((i, Vec::new()));
                }
                Level::City => {
                    if let Some((_, children)) = provinces.last_mut() {
                        close_city(&mut cities, children);
                    }
                    cities.push((i, Vec::new()));
                }
                Level::District => {
                    if let Some((_, districts)) = cities.last_mut() {
                        districts.push(pick(i, p.name));
                    }
                }
            }
        }
        close_province(&mut provinces, &mut cities, &mut items);
        MenuItem::Submenu {
            label: "手动定位".into(),
            items,
        }
    }
}

impl Content for WeatherContent {
    const NAME: &'static str = "weather";
    const CREATE: Option<&'static str> = Some("新建天气");
    /// `weather::WindowLimits`: 320 × 152 at the least.
    const MIN: Size = Size {
        width: 320.0,
        height: 152.0,
    };

    fn styles(&self) -> (&'static str, &'static [&'static str]) {
        ("天气样式", &STYLES)
    }

    fn style(&self) -> usize {
        usize::from(self.look.style.clamp(1, 4) - 1)
    }

    fn set_style(&mut self, style: usize) {
        self.look.style = (style.min(3) + 1) as u8;
        self.save();
    }

    fn square(&self) -> bool {
        false
    }

    fn draw(&self, host: &dyn Host, scene: &mut Scene, size: Size) {
        draw::draw(
            host,
            scene,
            size,
            &self.reading,
            &self.title(),
            self.look.city == "auto",
            self.look.style,
        );
    }

    fn next_tick(&self, _host: &dyn Host) -> Option<f64> {
        // The thread's answer is picked up here: often while it works.
        Some(if self.reading.loading || self.reading.snapshot.is_none() {
            1.0
        } else {
            30.0
        })
    }

    fn tick(&mut self, _host: &mut dyn Host) -> bool {
        let Some(w) = &self.worker else {
            return false;
        };
        let next = w.reading();
        let changed = next != self.reading;
        self.reading = next;
        self.offer();
        changed
    }

    fn menu_tail(&self) -> Vec<MenuItem> {
        vec![
            MenuItem::Action {
                id: REFRESH,
                label: "刷新天气".into(),
                checked: false,
            },
            self.places_menu(),
        ]
    }

    fn chose(&mut self, _host: &mut dyn Host, id: u32) -> bool {
        match id {
            REFRESH => {
                if let Some(w) = &self.worker {
                    w.refresh();
                    self.reading.loading = true;
                }
            }
            AUTO => self.set_city("auto".into()),
            id if id >= PLACE_FIRST => {
                let Some(city) = catalog().choice((id - PLACE_FIRST) as usize) else {
                    return false;
                };
                self.set_city(city);
            }
            _ => return false,
        }
        true
    }

    fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    fn shown(&mut self, host: &mut dyn Host, on: bool) {
        if on {
            if self.worker.is_none() {
                match host.net() {
                    Some(net) => {
                        self.worker = Some(Worker::start(net, self.cache(), &self.look.city));
                        self.reading.loading = true;
                    }
                    None => {
                        self.reading.miss = Some(Miss::Weather);
                    }
                }
            }
        } else {
            self.worker = None;
            self.reading = Reading::default();
        }
        self.offer();
    }

    fn reset(&mut self) {
        self.look.style = 1;
        self.set_city("auto".into());
        self.save();
    }

    fn open(panel: &Path) -> Self {
        let look = with_suffix(panel, ".look");
        if look.exists() {
            Self::read(look)
        } else {
            let mut w = Self::read(panel.to_path_buf());
            w.file = look;
            w
        }
    }

    fn fresh(panel: &Path) -> Self {
        let w = Self {
            file: with_suffix(panel, ".look"),
            ..Self::read(PathBuf::new())
        };
        w.save();
        w
    }
}

/// The weather widget on the desktop.
pub type WeatherWidget = Panel<WeatherContent>;

#[cfg(test)]
mod tests;
