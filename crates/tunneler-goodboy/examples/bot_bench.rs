//! Times full bot matches, where the AI's pathfinding dominates the tick. Run
//! with:
//!
//! ```text
//! cargo run --release -p tunneler-goodboy --example bot_bench
//! ```

use std::time::Instant;
use tunneler_core::bot::Bots;
use tunneler_core::config::{Driver, GameConfig};
use tunneler_core::sim::Match;

fn main() {
    println!("goodboy benchmark, release build\n");
    for tanks_per_team in [1u32, 2, 4] {
        let mut config = GameConfig::faithful_original(7);
        config.team_of_tank = (0..2)
            .flat_map(|team| std::iter::repeat_n(team as u8, tanks_per_team as usize))
            .collect();
        config.drivers = vec![Driver::Goodboy; config.team_of_tank.len()];
        let mut m = Match::new(config);
        let mut bots = Bots::from_config(m.config(), &m, Some(tunneler_goodboy::brain));

        let mut ticks = 0u64;
        let mut worst = 0f64;
        let start = Instant::now();
        while !m.over && ticks < 72 * 60 * 10 {
            let t0 = Instant::now();
            bots.apply(&mut m);
            worst = worst.max(t0.elapsed().as_secs_f64());
            m.step();
            ticks += 1;
        }
        let elapsed = start.elapsed();
        println!(
            "{:>2} tanks: {ticks:>6} ticks, {:>8.1} us/tick, worst bot tick {:>7.1} us",
            m.tanks.len(),
            elapsed.as_nanos() as f64 / ticks as f64 / 1000.0,
            worst * 1e6,
        );
    }
}
