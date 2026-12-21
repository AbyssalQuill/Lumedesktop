//! The countdown widget (`core/countdown`, `platform/windows/countdown`,
//! `apps/shell/countdown_session.cpp`).
//!
//! - [`event`]: holidays and own dates, counted down or up.
//! - [`countdown`]: its file, its three styles, and the panel it lives in.

pub mod countdown;
pub mod event;

pub use countdown::{Countdown, CountdownWidget};

#[cfg(test)]
mod tests {
    use lume_platform::LocalTime;
    use lume_platform::headless::HeadlessHost;
    use lume_scene::Op;
    use lume_widget::{Board, Instance, Widget};

    use crate::CountdownWidget;

    #[test]
    fn counts_to_spring_festival_in_three_styles() {
        let dir = std::env::temp_dir().join(format!("lume-countdown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("countdown-preferences.json");
        let mut host = HeadlessHost::new();
        host.wall = LocalTime {
            year: 2026,
            month: 12,
            day: 20,
            hour: 23,
            minute: 0,
            ..LocalTime::default()
        };
        let mut board = Board::default();
        let mut w = CountdownWidget::fresh(0x200, &path);
        w.start(&mut host, &mut board);
        let texts = |host: &HeadlessHost, w: &CountdownWidget| -> Vec<String> {
            host.surfaces[&w.surface().unwrap()]
                .scene
                .as_ref()
                .unwrap()
                .ops()
                .iter()
                .filter_map(|op| match op {
                    Op::Text { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            texts(&host, &w),
            ["春节", "还有", "48", "2027年2月6日 星期六"]
        );
        // The next draw is just after midnight.
        let (&tick, &after) = host.timers.iter().next_back().unwrap();
        assert_eq!(after, 3601.0);
        host.wall.day = 21;
        host.wall.hour = 0;
        w.event(&mut host, &mut board, &lume_platform::Event::Timer(tick));
        assert_eq!(texts(&host, &w)[2], "47");
        w.event(
            &mut host,
            &mut board,
            &lume_platform::Event::Menu {
                token: 0x0D00_0200,
                item: Some(1482),
            },
        );
        assert_eq!(texts(&host, &w), ["春节", "47", "天", "还有", "2027/2/6"]);
        assert_eq!(w.bounds().size, lume_geometry::Size::new(190.0, 190.0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
