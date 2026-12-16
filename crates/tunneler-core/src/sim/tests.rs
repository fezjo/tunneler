use super::*;
use crate::config::Darkness;
use crate::input::{BTN_DOWN, BTN_FIRE, BTN_LEFT, BTN_RETIRED, BTN_RIGHT, BTN_UP};

fn new_match(seed: u64) -> Match {
    Match::new(GameConfig::faithful_original(seed))
}

fn prop_match(seed: u64) -> Match {
    let mut c = GameConfig::faithful_original(seed);
    c.rules.proportional_digging = true;
    Match::new(c)
}

#[test]
fn kills_this_round_subtracts_the_round_start() {
    let mut m = new_match(1);
    m.round_start[0][Stat::Kills] = 3;
    m.tanks[0].stats[Stat::Kills] = 5;
    assert_eq!(m.kills_this_round(), 2);
}

#[test]
fn an_out_of_range_team_is_clamped_instead_of_panicking() {
    let mut config = GameConfig::faithful_original(1);
    config.teams = 2;
    config.team_of_tank = vec![0, 7];
    let m = Match::new(config);
    assert!(m.tanks.iter().all(|t| t.team < 2));
}

#[test]
fn a_match_needs_at_least_one_team() {
    let mut config = GameConfig::faithful_original(1);
    config.teams = 0;
    let m = Match::new(config);
    assert_eq!(m.config.teams, 1);
}

#[test]
fn a_new_round_keeps_the_terrain_and_who_dug_it() {
    let mut m = new_match(1);
    m.clear_dirt();
    m.teleport(0, 512, 256);
    m.tanks[0].dir = Dir::E;
    for x in 513..521 {
        m.world.set(x, 256, Terrain::DirtLight);
    }
    m.set_input(0, BTN_RIGHT);
    let carved = (0..80).find_map(|_| {
        m.step();
        (513..521)
            .find(|&x| m.world.get(x, 256) == Terrain::Empty)
            .map(|x| (x, 256))
    });
    let (x, y) = carved.expect("the tank never dug into the dirt");
    assert_eq!(m.world.dug(x, y), 0);
    m.next_round();
    assert_eq!(m.world.get(x, y), Terrain::Empty);
    assert_eq!(m.world.dug(x, y), 0);
}

#[test]
fn a_dig_logs_the_cell_it_empties_once() {
    let mut m = new_match(1);
    m.clear_dirt();
    m.teleport(0, 512, 256);
    m.tanks[0].dir = Dir::E;
    for x in 513..521 {
        m.world.set(x, 256, Terrain::DirtLight);
    }
    m.set_input(0, BTN_RIGHT);
    let carved = (0..80).find_map(|_| {
        m.step();
        (513..521).find(|&x| m.world.get(x, 256) == Terrain::Empty)
    });
    let x = carved.expect("the tank never dug into the dirt");
    let log = m.dug_cells().to_vec();
    assert!(log.contains(&(x, 256)), "the emptied cell is logged");
}

#[test]
fn a_blast_stain_logs_the_dirt_it_clears_once() {
    let mut m = new_match(1);
    m.world.set(300, 300, Terrain::DirtLight);
    m.stain(0, 300, 300);
    m.stain(0, 300, 300);
    assert_eq!(m.dug_cells(), [(300, 300)]);
}

#[test]
fn a_credited_bullet_kill_is_logged() {
    let mut m = new_match(1);
    m.clear_dirt();
    m.teleport(0, 512, 256);
    m.teleport(1, 542, 256);
    m.tanks[0].dir = Dir::E;
    m.tanks[1].shield = 1;
    m.set_input(0, BTN_FIRE);
    for _ in 0..100 {
        m.step();
        if !m.tanks[1].alive {
            break;
        }
    }
    assert_eq!(m.kill_events.len(), 1);
    let event = m.kill_events[0];
    assert_eq!((event.killer, event.victim, event.mine), (0, 1, false));
    assert_eq!(event.tick, m.tick);
}

#[test]
fn tunneling_out_the_word_gives_that_tank_the_rainbow() {
    let mut m = new_match(1);
    let (ex, ey) = m.egg.expect("the word is on the map");
    for dy in 0..map::EGG_H {
        for dx in 0..map::EGG_W {
            if map::egg_pixel(dx, dy) {
                let (x, y) = (ex + dx, ey + dy);
                m.world.set(x, y, Terrain::Empty);
                m.egg_dug(x, y, 0);
            }
        }
    }
    assert!(m.tanks[0].rainbow);
    assert!(!m.tanks[1].rainbow);
}

#[test]
fn the_next_round_cheat_starts_a_fresh_round_without_a_winner() {
    let mut m = new_match(1);
    let wins = m.round_wins.clone();
    m.next_round();
    assert_eq!(m.round, 1);
    assert_eq!(m.round_wins, wins);
    assert_eq!(m.round_end, 0);
    assert!(m.tanks.iter().all(|tank| tank.alive));

    m.round_end = 5;
    m.next_round();
    assert_eq!(
        m.round, 1,
        "a round already ended only needs its hold cleared"
    );
    assert_eq!(m.round_end, 0);
}

#[test]
fn a_cheat_teleport_beside_the_word_lands_in_clear_dirt() {
    for seed in 0..200 {
        let m = new_match(seed);
        let Some((ex, ey)) = m.egg else { continue };
        let (x, y) = m
            .egg_landing()
            .unwrap_or_else(|| panic!("seed {seed}: the word at {ex},{ey} has no landing"));
        for &(dx, dy, _) in &shape(Dir::E).pixels {
            assert!(
                m.world.get(x + dx, y + dy).is_dirt(),
                "seed {seed}: the tank misses the dirt at {x},{y}"
            );
        }
    }
}

#[test]
fn a_cheat_teleport_near_a_tank_lands_clear_of_it() {
    let mut m = new_match(3);
    clear_rect(&mut m, 450, 200, 650, 300, Terrain::Empty);
    place(&mut m, 0, 500, 256, Dir::E);
    place(&mut m, 1, 540, 256, Dir::W);
    clear_rect(&mut m, 530, 246, 550, 266, Terrain::Rock);
    for &(dx, dy, _) in &shape(m.tanks[1].dir).pixels {
        m.world.set(540 + dx, 256 + dy, Terrain::Empty);
    }
    let (x, y) = m.landing_near(0, 1).expect("no landing near the tank");
    assert!(
        !(530..=550).contains(&x) || !(246..=266).contains(&y),
        "the landing at {x},{y} stayed inside the rock ring"
    );
    let target = &m.tanks[1];
    assert!(!overlaps(
        shape(m.tanks[0].dir),
        x,
        y,
        shape(target.dir),
        target.x,
        target.y
    ));
    for &(dx, dy, _) in &shape(m.tanks[0].dir).pixels {
        assert!(
            !m.world.get(x + dx, y + dy).is_solid(),
            "the landing at {x},{y} overlaps solid terrain"
        );
    }
}

fn clear_rect(m: &mut Match, x0: i32, y0: i32, x1: i32, y1: i32, t: Terrain) {
    for x in x0..=x1 {
        for y in y0..=y1 {
            m.world.set(x, y, t);
        }
    }
}

fn place(m: &mut Match, i: usize, x: i32, y: i32, dir: Dir) {
    m.tanks[i].x = x;
    m.tanks[i].y = y;
    m.tanks[i].dir = dir;
}

fn drive(m: &mut Match, i: usize, buttons: u8, ticks: u32) {
    for _ in 0..ticks {
        m.set_input(i, buttons);
        m.step();
    }
}

#[test]
fn a_clear_step_shows_its_banked_fraction_between_ticks() {
    let mut m = new_match(1);
    let (x0, y0) = (120, 120);
    clear_rect(&mut m, x0 - 4, y0 - 3, x0 + 20, y0 + 3, Terrain::Empty);
    place(&mut m, 0, x0, y0, Dir::E);
    for _ in 0..12 {
        m.set_input(0, BTN_RIGHT);
        m.step();
        if m.draw_position(0).0 > m.tanks[0].x as f32 {
            break;
        }
    }
    let (x, y) = m.draw_position(0);
    assert_eq!(m.tanks[0].x, x0);
    assert!(x > x0 as f32 && x < (x0 + 1) as f32, "drawn x {x}");
    assert_eq!(y, y0 as f32);
    while m.tanks[0].x == x0 {
        m.set_input(0, BTN_RIGHT);
        m.step();
    }
    assert_eq!(m.draw_position(0).0, m.tanks[0].x as f32);
}

#[test]
fn a_tank_digging_draws_on_its_tile() {
    let mut m = new_match(1);
    let (x0, y0) = (120, 120);
    clear_rect(&mut m, x0 - 4, y0 - 3, x0 + 20, y0 + 3, Terrain::Empty);
    for &(px, py, _) in &shape(Dir::E).pixels {
        m.world.set(x0 + 1 + px, y0 + py, Terrain::DirtLight);
    }
    place(&mut m, 0, x0, y0, Dir::E);
    for _ in 0..12 {
        m.set_input(0, BTN_RIGHT);
        m.step();
        if m.tanks[0].move_acc > 0 {
            break;
        }
    }
    assert!(m.tanks[0].move_acc > 0);
    assert_eq!(m.draw_position(0).0, m.tanks[0].x as f32);
}

/// Speed in px/s after 600 ticks driving east out of a cleared footprint in
/// synthetic solid dirt, so the test does not depend on map generation.
fn px_per_second(mut m: Match, buttons: u8) -> f64 {
    const TICKS: u32 = 600;
    let (x0, y0) = (512, 256);
    clear_rect(&mut m, x0 - 8, y0 - 8, x0 + 400, y0 + 8, Terrain::DirtLight);
    place(&mut m, 0, x0, y0, Dir::E);
    for &(px, py, _) in &shape(Dir::E).pixels {
        m.world.set(x0 + px, y0 + py, Terrain::Empty);
    }
    drive(&mut m, 0, buttons, TICKS);
    (m.tanks[0].x - x0) as f64 * TICKS_PER_SECOND as f64 / TICKS as f64
}

/// Speed through a corridor whose only dirt is the one barrel-tip pixel the
/// tank must clear each step.
fn thin_face_px_per_second(mut m: Match) -> f64 {
    const TICKS: u32 = 600;
    let (x0, y0) = (120, 120);
    clear_rect(&mut m, x0 - 8, y0 - 8, x0 + 320, y0 + 8, Terrain::Empty);
    for n in 0..300 {
        m.world.set(x0 + 4 + n, y0, Terrain::DirtLight);
    }
    place(&mut m, 0, x0, y0, Dir::E);
    drive(&mut m, 0, BTN_RIGHT, TICKS);
    (m.tanks[0].x - x0) as f64 * TICKS_PER_SECOND as f64 / TICKS as f64
}

#[test]
fn fast_digging_clears_the_full_face_without_collision() {
    let mut m = new_match(1);
    let (x0, y0) = (120, 120);
    clear_rect(&mut m, x0 - 8, y0 - 8, x0 + 40, y0 + 8, Terrain::Empty);
    place(&mut m, 0, x0, y0, Dir::E);
    // A face pixel outside the tank footprint: nothing blocks the move.
    let (sx, sy) = (x0 + 3, y0 + 3);
    assert!(shape(Dir::E).delete.contains(&(3, 3)));
    m.world.set(sx, sy, Terrain::DirtLight);
    drive(&mut m, 0, BTN_RIGHT | BTN_FIRE, 12);
    assert_eq!(m.world.get(sx, sy), Terrain::Empty);
}

/// Fills a band with dirt, clears the tank footprint, and faces the tank so
/// it digs into solid dirt. The reference facing is West (the DOS up/left
/// clearing pattern); the simulation is direction-symmetric.
fn dirt_band(dir: Dir) -> Match {
    let mut m = new_match(1);
    let (x0, y0) = (512, 256);
    clear_rect(
        &mut m,
        x0 - 400,
        y0 - 8,
        x0 + 400,
        y0 + 8,
        Terrain::DirtLight,
    );
    place(&mut m, 0, x0, y0, dir);
    for &(px, py, _) in &shape(dir).pixels {
        m.world.set(x0 + px, y0 + py, Terrain::Empty);
    }
    m
}

/// Holding fire makes the tank advance while it digs, but only while the
/// shots keep the turret clear. Without fire, or with the shot budget spent
/// and the turret in fresh dirt, it digs at the normal ~6 px/s.
#[test]
fn fast_digging_into_dirt_needs_bullets() {
    fn speed(fire: bool, no_bullets: bool) -> f64 {
        let mut m = dirt_band(Dir::W);
        if no_bullets {
            m.tanks[0].fire_cooldown = u32::MAX;
        }
        let ticks = 600;
        let buttons = crate::input::BTN_LEFT | if fire { BTN_FIRE } else { 0 };
        drive(&mut m, 0, buttons, ticks);
        (512 - m.tanks[0].x) as f64 * TICKS_PER_SECOND as f64 / ticks as f64
    }
    let fast = speed(true, false);
    let stalled = speed(true, true);
    let short = fast * 0.6;
    assert!(
        speed(false, false) < short,
        "digging without fire should stay slow"
    );
    assert!(
        stalled < short,
        "fire alone must not fast-dig into a dirty turret ({stalled} px/s)"
    );
    assert!(
        fast > stalled * 1.3,
        "bullets should speed it up: {fast} vs {stalled} px/s"
    );
}

#[test]
fn only_fast_digging_widens_a_five_pixel_tunnel() {
    fn width(fire: bool) -> i32 {
        let mut m = new_match(1);
        let (x0, y0) = (120, 120);
        clear_rect(&mut m, x0 - 8, y0 - 8, x0 + 120, y0 + 8, Terrain::DirtLight);
        clear_rect(&mut m, x0 - 4, y0 - 2, x0 + 120, y0 + 2, Terrain::Empty);
        place(&mut m, 0, x0, y0, Dir::E);
        let buttons = BTN_RIGHT | if fire { BTN_FIRE } else { 0 };
        drive(&mut m, 0, buttons, 80);
        let cx = x0 + 10;
        (y0 - 5..=y0 + 5)
            .filter(|&y| m.world.get(cx, y) == Terrain::Empty)
            .count() as i32
    }
    assert_eq!(
        width(false),
        5,
        "a clear tunnel must not widen without fire"
    );
    assert_eq!(width(true), 7, "fast digging widens it to 7");
}

#[test]
fn proportional_digging_keeps_full_face_speed() {
    let faithful = px_per_second(new_match(1), BTN_RIGHT);
    let prop = px_per_second(prop_match(1), BTN_RIGHT);
    assert!(
        prop > faithful * 0.85 && prop < faithful * 1.25,
        "proportional {prop} vs faithful {faithful} px/s"
    );
}

#[test]
fn proportional_digging_makes_partial_faces_faster() {
    let faithful = thin_face_px_per_second(new_match(1));
    let prop = thin_face_px_per_second(prop_match(1));
    assert!(
        prop > faithful * 1.2,
        "proportional {prop} vs faithful {faithful} px/s"
    );
}

#[test]
fn proportional_digging_firing_still_speeds_up() {
    let dig = px_per_second(prop_match(1), BTN_RIGHT);
    let fire = px_per_second(prop_match(1), BTN_RIGHT | BTN_FIRE);
    assert!(fire > dig * 1.3, "firing {fire} vs digging {dig} px/s");
}

