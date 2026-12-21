//! The load reading for the performance widget
//! (`platform/windows/performance/performance_sampler.cpp`,
//! `performance_monitor.cpp`): one thread samples once a second while the
//! UI keeps asking, and lets go of its PDH query a few seconds after the
//! last ask.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use lume_platform::performance::{self, CpuCounters, GpuEngine, NetCounters, RawSample, Snapshot};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Performance::{
    PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::Win32::System::SystemInformation::{
    GROUP_AFFINITY, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{
    GetActiveProcessorCount, GetActiveProcessorGroupCount, GetCurrentThread, GetSystemTimes,
    GetThreadGroupAffinity, SetThreadGroupAffinity,
};
use windows::core::w;

/// The reading's time to live after the last ask.
const KEEP: Duration = Duration::from_secs(3);
const PERIOD: Duration = Duration::from_secs(1);
const PDH_FMT_NOCAP100: u32 = 0x8000;

#[derive(Debug, Default)]
struct State {
    latest: Option<Snapshot>,
    wanted_until: Option<Instant>,
    running: bool,
}

/// The shared reading and its thread.
#[derive(Debug, Default, Clone)]
pub struct Sampler {
    shared: Arc<(Mutex<State>, Condvar)>,
}

impl Sampler {
    /// The latest reading; asking keeps the thread sampling.
    pub fn latest(&self) -> Option<Snapshot> {
        let (lock, wake) = &*self.shared;
        let mut s = lock.lock().ok()?;
        s.wanted_until = Some(Instant::now() + KEEP);
        if !s.running {
            s.running = true;
            let shared = self.shared.clone();
            if std::thread::Builder::new()
                .name("lume-performance".into())
                .spawn(move || run(&shared))
                .is_err()
            {
                s.running = false;
            }
        }
        wake.notify_all();
        s.latest
    }
}

fn run(shared: &(Mutex<State>, Condvar)) {
    let (lock, wake) = shared;
    let mut gpu = Gpu::default();
    let mut previous: Option<RawSample> = None;
    loop {
        {
            let Ok(mut s) = lock.lock() else { return };
            while s.wanted_until.is_none_or(|t| Instant::now() > t) {
                // Idle: let go of the query; keep the last reading for a
                // steady first frame when asked again.
                gpu.close();
                previous = None;
                s = match wake.wait(s) {
                    Ok(s) => s,
                    Err(_) => return,
                };
            }
        }
        let deadline = Instant::now() + PERIOD;
        let raw = read(&mut gpu);
        let snap = performance::snapshot(&raw, previous.as_ref());
        {
            let Ok(mut s) = lock.lock() else { return };
            // A fresh start has no CPU delta yet: keep the older reading's.
            if !(previous.is_none()
                && snap.cpu.is_none()
                && s.latest.is_some_and(|l| l.cpu.is_some()))
            {
                s.latest = Some(snap);
            }
        }
        previous = Some(raw);
        let wait = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(wait);
    }
}

fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

/// `GetSystemTimes` answers for the calling thread's processor group only,
/// so on machines with more than 64 processors visit each group.
fn cpu() -> Option<CpuCounters> {
    let thread = unsafe { GetCurrentThread() };
    let mut original = GROUP_AFFINITY::default();
    if !unsafe { GetThreadGroupAffinity(thread, &raw mut original) }.as_bool() {
        return None;
    }
    let groups = unsafe { GetActiveProcessorGroupCount() };
    let mut out = CpuCounters::default();
    let mut ok = true;
    for group in 0..groups {
        if groups > 1 {
            let affinity = GROUP_AFFINITY {
                Group: group,
                Mask: 1,
                ..GROUP_AFFINITY::default()
            };
            if !unsafe { SetThreadGroupAffinity(thread, &raw const affinity, None) }.as_bool() {
                ok = false;
                break;
            }
        }
        let (mut idle, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        if unsafe {
            GetSystemTimes(
                Some(&raw mut idle),
                Some(&raw mut kernel),
                Some(&raw mut user),
            )
        }
        .is_err()
        {
            ok = false;
            break;
        }
        out.idle += ticks(idle);
        out.total += ticks(kernel) + ticks(user);
        out.processors += unsafe { GetActiveProcessorCount(group) };
    }
    if groups > 1 && !unsafe { SetThreadGroupAffinity(thread, &raw const original, None) }.as_bool()
    {
        return None;
    }
    ok.then_some(out)
}

/// Physical adapters that are up (as the original's monitor filtered).
fn network() -> Option<Vec<NetCounters>> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&raw mut table) }.is_err() || table.is_null() {
        return None;
    }
    let count = unsafe { (*table).NumEntries } as usize;
    let rows = unsafe { std::slice::from_raw_parts((*table).Table.as_ptr(), count) };
    let out = rows
        .iter()
        .filter(|a| {
            a.OperStatus == IfOperStatusUp
                && a.InterfaceAndOperStatusFlags._bitfield & 1 != 0
                && a.Type != IF_TYPE_SOFTWARE_LOOPBACK
                && a.Type != IF_TYPE_TUNNEL
        })
        .map(|a| NetCounters {
            id: unsafe { a.InterfaceLuid.Value },
            received: a.InOctets,
            sent: a.OutOctets,
        })
        .collect();
    unsafe { FreeMibTable(table.cast()) };
    Some(out)
}

