//! The places 手动定位 offers (`core/weather/china_locations.inc`,
//! `ui/assets/weather/locations.json`; `GeoNames`, CC BY 4.0): provinces,
//! their cities and the cities' districts, already in the menu's order
//! (`data/places.txt`, made by `tools/places-data.py`). A choice is saved
//! as `geo-<GeoNames id>`, as the original saved it.

use std::sync::OnceLock;

use crate::met::Location;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Province,
    City,
    District,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub level: Level,
    pub name: &'static str,
    /// `GeoNames` id; 0 for a heading with no place of its own (a province
    /// or city that is only a group).
    pub id: u32,
    pub latitude: f64,
    pub longitude: f64,
    /// The city a district is in, the province a city is in (indices).
    pub parent: Option<usize>,
}

/// Every place, in the menu's order.
#[derive(Debug)]
pub struct Catalog {
    pub places: Vec<Place>,
}

/// The original's first nine cities, saved by name before the list grew.
const LEGACY: [(&str, u32); 9] = [
    ("beijing", 1_816_670),
    ("shanghai", 1_796_236),
    ("guangzhou", 1_809_858),
    ("shenzhen", 1_795_565),
    ("hangzhou", 1_808_926),
    ("chengdu", 1_815_286),
    ("wuhan", 1_791_247),
    ("nanjing", 1_799_962),
    ("zhengzhou", 1_784_658),
];

fn read(text: &'static str) -> Catalog {
    let mut places = Vec::new();
    let (mut province, mut city) = (None, None);
    for line in text.lines() {
        let mut f = line.split('\t');
        let (Some(kind), Some(name)) = (f.next(), f.next()) else {
            continue;
        };
        let id = f.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let lat = f.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let lon = f.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let (level, parent) = match kind {
            "P" => (Level::Province, None),
            "C" => (Level::City, province),
            "D" => (Level::District, city),
            _ => continue,
        };
        match level {
            Level::Province => {
                province = Some(places.len());
                city = None;
            }
            Level::City => city = Some(places.len()),
            Level::District => {}
        }
        places.push(Place {
            level,
            name,
            id,
            latitude: lat,
            longitude: lon,
            parent,
        });
    }
    Catalog { places }
}

pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| read(include_str!("../data/places.txt")))
}

/// Great-circle distance, km.
pub fn distance_km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, lo1) = (a.0.to_radians(), a.1.to_radians());
    let (la2, lo2) = (b.0.to_radians(), b.1.to_radians());
    let h = ((la2 - la1) / 2.0).sin().powi(2)
        + la1.cos() * la2.cos() * ((lo2 - lo1) / 2.0).sin().powi(2);
    2.0 * 6371.0 * h.min(1.0).sqrt().asin()
}

impl Catalog {
    /// The place a saved choice names: `geo-<id>`, or one of the original
    /// nine names.
    pub fn find(&self, choice: &str) -> Option<usize> {
        let id = choice
            .strip_prefix("geo-")
            .filter(|n| !n.starts_with('0'))
            .and_then(|n| n.parse::<u32>().ok())
            .or_else(|| LEGACY.iter().find(|(k, _)| *k == choice).map(|(_, id)| *id))?;
        (id != 0)
            .then(|| self.places.iter().position(|p| p.id == id))
            .flatten()
    }

    /// The menu's id for a place.
    pub fn choice(&self, index: usize) -> Option<String> {
        self.places
            .get(index)
            .filter(|p| p.id != 0)
            .map(|p| format!("geo-{}", p.id))
    }

    /// The name shown for a place: a district with its city
    /// ("广州 · 天河区").
    pub fn title(&self, index: usize) -> String {
        let p = &self.places[index];
        match (p.level, p.parent) {
            (Level::District, Some(c)) => {
                let city = self.places[c].name;
                let city = city
                    .strip_suffix('市')
                    .filter(|c| c.chars().count() >= 2)
                    .unwrap_or(city);
                if city == p.name {
                    p.name.into()
                } else {
                    format!("{city} · {}", p.name)
                }
            }
            _ => p.name.into(),
        }
    }

    pub fn location(&self, index: usize) -> Location {
        let p = &self.places[index];
        Location {
            latitude: p.latitude,
            longitude: p.longitude,
            name: self.title(index),
        }
    }

    /// The nearest place within `km`, cities and districts first: what a
    /// found position is called.
    pub fn nearest(&self, latitude: f64, longitude: f64, km: f64) -> Option<usize> {
        self.places
            .iter()
            .enumerate()
            .filter(|(_, p)| p.id != 0 && p.level != Level::Province)
            .map(|(i, p)| {
                (
                    i,
                    distance_km((latitude, longitude), (p.latitude, p.longitude)),
                )
            })
            .filter(|(_, d)| *d <= km)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The places under `parent` (`None`: the provinces).
    pub fn children(&self, parent: Option<usize>) -> impl Iterator<Item = usize> + '_ {
        self.places.iter().enumerate().filter_map(move |(i, p)| {
            let top = parent.is_none() && p.level == Level::Province;
            (top || (parent.is_some() && p.parent == parent)).then_some(i)
        })
    }
}