#[test]
fn the_speed_cheat_multiplies_movement_past_one_pixel_a_tick() {
    fn distance(multiplier: i32) -> i32 {
        let mut m = new_match(1);
        let (x0, y0) = (120, 120);
        clear_rect(&mut m, x0 - 8, y0 - 8, x0 + 200, y0 + 8, Terrain::Empty);
        place(&mut m, 0, x0, y0, Dir::E);
        m.set_speed(0, multiplier);
        drive(&mut m, 0, BTN_RIGHT, TICKS_PER_SECOND);
        m.tanks[0].x - x0
    }
    let normal = distance(1);
    let fast = distance(8);
    assert!(
        fast >= normal * 7,
        "8x moved {fast} px, 1x moved {normal} px"
    );
}

#[test]
fn proportional_digging_free_tunnel_unchanged() {
    fn tunnel(mut m: Match) -> f64 {
        const TICKS: u32 = 600;
        let (x0, y0) = (120, 120);
        clear_rect(&mut m, x0 - 4, y0 - 3, x0 + 240, y0 + 3, Terrain::Empty);
        place(&mut m, 0, x0, y0, Dir::E);
        drive(&mut m, 0, BTN_RIGHT, TICKS);
        (m.tanks[0].x - x0) as f64 * TICKS_PER_SECOND as f64 / TICKS as f64
    }
    let faithful = tunnel(new_match(1));
    let prop = tunnel(prop_match(1));
    assert!((17.0..=19.0).contains(&prop), "tunnel {prop} px/s");
    assert_eq!(prop, faithful);
}

#[test]
fn a_different_pending_input_hashes_differently() {
    let a = new_match(5);
    let mut b = new_match(5);
    b.set_input(0, BTN_LEFT);
    assert_ne!(a.hash(), b.hash());
}

#[test]
fn the_hash_covers_the_counters_the_screen_shows() {
    let a = new_match(5);
    let mut b = new_match(5);
    b.tanks[0].stats[Stat::Kills] += 1;
    assert_ne!(a.hash(), b.hash());
}

#[test]
fn same_seed_same_hash() {
    let mut a = new_match(5);
    let mut b = new_match(5);
    for _ in 0..600 {
        a.set_input(0, BTN_RIGHT | BTN_FIRE);
        b.set_input(0, BTN_RIGHT | BTN_FIRE);
        a.step();
        b.step();
    }
    assert_eq!(a.hash(), b.hash());
}

#[test]
fn same_seed_reproduces() {
    let run = |seed: u64| -> Vec<u64> {
        let mut m = new_match(seed);
        let mut hashes = Vec::new();
        for t in 0..3000u32 {
            m.set_input(
                0,
                if t < 500 {
                    crate::input::BTN_UP | BTN_FIRE
                } else {
                    BTN_FIRE
                },
            );
            m.set_input(1, crate::input::BTN_LEFT | BTN_FIRE);
            m.step();
            if t % 100 == 0 {
                hashes.push(m.hash());
            }
        }
        hashes
    };
    assert_eq!(run(7), run(7));
}

#[test]
fn firing_spawns_bullets_and_drains_energy() {
    let mut m = new_match(1);
    m.tanks[0].x += 40;
    drive(&mut m, 0, BTN_FIRE, 1);
    assert_eq!(m.tanks[0].stats[Stat::ShotsFired], 1);
    assert!(m.tanks[0].energy < ENERGY_MAX);
}

/// The shot leaves from the muzzle, so its first drawn cell is never on the
/// tank's own footprint (the turret stays visible).
#[test]
fn a_shot_leaves_from_the_muzzle() {
    for dir in Dir::ALL {
        let mut m = new_match(1);
        m.tanks[0].dir = dir;
        drive(&mut m, 0, BTN_FIRE, 1);
        let (bx, by) = m.bullets[0].pixel();
        let (tx, ty) = (m.tanks[0].x, m.tanks[0].y);
        let on_tank = shape(dir)
            .pixels
            .iter()
            .any(|&(px, py, _)| tx + px == bx && ty + py == by);
        assert!(
            !on_tank,
            "{dir:?}: shot at ({bx},{by}) sits on its own tank"
        );
    }
}

/// DOS steps a bullet up to 4 px per 18 Hz frame (`FUN_1000_1981`); at the
/// sim's 4 ticks per DOS frame that is exactly one pixel per tick.
#[test]
fn a_bullet_moves_four_pixels_per_dos_frame() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    clear_rect(&mut m, x - 6, y - 6, x + 80, y + 6, Terrain::Empty);
    place(&mut m, 0, x, y, Dir::E);
    drive(&mut m, 0, BTN_FIRE, 1);
    let bx = m.bullets[0].x;
    drive(&mut m, 0, 0, TICKS_PER_SECOND / DOS_FRAMES_PER_SECOND);
    assert_eq!(m.bullets[0].x - bx, 4);
}

/// The tank spawns at its base centre: the shot drain is not waived in a
/// base (DOS charges 60 per shot everywhere).
#[test]
fn firing_in_base_costs_energy() {
    let mut m = new_match(1);
    drive(&mut m, 0, BTN_FIRE, 1);
    assert_eq!(m.tanks[0].stats[Stat::ShotsFired], 1);
    assert!(m.tanks[0].energy < ENERGY_MAX);
}

#[test]
fn holding_fire_without_firing_a_bullet_costs_no_shot_energy() {
    let mut m = new_match(1);
    m.tanks[0].x += 40;
    for _ in 0..MAX_SHOTS {
        m.spawn_bullet(0);
    }
    let before = m.tanks[0].energy;
    drive(&mut m, 0, BTN_FIRE, 1);
    assert_eq!(m.tanks[0].stats[Stat::ShotsFired], 0);
    assert_eq!(before - m.tanks[0].energy, m.tuning.energy_drain_idle);
}

#[test]
fn bullets_are_capped_per_player() {
    let mut m = new_match(1);
    drive(&mut m, 0, BTN_FIRE, 600);
    assert!(m.bullets.iter().filter(|b| b.owner == 0).count() <= MAX_SHOTS);
}

/// The base wall is cover: a shot that stops on it must not reach a tank
/// parked against the inside, even though that tank is within the 4 px hit
/// distance of the wall cell. Facing along the wall keeps the sprite legal.
#[test]
fn a_base_wall_stops_a_shot_from_damaging_the_tank_inside() {
    let mut m = new_match(1);
    let (cx, cy) = m.base_centers[1];
    let wall = cx + map::BASE_HALF;
    let dir = Dir::N;
    place(&mut m, 1, wall - 3, cy, dir);
    for &(px, py, _) in &shape(dir).pixels {
        let cell = m.world.get(wall - 3 + px, cy + py);
        assert!(!cell.is_solid(), "test setup overlaps the wall");
    }
    clear_rect(&mut m, wall + 1, cy - 4, wall + 24, cy + 4, Terrain::Empty);
    place(&mut m, 0, wall + 14, cy, Dir::W);
    let before = m.tanks[1].shield;
    drive(&mut m, 0, BTN_FIRE, 40);
    assert_eq!(m.world.get(wall, cy), Terrain::BaseWall(1));
    assert_eq!(m.tanks[1].shield, before, "the wall must shield the tank");
    assert_eq!(m.tanks[0].stats[Stat::ShotsHit], 0);
}

#[test]
fn the_history_keeps_the_pose_before_the_live_one() {
    let mut m = new_match(1);
    m.tanks[1].x = 100;
    m.step();
    m.step();
    m.tanks[1].x = 110;
    m.set_lag(0, 1);
    let pose = m
        .pose_at(1, m.rewind_of(0))
        .expect("the history has a pose from the last tick");
    assert_eq!(pose.x, 100);
}

#[test]
fn a_lag_compensated_hit_uses_the_rewound_pose() {
    let mut m = new_match(1);
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    clear_rect(&mut m, x - 20, y - 6, x + 40, y + 6, Terrain::Empty);
    place(&mut m, 0, x - 10, y, Dir::E);
    place(&mut m, 1, x, y, Dir::W);
    m.step();
    place(&mut m, 1, x + 30, y, Dir::W);
    let before = m.tanks[1].shield;
    m.resolve_hit_at(0, Dir::E, x, y, Terrain::Empty, Some(1));
    assert!(
        m.tanks[1].shield < before,
        "the shot must hit the tank where the history puts it"
    );
}

#[test]
fn bullet_damages_enemy_and_scores_hit() {
    let mut m = new_match(1);
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    place(&mut m, 1, x + 14, y, Dir::W);
    let before = m.tanks[1].shield;
    drive(&mut m, 0, BTN_FIRE, 40);
    assert!(m.tanks[1].shield < before);
    assert!(m.tanks[0].stats[Stat::ShotsHit] >= 1);
}

#[test]
fn a_shot_sets_the_last_shot_tick() {
    let mut m = assist_match();
    m.tick = 42;
    m.hurt(0, 1, SHOT_DAMAGE, false, (0, 0));
    assert_eq!(m.last_shot_tick, 42);
    m.tick = 99;
    m.hurt(0, 1, SHOT_DAMAGE, true, (0, 0));
    assert_eq!(m.last_shot_tick, 42, "mine damage is not a shot");
}

#[test]
fn a_shot_counts_the_dirt_it_destroys() {
    let mut m = prop_match(1);
    m.clear_dirt();
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    m.tanks[0].dir = Dir::E;
    for dx in 4..20 {
        for dy in -2..=2 {
            m.world.set(x + dx, y + dy, Terrain::DirtLight);
        }
    }
    let before = m.tanks[0].stats[Stat::Tunnel];
    drive(&mut m, 0, BTN_FIRE, 40);
    assert!(
        m.tanks[0].stats[Stat::Tunnel] > before,
        "a shot that clears dirt must count it"
    );
}

fn assist_match() -> Match {
    let mut config = GameConfig::faithful_original(1);
    config.team_of_tank = vec![0, 1, 0];
    Match::new(config)
}

#[test]
fn a_shot_adds_to_the_victims_damage_log() {
    let mut m = assist_match();
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    place(&mut m, 1, x + 14, y, Dir::W);
    drive(&mut m, 0, BTN_FIRE, 40);
    assert!(m.damage_dealt(0, 1) >= SHOT_DAMAGE as u32);
}

#[test]
fn just_under_a_third_of_the_shield_earns_no_assist() {
    let mut m = assist_match();
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    place(&mut m, 1, x + 14, y, Dir::W);
    m.record_damage(2, 1, SHIELD_MAX / 3 - 1);
    m.tanks[1].shield = 1;
    drive(&mut m, 0, BTN_FIRE, 40);
    assert_eq!(m.tanks[2].stats[Stat::Assists], 0);
}

#[test]
fn damage_over_a_third_of_the_shield_earns_a_kill_assist() {
    let mut m = assist_match();
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    place(&mut m, 1, x + 14, y, Dir::W);
    m.record_damage(2, 1, SHIELD_MAX / 3);
    m.tanks[1].shield = 1;
    drive(&mut m, 0, BTN_FIRE, 40);
    assert_eq!(m.tanks[2].stats[Stat::Assists], 1);
    assert_eq!(
        m.tanks[0].stats[Stat::Assists],
        0,
        "the killer needs no assist"
    );
    assert_eq!(m.last_round[2][Stat::Assists], 1);
}

#[test]
fn friendly_fire_does_not_earn_an_assist() {
    let mut config = GameConfig::faithful_original(1);
    config.team_of_tank = vec![0, 1, 1, 0];
    let mut m = Match::new(config);
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    place(&mut m, 1, x + 14, y, Dir::W);
    m.record_damage(2, 1, SHIELD_MAX / 3);
    m.tanks[1].shield = 1;
    drive(&mut m, 0, BTN_FIRE, 40);
    assert_eq!(m.tanks[2].stats[Stat::Assists], 0);
}

#[test]
fn a_mine_blast_contributes_to_a_later_assist() {
    let mut config = GameConfig::faithful_original(1);
    config.rules.mines = true;
    config.team_of_tank = vec![0, 1, 0];
    let mut m = Match::new(config);
    clear_rect(&mut m, 280, 290, 330, 310, Terrain::Empty);
    m.mines.push(Mine {
        x: 300,
        y: 300,
        owner: 0,
        owner_slot: 2,
        arm: 0,
    });
    place(&mut m, 1, 300, 300, Dir::E);
    m.step();
    assert!(m.tanks[1].alive);
    assert!(m.damage_dealt(2, 1) >= (SHIELD_MAX / 3) as u32);

    place(&mut m, 0, 314, 300, Dir::W);
    m.tanks[1].shield = 1;
    drive(&mut m, 0, BTN_FIRE, 40);
    assert_eq!(m.tanks[2].stats[Stat::Assists], 1);
}

#[test]
fn a_teammates_mine_kills_without_credit() {
    let mut config = GameConfig::faithful_original(1);
    config.rules.mines = true;
    config.team_of_tank = vec![0, 0, 1];
    let mut m = Match::new(config);
    clear_rect(&mut m, 280, 290, 330, 310, Terrain::Empty);
    m.mines.push(Mine {
        x: 300,
        y: 300,
        owner: 0,
        owner_slot: 0,
        arm: 0,
    });
    place(&mut m, 1, 300, 300, Dir::E);
    m.tanks[1].shield = 1;
    m.step();
    assert!(!m.tanks[1].alive);
    assert_eq!(m.tanks[1].stats[Stat::MineTriggers], 1);
    assert_eq!(m.tanks[0].stats[Stat::Kills], 0);
    assert_eq!(m.tanks[0].stats[Stat::MineHits], 0);
    assert!(m.kill_events.is_empty());
}

#[test]
fn a_teammates_bullet_kills_without_credit() {
    let mut config = GameConfig::faithful_original(1);
    config.rules.friendly_fire = FriendlyFire::On;
    config.team_of_tank = vec![0, 0, 1];
    let mut m = Match::new(config);
    let (x, y) = (120, 120);
    clear_rect(&mut m, x - 8, y - 8, x + 40, y + 8, Terrain::Empty);
    place(&mut m, 0, x, y, Dir::E);
    place(&mut m, 1, x + 14, y, Dir::W);
    m.record_damage(2, 1, SHIELD_MAX / 3);
    m.tanks[1].shield = 1;
    drive(&mut m, 0, BTN_FIRE, 40);
    assert!(!m.tanks[1].alive);
    assert_eq!(m.tanks[0].stats[Stat::Kills], 0);
    assert_eq!(m.tanks[2].stats[Stat::Assists], 0);
    assert!(m.kill_events.is_empty());
}

#[test]
fn a_respawn_clears_damage_toward_an_assist() {
    let mut config = GameConfig::faithful_original(1);
    config.rules.respawns_per_team = 1;
    config.team_of_tank = vec![0, 1, 0];
    let mut m = Match::new(config);
    m.record_damage(0, 1, SHIELD_MAX / 3);
    m.kill_slot(1);
    for _ in 0..=m.tuning.respawn_ticks {
        m.step();
    }
    assert!(m.tanks[1].alive);
    assert_eq!(m.damage_dealt(0, 1), 0);
}

#[test]
fn damage_credit_stops_at_one_bar_per_engagement() {
    let mut m = assist_match();
    m.hurt(0, 1, SHIELD_MAX, false, (0, 0));
    assert_eq!(m.damage_credit(0, 1), SHIELD_MAX as u32);
    m.tanks[1].shield = SHIELD_MAX;
    m.hurt(0, 1, SHIELD_MAX, false, (0, 0));
    assert_eq!(m.damage_credit(0, 1), SHIELD_MAX as u32);
}

