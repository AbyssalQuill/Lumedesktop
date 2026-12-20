//! The computer's load, for the performance widget
//! (`core/performance/performance_metrics.cpp`): raw counters as the
//! backend reads them, and the percentages and rates they come to.
//!
//! The backend samples about once a second in the background, and only
//! while someone keeps asking ([`crate::Host::performance`]).

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuCounters {
    pub idle: u64,
    /// Kernel plus user time, idle included (as `GetSystemTimes` counts it).
    pub total: u64,
    pub processors: u32,
}

/// One network adapter's byte counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NetCounters {
    pub id: u64,
    pub received: u64,
    pub sent: u64,
}

/// One GPU engine's load (`\GPU Engine(*)\Utilization Percentage`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GpuEngine {
    pub name: String,
    pub usage: f64,
}

/// One reading.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RawSample {
    pub millis: u64,
    pub cpu: Option<CpuCounters>,
    pub total_memory: u64,
    pub free_memory: u64,
    pub interfaces: Option<Vec<NetCounters>>,
    pub engines: Option<Vec<GpuEngine>>,
}

/// What the widget shows. A reading that needs a previous one (CPU, the
/// network) is absent on the first.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Snapshot {
    /// Percent.
    pub cpu: Option<f64>,
    pub memory: Option<f64>,
    pub gpu: Option<f64>,
    /// Bytes a second.
    pub download: Option<f64>,
    pub upload: Option<f64>,
    pub used_memory: u64,
    pub total_memory: u64,
}

/// The busiest GPU's load: engines grouped by adapter and physical engine
/// (the name from `_luid_` on), each group's processes summed and capped
/// at 100. Adding different engines would overstate it.
pub fn gpu_usage(engines: Option<&[GpuEngine]>) -> Option<f64> {
    let engines = engines?;
    let mut totals: BTreeMap<&str, f64> = BTreeMap::new();
    let mut busiest: f64 = 0.0;
    for e in engines {
        if !e.usage.is_finite() || e.usage < 0.0 {
            continue;
        }
        let Some(at) = e.name.find("_luid_") else {
            continue;
        };
        let total = totals.entry(&e.name[at..]).or_default();
        *total = (*total + e.usage).min(100.0);
        busiest = busiest.max(*total);
    }
    Some(busiest)
}

/// `current` against `previous` (`CreateSnapshot`).
pub fn snapshot(current: &RawSample, previous: Option<&RawSample>) -> Snapshot {
    let used = current.total_memory - current.free_memory.min(current.total_memory);
    let mut s = Snapshot {
        total_memory: current.total_memory,
        used_memory: used,
        memory: (current.total_memory > 0)
            .then(|| used as f64 * 100.0 / current.total_memory as f64),
        gpu: gpu_usage(current.engines.as_deref()),
        ..Snapshot::default()
    };
    let Some(prev) = previous.filter(|p| current.millis > p.millis) else {
        return s;
    };
    if let (Some(c), Some(p)) = (current.cpu, prev.cpu)
        && c.processors != 0
        && c.processors == p.processors
        && c.total > p.total
        && c.idle >= p.idle
    {
        let total = c.total - p.total;
        let idle = c.idle - p.idle;
        if idle <= total {
            s.cpu = Some((total - idle) as f64 * 100.0 / total as f64);
        }
    }
    if let (Some(now), Some(before)) = (&current.interfaces, &prev.interfaces) {
        let seconds = (current.millis - prev.millis) as f64 / 1000.0;
        let (mut down, mut up) = (0.0, 0.0);
        for a in now {
            let Some(old) = before.iter().find(|o| o.id == a.id) else {
                continue;
            };
            if a.received >= old.received {
                down += (a.received - old.received) as f64 / seconds;
            }
            if a.sent >= old.sent {
                up += (a.sent - old.sent) as f64 / seconds;
            }
        }
        s.download = Some(down);
        s.upload = Some(up);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_and_loads_from_two_readings() {
        let engine = |name: &str, usage| GpuEngine {
            name: name.into(),
            usage,
        };
        let a = RawSample {
            millis: 1000,
            cpu: Some(CpuCounters {
                idle: 100,
                total: 200,
                processors: 8,
            }),
            total_memory: 16,
            free_memory: 4,
            interfaces: Some(vec![NetCounters {
                id: 1,
                received: 0,
                sent: 0,
            }]),
            engines: None,
        };
        let b = RawSample {
            millis: 3000,
            cpu: Some(CpuCounters {
                idle: 130,
                total: 300,
                processors: 8,
            }),
            interfaces: Some(vec![NetCounters {
                id: 1,
                received: 4096,
                sent: 1024,
            }]),
            engines: Some(vec![
                engine("pid_1_luid_0x1_phys_0_eng_0_engtype_3D", 30.0),
                engine("pid_2_luid_0x1_phys_0_eng_0_engtype_3D", 25.0),
                engine("pid_2_luid_0x1_phys_0_eng_1_engtype_Copy", 70.0),
            ]),
            ..a.clone()
        };
        let first = snapshot(&a, None);
        assert_eq!(
            (first.cpu, first.memory, first.download),
            (None, Some(75.0), None)
        );
        let s = snapshot(&b, Some(&a));
        assert_eq!(s.cpu, Some(70.0));
        assert_eq!((s.download, s.upload), (Some(2048.0), Some(512.0)));
        // 3D: two processes add up to 55; the copy engine alone is busier.
        assert_eq!(s.gpu, Some(70.0));
    }
}
