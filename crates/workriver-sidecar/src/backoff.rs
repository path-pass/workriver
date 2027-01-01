//! The one retry rule of a connection or a loop that fails again and again (sidecar.md 3.1,
//! runtime.md 12.7, services.md 5): the sidecar's reconnect, the data service's consumer
//! begun again after a panic, the machine service's reconnect, and the start again of a manager
//! or a teamlead that ended by itself (runtime.md 7).

use std::time::Duration;

/// The wait after each failure: the first, doubling up to the most while what failed keeps
/// failing soon. Judged at the failure: only what had lived longer than the most starts again
/// from the first.
#[derive(Clone, Copy, Debug)]
pub struct Backoff {
    first: Duration,
    most: Duration,
    next: Duration,
}

impl Backoff {
    pub fn new(first: Duration, most: Duration) -> Backoff {
        Backoff { first, most, next: first }
    }

    /// The wait after a failure of what had lived `lived` (a connection since it was up, a
    /// consumer since it began; zero for what never came up).
    pub fn after(&mut self, lived: Duration) -> Duration {
        if lived > self.most {
            self.next = self.first;
        }
        let wait = self.next;
        self.next = (self.next * 2).min(self.most);
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn what_fails_soon_waits_twice_as_long_each_time_up_to_the_most() {
        let mut b = Backoff::new(MS * 250, MS * 5000);
        let waits: Vec<Duration> = (0..8).map(|_| b.after(Duration::ZERO)).collect();
        assert_eq!(waits, [250, 500, 1000, 2000, 4000, 5000, 5000, 5000].map(|n| MS * n));
    }

    #[test]
    fn only_what_lived_longer_than_the_most_starts_again_from_the_first() {
        let mut b = Backoff::new(MS * 250, MS * 5000);
        for _ in 0..4 {
            b.after(Duration::ZERO);
        }
        assert_eq!(b.after(MS * 5000), MS * 4000, "lived as long as the most: it doubles on");
        assert_eq!(b.after(MS * 4999), MS * 5000);
        assert_eq!(b.after(MS * 5001), MS * 250, "lived longer than the most: the first again");
        assert_eq!(b.after(Duration::ZERO), MS * 500);
    }
}