#[test]
fn a_respawn_banks_damage_and_resets_the_cap() {
    let mut m = assist_match();
    m.hurt(0, 1, SHIELD_MAX, false, (0, 0));
    m.revive_at_spawn(1);
    assert_eq!(m.damage_credit(0, 1), 0);
    assert_eq!(m.damage_score(0, 1), SHIELD_MAX as u32);
    m.tanks[1].invulnerable_ticks = 0;
    m.hurt(0, 1, SHIELD_MAX, false, (0, 0));
    m.revive_at_spawn(0);
    assert_eq!(m.damage_credit(0, 1), 0);
    assert_eq!(m.damage_score(0, 1), 2 * SHIELD_MAX as u32);
}

#[test]
fn entering_an_enemy_base_is_remembered_for_the_match() {
    let mut m = new_match(1);
    let (cx, cy) = m.base_centers[1];
    m.teleport(0, cx, cy);
    m.step();
    assert!(m.tanks[0].visited_enemy_base);
    m.kill_slot(0);
    m.revive_at_spawn(0);
    assert!(m.tanks[0].visited_enemy_base);
    m.next_round();
    assert!(m.tanks[0].visited_enemy_base);
}

#[test]
fn the_base_visit_starts_inside_the_wall() {
    let (cx, cy) = new_match(1).base_centers[1];
    let mut inside = new_match(1);
    inside.teleport(0, cx + map::BASE_HALF - 1, cy);
    inside.step();
    assert!(inside.tanks[0].visited_enemy_base);

    let mut wall = new_match(1);
    wall.teleport(0, cx + map::BASE_HALF, cy);
    wall.step();
    assert!(!wall.tanks[0].visited_enemy_base);
}

#[test]
fn a_killing_shot_credits_the_shooter_and_round_stats_stay_frozen() {
    let mut m = new_match(1);
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    place(&mut m, 1, x + 14, y, Dir::W);
    m.tanks[1].shield = 1;
    drive(&mut m, 0, BTN_FIRE, 40);
    assert_eq!(m.tanks[0].stats[Stat::Kills], 1);
    assert_eq!(m.tanks[1].stats[Stat::Deaths], 1);
    assert_eq!(m.last_round[0][Stat::Kills], 1);
    assert!(m.won_last_round(0));
    assert_eq!(m.last_round[1][Stat::Deaths], 1);
    assert!(!m.won_last_round(1));

    let frozen = m.last_round.clone();
    for _ in 0..m.tuning.round_end_ticks {
        m.step();
        assert_eq!(
            m.last_round, frozen,
            "the finished round's stats stay frozen"
        );
    }

    m.set_team(1, 0);
    assert!(
        !m.won_last_round(1),
        "a later team switch does not credit the finished round"
    );
}

