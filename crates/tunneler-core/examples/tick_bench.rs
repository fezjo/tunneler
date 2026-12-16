use std::hint::black_box;
use std::time::Instant;
use tunneler_core::config::{GameConfig, StainMode};
use tunneler_core::sim::Match;
use tunneler_core::tuning::TICKS_PER_SECOND;
use tunneler_core::world::Terrain;

/// A chaotic 8-tank arena: 2 teams x 4, half dirt, tanks fed pseudo-random
/// directions plus fire so they rotate, move, dig, shoot and die.
fn chaos(stain: StainMode) -> Match {
    let mut config = GameConfig::faithful_original(7);
    config.team_of_tank = vec![0, 0, 0, 0, 1, 1, 1, 1];
    config.rules.stain_mode = stain;
    let mut m = Match::new(config);

    let (cx, cy) = (512, 256);
    for y in cy - 40..=cy + 40 {
        for x in cx - 120..=cx + 120 {
            let dirt = (x + y) % 3 == 0;
            m.world.set(
                x,
                y,
                if dirt {
                    Terrain::DirtLight
                } else {
                    Terrain::Empty
                },
            );
        }
    }
    for (i, tank) in m.tanks.iter_mut().enumerate() {
        tank.x = cx - 90 + (i as i32 / 4) * 180;
        tank.y = cy - 30 + (i as i32 % 4) * 20;
    }
    m
}

fn run(name: &str, ticks: u32, stain: StainMode) {
    let mut m = chaos(stain);
    let mut rng: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    for _ in 0..1000 {
        for slot in 0..m.tanks.len() {
            m.set_input(slot, next() as u8);
        }
        m.step();
    }
    let mut peak_particles = 0usize;
    let mut peak_bullets = 0usize;
    let start = Instant::now();
    for _ in 0..ticks {
        for slot in 0..m.tanks.len() {
            m.set_input(slot, next() as u8);
        }
        m.step();
        black_box(m.tick);
        peak_particles = peak_particles.max(m.particles.len());
        peak_bullets = peak_bullets.max(m.bullets.len());
    }
    let elapsed = start.elapsed();
    let per_tick = elapsed.as_nanos() as f64 / ticks as f64;
    println!(
        "{name:<22} {per_tick:>10.1} ns/tick  {:>7.3} us/tick  \
         {:.2}% of a {TICKS_PER_SECOND} Hz slot  \
         (peak {peak_bullets} bullets, {peak_particles} particles)",
        per_tick / 1000.0,
        per_tick / (1e9 / TICKS_PER_SECOND as f64) * 100.0
    );
}

/// A normal match: every tank holds one direction and fires, turning to a new
/// direction once a second instead of every tick.
fn play(ticks: u32) {
    use tunneler_core::input::{BTN_DOWN, BTN_FIRE, BTN_LEFT, BTN_RIGHT, BTN_UP};
    let mut m = chaos(StainMode::Off);
    let dirs = [
        BTN_RIGHT,
        BTN_LEFT,
        BTN_UP,
        BTN_DOWN,
        BTN_RIGHT | BTN_UP,
        BTN_LEFT | BTN_DOWN,
        BTN_RIGHT | BTN_DOWN,
        BTN_LEFT | BTN_UP,
    ];
    let mut rng: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut held = [0u8; 8];
    for _ in 0..1000 {
        for (slot, h) in held.iter_mut().enumerate() {
            *h = dirs[(next() as usize) % dirs.len()];
            m.set_input(slot, *h | BTN_FIRE);
        }
        m.step();
    }
    let start = Instant::now();
    for t in 0..ticks {
        if t % TICKS_PER_SECOND == 0 {
            for h in &mut held {
                *h = dirs[(next() as usize) % dirs.len()];
            }
        }
        for (slot, &h) in held.iter().enumerate() {
            m.set_input(slot, h | BTN_FIRE);
        }
        m.step();
        black_box(m.tick);
    }
    let per_tick = start.elapsed().as_nanos() as f64 / ticks as f64;
    println!(
        "{:<22} {per_tick:>10.1} ns/tick  {:>7.3} us/tick",
        "play (hold + fire)",
        per_tick / 1000.0
    );
}

fn main() {
    println!("tunneler-core tick benchmark, 8 tanks, release build\n");
    run("chaos (stain off)", 500_000, StainMode::Off);
    run("chaos (stain single)", 500_000, StainMode::Single);
    run("chaos (stain team)", 500_000, StainMode::Team);
    run("chaos (stain player)", 500_000, StainMode::Player);
    play(500_000);

    // Idle baseline: 8 tanks, no inputs, generated map, nothing happening.
    let config = {
        let mut c = GameConfig::faithful_original(7);
        c.team_of_tank = vec![0, 0, 0, 0, 1, 1, 1, 1];
        c
    };
    let mut idle = Match::new(config);
    let start = Instant::now();
    for _ in 0..500_000 {
        idle.step();
        black_box(idle.tick);
    }
    let elapsed = start.elapsed();
    println!(
        "\n{:<22} {:>10.1} ns/tick",
        "idle 8 tanks",
        elapsed.as_nanos() as f64 / 500_000.0
    );
}
