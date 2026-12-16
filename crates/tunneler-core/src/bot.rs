use crate::clock::Clock;
use crate::config::{Driver, GameConfig};
use crate::sim::Match;
use crate::tuning::BOT_TURN_TICKS;

pub use crate::overlay::{BotOverlay, BotPoint, Decisions};

/// An in-process AI steering one tank.
pub trait Brain: Send {
    fn decision_due(&self, turn: u32) -> bool;
    /// The buttons for the current tick.
    fn buttons(&mut self, m: &Match) -> u8;
    /// Drops the held input, so the next tick decides afresh.
    fn observe(&mut self);
    fn overlay(&self) -> BotOverlay;
    fn clone_box(&self) -> Box<dyn Brain>;
}

impl Clone for Box<dyn Brain> {
    fn clone(&self) -> Self {
        self.clone_box()
    }
}

/// Creates the brain for a `Driver::Goodboy` slot.
pub type Factory = fn(slot: usize, m: &Match) -> Box<dyn Brain>;

/// Drives the AI-owned slots of a match. The slot list is fixed for a match.
/// Without a factory the AI slots get no input.
#[derive(Clone)]
pub struct Bots {
    bots: Vec<(usize, Box<dyn Brain>)>,
    timing: Vec<Decisions>,
}

impl Bots {
    pub fn from_config(config: &GameConfig, m: &Match, factory: Option<Factory>) -> Self {
        let bots = factory.map_or_else(Vec::new, |factory| {
            (0..config.drivers.len().min(m.tanks.len()))
                .filter(|&slot| config.driver(slot) == Driver::Goodboy)
                .map(|slot| (slot, factory(slot, m)))
                .collect()
        });
        Bots {
            bots,
            timing: Vec::new(),
        }
    }

    fn drive(&mut self, i: usize, m: &Match) -> (usize, u8) {
        let (slot, bot) = &mut self.bots[i];
        let slot = *slot;
        let alive = !m.over && m.tanks.get(slot).is_some_and(|t| t.alive);
        let due = alive && bot.decision_due((m.tick / u64::from(BOT_TURN_TICKS)) as u32);
        let clock = Clock::now();
        let buttons = bot.buttons(m);
        if due {
            if self.timing.len() <= slot {
                self.timing.resize_with(slot + 1, Decisions::new);
            }
            self.timing[slot].record(clock.us());
        }
        (slot, buttons)
    }

    /// Each bot's buttons written into `out`, indexed by slot.
    pub fn fill(&mut self, m: &Match, out: &mut [u32]) {
        for i in 0..self.bots.len() {
            let (slot, buttons) = self.drive(i, m);
            if let Some(cell) = out.get_mut(slot) {
                *cell = buttons as u32;
            }
        }
    }

    pub fn apply(&mut self, m: &mut Match) {
        for i in 0..self.bots.len() {
            let (slot, buttons) = self.drive(i, m);
            m.set_input_direct(slot, buttons);
        }
    }

    /// Each bot's current overlay.
    pub fn debug(&self) -> Vec<(usize, BotOverlay)> {
        self.bots
            .iter()
            .map(|(slot, bot)| {
                let mut overlay = bot.overlay();
                overlay.text.push(self.timing_line(*slot));
                (*slot, overlay)
            })
            .collect()
    }

    fn timing_line(&self, slot: usize) -> String {
        let zero = Decisions::new();
        self.timing.get(slot).unwrap_or(&zero).overlay_line()
    }

    /// Updates every bot's view without steering and holds its input at zero.
    /// A frozen bot still notices mines planted near it, even after a snapshot
    /// restores the inputs it had before the freeze.
    pub fn observe(&mut self, m: &mut Match) {
        for (slot, bot) in &mut self.bots {
            bot.observe();
            m.set_input_direct(*slot, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Idle;

    impl Brain for Idle {
        fn decision_due(&self, _turn: u32) -> bool {
            true
        }

        fn buttons(&mut self, _m: &Match) -> u8 {
            0
        }

        fn observe(&mut self) {}

        fn overlay(&self) -> BotOverlay {
            BotOverlay::default()
        }

        fn clone_box(&self) -> Box<dyn Brain> {
            Box::new(self.clone())
        }
    }

    #[test]
    fn bots_debug_reports_a_decision_timing_line() {
        let m = Match::new(GameConfig::faithful_original(1));
        let mut config = m.config.clone();
        config.drivers = vec![Driver::Goodboy];
        let mut bots = Bots::from_config(&config, &m, Some(|_, _| Box::new(Idle)));
        let mut desired = vec![0u32; m.tanks.len()];
        bots.fill(&m, &mut desired);
        let overlay = bots.debug().remove(0).1;
        assert!(overlay.text.iter().any(|line| line.starts_with("dec max8")));
    }
}
