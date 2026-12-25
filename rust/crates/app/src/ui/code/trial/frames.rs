//! Timed, automation-only observations of the terminal stand-in. No polling,
//! redraw requests, disk access or heap allocation in the frame callback.
use std::time::{Duration, Instant};

pub(crate) fn request(line: &str) -> Option<(u64, Duration)> {
    let (id, millis) = line.strip_prefix("measure-renders ")?.split_once(' ')?;
    let id = id.parse().ok()?;
    let ms = millis.parse().ok()?;
    (id > 0 && (1..=300_000).contains(&ms)).then(|| (id, Duration::from_millis(ms)))
}

pub(super) struct Frames {
    last: Instant,
    pub gaps: u64,
    pub longest: Duration,
    pub inactive: u64,
}

impl Frames {
    pub fn new(now: Instant) -> Self {
        Self {
            last: now,
            gaps: 0,
            longest: Duration::ZERO,
            inactive: 0,
        }
    }

    pub fn observe(&mut self, now: Instant, active: bool) {
        self.elapsed_until(now);
        self.inactive += u64::from(!active);
    }

    // Include both boundaries so that a stall before the first frame or
    // after the final frame cannot be hidden by the average.
    pub fn elapsed_until(&mut self, now: Instant) {
        let gap = now.duration_since(self.last);
        self.gaps += u64::from(gap > Duration::from_millis(25));
        self.longest = self.longest.max(gap);
        self.last = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_requests_are_bounded_and_cannot_consume_other_commands() {
        assert_eq!(
            request("measure-renders 7 10000"),
            Some((7, Duration::from_secs(10)))
        );
        for line in [
            "trial run",
            "measure-renders",
            "measure-renders 1",
            "measure-renders 0 10",
            "measure-renders 4 0",
            "measure-renders 4 -1",
            "measure-renders 4 300001",
            "measure-renders 1 2000 quit",
            "measure-renders 1 1234567890123456789012345",
        ] {
            assert_eq!(request(line), None);
        }
    }

    #[test]
    fn reports_slow_intervals_and_loss_of_focus_even_if_the_last_frame_is_active() {
        let start = Instant::now();
        let mut frames = Frames::new(start);
        let at = |ms| start + Duration::from_millis(ms);
        frames.observe(at(40), true);
        frames.observe(at(65), false);
        frames.observe(at(100), true);
        frames.elapsed_until(at(180));
        assert_eq!(
            (frames.gaps, frames.inactive, frames.longest),
            (3, 1, Duration::from_millis(80))
        );
    }
}
