use tunneler_core::bot::Brain;
use tunneler_core::config::GameConfig;
use tunneler_core::sim::Match;
use tunneler_goodboy::GoodboyBot;

const MAX_TICKS: u64 = 72 * 60 * 4;

#[test]
fn goodboy_beats_an_idle_tank() {
    let mut m = Match::new(GameConfig::faithful_original(1));
    let mut goodboy = GoodboyBot::new(0, &m);
    while !m.over && m.tick < MAX_TICKS {
        m.set_input_direct(0, goodboy.buttons(&m));
        m.set_input_direct(1, 0);
        m.step();
    }
    assert!(m.over);
    assert!(m.round_wins[0] > m.round_wins[1]);
}