fn effects(m: &Match) -> Vec<u8> {
    m.song
        .events
        .iter()
        .filter_map(|e| match e {
            crate::sound::SoundEvent::Effect { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

/// A shot is one effect-4 trigger, and the trigger fires only when a bullet
/// is actually produced — not on the cooldown ticks that refuse the shot.
#[test]
fn firing_emits_one_fire_effect_per_shot() {
    let mut m = new_match(1);
    m.set_input(0, BTN_FIRE);
    let mut ticks = Vec::new();
    for t in 0..TICKS_PER_SECOND {
        m.step();
        if effects(&m).contains(&sound::FIRE) {
            ticks.push(t);
        }
    }
    assert_eq!(ticks.len(), 9, "one shot per 2 DOS frames: {ticks:?}");
    assert_eq!(ticks.len(), m.tanks[0].stats[Stat::ShotsFired] as usize);
    assert!(ticks.windows(2).all(|w| w[1] - w[0] >= 2), "{ticks:?}");
}

#[test]
fn a_terrain_impact_emits_effect_zero_and_a_tank_hit_effect_two() {
    fn run(enemy: bool) -> Vec<u8> {
        let mut m = new_match(1);
        let (x, y) = (m.tanks[0].x, m.tanks[0].y);
        clear_rect(&mut m, x - 6, y - 6, x + 40, y + 6, Terrain::Empty);
        place(&mut m, 0, x, y, Dir::E);
        for dy in -6..=6 {
            m.world.set(x + 40, y + dy, Terrain::DirtLight);
        }
        if enemy {
            place(&mut m, 1, x + 12, y, Dir::W);
        }
        m.set_input(0, BTN_FIRE);
        let mut heard = Vec::new();
        for _ in 0..60 {
            m.step();
            heard.extend(effects(&m));
        }
        heard
    }
    assert!(run(false).contains(&sound::IMPACT));
    assert!(run(true).contains(&sound::TANK));
}

#[test]
fn a_single_tank_team_respawns_within_the_round() {
    let mut config = GameConfig::faithful_original(1);
    config.rules.respawns_per_team = 1;
    let mut m = Match::new(config);
    m.kill(0);
    m.step();
    assert_eq!(m.round_end, 0, "a banked respawn keeps the round alive");
    assert!(!m.tanks[0].alive);

    for _ in 0..=m.tuning.respawn_ticks {
        m.step();
    }
    assert!(m.tanks[0].alive, "the tank returns after the delay");
    assert_eq!(m.tanks[0].shield, SHIELD_MAX);
    assert_eq!(
        m.respawns_left,
        vec![0, 1],
        "only the dead tank's team pays"
    );

    m.kill(0);
    m.step();
    assert_eq!(
        m.round_end, m.tuning.round_end_ticks,
        "the pool is empty, so the next death ends the round"
    );
}

#[test]
fn a_retired_tank_stays_dead_and_costs_its_team_nothing() {
    let mut config = GameConfig::faithful_original(1);
    config.rules.respawns_per_team = 3;
    let mut m = Match::new(config.clone());
    m.set_input_direct(0, BTN_RETIRED);
    m.kill(0);
    assert_eq!(m.tanks[0].respawn_timer, 0, "no return is scheduled");
    assert_eq!(m.respawns_left, vec![3, 3], "its team keeps the pool");

    let mut m = Match::new(config);
    m.kill(0);
    assert!(
        m.tanks[0].respawn_timer > 0,
        "a seat still in the match returns"
    );
    m.set_input_direct(0, BTN_RETIRED);
    m.step();
    assert_eq!(
        m.tanks[0].respawn_timer, 0,
        "retiring while waiting cancels the return"
    );
}

fn sprites_overlap(m: &Match, a: usize, b: usize) -> bool {
    let (ta, tb) = (&m.tanks[a], &m.tanks[b]);
    shape(ta.dir).pixels.iter().any(|&(px, py, _)| {
        shape(tb.dir)
            .pixels
            .iter()
            .any(|&(qx, qy, _)| ta.x + px == tb.x + qx && ta.y + py == tb.y + qy)
    })
}

#[test]
fn a_fresh_respawn_is_briefly_invulnerable() {
    let mut config = GameConfig::faithful_original(1);
    config.rules.respawns_per_team = 1;
    let mut m = Match::new(config);
    m.clear_dirt();
    m.kill(0);
    for _ in 0..=m.tuning.respawn_ticks {
        m.step();
    }
    assert!(m.tanks[0].alive, "the tank returns");

    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    place(&mut m, 1, x + 14, y, Dir::W);
    let shield = m.tanks[0].shield;
    let invulnerable = m.tuning.respawn_invulnerable_ticks;
    drive(&mut m, 1, BTN_FIRE, invulnerable / 2);
    assert_eq!(m.tanks[0].shield, shield, "a returning tank ignores fire");

    drive(&mut m, 1, BTN_FIRE, invulnerable);
    assert!(m.tanks[0].shield < shield, "the protection expires");
}

#[test]
fn a_fresh_respawn_shrugs_off_a_mine() {
    let mut config = GameConfig::faithful_original(1);
    config.rules.respawns_per_team = 1;
    config.rules.mines = true;
    let mut m = Match::new(config);
    m.kill(0);
    for _ in 0..=m.tuning.respawn_ticks {
        m.step();
    }
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    let mine = || Mine {
        x,
        y,
        owner: 1,
        owner_slot: 1,
        arm: 0,
    };
    let shield = m.tanks[0].shield;
    m.mines.push(mine());
    m.step();
    assert_eq!(m.tanks[0].shield, shield, "a returning tank ignores mines");

    for _ in 0..m.tuning.respawn_invulnerable_ticks {
        m.step();
    }
    m.mines.push(mine());
    m.step();
    assert!(m.tanks[0].shield < shield, "the protection expires");
}

#[test]
fn a_respawn_never_stacks_on_a_live_tank() {
    let mut config = GameConfig::faithful_original(1);
    config.team_of_tank = vec![0, 0, 1, 1];
    config.rules.respawns_per_team = 1;
    let mut m = Match::new(config);

    let spawn = m.tanks[0].spawn;
    let dir = m.spawn_dirs[0];
    m.kill(0);
    place(&mut m, 1, spawn.0, spawn.1, dir);
    for _ in 0..=m.tuning.respawn_ticks {
        m.step();
    }
    assert!(m.tanks[0].alive, "the respawn still happens");
    assert!(
        !sprites_overlap(&m, 0, 1),
        "the returning tank must not come back inside its teammate"
    );
}

#[test]
fn killing_a_whole_multi_tank_team_leaves_it_down() {
    let mut config = GameConfig::faithful_original(1);
    config.teams = 2;
    config.team_of_tank = vec![0, 0, 1, 1];
    config.rules.respawns_per_team = 2;
    let mut m = Match::new(config);

    m.kill(0);
    m.kill(1);
    m.step();
    assert!(m.tanks[..2].iter().all(|t| !t.alive));
    assert!(
        m.tanks[..2].iter().all(|t| t.respawn_timer == 0),
        "a wiped team drops its pending respawns"
    );
    assert_eq!(
        m.round_wins,
        vec![0, 1],
        "the surviving team takes the round"
    );
    assert_eq!(m.respawns_left[1], 2, "the other team's pool is untouched");
}

#[test]
fn death_awards_round_and_respawns() {
    let mut m = new_match(1);
    m.kill(0);
    for _ in 0..=m.tuning.round_end_ticks {
        m.step();
    }
    assert_eq!(m.round_wins, vec![0, 1]);
    assert_eq!(m.round, 1);
    assert!(m.tanks[0].alive);
    assert_eq!(m.tanks[0].shield, SHIELD_MAX);
    assert_eq!(m.tanks[0].energy, ENERGY_MAX);
}

#[test]
fn a_free_for_all_round_ends_on_the_last_tank_standing() {
    let mut config = GameConfig::faithful_original(1);
    config.teams = 3;
    let mut m = Match::new(config);
    assert_eq!(m.tanks.len(), 3);

    m.kill(0);
    m.step();
    assert_eq!(
        m.round_end, 0,
        "the first death does not end a three-way round"
    );

    m.kill(1);
    m.step();
    assert_eq!(m.round_end, m.tuning.round_end_ticks);
    assert_eq!(m.round_wins, vec![0, 0, 1], "only the survivor scores");
}

fn team_match(seed: u64, teams: u32, per_team: u32) -> Match {
    let mut config = GameConfig::faithful_original(seed);
    config.teams = teams;
    config.team_of_tank = (0..teams)
        .flat_map(|team| std::iter::repeat_n(team as u8, per_team as usize))
        .collect();
    Match::new(config)
}

#[test]
fn a_four_per_team_roster_spawns_apart_and_survives() {
    let mut m = team_match(1, 2, 4);
    assert_eq!(m.tanks.len(), 8);
    let spawns: std::collections::HashSet<(i32, i32)> =
        m.tanks.iter().map(|t| (t.x, t.y)).collect();
    assert_eq!(spawns.len(), 8, "every tank needs its own spawn cell");
    for _ in 0..600 {
        m.step();
    }
    assert!(m.tanks.iter().all(|t| t.alive));
    assert_eq!(m.round_end, 0);
}

#[test]
fn teammates_spawn_apart_and_their_team_scores_once() {
    let mut m = team_match(1, 2, 2);
    assert_eq!(m.tanks.len(), 4);
    assert_eq!(
        m.tanks.iter().map(|t| t.team).collect::<Vec<_>>(),
        vec![0, 0, 1, 1]
    );
    let spawns: std::collections::HashSet<(i32, i32)> =
        m.tanks.iter().map(|t| (t.x, t.y)).collect();
    assert_eq!(spawns.len(), 4, "teammates must not stack");

    m.kill(0);
    m.step();
    assert_eq!(m.round_end, 0, "team 0 still has a live tank");

    m.kill(1);
    m.step();
    assert_eq!(m.round_end, m.tuning.round_end_ticks);
    assert_eq!(m.round_wins, vec![0, 1], "the surviving team scores once");
}

#[test]
fn teams_may_be_different_sizes() {
    let mut config = GameConfig::faithful_original(1);
    config.teams = 2;
    config.team_of_tank = vec![0, 0, 1];
    let mut m = Match::new(config);
    assert_eq!(
        m.tanks.iter().map(|t| t.team).collect::<Vec<_>>(),
        vec![0, 0, 1]
    );
    let spawns: std::collections::HashSet<(i32, i32)> =
        m.tanks.iter().map(|t| (t.x, t.y)).collect();
    assert_eq!(spawns.len(), 3, "teammates must not stack");
    for (i, tank) in m.tanks.iter().enumerate() {
        let base = m.base_centers[tank.team as usize];
        assert!(
            mine::within_radius(base.0, base.1, BASE_RECHARGE_RADIUS, tank.x, tank.y),
            "tank {i} spawned outside its team's base"
        );
    }

    m.kill(2);
    m.step();
    assert_eq!(m.round_wins, vec![1, 0], "the surviving team scores once");
}

fn corridor(mode: FriendlyFire) -> Match {
    let mut config = GameConfig::faithful_original(1);
    config.teams = 2;
    config.team_of_tank = vec![0, 0, 1, 1];
    config.rules.friendly_fire = mode;
    let mut m = Match::new(config);
    let (x, y) = (120, 120);
    clear_rect(&mut m, x - 8, y - 8, x + 40, y + 8, Terrain::Empty);
    place(&mut m, 0, x, y, Dir::E);
    place(&mut m, 1, x + 12, y, Dir::E); // teammate, directly in the line of fire
    place(&mut m, 2, x + 24, y, Dir::W); // enemy behind the teammate
    m
}

fn one_shot(m: &mut Match) {
    drive(m, 0, BTN_FIRE, 1);
    drive(m, 0, 0, 30);
}

#[test]
fn friendly_fire_modes() {
    let mut pass = corridor(FriendlyFire::Pass);
    one_shot(&mut pass);
    assert_eq!(
        pass.tanks[1].shield, SHIELD_MAX,
        "pass: the teammate is untouched"
    );
    assert!(
        pass.tanks[2].shield < SHIELD_MAX,
        "pass: the shot flies over the teammate to the enemy"
    );

    let mut block = corridor(FriendlyFire::Block);
    one_shot(&mut block);
    assert_eq!(
        block.tanks[1].shield, SHIELD_MAX,
        "block: the teammate is untouched"
    );
    assert_eq!(
        block.tanks[2].shield, SHIELD_MAX,
        "block: the shot stops at the teammate"
    );

    let mut on = corridor(FriendlyFire::On);
    one_shot(&mut on);
    assert!(
        on.tanks[1].shield < SHIELD_MAX,
        "on: the teammate takes the shot"
    );
    assert_eq!(
        on.tanks[2].shield, SHIELD_MAX,
        "on: the shot stops at the teammate"
    );
}

#[test]
fn death_explosion_clears_dirt() {
    let mut m = new_match(1);
    m.tanks[0].x = 120;
    m.tanks[0].y = 120;
    let dirt = |m: &Match| m.world.tiles().iter().filter(|t| t.is_dirt()).count();
    let before = dirt(&m);
    m.kill(0);
    for _ in 0..(DEATH_LIVES[0] as u32) * TICKS_PER_SECOND / DOS_FRAMES_PER_SECOND {
        m.step();
    }
    assert!(dirt(&m) < before);
}

/// Fragments advance on the ~18 Hz DOS frame, not the 60 Hz sim tick: a
/// death burst that lives 24 DOS frames is still alive after one second
/// (60 ticks = 18 frames), not expired after 0.4 s.
#[test]
fn fragments_advance_at_the_dos_frame_rate() {
    let mut m = new_match(1);
    let (x0, y0) = (256, 256);
    clear_rect(&mut m, x0 - 60, y0 - 60, x0 + 60, y0 + 60, Terrain::Empty);
    m.tanks[0].x = x0;
    m.tanks[0].y = y0;
    m.kill(0);
    for _ in 0..TICKS_PER_SECOND {
        m.step();
    }
    let ages: Vec<i32> = m
        .particles
        .iter()
        .filter(|p| p.life == DEATH_LIVES[0])
        .map(|p| p.age)
        .collect();
    assert!(!ages.is_empty());
    assert!(
        ages.iter().all(|a| *a == DOS_FRAMES_PER_SECOND as i32),
        "{ages:?}"
    );
}

/// `FUN_1000_0fd5`: each axis is an independent `Random(32) - Random(32)`.
#[test]
fn fragment_velocity_is_a_per_axis_random_32() {
    let mut m = new_match(1);
    m.kill(0);
    assert!(m
        .particles
        .iter()
        .all(|p| (-31..=31).contains(&p.vx) && (-31..=31).contains(&p.vy)));
    let distinct: std::collections::HashSet<i32> = m.particles.iter().map(|p| p.vx).collect();
    assert!(distinct.len() > 20, "only {} velocities", distinct.len());
}

/// A tank hit throws more, longer-lived fragments than a wall impact.
#[test]
fn a_tank_hit_bursts_bigger_than_a_wall_impact() {
    fn lives_after_first_impact(enemy: bool) -> Vec<i32> {
        let mut m = new_match(1);
        let (x, y) = (120, 120);
        clear_rect(&mut m, x - 10, y - 10, x + 40, y + 10, Terrain::Empty);
        place(&mut m, 0, x, y, Dir::E);
        if enemy {
            place(&mut m, 1, x + 12, y, Dir::W);
        } else {
            for dy in -10..=10 {
                m.world.set(x + 30, y + dy, Terrain::DirtLight);
            }
        }
        drive(&mut m, 0, BTN_FIRE, 1);
        m.set_input(0, 0);
        for _ in 0..60 {
            if !m.particles.is_empty() {
                break;
            }
            m.step();
        }
        m.particles.iter().map(|p| p.life).collect()
    }
    let wall = lives_after_first_impact(false);
    let tank = lives_after_first_impact(true);
    assert!(tank.len() > wall.len());
    assert!(tank.iter().min() > wall.iter().max());
}

/// `FUN_1000_1981` steps over every cell within 3 px of the shooter, so a shot
/// that meets dirt there keeps flying and bursts at the first wall past 3 px.
#[test]
fn shots_step_over_terrain_within_three_pixels_of_the_shooter() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    clear_rect(&mut m, x - 8, y - 8, x + 20, y + 8, Terrain::Empty);
    place(&mut m, 0, x, y, Dir::E);
    m.world.set(x + 2, y, Terrain::DirtLight);
    m.world.set(x + 12, y, Terrain::DirtLight);
    m.bullets.push(Bullet::new(0, x + 1, y, Dir::E));
    m.step();
    assert_eq!(
        m.bullets.len(),
        1,
        "dirt next to the shooter stopped the shot"
    );
    for _ in 0..30 {
        if !m.particles.is_empty() {
            break;
        }
        m.step();
    }
    assert!(
        !m.particles.is_empty(),
        "the shot never reached the far wall"
    );
}

#[test]
fn death_explosion_uses_many_directions() {
    let mut m = new_match(1);
    m.kill(0);
    let dirs: std::collections::HashSet<(i32, i32)> =
        m.particles.iter().map(|p| (p.vx, p.vy)).collect();
    assert!(dirs.len() > 60, "only {} distinct directions", dirs.len());
}

/// The per-axis fragment velocity is symmetric, so clearing has no up/left
/// vs down/right preference. A pocket is cleared first so the first wall
/// sits beyond the point-blank guard.
#[test]
fn tunnelling_is_direction_symmetric() {
    fn dug(dir: Dir, seed: u64) -> i32 {
        let mut m = new_match(seed);
        let (x0, y0) = (512, 256);
        clear_rect(
            &mut m,
            x0 - 40,
            y0 - 40,
            x0 + 40,
            y0 + 40,
            Terrain::DirtLight,
        );
        place(&mut m, 0, x0, y0, dir);
        let (dx, dy) = dir.delta();
        for d in 1..=5 {
            for p in -3..=3 {
                m.world
                    .set(x0 + dx * d + dy * p, y0 + dy * d + dx * p, Terrain::Empty);
            }
        }
        let ray: Vec<(i32, i32)> = (6..60).map(|d| (x0 + dx * d, y0 + dy * d)).collect();
        let was_dirt: Vec<bool> = ray
            .iter()
            .map(|&(x, y)| m.world.get(x, y).is_dirt())
            .collect();
        drive(&mut m, 0, BTN_FIRE, 600);
        ray.iter()
            .zip(was_dirt)
            .filter(|(&(x, y), dirt)| *dirt && !m.world.get(x, y).is_dirt())
            .count() as i32
    }
    let total = |dir: Dir| (0..16).map(|s| dug(dir, s)).sum::<i32>();
    let close = |a: i32, b: i32| (a - b).abs() * 10 < a + b;
    let (e, w) = (total(Dir::E), total(Dir::W));
    let (n, s) = (total(Dir::N), total(Dir::S));
    assert!(e > 0 && w > 0, "E={e} W={w}");
    assert!(close(e, w), "E={e} W={w}");
    assert!(close(n, s), "N={n} S={s}");
}

#[test]
fn firing_clears_tunnel_at_target_depth_per_shot() {
    let mut dug = 0i64;
    let mut shots = 0i64;
    for seed in 1..=8u64 {
        let mut m = new_match(seed);
        let (x0, y0) = (512, 256);
        place(&mut m, 0, x0, y0, Dir::E);
        for &(px, py, _) in &shape(Dir::E).pixels {
            m.world.set(x0 + px, y0 + py, Terrain::Empty);
        }
        drive(&mut m, 0, BTN_FIRE, 600);
        let mut d = 0;
        while !m.world.get(x0 + 1 + d, y0).is_dirt() {
            d += 1;
            if d > 200 {
                break;
            }
        }
        dug += (d - 3) as i64;
        shots += m.tanks[0].stats[Stat::ShotsFired] as i64;
    }
    let px_per_shot = dug as f64 / shots as f64;
    assert!(
        (0.4..=1.5).contains(&px_per_shot),
        "{px_per_shot} px/shot (DOS ~0.5-1.5, RE_FINDINGS → Impact fragments)"
    );
}

#[test]
fn firing_speeds_up_digging() {
    fn advance(fire: bool, tunnel: bool) -> i32 {
        let mut m = dirt_band(Dir::E);
        if tunnel {
            clear_rect(&mut m, 512 - 8, 256 - 2, 512 + 200, 256 + 2, Terrain::Empty);
        }
        let buttons = BTN_RIGHT | if fire { BTN_FIRE } else { 0 };
        drive(&mut m, 0, buttons, 120);
        m.tanks[0].x - 512
    }

    let tunnel = advance(false, true);
    let fast = advance(true, false);
    let dig = advance(false, false);
    assert!(
        fast > dig,
        "firing should speed digging up ({fast} vs {dig})"
    );
    assert!(
        fast <= tunnel,
        "fast digging into dirt should not outrun a clear tunnel"
    );
}

/// DOS fast digging into untouched dirt runs at tunnel speed, ~17.5 px/s
/// (`docs/dos/DC_FINDINGS.md` → Movement). The live fragments keep the
/// footprint gate open, so it matches the DOS rate.
#[test]
fn fast_digging_reaches_dos_speed() {
    let mut m = dirt_band(Dir::W);
    let ticks = 600;
    drive(&mut m, 0, crate::input::BTN_LEFT | BTN_FIRE, ticks);
    let fast = (512 - m.tanks[0].x) as f64 * TICKS_PER_SECOND as f64 / ticks as f64;
    assert!(
        (17.6..18.0).contains(&fast),
        "fast digging {fast} px/s (target 17.6..18)"
    );
}

/// Stains off all round must leave no stain data at all: nothing to
/// snapshot or hand to the renderer.
#[test]
fn stains_off_all_round_records_nothing() {
    let mut m = dirt_band(Dir::W);
    drive(&mut m, 0, crate::input::BTN_LEFT | BTN_FIRE, 600);
    assert!(
        m.world.stains().iter().all(|&s| s == u8::MAX),
        "stains off must leave the map clean"
    );
}

/// The stain options only change what is shown: the same firing run leaves
/// the same tunnel whether stains are off, single-coloured, by team or by
/// player.
#[test]
fn stain_modes_do_not_change_the_map() {
    let mut off = dirt_band(Dir::W);
    drive(&mut off, 0, crate::input::BTN_LEFT | BTN_FIRE, 600);
    for mode in [StainMode::Single, StainMode::Team, StainMode::Player] {
        let mut m = dirt_band(Dir::W);
        m.config.rules.stain_mode = mode;
        drive(&mut m, 0, crate::input::BTN_LEFT | BTN_FIRE, 600);
        assert_eq!(
            m.world.tiles(),
            off.world.tiles(),
            "{mode:?} changed the map"
        );
        assert_eq!(
            m.tanks.iter().map(|t| (t.x, t.y)).collect::<Vec<_>>(),
            off.tanks.iter().map(|t| (t.x, t.y)).collect::<Vec<_>>(),
            "{mode:?} changed tank movement"
        );
        assert!(
            m.world.stains().iter().any(|&s| s != u8::MAX),
            "{mode:?} should record stains"
        );
    }
}

fn two_tanks_fire_sideways(mode: StainMode) -> Match {
    let mut m = dirt_band(Dir::W);
    m.config.rules.stain_mode = mode;
    m.tanks[1].team = 0;
    place(&mut m, 1, 700, 256, Dir::E);
    for _ in 0..600 {
        m.set_input(0, crate::input::BTN_LEFT | BTN_FIRE);
        m.set_input(1, BTN_RIGHT | BTN_FIRE);
        m.step();
    }
    m
}

#[test]
fn stains_remember_the_creating_tank_in_every_mode() {
    for mode in [StainMode::Single, StainMode::Team, StainMode::Player] {
        let m = two_tanks_fire_sideways(mode);
        assert!(m.world.stains().contains(&0), "{mode:?} lost tank 0");
        assert!(
            m.world.stains().contains(&1),
            "{mode:?} must keep a teammate's own slot"
        );
    }
}

/// A stain is a tint over the crater, not a replacement for it: the shot
/// must still clear the dirt it hits.
#[test]
fn stains_still_carve_the_shot_crater() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    clear_rect(&mut m, x - 8, y - 8, x + 40, y + 8, Terrain::Empty);
    for dy in -6..=6 {
        m.world.set(x + 20, y + dy, Terrain::DirtLight);
    }
    place(&mut m, 0, x, y, Dir::E);
    m.config.rules.stain_mode = StainMode::Player;
    drive(&mut m, 0, BTN_FIRE, 120);
    assert_ne!(
        m.world.get(x + 20, y),
        Terrain::DirtLight,
        "the shot must clear the wall it hits, not just tint it"
    );
    assert!(m.world.stains().iter().any(|&s| s != u8::MAX));
}

/// DOS moves ~6 px/s digging and ~18 px/s in a clear tunnel. Fast digging
/// into untouched dirt runs at tunnel speed: the live fragments keep the
/// footprint gate open.
#[test]
fn movement_speeds_match_dos() {
    fn px_per_second(tunnel: bool, fire: bool) -> f64 {
        let mut m = dirt_band(Dir::E);
        if tunnel {
            clear_rect(&mut m, 512 - 8, 256 - 3, 512 + 240, 256 + 3, Terrain::Empty);
        }
        let buttons = BTN_RIGHT | if fire { BTN_FIRE } else { 0 };
        let ticks = 600;
        drive(&mut m, 0, buttons, ticks);
        (m.tanks[0].x - 512) as f64 * TICKS_PER_SECOND as f64 / ticks as f64
    }

    let dig = px_per_second(false, false);
    let tunnel = px_per_second(true, false);
    let fast = px_per_second(false, true);
    assert!((5.5..=6.5).contains(&dig), "digging {dig} px/s");
    assert!((17.0..=19.0).contains(&tunnel), "tunnel {tunnel} px/s");
    assert!(fast > dig && fast <= tunnel, "fast digging {fast} px/s");
}

/// The tick rate is a presentation detail: the same scenario reaches the
/// same px/s and drains the same energy/s at 60 and 72 Hz, up to the
/// fixed-point rounding that lands a px/s speed on a whole tick.
#[test]
fn speeds_and_drains_do_not_depend_on_the_tick_rate() {
    fn run(tps: u32) -> (f64, f64) {
        let mut m = dirt_band(Dir::E);
        m.tuning = Tuning::at(tps);
        clear_rect(&mut m, 512 - 8, 256 - 3, 512 + 240, 256 + 3, Terrain::Empty);
        for c in m.base_centers.iter_mut() {
            *c = (-10_000, -10_000);
        }
        m.set_energy(0, ENERGY_MAX);
        let ticks = 10 * tps;
        drive(&mut m, 0, BTN_RIGHT, ticks);
        let seconds = ticks as f64 / tps as f64;
        (
            (m.tanks[0].x - 512) as f64 / seconds,
            (ENERGY_MAX - m.tanks[0].energy) as f64 / seconds,
        )
    }
    let (px60, drain60) = run(60);
    let (px72, drain72) = run(72);
    assert!((px60 - px72).abs() < 0.2, "{px60} vs {px72} px/s");
    assert!(
        (drain60 - drain72).abs() < drain72 * 0.01,
        "{drain60} vs {drain72}/s"
    );
}

/// DOS drains 36.9 of 11400 energy/s idle, 61.2 digging and 74 moving in a
/// tunnel. Digging costs one 2-unit charge on each of its action frames per
/// pixel; the sim charges the same 2 units once per dig/move event.
#[test]
fn energy_drain_matches_dos() {
    fn dos_per_second(mut m: Match, buttons: u8) -> f64 {
        for c in m.base_centers.iter_mut() {
            *c = (-10_000, -10_000);
        }
        m.set_energy(0, ENERGY_MAX);
        drive(&mut m, 0, buttons, 600);
        (ENERGY_MAX - m.tanks[0].energy) as f64 * TICKS_PER_SECOND as f64 / 600.0 * 11400.0
            / ENERGY_MAX as f64
    }
    let mut tunnel = dirt_band(Dir::E);
    clear_rect(
        &mut tunnel,
        512 - 8,
        256 - 3,
        512 + 240,
        256 + 3,
        Terrain::Empty,
    );
    let idle = dos_per_second(new_match(1), 0);
    let dig = dos_per_second(dirt_band(Dir::E), BTN_RIGHT);
    let tunnel = dos_per_second(tunnel, BTN_RIGHT);
    for (got, want) in [(idle, 36.9), (dig, 61.2), (tunnel, 74.0)] {
        assert!(
            (want * 0.9..=want * 1.1).contains(&got),
            "{got:.1}/s vs DOS {want}/s"
        );
    }
}

/// DOS fires one bullet every second DOS frame (2/18 s) while held.
#[test]
fn held_fire_emits_nine_shots_per_second() {
    let mut m = new_match(1);
    drive(&mut m, 0, BTN_FIRE, TICKS_PER_SECOND);
    assert_eq!(m.tanks[0].stats[Stat::ShotsFired], 9);
}

#[test]
fn first_to_three_round_wins_ends_match() {
    let mut m = new_match(1);
    for _ in 0..5 {
        m.kill(0);
        for _ in 0..=m.tuning.round_end_ticks {
            m.step();
        }
    }
    assert!(m.over);
    assert_eq!(m.round_wins[1], 3);
}

#[test]
fn digging_clears_dirt_without_moving() {
    let mut m = new_match(1);
    // Drive the blue tank out of its base opening and into dirt.
    let start = (m.tanks[0].x, m.tanks[0].y);
    drive(&mut m, 0, BTN_RIGHT, 400);
    assert!(m.tanks[0].x > start.0, "tank should have advanced east");
    // Somewhere along the path dirt must have been cleared.
    let cleared = m
        .world
        .tiles()
        .iter()
        .filter(|t| **t == Terrain::Empty)
        .count();
    assert!(cleared > 35 * 35, "tunnel should have been dug");
}

#[test]
fn digging_emits_the_dos_dig_effect() {
    let mut m = dirt_band(Dir::W);
    let mut dug = false;
    for _ in 0..120 {
        m.set_input(0, crate::input::BTN_LEFT);
        m.step();
        dug |= effects(&m).contains(&sound::DIG);
    }
    assert!(dug, "digging must emit the DOS dig effect");
}

/// The dig click sounds once per carved pixel, not every tick: the DOS
/// original clicks at the ~6 px/s dig rate, so a per-tick retrigger is a
/// buzz three times too fast.
#[test]
fn the_dig_click_fires_once_per_carved_pixel() {
    let mut m = dirt_band(Dir::W);
    let mut prev = m.tanks[0].stats[Stat::Tunnel];
    let mut carved = 0;
    let mut clicks = 0;
    for _ in 0..600 {
        m.set_input(0, crate::input::BTN_LEFT);
        m.step();
        let dug = m.tanks[0].stats[Stat::Tunnel] > prev;
        prev = m.tanks[0].stats[Stat::Tunnel];
        let click = effects(&m).contains(&sound::DIG);
        assert!(
            !click || dug,
            "the dig click must not sound without a carve"
        );
        carved += dug as usize;
        clicks += click as usize;
    }
    assert!(carved > 0, "the tank must have dug");
    assert_eq!(clicks, carved, "one dig click per carved pixel");
}

#[test]
fn rock_blocks_movement() {
    let mut m = new_match(1);
    let x = m.tanks[0].x;
    let y = m.tanks[0].y;
    // Wall the tank in on the east side.
    for dy in -5..=5 {
        m.world.set(x + 5, y + dy, Terrain::Rock);
    }
    let before = m.tanks[0].x;
    let mut blocked = false;
    for _ in 0..200 {
        m.set_input(0, BTN_RIGHT);
        m.step();
        blocked |= effects(&m).contains(&sound::BLOCKED);
    }
    assert!(m.tanks[0].x < before + 5);
    assert!(blocked, "a refused move must emit the DOS blocked effect");
}

#[test]
fn rotation_is_blocked_by_solid_terrain() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    place(&mut m, 0, x, y, Dir::E);
    clear_rect(&mut m, x - 4, y - 4, x + 4, y + 4, Terrain::Empty);

    let (bx, by) = (x, y - 3);
    for solid in [Terrain::Rock, Terrain::BaseWall(1)] {
        m.world.set(bx, by, solid);
        drive(&mut m, 0, crate::input::BTN_UP, 10);
        assert_eq!(m.tanks[0].dir, Dir::E, "blocked by {solid:?}");
    }

    m.world.set(bx, by, Terrain::DirtDark);
    drive(&mut m, 0, crate::input::BTN_UP, 10);
    assert_eq!(m.tanks[0].dir, Dir::N);
    assert_eq!(m.world.get(bx, by), Terrain::Empty);
}

#[test]
fn a_blocked_turn_still_buzzes_on_a_dos_frame() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    place(&mut m, 0, x, y, Dir::E);
    clear_rect(&mut m, x - 4, y - 4, x + 4, y + 4, Terrain::Empty);
    m.world.set(x, y - 3, Terrain::Rock);
    let mut buzzed = false;
    for _ in 0..20 {
        m.set_input(0, crate::input::BTN_UP);
        m.step();
        buzzed |= effects(&m).contains(&sound::BLOCKED);
    }
    assert_eq!(m.tanks[0].dir, Dir::E, "the turn is blocked");
    assert!(buzzed, "a refused turn must emit the DOS blocked effect");
}

