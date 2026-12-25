//! Timed, automation-only observations of the terminal stand-in. No polling,
//! redraw requests, disk access or heap allocation in the frame callback.
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Renders,
    Clock,
}

pub(crate) fn request(line: &str) -> Option<(u64, Duration, Source)> {
    let (name, rest) = line.split_once(' ')?;
    let source = match name {
        "measure-renders" => Source::Renders,
        "measure-clock" => Source::Clock,
        _ => return None,
    };
    let (id, millis) = rest.split_once(' ')?;
    let id = id.parse().ok()?;
    let ms = millis.parse().ok()?;
    (id > 0 && (1..=300_000).contains(&ms)).then(|| (id, Duration::from_millis(ms), source))
}

pub(super) struct Frames {
    clock_start: Option<Instant>,
    last: Instant,
    pub observations: u64,
    pub gaps: u64,
    pub longest: Duration,
    pub inactive: u64,
}

impl Frames {
    pub fn new(now: Instant, source: Source) -> Self {
        Self {
            clock_start: (source == Source::Clock).then_some(now),
            last: now,
            observations: 0,
            gaps: 0,
            longest: Duration::ZERO,
            inactive: 0,
        }
    }

    // A late callback belongs to the original window sample only. Returning
    // false ends the callback chain without scheduling another frame.
    pub fn observe(&mut self, clock: Option<Instant>, now: Instant, active: bool) -> bool {
        if clock != self.clock_start {
            return false;
        }
        self.elapsed_until(now);
        self.observations += 1;
        self.inactive += u64::from(!active);
        true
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
            Some((7, Duration::from_secs(10), Source::Renders))
        );
        assert_eq!(
            request("measure-clock 9 3000"),
            Some((9, Duration::from_secs(3), Source::Clock))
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
            "measure-clock 0 3000",
            "measure-clock 1 300001",
            "measure-clock 2 3000 trial run",
        ] {
            assert_eq!(request(line), None);
        }
    }

    #[test]
    fn reports_slow_intervals_and_loss_of_focus_even_if_the_last_frame_is_active() {
        let start = Instant::now();
        let mut frames = Frames::new(start, Source::Renders);
        let at = |ms| start + Duration::from_millis(ms);
        frames.observe(None, at(40), true);
        frames.observe(None, at(65), false);
        frames.observe(None, at(100), true);
        frames.elapsed_until(at(180));
        assert_eq!(
            (frames.gaps, frames.inactive, frames.longest),
            (3, 1, Duration::from_millis(80))
        );
    }

    #[test]
    fn clock_callbacks_cannot_count_redraws_or_leak_into_the_next_sample() {
        let start = Instant::now();
        let later = start + Duration::from_millis(30);
        let mut clock = Frames::new(start, Source::Clock);
        assert!(!clock.observe(None, later, false));
        assert!(clock.observe(Some(start), later, true));
        assert_eq!((clock.observations, clock.inactive, clock.gaps), (1, 0, 1));
        for source in [Source::Clock, Source::Renders] {
            let mut next = Frames::new(later, source);
            assert!(!next.observe(Some(start), later, false));
            assert_eq!((next.observations, next.inactive), (0, 0));
        }
    }
}
