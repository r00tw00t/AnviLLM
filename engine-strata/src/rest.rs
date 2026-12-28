//! Eco: the model takes a short rest after each piece of work, so the graphics card and the processor
//! are busy for less of the time. What it calculates stays the same, it only takes longer.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Half as long as the work before it: busy for two thirds of the time.
pub const ECO: usize = 50;
/// A stop is noticed at least this often.
const LOOK: Duration = Duration::from_millis(50);

/// In percent of the work before it, for the whole process: there is only one model at a time.
static PERCENT: AtomicUsize = AtomicUsize::new(0);

/// From the next text that is read or written on. 0 is no rest.
pub fn set_rest(percent: usize) {
    PERCENT.store(percent, Ordering::Relaxed);
}

/// The rests of one text.
pub(crate) struct Rests {
    percent: usize,
    /// Since when it has been working.
    since: Instant,
}

impl Rests {
    pub fn begin() -> Self {
        Self::of(PERCENT.load(Ordering::Relaxed))
    }

    fn of(percent: usize) -> Self {
        Self { percent, since: Instant::now() }
    }

    /// Between two pieces of work.
    pub fn rest(&mut self, stopped: &dyn Fn() -> bool) {
        if self.percent == 0 {
            return;
        }
        let begin = Instant::now();
        let length = begin.duration_since(self.since) * self.percent as u32 / 100;
        while let Some(left) = length.checked_sub(begin.elapsed()).filter(|left| !left.is_zero()) {
            if stopped() {
                break;
            }
            std::thread::sleep(left.min(LOOK));
        }
        self.since = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Duration = Duration::from_millis(60);

    #[test]
    fn rests_as_long_as_asked_and_only_for_new_work() {
        let mut rests = Rests::of(ECO);
        std::thread::sleep(WORK);
        let begin = Instant::now();
        rests.rest(&|| false);
        assert!(begin.elapsed() >= WORK / 2, "{:?}", begin.elapsed());
        assert!(rests.since >= begin + WORK / 2, "the rest is no work");
    }

    #[test]
    fn standard_never_rests_and_a_stop_ends_a_rest() {
        let never = || -> bool { panic!("nothing to wait for") };
        let mut none = Rests::of(0);
        std::thread::sleep(WORK);
        none.rest(&never);
        // A rest of ten minutes.
        let mut long = Rests::of(1_000_000);
        std::thread::sleep(WORK);
        let (begin, looks) = (Instant::now(), std::cell::Cell::new(0));
        long.rest(&|| looks.replace(looks.get() + 1) == 1);
        assert!(begin.elapsed() < Duration::from_secs(20) && looks.get() == 2);
    }
}