#[test]
fn blocked_turn_rides_a_move() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    place(&mut m, 0, x, y, Dir::E);
    clear_rect(&mut m, x - 8, y - 8, x + 8, y + 8, Terrain::Empty);
    // The southernmost pixel of the north footprint blocks an in-place turn
    // but not the move, which shifts the footprint north past it.
    let (px, py) = shape(Dir::N)
        .pixels
        .iter()
        .map(|p| (p.0, p.1))
        .max_by_key(|p| p.1)
        .unwrap();
    m.world.set(x + px, y + py, Terrain::Rock);
    drive(&mut m, 0, crate::input::BTN_UP, 20);
    assert_eq!(m.tanks[0].dir, Dir::N);
    assert!(m.tanks[0].y < y, "turn should have ridden the move");
}

#[test]
fn a_turn_ride_spends_the_move_action() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    place(&mut m, 0, x, y, Dir::E);
    clear_rect(&mut m, x - 8, y - 8, x + 8, y + 8, Terrain::Empty);
    let (px, py) = shape(Dir::N)
        .pixels
        .iter()
        .map(|p| (p.0, p.1))
        .max_by_key(|p| p.1)
        .unwrap();
    m.world.set(x + px, y + py, Terrain::Rock);
    for _ in 0..20 {
        let before = m.tanks[0].energy;
        m.set_input(0, BTN_UP);
        m.step();
        if m.tanks[0].y < y {
            assert_eq!(
                before - m.tanks[0].energy,
                m.tuning.energy_drain_idle + ENERGY_DRAIN_ACTION,
                "the ride moved, so it must pay the move action"
            );
            return;
        }
    }
    panic!("the ride never moved");
}

/// The ride gate reads the candidate one step away, not the cell beyond it:
/// dirt only under the second step north must not stop a ride whose first
/// step is clear.
#[test]
fn the_turn_ride_gate_reads_the_candidate() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    place(&mut m, 0, x, y, Dir::E);
    clear_rect(&mut m, x - 10, y - 10, x + 10, y + 10, Terrain::Empty);
    // A rock under the south track blocks the in-place north turn.
    m.world.set(x + 2, y + 3, Terrain::Rock);
    // Dirt sits under the second step's barrel tip, outside the first
    // step's footprint, so it must not block the ride.
    m.world.set(x, y - 5, Terrain::DirtLight);
    drive(&mut m, 0, crate::input::BTN_UP, 20);
    assert_eq!(m.tanks[0].dir, Dir::N);
    assert!(m.tanks[0].y < y, "the ride must move north");
}

#[test]
fn footprint_never_overlaps_solid() {
    for seed in 0..40u64 {
        let mut m = new_match(seed);
        let mut r = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        for step in 0..500 {
            r = r
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            m.set_input(0, (r >> 3) as u8 & 0x1f);
            r = r
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            m.set_input(1, (r >> 3) as u8 & 0x1f);
            m.step();
            for t in &m.tanks {
                if !t.alive {
                    continue;
                }
                for &(px, py, _) in &shape(t.dir).pixels {
                    assert!(
                        !m.world.get(t.x + px, t.y + py).is_solid(),
                        "seed {seed} step {step}: tank overlaps solid"
                    );
                }
            }
        }
    }
}

#[test]
fn a_tap_does_not_ride_a_move() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    place(&mut m, 0, x, y, Dir::E);
    clear_rect(&mut m, x - 8, y - 8, x + 8, y + 8, Terrain::Empty);
    let (px, py) = shape(Dir::N)
        .pixels
        .iter()
        .map(|p| (p.0, p.1))
        .max_by_key(|p| p.1)
        .unwrap();
    m.world.set(x + px, y + py, Terrain::Rock);

    drive(&mut m, 0, 0, 10);
    drive(&mut m, 0, crate::input::BTN_UP, 1);
    drive(&mut m, 0, 0, 10);
    assert_eq!(m.tanks[0].dir, Dir::E, "a tap must not turn when blocked");
    assert_eq!((m.tanks[0].x, m.tanks[0].y), (x, y));
}

#[test]
fn a_tap_turns_in_place() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    place(&mut m, 0, x, y, Dir::E);
    clear_rect(&mut m, x - 8, y - 8, x + 8, y + 8, Terrain::Empty);
    drive(&mut m, 0, 0, 10);
    drive(&mut m, 0, crate::input::BTN_UP, 1);
    drive(&mut m, 0, 0, 10);
    assert_eq!(m.tanks[0].dir, Dir::N);
    assert_eq!((m.tanks[0].x, m.tanks[0].y), (x, y), "a tap must not move");
}

#[test]
fn a_short_tap_only_turns() {
    let mut m = new_match(1);
    let (x, y) = (120, 120);
    place(&mut m, 0, x, y, Dir::E);
    clear_rect(&mut m, x - 8, y - 8, x + 8, y + 8, Terrain::Empty);
    drive(&mut m, 0, 0, 10);
    drive(&mut m, 0, crate::input::BTN_UP, TURN_GRACE_TICKS);
    drive(&mut m, 0, 0, 10);
    assert_eq!(m.tanks[0].dir, Dir::N);
    assert_eq!(
        (m.tanks[0].x, m.tanks[0].y),
        (x, y),
        "a tap within the grace must not move"
    );
}

/// Direct input comes from a bot or a script that sends whole commands, so it
/// gets one 18 Hz bot frame of grace: the tank turns on one turn and steps
/// during the next, once its movement bank is full.
#[test]
fn a_direct_turn_holds_for_one_bot_frame() {
    let mut m = new_match(1);
    let (x0, y0) = (60, 120);
    clear_rect(&mut m, x0 - 8, y0 - 8, x0 + 40, y0 + 8, Terrain::Empty);
    place(&mut m, 0, x0, y0, Dir::E);
    while m.tanks[0].stats[Stat::Distance] == 0 {
        m.set_input_direct(0, BTN_RIGHT);
        m.step();
    }
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    for _ in 0..BOT_TURN_TICKS {
        m.set_input_direct(0, 0);
        m.step();
    }

    m.set_input_direct(0, BTN_UP);
    m.step();
    assert_eq!(m.tanks[0].dir, Dir::N);
    assert_eq!((m.tanks[0].x, m.tanks[0].y), (x, y));
    for i in 1..2 * BOT_TURN_TICKS {
        m.set_input_direct(0, BTN_UP);
        m.step();
        let moved = (m.tanks[0].x, m.tanks[0].y) != (x, y);
        if i < BOT_TURN_TICKS {
            assert!(!moved, "moved inside the bot turn grace");
        } else if moved {
            assert_eq!((m.tanks[0].x, m.tanks[0].y), (x, y - 1));
            return;
        }
    }
    panic!("a direct turn never stepped");
}

#[test]
fn turning_while_moving_is_immediate() {
    let mut m = new_match(1);
    let (x0, y0) = (60, 120);
    clear_rect(&mut m, x0 - 40, y0 - 40, x0 + 120, y0 + 40, Terrain::Empty);
    place(&mut m, 0, x0, y0, Dir::E);
    drive(&mut m, 0, crate::input::BTN_RIGHT, 30);
    assert!(m.tanks[0].x > x0 + 5, "should be driving east");

    let mut facing = None;
    for t in 0..30 {
        let before = m.tanks[0].y;
        m.set_input(0, crate::input::BTN_UP);
        m.step();
        if m.tanks[0].dir == Dir::N {
            let since = *facing.get_or_insert(t);
            assert_eq!(m.tanks[0].turn_grace, 0, "a moving turn added grace");
            if m.tanks[0].y < before {
                assert!(t - since <= 4, "stalled {} ticks after turning", t - since);
                return;
            }
        }
    }
    panic!("never moved north");
}

#[test]
fn a_moving_turn_steps_in_the_same_tick() {
    let mut m = new_match(1);
    let (x0, y0) = (60, 120);
    clear_rect(&mut m, x0 - 40, y0 - 40, x0 + 120, y0 + 40, Terrain::Empty);
    place(&mut m, 0, x0, y0, Dir::E);
    while m.tanks[0].x == x0 {
        m.set_input_direct(0, BTN_RIGHT);
        m.step();
    }
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    for _ in 0..3 {
        m.set_input_direct(0, BTN_RIGHT);
        m.step();
    }
    assert_eq!((m.tanks[0].x, m.tanks[0].y), (x, y));

    m.set_input_direct(0, BTN_UP);
    m.step();
    assert_eq!(m.tanks[0].dir, Dir::N);
    assert_eq!(
        (m.tanks[0].x, m.tanks[0].y),
        (x, y - 1),
        "a turn while moving spent the movement tick"
    );
}

/// Re-aiming while moving must not slow the tank down: a tank that changes
/// facing every tick still advances.
#[test]
fn re_aiming_while_moving_keeps_the_speed() {
    for turns in [1, 4] {
        let mut m = new_match(1);
        let (x0, y0) = (400, 300);
        clear_rect(&mut m, x0 - 140, y0 - 10, x0 + 40, y0 + 10, Terrain::Empty);
        place(&mut m, 0, x0, y0, Dir::E);
        for tick in 0..400 {
            let dir = if (tick / turns) % 2 == 0 {
                Dir::E
            } else {
                Dir::W
            };
            m.set_input_direct(
                0,
                crate::input::Input {
                    dir: Some(dir),
                    fire: false,
                }
                .buttons(),
            );
            m.step();
        }
        assert_eq!(
            m.tanks[0].stats[Stat::Distance],
            100,
            "a turn every {turns} ticks did not hold 18 px/s"
        );
    }
}

#[test]
fn opposing_buttons_cancel() {
    let mut m = new_match(1);
    let start = (m.tanks[0].x, m.tanks[0].y);
    drive(&mut m, 0, BTN_RIGHT | crate::input::BTN_LEFT, 120);
    assert_eq!((m.tanks[0].x, m.tanks[0].y), start);
}