/// The GPU engines' counter. Opening it can fail (no counters, a
/// disabled service): then it is tried again after 30 s.
#[derive(Debug, Default)]
struct Gpu {
    query: Option<(PDH_HQUERY, PDH_HCOUNTER)>,
    retry_at: u64,
    warm: bool,
}

impl Gpu {
    fn close(&mut self) {
        if let Some((q, _)) = self.query.take() {
            unsafe { PdhCloseQuery(q) };
        }
        self.warm = false;
    }

    fn read(&mut self) -> Option<Vec<GpuEngine>> {
        let now = unsafe { GetTickCount64() };
        if self.query.is_none() {
            if now < self.retry_at {
                return None;
            }
            self.retry_at = now + 30_000;
            let mut q = PDH_HQUERY::default();
            let mut c = PDH_HCOUNTER::default();
            let opened = unsafe { PdhOpenQueryW(None, 0, &raw mut q) } == 0
                && unsafe {
                    PdhAddEnglishCounterW(
                        q,
                        w!("\\GPU Engine(*)\\Utilization Percentage"),
                        0,
                        &raw mut c,
                    )
                } == 0;
            if !opened {
                if !q.0.is_null() {
                    unsafe { PdhCloseQuery(q) };
                }
                return None;
            }
            self.query = Some((q, c));
        }
        let (q, c) = self.query?;
        if unsafe { PdhCollectQueryData(q) } != 0 {
            self.retry_at = now + 30_000;
            self.close();
            return None;
        }
        // Rates need two collections.
        if !self.warm {
            self.warm = true;
            return None;
        }
        let format = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100);
        let (mut bytes, mut count) = (0u32, 0u32);
        let status = unsafe {
            PdhGetFormattedCounterArrayW(c, format, &raw mut bytes, &raw mut count, None)
        };
        if status == 0 && count == 0 {
            return Some(Vec::new());
        }
        if status != PDH_MORE_DATA || bytes == 0 || bytes > 16 * 1024 * 1024 {
            return None;
        }
        // Items first, their names after them in the same buffer.
        let words = (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
        let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); words];
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                c,
                format,
                &raw mut bytes,
                &raw mut count,
                Some(buffer.as_mut_ptr()),
            )
        };
        if status != 0 {
            return None;
        }
        let items = &buffer[..(count as usize).min(buffer.len())];
        Some(
            items
                .iter()
                .filter(|i| {
                    !i.szName.is_null()
                        && (i.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA
                            || i.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA)
                })
                .map(|i| GpuEngine {
                    name: unsafe { i.szName.to_string() }.unwrap_or_default(),
                    usage: unsafe { i.FmtValue.Anonymous.doubleValue },
                })
                .collect(),
        )
    }
}

fn read(gpu: &mut Gpu) -> RawSample {
    let mut memory = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..MEMORYSTATUSEX::default()
    };
    let have_memory = unsafe { GlobalMemoryStatusEx(&raw mut memory) }.is_ok();
    RawSample {
        millis: unsafe { GetTickCount64() },
        cpu: cpu(),
        total_memory: if have_memory { memory.ullTotalPhys } else { 0 },
        free_memory: if have_memory { memory.ullAvailPhys } else { 0 },
        interfaces: network(),
        engines: gpu.read(),
    }
}
