//! The timer (`core/pomodoro/pomodoro_timer.h`): pure, fed milliseconds of
//! any monotonic clock.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Focus,
    ShortBreak,
    LongBreak,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Focus => "专注",
            Self::ShortBreak => "短休息",
            Self::LongBreak => "长休息",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// 1–120 minutes.
    pub focus: i64,
    /// 1–60.
    pub short_break: i64,
    /// 1–60.
    pub long_break: i64,
    /// Focus sessions before the long break, 2–8.
    pub rounds: i64,
    /// The next phase starts by itself.
    pub auto_start: bool,
    /// A sound when a phase ends.
    pub sound: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            focus: 40,
            short_break: 5,
            long_break: 15,
            rounds: 4,
            auto_start: true,
            sound: true,
        }
    }
}

impl Settings {
    pub fn valid(&self) -> bool {
        (1..=120).contains(&self.focus)
            && (1..=60).contains(&self.short_break)
            && (1..=60).contains(&self.long_break)
            && (2..=8).contains(&self.rounds)
    }

    fn length(&self, phase: Phase) -> i64 {
        60_000
            * match phase {
                Phase::Focus => self.focus,
                Phase::ShortBreak => self.short_break,
                Phase::LongBreak => self.long_break,
            }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub phase: Phase,
    pub running: bool,
    /// The focus session in progress or next, from 1.
    pub round: i64,
    pub rounds: i64,
    /// Focus sessions finished today.
    pub completed: i64,
    /// Milliseconds left in the phase.
    pub remaining: i64,
    pub length: i64,
}

impl Snapshot {
    /// Not started yet: paused at the phase's full length.
    pub fn fresh(&self) -> bool {
        !self.running && self.remaining >= self.length
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timer {
    settings: Settings,
    phase: Phase,
    running: bool,
    round: i64,
    completed: i64,
    remaining: i64,
    ends_at: i64,
}

impl Timer {
    pub fn new(settings: Settings) -> Self {
        let settings = if settings.valid() {
            settings
        } else {
            Settings::default()
        };
        Self {
            remaining: settings.length(Phase::Focus),
            settings,
            phase: Phase::Focus,
            running: false,
            round: 1,
            completed: 0,
            ends_at: 0,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// New lengths apply at once to a phase not yet started; a phase under
    /// way keeps the time already spent.
    pub fn configure(&mut self, next: Settings, now: i64) -> bool {
        if !next.valid() {
            return false;
        }
        self.advance(now);
        let spent = self.settings.length(self.phase) - self.remaining;
        self.settings = next;
        self.round = self.round.min(next.rounds);
        self.remaining = (next.length(self.phase) - spent).max(1000);
        if self.running {
            self.ends_at = now + self.remaining;
        }
        true
    }

    pub fn start(&mut self, now: i64) {
        if !self.running {
            self.running = true;
            self.ends_at = now + self.remaining;
        }
    }

    pub fn pause(&mut self, now: i64) {
        self.advance(now);
        self.running = false;
    }

    pub fn toggle(&mut self, now: i64) {
        if self.running {
            self.pause(now);
        } else {
            self.start(now);
        }
    }

    /// Back to the start of this phase, paused; `everything` also back to
    /// the first round with the day's count cleared.
    pub fn reset(&mut self, everything: bool) {
        self.running = false;
        if everything {
            self.phase = Phase::Focus;
            self.round = 1;
            self.completed = 0;
        }
        self.remaining = self.settings.length(self.phase);
    }

    /// Ends this phase now; a skipped focus session is not counted.
    pub fn skip(&mut self, now: i64) {
        self.advance(now);
        self.finish(now, false);
    }

    pub fn new_day(&mut self) {
        self.completed = 0;
    }

    pub fn completed(&self) -> i64 {
        self.completed
    }

    pub fn set_completed(&mut self, n: i64) {
        self.completed = n.max(0);
    }

    /// Brings the timer to `now`; `true` when a phase ended. A machine
    /// asleep through several phases ends only one: nobody was there.
    pub fn advance(&mut self, now: i64) -> bool {
        let mut ended = false;
        if self.running && now >= self.ends_at {
            self.finish(self.ends_at, true);
            ended = true;
            if self.running {
                self.ends_at = now + self.remaining;
            }
        }
        if self.running {
            self.remaining = (self.ends_at - now).max(0);
        }
        ended
    }

    pub fn state(&self) -> Snapshot {
        Snapshot {
            phase: self.phase,
            running: self.running,
            round: self.round,
            rounds: self.settings.rounds,
            completed: self.completed,
            remaining: self.remaining,
            length: self.settings.length(self.phase),
        }
    }

    fn finish(&mut self, now: i64, counted: bool) {
        if self.phase == Phase::Focus {
            if counted {
                self.completed += 1;
            }
            self.phase = if self.round >= self.settings.rounds {
                Phase::LongBreak
            } else {
                Phase::ShortBreak
            };
        } else {
            self.round = if self.phase == Phase::LongBreak {
                1
            } else {
                (self.round + 1).min(self.settings.rounds)
            };
            self.phase = Phase::Focus;
        }
        self.remaining = self.settings.length(self.phase);
        self.running = self.settings.auto_start;
        self.ends_at = now + self.remaining;
    }
}

/// "25:00", rounded up so a phase starts on its full length and ends on 00:00.
pub fn clock(milliseconds: i64) -> String {
    let s = ((milliseconds + 999) / 1000).max(0);
    format!("{:02}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_and_breaks() {
        let mut t = Timer::new(Settings {
            rounds: 2,
            ..Settings::default()
        });
        assert_eq!(clock(t.state().remaining), "40:00");
        t.start(0);
        assert!(!t.advance(60_000));
        assert_eq!(clock(t.state().remaining), "39:00");
        assert!(t.advance(40 * 60_000));
        let s = t.state();
        assert_eq!(
            (s.phase, s.completed, s.running),
            (Phase::ShortBreak, 1, true)
        );
        // Asleep through the break and the next focus: only the break ends.
        assert!(t.advance(40 * 60_000 + 60 * 60_000));
        assert_eq!((t.state().phase, t.state().round), (Phase::Focus, 2));
        t.skip(41 * 60_000 + 60 * 60_000);
        assert_eq!(
            (t.state().phase, t.state().completed),
            (Phase::LongBreak, 1)
        );
        t.reset(true);
        assert_eq!(
            (t.state().phase, t.state().round, t.state().running),
            (Phase::Focus, 1, false)
        );
        assert!(t.state().fresh());
    }

    #[test]
    fn new_lengths_keep_the_time_spent() {
        let mut t = Timer::new(Settings::default());
        t.start(0);
        t.advance(10 * 60_000);
        assert!(t.configure(
            Settings {
                focus: 30,
                ..Settings::default()
            },
            10 * 60_000
        ));
        assert_eq!(clock(t.state().remaining), "20:00");
        assert!(!t.configure(
            Settings {
                rounds: 9,
                ..Settings::default()
            },
            0
        ));
        assert_eq!(clock(1), "00:01");
    }
}
