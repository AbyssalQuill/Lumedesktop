//! Wall-clock time, for what shows the time of day (the time widget, the
//! calendar). [`crate::Host::now`] is a monotonic clock for animation.

/// The time in the user's time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocalTime {
    pub year: u16,
    /// 1–12.
    pub month: u8,
    /// 1–31.
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millis: u16,
}

impl LocalTime {
    /// 0 for Sunday (Sakamoto's method; Gregorian calendar).
    pub fn weekday(&self) -> u8 {
        const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let m = usize::from(self.month.clamp(1, 12)) - 1;
        let y = i32::from(self.year) - i32::from(m < 2);
        ((y + y / 4 - y / 100 + y / 400 + T[m] + i32::from(self.day)).rem_euclid(7)) as u8
    }

    /// Seconds until the next whole second, or the next whole minute.
    pub fn until_next(&self, minute: bool) -> f64 {
        let ms = f64::from(self.millis.min(999));
        let rest = if minute {
            f64::from(59 - self.second.min(59)) * 1000.0 + (1000.0 - ms)
        } else {
            1000.0 - ms
        };
        rest / 1000.0
    }
}

impl Default for LocalTime {
    fn default() -> Self {
        Self {
            year: 2026,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            millis: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekdays_and_ticks() {
        let t = |year, month, day| LocalTime {
            year,
            month,
            day,
            ..LocalTime::default()
        };
        assert_eq!(t(2026, 12, 20).weekday(), 0);
        assert_eq!(t(2024, 2, 29).weekday(), 4);
        assert_eq!(t(2000, 1, 1).weekday(), 6);
        let at = LocalTime {
            second: 58,
            millis: 250,
            ..LocalTime::default()
        };
        assert!((at.until_next(false) - 0.75).abs() < 1e-9);
        assert!((at.until_next(true) - 1.75).abs() < 1e-9);
    }
}

/// When a time zone switches between standard and daylight time, in the
/// form Windows keeps it (`SYSTEMTIME` in `TIME_ZONE_INFORMATION`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ZoneSwitch {
    /// 0: every year, with `day` the week (1–5, 5 = last) of `weekday`;
    /// else only that year, on that `day`.
    pub year: u16,
    pub month: u8,
    pub day: u8,
    /// 0 for Sunday.
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millis: u16,
}

/// One year's rules of the user's time zone. Biases are minutes, with
/// UTC = local time + bias (Windows' sign).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ZoneRules {
    pub bias: i32,
    pub standard_bias: i32,
    pub daylight_bias: i32,
    /// Both or neither: the zone keeps daylight time that year.
    pub standard: Option<ZoneSwitch>,
    pub daylight: Option<ZoneSwitch>,
}
