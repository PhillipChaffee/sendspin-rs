//! Synchronous decisions for one clock synchronization burst.

pub(super) const TIME_BURST_SIZE: usize = 8;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next<T> {
    Wait,
    Send,
    Finish(Option<T>),
}

pub(super) struct Burst<T> {
    remaining: usize,
    best: Option<(i64, T)>,
}

impl<T> Burst<T> {
    pub(super) const fn new() -> Self {
        Self {
            remaining: TIME_BURST_SIZE,
            best: None,
        }
    }

    /// A missing reply is a timeout. An unrelated reply leaves the current
    /// request pending and must never enter the error calculation.
    pub(super) fn observe(
        &mut self,
        sent: i64,
        reply: Option<(i64, T)>,
        max_error: impl FnOnce(&T) -> i64,
    ) -> Next<T> {
        if self.remaining == 0 {
            return Next::Finish(None);
        }
        let Some((echo, sample)) = reply else {
            self.remaining = 0;
            self.best = None;
            return Next::Finish(None);
        };
        if echo != sent {
            return Next::Wait;
        }
        let error = max_error(&sample);
        if error > 0 && self.best.as_ref().is_none_or(|(best, _)| error < *best) {
            self.best = Some((error, sample));
        }
        self.remaining -= 1;
        if self.remaining == 0 {
            Next::Finish(self.best.take().map(|(_, sample)| sample))
        } else {
            Next::Send
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Burst, Next};

    #[test]
    fn burst_sync_final_timeout_discards_a_positive_minimum() {
        let mut burst = Burst::new();
        for error in [-1, 0, 0, 0, 0, 1, 2] {
            assert_eq!(burst.observe(1, Some((1, error)), |&e| e), Next::Send);
        }
        assert_eq!(burst.observe(2, None, |&e| e), Next::Finish(None));
        assert_eq!(burst.observe(2, Some((2, 1)), |&e| e), Next::Finish(None));
    }
}