#[test]
fn energy_drains_outside_base() {
    let mut m = new_match(1);
    drive(&mut m, 0, crate::input::BTN_UP, 400);
    assert!(m.tanks[0].energy < ENERGY_MAX);
}

/// A tank below `0xc80` energy flickers its viewport. Covers the whole
/// trigger: the threshold gate, `Random(energy)` against the chance and
/// the burst countdown. Nothing else consumes `static_timer`.
#[test]
fn low_energy_starts_a_static_burst() {
    let mut m = new_match(3);
    m.tanks[0].x = 0;
    m.tanks[0].y = 0;
    m.set_energy(0, STATIC_ENERGY_HEAVY);
    let mut on = 0;
    for _ in 0..600 {
        m.step();
        if m.tanks[0].static_timer > 0 {
            on += 1;
        }
    }
    assert!(on > 0);
}

/// A burst lights the pane for exactly the `Random(5)` frames it was drawn
/// with. The original samples the flag before counting down; decrementing
/// first drops one frame off every burst.
#[test]
fn static_burst_lasts_the_drawn_frames() {
    let mut m = new_match(3);
    m.tanks[0].x = 0;
    m.tanks[0].y = 0;

    // `Random(energy)` with tiny energy always fires, and nothing else draws
    // from the rng before the first frame tick, so this probe is the burst
    // that frame will start.
    let (state, inc) = m.rng.state();
    let mut probe = Pcg32::new(0);
    probe.set_state(state, inc);
    probe.below(1);
    let drawn = probe.below(STATIC_BURST_HEAVY);
    assert!(drawn > 0);

    let mut on = 0;
    for tick in 0..24 {
        // Low energy until the burst starts, then no reset can extend it.
        m.set_energy(0, if tick <= 3 { 10 } else { ENERGY_MAX });
        m.step();
        if tick >= 3 && m.tanks[0].static_timer > 0 {
            on += 1;
        }
    }
    assert_eq!(on, drawn * 4);
}

/// At full energy (sitting in the base) the trigger never fires, so the
/// threshold is not simply "always on".
#[test]
fn full_energy_never_starts_static() {
    let mut m = new_match(3);
    for _ in 0..2000 {
        m.step();
        assert_eq!(m.tanks[0].static_timer, 0);
    }
}

/// DOS recharges only within `distance < 15`, a Chebyshev `±14` square: the
/// wall is at `±17`, so being near it must already drain.
#[test]
fn recharge_zone_matches_dos_radius() {
    fn energy_at(offset: i32) -> i32 {
        let mut m = new_match(1);
        let (cx, cy) = m.base_centers[0];
        m.set_energy(0, ENERGY_MAX / 2);
        m.tanks[0].x = cx + offset;
        m.tanks[0].y = cy;
        m.step();
        m.tanks[0].energy
    }
    let start = ENERGY_MAX / 2;
    assert!(energy_at(0) > start);
    assert!(energy_at(BASE_RECHARGE_RADIUS) > start);
    assert!(energy_at(BASE_RECHARGE_RADIUS + 1) < start);
}

/// A tank starts at its base centre, so it is already camping.
fn homebase_match(seed: u64) -> Match {
    let mut config = GameConfig::faithful_original(seed);
    config.rules.homebase_damage = true;
    Match::new(config)
}

#[test]
fn homebase_damage_is_off_by_default() {
    let mut m = new_match(1);
    drive(&mut m, 0, 0, 2000);
    assert_eq!(m.tanks[0].shield, SHIELD_MAX);
    assert_eq!(m.tanks[0].energy, ENERGY_MAX);
}

#[test]
fn camping_drains_shield_and_energy_to_their_floors() {
    let mut m = homebase_match(1);
    let grace = m.tuning.homebase_grace_ticks;
    drive(&mut m, 0, 0, grace + 8 * TICKS_PER_SECOND);
    assert_eq!(m.tanks[0].shield, HOMEBASE_SHIELD_FLOOR);
    assert_eq!(m.tanks[0].energy, HOMEBASE_ENERGY_FLOOR);
    assert!(m.tanks[0].alive, "the camp burn never kills");
}

/// The 5 s warning blinks while the tank still has grace banked, and is dark
/// before that window.
#[test]
fn camping_warns_before_it_bites() {
    let mut m = homebase_match(1);
    let before = m.tuning.homebase_grace_ticks - m.tuning.homebase_warn_ticks;
    for _ in 0..before - 1 {
        m.step();
        assert_ne!(m.homebase_flag(0), 1, "warning came early");
    }
    let mut lit = false;
    for _ in 0..m.tuning.homebase_blink_ticks {
        m.step();
        lit |= m.homebase_flag(0) == 1;
    }
    assert!(lit, "warning never lit in its window");
}

/// Stepping out and straight back in must not clear the bank; the next tick
/// past the grace still bites.
#[test]
fn a_brief_trip_out_does_not_reset_the_camp_meter() {
    let mut m = homebase_match(1);
    let (cx, cy) = m.base_centers[0];
    let outside = cx + BASE_RECHARGE_RADIUS + 40;
    clear_rect(&mut m, cx, cy, outside + 40, cy + 20, Terrain::Empty);
    let grace = m.tuning.homebase_grace_ticks;
    drive(&mut m, 0, 0, grace - 60);
    place(&mut m, 0, outside, cy, Dir::E);
    drive(&mut m, 0, 0, 30);
    place(&mut m, 0, cx, cy, Dir::E);
    drive(&mut m, 0, 0, 61);
    assert!(m.tanks[0].shield < SHIELD_MAX, "the drain resumed at once");
}

/// The ring between the recharge radius and the wider camp radius is punished
/// both ways: no recharge, and the camp meter still fills.
#[test]
fn the_ring_between_the_radii_gets_both_downside() {
    let mut m = homebase_match(1);
    let (cx, cy) = m.base_centers[0];
    m.set_energy(0, ENERGY_MAX / 2);
    place(&mut m, 0, cx + BASE_RECHARGE_RADIUS + 1, cy, Dir::E);
    m.step();
    assert!(
        m.tanks[0].energy < ENERGY_MAX / 2,
        "the ring must not recharge"
    );
    assert_eq!(m.tanks[0].camp, 1, "but it still counts as camping");
}

/// Ten continuous seconds away clear the bank, so the tank earns a fresh grace.
#[test]
fn ten_seconds_away_resets_the_camp_meter() {
    let mut m = homebase_match(1);
    let (cx, cy) = m.base_centers[0];
    let outside = cx + BASE_RECHARGE_RADIUS + 40;
    clear_rect(&mut m, cx, cy, outside + 40, cy + 20, Terrain::Empty);
    let (grace, reset) = (m.tuning.homebase_grace_ticks, m.tuning.homebase_reset_ticks);
    drive(&mut m, 0, 0, grace);
    assert_eq!(m.tanks[0].camp, m.tuning.homebase_grace_ticks);
    place(&mut m, 0, outside, cy, Dir::E);
    drive(&mut m, 0, 0, reset + 1);
    assert_eq!(m.tanks[0].camp, 0);
    assert_eq!(m.homebase_flag(0), 2, "the clear fires a signal");
}

/// The camp cheat drops a tank straight into the punished state, or wipes the
/// meter, skipping the grace and the away wait.
#[test]
fn the_camp_cheat_fills_or_clears_the_meter() {
    let mut m = homebase_match(1);
    m.set_homebase_camp(0, true);
    assert!(m.homebase_camped(0));
    assert_eq!(m.tanks[0].camp, m.tuning.homebase_grace_ticks);
    drive(&mut m, 0, 0, 4);
    assert!(m.tanks[0].shield < SHIELD_MAX, "a full bank must bite");
    m.set_homebase_camp(0, false);
    assert!(!m.homebase_camped(0));
    assert_eq!(m.tanks[0].camp, 0);
}

#[test]
fn god_mode_ignores_bullet_damage() {
    let mut m = new_match(1);
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    place(&mut m, 1, x + 14, y, Dir::W);
    m.set_god(1, true);
    let before = m.tanks[1].shield;
    drive(&mut m, 0, BTN_FIRE, 40);
    assert_eq!(m.tanks[1].shield, before);
    assert!(m.tanks[1].alive);
}

#[test]
fn god_mode_does_not_drain_energy() {
    let mut m = new_match(1);
    m.set_god(0, true);
    let before = m.tanks[0].energy;
    drive(&mut m, 0, BTN_RIGHT | BTN_FIRE, 60);
    assert_eq!(m.tanks[0].energy, before);
}

#[test]
fn no_clip_walks_through_dirt_without_digging() {
    let mut m = dirt_band(Dir::E);
    let x0 = m.tanks[0].x;
    let dirt = m.world.tiles().iter().filter(|t| t.is_dirt()).count();
    m.set_no_clip(0, NoClip::Ghost);
    drive(&mut m, 0, BTN_RIGHT, 120);
    assert!(m.tanks[0].x > x0 + 20, "the tank walks through the dirt");
    assert_eq!(
        m.world.tiles().iter().filter(|t| t.is_dirt()).count(),
        dirt,
        "and digs none of it"
    );
}

#[test]
fn no_clip_walks_through_solid_rock() {
    let mut m = new_match(1);
    let (x0, y0) = (300, 300);
    clear_rect(&mut m, x0 - 8, y0 - 8, x0 + 80, y0 + 8, Terrain::Empty);
    let wall = x0 + 10;
    m.world.set(wall, y0, Terrain::Rock);
    place(&mut m, 0, x0, y0, Dir::E);
    m.set_no_clip(0, NoClip::Ghost);
    drive(&mut m, 0, BTN_RIGHT, 200);
    assert!(m.tanks[0].x > wall, "the tank crosses the rock");
    assert_eq!(m.world.get(wall, y0), Terrain::Rock, "the rock stays");
}

#[test]
fn unlimited_shots_exceed_the_cap() {
    let mut m = new_match(1);
    let (x0, y0) = (200, 200);
    clear_rect(&mut m, x0 - 20, y0 - 20, x0 + 400, y0 + 20, Terrain::Empty);
    place(&mut m, 0, x0, y0, Dir::E);
    m.set_unlimited_shots(true);
    drive(&mut m, 0, BTN_FIRE, 200);
    assert!(m.shots_in_flight(0) > MAX_SHOTS);
}

#[test]
fn ghost_no_clip_does_not_dig_when_turning() {
    let mut m = dirt_band(Dir::E);
    let (x, y) = (m.tanks[0].x, m.tanks[0].y);
    for &(px, py, _) in &shape(Dir::E).pixels {
        m.world.set(x + px, y + py, Terrain::DirtLight);
    }
    let dirt = m.world.tiles().iter().filter(|t| t.is_dirt()).count();
    m.set_no_clip(0, NoClip::Ghost);
    drive(&mut m, 0, BTN_DOWN, 10);
    assert_eq!(
        m.world.tiles().iter().filter(|t| t.is_dirt()).count(),
        dirt,
        "ghost no-clip dug dirt while turning"
    );
}

#[test]
fn ghost_no_clip_does_not_trigger_mines() {
    let mut m = new_match(1);
    m.edit_rules(|r| r.mines = true);
    let (x, y) = (300, 300);
    place(&mut m, 0, x, y, Dir::E);
    m.mines.push(crate::mine::Mine {
        x,
        y,
        owner: 1,
        owner_slot: 1,
        arm: 0,
    });
    m.set_no_clip(0, NoClip::Ghost);
    m.step();
    assert_eq!(m.tanks[0].stats[Stat::MineTriggers], 0);
    assert_eq!(m.mines.len(), 1);

    m.set_no_clip(0, NoClip::Dig);
    m.step();
    assert_eq!(m.tanks[0].stats[Stat::MineTriggers], 1);
    assert!(m.mines.is_empty());
}

#[test]
fn no_clip_dig_clears_dirt_but_not_rock() {
    let mut m = dirt_band(Dir::E);
    let x0 = m.tanks[0].x;
    let y = m.tanks[0].y;
    let rock = x0 + 20;
    let wall = x0 + 30;
    m.world.set(rock, y, Terrain::Rock);
    m.world.set(wall, y, Terrain::BaseWall(0));
    let dirt = m.world.tiles().iter().filter(|t| t.is_dirt()).count();
    m.set_no_clip(0, NoClip::Dig);
    drive(&mut m, 0, BTN_RIGHT, 200);
    assert!(m.tanks[0].x > wall, "the tank walks through the wall");
    assert!(
        m.world.tiles().iter().filter(|t| t.is_dirt()).count() < dirt,
        "the tank cleared no dirt"
    );
    assert_eq!(m.world.get(rock, y), Terrain::Rock);
    assert_eq!(m.world.get(wall, y), Terrain::BaseWall(0));
    let t = &m.tanks[0];
    assert!(
        shape(t.dir)
            .pixels
            .iter()
            .all(|&(px, py, _)| !m.world.get(t.x + px, t.y + py).is_dirt()),
        "the dirt under the tank stayed"
    );
}

#[test]
fn unlimited_mines_plant_instead_of_shooting() {
    let mut m = new_match(1);
    m.edit_rules(|r| r.mines = true);
    let (x0, y0) = (200, 200);
    clear_rect(&mut m, x0 - 20, y0 - 20, x0 + 20, y0 + 20, Terrain::Empty);
    place(&mut m, 0, x0, y0, Dir::E);
    m.set_unlimited_mines(0, true);
    drive(&mut m, 0, BTN_FIRE, 72);
    assert!(
        m.tanks[0].stats[Stat::MinesPlanted] > 1,
        "unlimited mines planted only one"
    );
    assert!(
        m.tanks[0].stats[Stat::MinesPlanted] < 20,
        "unlimited mines planted one per tick"
    );
    assert_eq!(m.tanks[0].stats[Stat::ShotsFired], 0, "the tank shot too");

    m.set_input(1, BTN_FIRE);
    for _ in 0..24 {
        m.set_input(0, BTN_FIRE);
        m.step();
    }
    assert!(
        m.tanks[1].stats[Stat::ShotsFired] > 0,
        "the other tank stopped shooting"
    );
}

#[test]
fn clear_dirt_removes_all_dirt_and_invalidates_the_terrain() {
    let mut m = new_match(1);
    let revision = m.terrain_revision;
    m.clear_dirt();
    assert!(m.world.tiles().iter().all(|t| !t.is_dirt()));
    assert!(m.terrain_revision > revision, "bots kept a stale terrain");
}

#[test]
fn a_cheat_paint_carves_but_spares_the_base_wall() {
    let mut m = new_match(1);
    let (cx, cy) = m.base_centers[0];
    m.paint_rect(Terrain::Empty, cx - 30, cy - 30, 60, 60);
    assert_eq!(m.world.get(cx, cy), Terrain::Empty);
    assert_eq!(m.world.get(cx - map::BASE_HALF, cy), Terrain::BaseWall(0));
}

#[test]
fn a_cheat_paint_ignores_a_rectangle_off_the_map() {
    let mut m = new_match(1);
    m.paint_rect(Terrain::WaterLake, -10, 200, 5, 5);
    assert!(!m.world.get(0, 200).is_water());
    m.paint_rect(Terrain::WaterLake, -3, 210, 5, 5);
    assert!(m.world.get(0, 210).is_water());
    assert!(m.world.get(1, 210).is_water());
    assert!(!m.world.get(2, 210).is_water());
}

