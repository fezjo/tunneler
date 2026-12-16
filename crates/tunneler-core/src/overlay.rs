/// Most decision times the debug overlay keeps, a few hundred ticks at the
/// bot-turn cadence.
pub(crate) const DECISION_SAMPLES: usize = 64;

/// How many of the newest decisions the overlay's `max8` covers.
pub const RECENT_DECISIONS: usize = 8;

/// The last [`DECISION_SAMPLES`] decision times, in microseconds.
#[derive(Clone)]
pub struct Decisions {
    samples: [u32; DECISION_SAMPLES],
    at: usize,
    len: usize,
}

impl Decisions {
    pub fn new() -> Self {
        Decisions {
            samples: [0; DECISION_SAMPLES],
            at: 0,
            len: 0,
        }
    }

    pub fn record(&mut self, us: u32) {
        self.samples[self.at] = us;
        self.at = (self.at + 1) % DECISION_SAMPLES;
        self.len = (self.len + 1).min(DECISION_SAMPLES);
    }

    pub(crate) fn recent_max(&self, n: usize) -> u32 {
        let n = n.min(self.len);
        (0..n)
            .map(|i| self.samples[(self.at + DECISION_SAMPLES - n + i) % DECISION_SAMPLES])
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn p90(&self) -> u32 {
        if self.len == 0 {
            return 0;
        }
        let mut sorted = self.samples[..self.len].to_vec();
        sorted.sort_unstable();
        sorted[(self.len * 9).div_ceil(10) - 1]
    }

    pub(crate) fn max(&self) -> u32 {
        self.samples[..self.len].iter().copied().max().unwrap_or(0)
    }

    pub fn overlay_line(&self) -> String {
        format!(
            "dec max8 {:.2}ms p90 {:.2}ms max {:.2}ms",
            self.recent_max(RECENT_DECISIONS) as f64 / 1000.0,
            self.p90() as f64 / 1000.0,
            self.max() as f64 / 1000.0
        )
    }
}

impl Default for Decisions {
    fn default() -> Self {
        Decisions::new()
    }
}

/// One pixel in a bot's debug overlay, in world coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BotPoint {
    pub x: i32,
    pub y: i32,
    /// `0xRRGGBBAA`.
    pub rgba: u32,
}

/// What one bot wants the debug overlay to show for this decision.
#[derive(Clone, Default)]
pub struct BotOverlay {
    pub long_route: Vec<(i32, i32)>,
    /// The exact window the bot is following.
    pub short_route: Vec<(i32, i32)>,
    pub target: Option<(i32, i32)>,
    pub points: Vec<BotPoint>,
    pub text: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decisions_report_the_recent_max_and_percentiles() {
        let mut decisions = Decisions::new();
        assert_eq!(
            (decisions.recent_max(8), decisions.p90(), decisions.max()),
            (0, 0, 0)
        );

        let mut one = Decisions::new();
        one.record(10);
        assert_eq!((one.recent_max(8), one.p90(), one.max()), (10, 10, 10));

        for us in (1..=20).rev() {
            decisions.record(us);
        }
        // Newest eight samples are 8 down to 1; the oldest are 20 down to 9.
        assert_eq!(decisions.recent_max(8), 8);
        assert_eq!(decisions.recent_max(2), 2);
        assert_eq!(decisions.recent_max(0), 0);
        assert_eq!(decisions.max(), 20);
        assert_eq!(decisions.p90(), 18);
        for _ in 0..DECISION_SAMPLES {
            decisions.record(5);
        }
        assert_eq!(
            (decisions.recent_max(8), decisions.p90(), decisions.max()),
            (5, 5, 5)
        );
        decisions.record(1000);
        assert_eq!(
            (decisions.recent_max(8), decisions.p90(), decisions.max()),
            (1000, 5, 1000)
        );
    }
}
