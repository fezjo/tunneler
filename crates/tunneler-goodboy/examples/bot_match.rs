//! Plays two goodboy bots against each other and reports the match. Run with:
//!
//! ```text
//! cargo run -p tunneler-goodboy --example bot_match -- [seed]
//! ```

use tunneler_core::bot::Brain;
use tunneler_core::config::GameConfig;
use tunneler_core::sim::Match;
use tunneler_core::tank::Stat;
use tunneler_goodboy::GoodboyBot;

const MAX_TICKS: u64 = 72 * 60 * 10;

fn main() {
    let seed = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let mut m = Match::new(GameConfig::faithful_original(seed));
    let mut bots = [GoodboyBot::new(0, &m), GoodboyBot::new(1, &m)];

    while !m.over && m.tick < MAX_TICKS {
        m.set_input_direct(0, bots[0].buttons(&m));
        m.set_input_direct(1, bots[1].buttons(&m));
        m.step();
    }

    println!(
        "seed {seed}: {} s, round wins {:?}, over {}",
        m.tick / 72,
        m.round_wins,
        m.over
    );
    for (i, t) in m.tanks.iter().enumerate() {
        println!(
            "  tank {i}: alive={} energy={} shield={} kills={} deaths={} fired={} hit={} tunnel={}",
            t.alive,
            t.energy,
            t.shield,
            t.stats[Stat::Kills],
            t.stats[Stat::Deaths],
            t.stats[Stat::ShotsFired],
            t.stats[Stat::ShotsHit],
            t.stats[Stat::Tunnel]
        );
    }
}