#[test]
fn a_cheat_paint_line_has_the_requested_even_width() {
    let mut m = new_match(1);
    m.paint_rect(Terrain::DirtLight, 190, 90, 60, 20);
    m.paint_line(Terrain::Rock, 200, 100, 240, 100, 4);
    for y in 99..=102 {
        assert_eq!(m.world.get(220, y), Terrain::Rock, "row {y}");
    }
    assert_eq!(m.world.get(220, 98), Terrain::DirtLight);
    assert_eq!(m.world.get(220, 103), Terrain::DirtLight);
}

#[test]
fn a_cheat_paint_line_clips_to_the_map() {
    let mut m = new_match(1);
    m.paint_line(Terrain::WaterLake, -100, 100, 100, 300, 1);
    assert!(m.world.get(0, 200).is_water());
    assert!(m.world.get(50, 250).is_water());
    assert!(!m.world.get(0, 100).is_water());
}

#[test]
fn a_cheat_paint_line_that_misses_the_map_paints_nothing() {
    let mut m = new_match(1);
    m.paint_line(Terrain::WaterLake, -10, 1000, 2000, 400, 1);
    assert!(m.world.tiles().iter().all(|t| !t.is_water()));
}

#[test]
fn a_cheat_paint_line_survives_extreme_endpoints() {
    let mut m = new_match(1);
    m.paint_line(
        Terrain::WaterLake,
        i32::MIN,
        i32::MIN,
        i32::MAX,
        i32::MAX,
        3,
    );
    m.paint_line(Terrain::WaterLake, i32::MAX, 100, i32::MIN, 120, 3);
    assert!(m.world.tiles().iter().any(|t| t.is_water()));
}

#[test]
fn remapping_drops_the_cheat_paint_log() {
    let mut m = new_match(1);
    m.paint_rect(Terrain::WaterLake, 100, 100, 10, 10);
    m.remap(false);
    assert!(m.painted.is_empty());
}

#[test]
fn a_cheat_paint_line_is_diagonal_and_wide() {
    let mut m = new_match(1);
    m.paint_line(Terrain::WaterLake, 100, 100, 140, 140, 5);
    for i in 0..=40 {
        assert!(m.world.get(100 + i, 100 + i).is_water(), "diagonal at {i}");
    }
    assert!(m.world.get(124, 120).is_water());
    assert!(!m.world.get(125, 120).is_water());
}

#[test]
fn a_short_turret_line_paints_past_the_muzzle_without_touching_the_tank() {
    for dir in Dir::ALL {
        for width in [1, 2, 3, 5] {
            for length in 1..=width {
                let mut m = new_match(1);
                clear_rect(&mut m, 30, 30, 150, 150, Terrain::DirtLight);
                place(&mut m, 0, 90, 90, dir);
                m.paint_from_turret(Terrain::Rock, 0, length, width);
                let (mx, my) = shape(dir).muzzle;
                let (dx, dy) = dir.delta();
                assert_eq!(
                    m.world.get(90 + mx + dx, 90 + my + dy),
                    Terrain::Rock,
                    "dir {dir:?} width {width} length {length} misses the first cell"
                );
                for &(px, py, _) in &shape(dir).pixels {
                    assert_ne!(
                        m.world.get(90 + px, 90 + py),
                        Terrain::Rock,
                        "dir {dir:?} width {width} length {length} paints the tank at {px},{py}"
                    );
                }
            }
        }
    }
}

#[test]
fn paint_from_the_turret_runs_along_the_facing() {
    let mut m = new_match(1);
    clear_rect(&mut m, 50, 50, 100, 80, Terrain::DirtLight);
    place(&mut m, 0, 60, 60, Dir::E);
    m.paint_from_turret(Terrain::Empty, 0, 20, 1);
    let (mx, my) = shape(Dir::E).muzzle;
    assert_eq!(m.world.get(60 + mx, 60 + my), Terrain::DirtLight);
    assert_eq!(m.world.get(60 + mx + 1, 60 + my), Terrain::Empty);
    assert_eq!(m.world.get(60 + mx + 20, 60 + my), Terrain::Empty);
}

#[test]
fn a_turret_line_never_paints_the_tank() {
    for dir in Dir::ALL {
        for width in [2, 4, 5] {
            let mut m = new_match(1);
            clear_rect(&mut m, 30, 30, 150, 150, Terrain::DirtLight);
            place(&mut m, 0, 90, 90, dir);
            m.paint_from_turret(Terrain::Rock, 0, 40, width);
            for &(px, py, _) in &shape(dir).pixels {
                assert_ne!(
                    m.world.get(90 + px, 90 + py),
                    Terrain::Rock,
                    "dir {dir:?} width {width} tank cell {px},{py}"
                );
            }
            let (mx, my) = shape(dir).muzzle;
            let (dx, dy) = dir.delta();
            assert_eq!(
                m.world.get(90 + mx + dx * 20, 90 + my + dy * 20),
                Terrain::Rock,
                "dir {dir:?} width {width} misses the line"
            );
        }
    }
}

#[test]
fn win_match_ends_the_match() {
    let mut m = new_match(1);
    m.win_match(1);
    assert!(m.over);
    assert!(m.round_wins[1] >= m.config.rules.rounds_to_win);
}

#[test]
fn the_win_round_cheat_scores_one_round_for_that_team() {
    let mut m = new_match(1);
    m.win_round(9);
    assert_eq!(m.round_wins, vec![0, 0], "an unknown team scores nothing");

    m.win_round(1);
    assert_eq!(m.round_wins, vec![0, 1]);
    assert!(m.round_end > 0, "the round winds down after the cheat");
    assert!(!m.over);
    assert!(!m.won_last_round(0));
    assert!(m.won_last_round(1));

    m.win_round(1);
    assert_eq!(m.round_wins, vec![0, 1], "a round is awarded only once");
}

fn mine_match(seed: u64) -> Match {
    let mut config = GameConfig::faithful_original(seed);
    config.rules.mines = true;
    Match::new(config)
}

/// A cell at least `PLANT_ORIGIN_CLEARANCE` from every base, so a mine may be
/// planted there whatever base it came from.
fn plantable_spot(m: &Match) -> (i32, i32) {
    (0..m.world.w)
        .step_by(4)
        .flat_map(|x| (0..m.world.h).step_by(4).map(move |y| (x, y)))
        .find(|&(x, y)| {
            m.base_centers
                .iter()
                .all(|&(bx, by)| distance(x - bx, y - by) > mine::PLANT_ORIGIN_CLEARANCE)
        })
        .expect("a spot far from every base")
}

#[test]
fn a_pickup_mine_waits_in_each_base_corner() {
    let m = mine_match(1);
    assert_eq!(m.pickups.len(), m.base_centers.len());
    assert!(m.pickups.iter().all(Pickup::present));
    for (&(cx, cy), pickup) in m.base_centers.iter().zip(&m.pickups) {
        assert_eq!((pickup.x, pickup.y), mine::pickup_spot(cx, cy));
    }
}

#[test]
fn mines_off_spawns_nothing() {
    assert!(new_match(1).pickups.is_empty());
}

#[test]
fn driving_over_a_pickup_makes_a_tank_carry_then_it_respawns() {
    let mut m = mine_match(1);
    let (x, y) = (m.pickups[0].x, m.pickups[0].y);
    place(&mut m, 0, x, y, Dir::E);
    m.step();
    assert!(m.tanks[0].has_mine);
    assert!(!m.pickups[0].present(), "the taken mine is gone");

    for _ in 0..(mine::PICKUP_RESPAWN_SECONDS * TICKS_PER_SECOND - 1) {
        m.step();
    }
    assert!(!m.pickups[0].present(), "only after the full wait");
    m.step();
    assert!(m.pickups[0].present());
}

#[test]
fn an_enemy_can_take_the_mine_from_your_base() {
    let mut m = mine_match(1);
    let (x, y) = (m.pickups[0].x, m.pickups[0].y);
    place(&mut m, 1, x, y, Dir::E);
    m.step();
    assert!(m.tanks[1].has_mine);
    assert!(!m.pickups[0].present());
}

#[test]
fn a_carried_mine_blocks_shooting() {
    let mut m = mine_match(1);
    let (x, y) = (m.pickups[0].x, m.pickups[0].y);
    place(&mut m, 0, x, y, Dir::E);
    m.step();
    assert!(m.tanks[0].has_mine);

    drive(&mut m, 0, BTN_FIRE, 10);
    assert_eq!(
        m.tanks[0].stats[Stat::ShotsFired],
        0,
        "a carrying tank cannot shoot"
    );
    assert!(m.bullets.is_empty());
    assert!(m.tanks[0].has_mine, "and cannot plant inside its base");
    assert!(m.mines.is_empty());
}

#[test]
fn a_mine_is_planted_only_away_from_the_base_it_came_from() {
    let mut m = mine_match(1);
    m.tanks[0].has_mine = true;
    m.tanks[0].mine_base = Some(m.base_centers[0]);
    let (cx, cy) = m.base_centers[0];
    place(&mut m, 0, cx + mine::PLANT_ORIGIN_CLEARANCE - 1, cy, Dir::E);
    drive(&mut m, 0, BTN_FIRE, 1);
    assert!(m.mines.is_empty(), "too close to its own base to plant");
    assert!(m.tanks[0].has_mine);

    let (x, y) = plantable_spot(&m);
    place(&mut m, 0, x, y, Dir::E);
    drive(&mut m, 0, BTN_FIRE, 1);
    assert_eq!(m.mines.len(), 1);
    assert_eq!((m.mines[0].x, m.mines[0].y), (x, y));
    assert_eq!(m.tanks[0].stats[Stat::MinesPlanted], 1);
    assert!(!m.tanks[0].has_mine);
}

#[test]
fn a_mine_is_planted_near_another_base_only_outside_its_walls() {
    let mut m = mine_match(1);
    m.tanks[0].has_mine = true;
    m.tanks[0].mine_base = Some(m.base_centers[0]);
    let (bx, by) = m.base_centers[1];
    place(&mut m, 0, bx, by, Dir::E);
    drive(&mut m, 0, BTN_FIRE, 1);
    assert!(m.mines.is_empty(), "inside another base");
    assert!(m.tanks[0].has_mine);

    place(&mut m, 0, bx + mine::PLANT_BASE_CLEARANCE, by, Dir::E);
    drive(&mut m, 0, BTN_FIRE, 1);
    assert!(m.mines.is_empty(), "on another base's wall");

    place(
        &mut m,
        0,
        bx + mine::PLANT_BASE_CLEARANCE - 4,
        by + mine::PLANT_BASE_CLEARANCE - 4,
        Dir::E,
    );
    drive(&mut m, 0, BTN_FIRE, 1);
    assert!(m.mines.is_empty(), "inside another base's corner");

    let (ax, ay) = m.base_centers[0];
    let (dx, dy) = (bx - ax, by - ay);
    let len = distance(dx, dy).max(1);
    let reach = mine::PLANT_ORIGIN_CLEARANCE - 1;
    place(
        &mut m,
        0,
        bx + dx * reach / len,
        by + dy * reach / len,
        Dir::E,
    );
    drive(&mut m, 0, BTN_FIRE, 1);
    assert_eq!(m.mines.len(), 1, "clear of the walls, it may plant");
}

#[test]
fn a_cheat_given_mine_is_planted_anywhere() {
    let mut m = mine_match(1);
    m.give_mine(0, true);
    let (cx, cy) = m.base_centers[0];
    place(&mut m, 0, cx, cy, Dir::E);
    drive(&mut m, 0, BTN_FIRE, 1);
    assert_eq!(m.mines.len(), 1, "inside a base, with no origin to respect");
}

#[test]
fn a_planted_mine_buries_then_arms_and_turns_invisible() {
    let mut m = mine_match(1);
    m.tanks[0].has_mine = true;
    m.tanks[0].mine_base = Some(m.base_centers[0]);
    let (x, y) = plantable_spot(&m);
    place(&mut m, 0, x, y, Dir::E);
    let arm = mine::ARM_SECONDS * TICKS_PER_SECOND;
    drive(&mut m, 0, BTN_FIRE, 1);
    assert_eq!(m.mines[0].visible_size(arm), mine::MINE_SIZE);

    place(&mut m, 0, x + 100, y, Dir::E);
    for _ in 0..arm / 2 {
        m.step();
    }
    let half = m.mines[0].visible_size(arm);
    assert!(
        half < mine::MINE_SIZE && half > 0,
        "it shrinks while burying"
    );

    for _ in 0..arm {
        m.step();
    }
    assert!(m.mines[0].armed());
    assert_eq!(
        m.mines[0].visible_size(arm),
        0,
        "an armed mine is invisible"
    );
}

#[test]
fn a_planted_mine_survives_into_the_next_round() {
    let mut m = mine_match(1);
    m.tanks[0].has_mine = true;
    m.tanks[0].mine_base = Some(m.base_centers[0]);
    let (x, y) = plantable_spot(&m);
    place(&mut m, 0, x, y, Dir::E);
    drive(&mut m, 0, BTN_FIRE, 1);
    assert_eq!(m.mines.len(), 1);

    m.next_round();
    assert_eq!(m.mines.len(), 1, "the planted mine is still in the dirt");
    assert_eq!((m.mines[0].x, m.mines[0].y), (x, y));
}

#[test]
fn an_armed_mine_halves_a_touching_tank_shield() {
    let mut m = mine_match(1);
    m.mines.push(Mine {
        x: 300,
        y: 300,
        owner: 0,
        owner_slot: 0,
        arm: 0,
    });
    place(&mut m, 1, 300, 300, Dir::E);
    m.step();
    assert_eq!(m.tanks[1].shield, SHIELD_MAX - SHIELD_MAX / 2);
    assert!(m.tanks[1].alive);
    assert_eq!(m.tanks[0].stats[Stat::MineHits], 1);
    assert_eq!(m.tanks[1].stats[Stat::MineTriggers], 1);
    assert!(m.mines.is_empty(), "the blast consumes the mine");
    assert!(m.particles.len() >= MINE_FRAGMENTS * MINE_LIVES.len());
}

#[test]
fn a_mine_can_kill_and_credits_the_planter() {
    let mut m = mine_match(1);
    m.mines.push(Mine {
        x: 300,
        y: 300,
        owner: 0,
        owner_slot: 0,
        arm: 0,
    });
    m.tanks[1].shield = SHIELD_MAX / 4;
    place(&mut m, 1, 300, 300, Dir::E);
    m.step();
    assert!(!m.tanks[1].alive);
    assert_eq!(m.tanks[0].stats[Stat::Kills], 1);
    assert_eq!(m.tanks[0].stats[Stat::MineHits], 1);
    assert_eq!(m.tanks[1].stats[Stat::MineTriggers], 1);
}

#[test]
fn a_round_credits_the_mines_planted_hits_and_triggers() {
    let mut m = mine_match(1);
    m.tanks[0].stats[Stat::MinesPlanted] = 4;
    m.tanks[0].stats[Stat::MineHits] = 3;
    m.tanks[0].stats[Stat::MineTriggers] = 2;
    m.kill_slot(1);
    m.step();
    assert_eq!(m.last_round[0][Stat::MinesPlanted], 4);
    assert_eq!(m.last_round[0][Stat::MineHits], 3);
    assert_eq!(m.last_round[0][Stat::MineTriggers], 2);
}

