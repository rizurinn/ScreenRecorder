/// Maps monotonic timestamps to recording time, which leaves out every pause.
pub struct Clock {
    base: i64,
    /// Start and end of each pause. The end is `i64::MAX` while the pause lasts.
    pauses: Vec<(i64, i64)>,
}

impl Clock {
    pub fn new(base: i64) -> Self {
        Clock { base, pauses: Vec::new() }
    }

    pub fn paused(&self) -> bool {
        self.pauses.last().is_some_and(|p| p.1 == i64::MAX)
    }

    pub fn pause(&mut self, now: i64) {
        if !self.paused() {
            self.pauses.push((now, i64::MAX));
        }
    }

    pub fn resume(&mut self, now: i64) {
        if self.paused() {
            self.pauses.last_mut().unwrap().1 = now;
        }
    }

    /// A timestamp inside a pause maps to the moment the pause started.
    pub fn map(&self, ts: i64) -> i64 {
        let paused: i64 = self.pauses.iter().map(|&(start, end)| (ts.min(end) - start).max(0)).sum();
        (ts - self.base - paused).max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_pauses() {
        let mut c = Clock::new(1000);
        assert_eq!(c.map(900), 0);
        assert_eq!(c.map(1500), 500);
        c.pause(2000);
        c.pause(2100); // a second pause request changes nothing
        assert!(c.paused());
        assert_eq!(c.map(5000), 1000);
        c.resume(6000);
        c.resume(7000);
        assert!(!c.paused());
        assert_eq!(c.map(6500), 1500);
        // a frame captured before the pause but delivered after it keeps its time
        assert_eq!(c.map(1900), 900);
        c.pause(7000);
        c.resume(8000);
        assert_eq!(c.map(8100), 2100);
    }
}
