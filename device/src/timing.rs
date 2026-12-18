//! Convert TIM3 counts to wrapping 10 ms ticks without losing fractional ticks.
pub struct Clock {
    ticks: u32,
    remainder: u32,
}

impl Clock {
    pub const fn new() -> Self {
        Self { ticks: 0, remainder: 0 }
    }

    pub fn advance(&mut self, counts: u16) -> u32 {
        self.remainder += counts as u32;
        self.ticks = self.ticks.wrapping_add(self.remainder / 100);
        self.remainder %= 100;
        self.ticks
    }
}

/// The first observation starts debounce. Only subsequent polls count elapsed time.
pub fn held_ticks(old: u16, elapsed: u16) -> u16 {
    if old == 0 { 1 } else { old.saturating_add(elapsed) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_counts_and_rollover() {
        let mut c = Clock::new();
        assert_eq!(c.advance(99), 0);
        assert_eq!(c.advance(201), 3);
        c.ticks = u32::MAX;
        assert_eq!(c.advance(125), 0);
        assert_eq!(c.advance(75), 1);
    }

    #[test]
    fn slow_frame_does_not_fake_a_first_press() {
        assert_eq!(held_ticks(0, 65), 1);
        assert_eq!(held_ticks(58, 5), 63);
        assert_eq!(held_ticks(u16::MAX, 5), u16::MAX);
    }
}