#[test]
fn a_map_option_cheat_rebuilds_the_map() {
    let mut m = new_match(7);
    let dry = m.hash();
    m.edit_rules(|r| r.water = true);
    assert!(m.world.tiles().iter().any(|t| t.is_water()));
    assert_ne!(m.hash(), dry);
}

#[test]
fn water_blocks_a_tank_but_lets_shots_fly_over() {
    let mut m = new_match(1);
    let (x0, y0) = (200, 200);
    clear_rect(&mut m, x0 - 8, y0 - 8, x0 + 40, y0 + 8, Terrain::Empty);
    place(&mut m, 0, x0, y0, Dir::E);
    m.world.set(x0 + 20, y0, Terrain::WaterPuddle);

    let mut crossed = false;
    for _ in 0..30 {
        m.set_input(0, BTN_FIRE);
        m.step();
        crossed |= m.bullets.iter().any(|b| b.x > x0 + 20);
    }
    assert!(crossed, "a shot must fly over water");
    assert_eq!(
        m.world.get(x0 + 20, y0),
        Terrain::WaterPuddle,
        "water is indestructible"
    );

    drive(&mut m, 0, BTN_RIGHT, 60);
    assert!(m.tanks[0].x < x0 + 20, "water must stop the tank");
}

#[test]
fn lava_drains_shield_and_can_kill() {
    let mut m = new_match(1);
    let (x0, y0) = (200, 200);
    clear_rect(&mut m, x0 - 8, y0 - 8, x0 + 8, y0 + 8, Terrain::Empty);
    place(&mut m, 0, x0, y0, Dir::E);
    for &(px, py, _) in &shape(Dir::E).pixels {
        m.world.set(x0 + px, y0 + py, Terrain::LavaPuddle);
    }

    let before = m.tanks[0].shield;
    drive(&mut m, 0, 0, 10);
    assert!(m.tanks[0].shield < before, "lava must drain shield");
    assert_eq!(
        m.world.get(x0, y0),
        Terrain::LavaPuddle,
        "lava is indestructible"
    );

    m.set_shield(0, 1);
    m.step();
    assert!(!m.tanks[0].alive, "a drained shield kills");
}

#[test]
fn fragments_leave_liquids_alone() {
    let mut m = new_match(1);
    let liquids = [
        Terrain::WaterPuddle,
        Terrain::WaterLake,
        Terrain::WaterRiver,
        Terrain::LavaPuddle,
        Terrain::LavaLake,
        Terrain::LavaRiver,
    ];
    for terrain in liquids {
        m.world.set(300, 300, terrain);
        m.stain(0, 300, 300);
        assert_eq!(m.world.get(300, 300), terrain);
    }
}

/// A one-pixel free tunnel along the barrel leaves the turret clear while
/// the hull digs. Holding fire then fast-digs, with or without bullets in
/// the air; without fire the hull keeps digging. Without fire the shot
/// budget cannot matter, so only one such case is needed.
#[test]
fn a_clear_turret_fast_digs_diagonally_with_or_without_bullets() {
    fn speed(dir: Dir, buttons: u8, no_bullets: bool) -> f64 {
        const TICKS: u32 = 300;
        let mut m = new_match(1);
        let (x0, y0) = (256, 256);
        let (dx, dy) = dir.delta();
        clear_rect(
            &mut m,
            x0 - 150,
            y0 - 150,
            x0 + 150,
            y0 + 150,
            Terrain::DirtLight,
        );
        for &(px, py, kind) in &shape(dir).pixels {
            m.world.set(x0 + px, y0 + py, Terrain::Empty);
            if kind == Pixel::Barrel {
                for t in 0..=200 {
                    m.world
                        .set(x0 + px + dx * t, y0 + py + dy * t, Terrain::Empty);
                }
            }
        }
        if no_bullets {
            m.tanks[0].fire_cooldown = u32::MAX;
        }
        place(&mut m, 0, x0, y0, dir);
        drive(&mut m, 0, buttons, TICKS);
        m.tanks[0].stats[Stat::Distance] as f64 * TICKS_PER_SECOND as f64 / TICKS as f64
    }
    use crate::input::{BTN_DOWN, BTN_LEFT, BTN_UP};
    let cases = [
        (Dir::NE, BTN_UP | BTN_RIGHT),
        (Dir::SE, BTN_DOWN | BTN_RIGHT),
        (Dir::SW, BTN_DOWN | BTN_LEFT),
        (Dir::NW, BTN_UP | BTN_LEFT),
    ];
    for (dir, buttons) in cases {
        let dig = speed(dir, buttons, false);
        let fast = speed(dir, buttons | BTN_FIRE, false);
        let fast_empty = speed(dir, buttons | BTN_FIRE, true);
        assert!(
            fast > dig * 1.3,
            "{dir:?}: a clear turret should fast-dig ({fast} vs {dig} px/s)"
        );
        assert!(
            fast_empty > dig * 1.3,
            "{dir:?}: an empty shot budget must not stop fast digging \
                 ({fast_empty} vs {dig} px/s)"
        );
        assert!(
            (fast - fast_empty).abs() < fast * 0.05,
            "{dir:?}: bullets must not change clear-turret speed ({fast} vs {fast_empty})"
        );
    }
}

#[test]
fn a_held_turn_escapes_a_wall_below() {
    for (buttons, dir) in [
        (crate::input::BTN_UP, Dir::N),
        (crate::input::BTN_UP | crate::input::BTN_RIGHT, Dir::NE),
        (crate::input::BTN_UP | crate::input::BTN_LEFT, Dir::NW),
    ] {
        let mut m = new_match(1);
        let (x, y) = (120, 120);
        place(&mut m, 0, x, y, Dir::W);
        clear_rect(&mut m, x - 8, y - 8, x + 8, y + 8, Terrain::Empty);
        clear_rect(&mut m, x - 8, y + 3, x + 8, y + 3, Terrain::Rock);
        let (dx, dy) = dir.delta();
        for &(px, py, _) in &shape(dir).pixels {
            m.world.set(x + dx + px, y + dy + py, Terrain::DirtLight);
        }
        for &(px, py, _) in &shape(Dir::W).pixels {
            m.world.set(x + px, y + py, Terrain::Empty);
        }
        for &(px, py) in &shape(Dir::W).delete {
            m.world.set(x + 1 + px, y + py, Terrain::Empty);
        }

        drive(&mut m, 0, 0, 10);
        drive(&mut m, 0, buttons, 200);

        assert_eq!(m.tanks[0].dir, dir, "the turn must go through");
        assert!(m.tanks[0].y < y, "the tank must dig out");
        assert_eq!(
            m.world.get(x, y + 3),
            Terrain::Rock,
            "the wall must survive"
        );
    }
}

#[test]
fn inserting_a_tank_keeps_bullet_and_mine_owners() {
    let mut m = new_match(1);
    m.clear_entities();
    m.bullets.push(Bullet::new(1, 200, 200, Dir::E));
    m.mines.push(Mine {
        x: 300,
        y: 300,
        owner: 1,
        owner_slot: 1,
        arm: 0,
    });
    m.particles.push(Particle::new(1, 10, 10, 0, 0, 5));
    m.world.set_stain(10, 10, 1);
    m.insert_tank(0, 0, 7);
    assert_eq!(m.tanks.len(), 3);
    assert_eq!(m.bullets[0].owner, 2);
    assert_eq!(m.mines[0].owner_slot, 2);
    assert_eq!(m.particles[0].owner, 2);
    assert_eq!(m.world.stain(10, 10), 2);
    assert_eq!(m.config.team_of_tank, vec![0, 0, 1]);
    assert_eq!(m.config.colors, vec![7, 0, 0]);
}

#[test]
fn a_predicted_copy_syncs_only_the_changed_cells() {
    let mut confirmed = new_match(1);
    let mut copy = confirmed.clone();
    confirmed.track_terrain(true);
    copy.track_terrain(true);
    confirmed.world.set(10, 10, Terrain::Empty);
    copy.world.set(12, 10, Terrain::Empty);
    copy.world.set_stain(12, 10, 3);
    confirmed.tanks[1].x += 5;
    confirmed.fragment_enter(10, 10);

    copy.rebase_predicted_from(&mut confirmed);

    assert_eq!(copy.world.get(10, 10), Terrain::Empty);
    assert_eq!(copy.world.get(12, 10), confirmed.world.get(12, 10));
    assert_eq!(copy.world.stain(12, 10), confirmed.world.stain(12, 10));
    assert_eq!(copy.tanks[1].x, confirmed.tanks[1].x);
    assert_eq!(
        copy.fragment_count[(10 * confirmed.world.w + 10) as usize],
        1
    );
}

fn rebased_copy_matches_a_clone_after(edit: impl Fn(&mut Match)) {
    let mut confirmed = new_match(1);
    confirmed.track_terrain(true);
    let mut copy = confirmed.clone();
    copy.track_terrain(true);
    for _ in 0..5 {
        copy.set_input(0, BTN_FIRE | BTN_RIGHT);
        copy.step();
    }
    edit(&mut confirmed);
    for _ in 0..3 {
        confirmed.step();
    }
    let mut twin = confirmed.clone();
    copy.rebase_predicted_from(&mut confirmed);
    for m in [&mut copy, &mut twin] {
        m.set_input(0, BTN_FIRE | BTN_LEFT);
        m.step();
    }
    assert_eq!(copy.hash(), twin.hash());
}

#[test]
fn a_rebased_copy_steps_like_a_clone() {
    rebased_copy_matches_a_clone_after(|_| {});
}

#[test]
fn a_rebased_copy_steps_like_a_clone_after_a_paint() {
    rebased_copy_matches_a_clone_after(|m| m.paint_rect(Terrain::Rock, 100, 100, 20, 20));
}

#[test]
fn a_rebased_copy_steps_like_a_clone_after_fragments_change() {
    rebased_copy_matches_a_clone_after(|m| {
        m.particles
            .push(crate::projectile::Particle::new(1, 100, 100, 32, 0, 100));
        m.rebuild_fragments();
    });
}

#[test]
fn inserting_and_removing_a_tank_keeps_the_rewind_slots_aligned() {
    let mut m = new_match(1);
    m.set_lag(0, 3);
    m.set_lag(1, 5);
    m.step();
    m.insert_tank(1, 0, 7);
    m.set_lag(2, 7);
    assert_eq!(m.lag_ticks(0), 3);
    assert_eq!(m.lag_ticks(1), 0);
    assert_eq!(m.lag_ticks(2), 7);
    assert_eq!(m.history.len(), 3);
    m.remove_tank(1);
    assert_eq!(m.lag_ticks(1), 7);
    assert_eq!(m.history.len(), 2);
}

#[test]
fn inserting_a_tank_avoids_the_teammate_in_its_base() {
    let mut m = new_match(1);
    m.insert_tank(0, m.tanks[0].team, 7);
    assert!(
        !sprites_overlap(&m, 0, 1),
        "the new tank must not spawn inside its teammate"
    );
}

#[test]
fn tanks_that_do_not_overlap_still_block_each_other() {
    let mut m = new_match(1);
    clear_rect(&mut m, 60, 80, 180, 160, Terrain::Empty);
    place(&mut m, 0, 100, 120, Dir::E);
    place(&mut m, 1, 130, 120, Dir::W);
    for _ in 0..200 {
        m.set_input(0, BTN_RIGHT);
        m.step();
        assert!(
            !sprites_overlap(&m, 0, 1),
            "a moving tank must never pass through a tank it did not overlap"
        );
    }

    place(&mut m, 0, 120, 120, Dir::E);
    place(&mut m, 1, 120, 125, Dir::E);
    assert!(
        !m.can_face(0, Dir::N),
        "a turn into another tank's sprite must be refused"
    );
}

#[test]
fn overlapping_tanks_can_drive_apart() {
    let mut m = new_match(1);
    clear_rect(&mut m, 60, 80, 180, 160, Terrain::Empty);
    place(&mut m, 0, 120, 120, Dir::E);
    place(&mut m, 1, 122, 120, Dir::E);
    assert!(sprites_overlap(&m, 0, 1));
    drive(&mut m, 0, BTN_LEFT, 80);
    assert!(
        !sprites_overlap(&m, 0, 1),
        "an overlapping pair must be able to separate"
    );
}

#[test]
fn removing_a_tank_drops_its_own_bullets_and_mines() {
    let mut m = new_match(1);
    m.clear_entities();
    m.bullets.push(Bullet::new(1, 200, 200, Dir::E));
    m.bullets.push(Bullet::new(0, 100, 100, Dir::E));
    m.mines.push(Mine {
        x: 300,
        y: 300,
        owner: 1,
        owner_slot: 1,
        arm: 0,
    });
    m.particles.push(Particle::new(1, 10, 10, 0, 0, 5));
    m.world.set_stain(10, 10, 0);
    m.world.set_stain(12, 10, 1);
    m.remove_tank(1);
    assert_eq!(m.tanks.len(), 1);
    assert_eq!(m.bullets.len(), 1);
    assert_eq!(m.bullets[0].owner, 0);
    assert!(m.particles.is_empty());
    assert_eq!(m.world.stain(10, 10), 0);
    assert_eq!(m.world.stain(12, 10), u8::MAX);
    assert!(m.mines.is_empty());
}

#[test]
fn live_rule_options_keep_the_world_and_map_options_rebuild_it() {
    let mut m = new_match(1);
    let revision = m.terrain_revision;
    let mut next = m.config().rules.clone();
    next.darkness = Darkness::Terrain;
    next.friendly_fire = FriendlyFire::On;
    next.rounds_to_win = 1;
    assert!(!m.apply_rules(&next));
    assert_eq!(m.terrain_revision, revision);
    assert_eq!(m.config().rules.darkness, Darkness::Terrain);
    assert_eq!(m.config().rules.friendly_fire, FriendlyFire::On);
    assert_eq!(m.config().rules.rounds_to_win, 1);
    next.water = true;
    assert!(m.apply_rules(&next));
    assert!(m.terrain_revision > revision);
}

#[test]
fn a_new_respawn_count_starts_next_round() {
    let mut m = new_match(1);
    m.config.rules.respawns_per_team = 2;
    assert_eq!(m.respawns_left, vec![0, 0]);
    m.next_round();
    assert_eq!(m.respawns_left, vec![2, 2]);
}

#[test]
fn a_moved_tank_respawns_in_its_new_base() {
    let mut config = GameConfig::faithful_original(1);
    config.teams = 2;
    config.team_of_tank = vec![0, 0, 1, 1];
    config.rules.respawns_per_team = 1;
    let mut m = Match::new(config);
    m.mines.push(Mine {
        x: 10,
        y: 10,
        owner: 0,
        owner_slot: 0,
        arm: 0,
    });
    m.set_team(0, 1);
    assert_eq!(m.mines[0].owner, 1);
    let (bx, by) = m.base_centers[1];
    m.kill(0);
    for _ in 0..=m.tuning.respawn_ticks {
        m.step();
    }
    let tank = &m.tanks[0];
    assert!(tank.alive, "the respawn did not happen");
    assert!(
        (tank.x - bx).abs().max((tank.y - by).abs()) <= BASE_RECHARGE_RADIUS + 2,
        "tank respawned at ({}, {}), not near base 1 ({bx}, {by})",
        tank.x,
        tank.y
    );
}
