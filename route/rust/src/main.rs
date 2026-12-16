use std::env;
use std::fs;
use std::time::Instant;

use tunneler_route::{parse_dump, Dump, Planner};

/// Chebyshev distance between two cells.
fn cheb(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

/// Dirt cells covered by the dig shapes along a route, deduplicated and in path order.
fn dirt_along(
    path: &[(i32, i32)],
    dump: &Dump,
    w: usize,
    h: usize,
    tiles: &[u8],
) -> Vec<(i32, i32)> {
    let mut seen = std::collections::HashSet::new();
    let mut cells = Vec::new();
    for pair in path.windows(2) {
        let (ax, ay) = pair[0];
        let (bx, by) = pair[1];
        let Some(d) = tunneler_route::dir_index(bx - ax, by - ay) else {
            continue;
        };
        for &(px, py) in &dump.shapes[d] {
            let x = bx + px;
            let y = by + py;
            if x >= 0
                && y >= 0
                && (x as usize) < w
                && (y as usize) < h
                && matches!(tiles[y as usize * w + x as usize], 1 | 2)
                && seen.insert((x, y))
            {
                cells.push((x, y));
            }
        }
    }
    cells
}

/// Drives a route in window-sized steps and returns window times, walked cost, decision count and whether the goal was reached.
fn steer(
    planner: &mut Planner,
    start: (i32, i32),
    goal: (i32, i32),
    price: u64,
) -> (Vec<f64>, u64, u64, usize, bool) {
    let Some(route) = planner.route(start, goal, price) else {
        return (Vec::new(), 0, 0, 0, false);
    };
    let path = route.path;
    let mut current = start;
    let mut index = 0usize;
    let mut walk = vec![start];
    let mut decisions = 0usize;
    let mut times = Vec::new();
    let mut reached = false;
    while current != goal {
        if decisions >= 4096 {
            break;
        }
        let t0 = Instant::now();
        let Some(window) = planner.window(current, price, &path[index..], 96) else {
            break;
        };
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        decisions += 1;
        let mut spent = 0u64;
        let mut moved = false;
        for &cell in &window.path[1..] {
            let Some(d) = tunneler_route::dir_index(cell.0 - current.0, cell.1 - current.1) else {
                break;
            };
            let i = (cell.1 as usize + tunneler_route::PAD)
                * (planner.width() + 2 * tunneler_route::PAD)
                + cell.0 as usize
                + tunneler_route::PAD;
            let (t, _) = planner.edge(d, i, price);
            spent += t;
            walk.push(cell);
            current = cell;
            moved = true;
            if current == goal || spent >= 8 {
                break;
            }
        }
        if !moved {
            break;
        }
        let mut best_i = index;
        let mut best_d = cheb(path[index], current);
        for (i, &cell) in path.iter().enumerate().skip(index) {
            let d = cheb(cell, current);
            if d < best_d {
                best_d = d;
                best_i = i;
            }
        }
        index = best_i;
    }
    if current == goal {
        reached = true;
    }
    let (turns, energy) = planner.path_cost(&walk, price);
    (times, turns, energy, decisions, reached)
}

/// Benchmarks route, window and update timing for one map and price.
fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: route-bench <map> <price> [--dig-in FILE] [--dig-out FILE] [--no-window] [--reps N] [--max-prices N]");
        std::process::exit(2);
    }
    let map_path = &args[1];
    let price: u64 = args[2].parse().expect("price");
    let mut dig_in: Option<String> = None;
    let mut dig_out: Option<String> = None;
    let mut do_window = true;
    let mut reps = 5usize;
    let mut max_prices = tunneler_route::DEFAULT_MAX_PRICES;
    let mut i = 3;
    while i < args.len() {
        match args[i].as_str() {
            "--dig-in" => {
                dig_in = Some(args[i + 1].clone());
                i += 2;
            }
            "--dig-out" => {
                dig_out = Some(args[i + 1].clone());
                i += 2;
            }
            "--no-window" => {
                do_window = false;
                i += 1;
            }
            "--reps" => {
                reps = args[i + 1].parse().expect("reps");
                i += 2;
            }
            "--max-prices" => {
                max_prices = args[i + 1].parse().expect("max-prices");
                i += 2;
            }
            other => panic!("unknown argument {other}"),
        }
    }

    let t0 = Instant::now();
    let bytes = fs::read(map_path).expect("read map");
    let dump = parse_dump(&bytes).expect("parse dump");
    let mut planner = Planner::new(dump.clone());
    planner.set_max_prices(max_prices);
    let build_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "info w={} h={} start={},{} goal={},{} build_ms={:.3} portals={}",
        dump.w,
        dump.h,
        dump.start.0,
        dump.start.1,
        dump.goal.0,
        dump.goal.1,
        build_ms,
        planner.portal_count()
    );

    let t0 = Instant::now();
    let route = planner.route(dump.start, dump.goal, price);
    let cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let Some(route) = route else {
        println!("price={price} route=none");
        std::process::exit(0);
    };
    let mut warm = Vec::new();
    for _ in 0..reps {
        let t0 = Instant::now();
        planner.route(dump.start, dump.goal, price);
        warm.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    warm.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "route price={} turns={} energy={} cells={} portals={} expanded={} cold_ms={:.3} warm_ms={:.3}",
        price,
        route.turns,
        route.energy,
        route.path.len(),
        route.portals,
        route.expanded,
        cold_ms,
        warm[reps / 2]
    );

    if do_window {
        let (times, walk_turns, walk_energy, decisions, reached) =
            steer(&mut planner, dump.start, dump.goal, price);
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        let max = times.iter().cloned().fold(0.0f64, f64::max);
        println!(
            "window price={} mean_ms={:.3} max_ms={:.3} decisions={} walk_turns={} walk_energy={} reached={}",
            price, mean, max, decisions, walk_turns, walk_energy, reached as u8
        );
    }

    let chosen = if let Some(path) = &dig_in {
        fs::read_to_string(path)
            .expect("read dig")
            .split_whitespace()
            .collect::<Vec<_>>()
            .chunks(2)
            .map(|pair| (pair[0].parse().unwrap(), pair[1].parse().unwrap()))
            .collect::<Vec<(i32, i32)>>()
    } else {
        let mut cells = dirt_along(&route.path, &dump, dump.w, dump.h, planner.tiles());
        cells.truncate(300);
        cells
    };
    if let Some(path) = &dig_out {
        let text: Vec<String> = chosen.iter().map(|c| format!("{} {}", c.0, c.1)).collect();
        fs::write(path, text.join("\n")).expect("write dig");
    }
    if !chosen.is_empty() {
        let before = (route.turns, route.energy);
        let t0 = Instant::now();
        planner
            .update_terrain_dig(&chosen)
            .expect("update_terrain_dig");
        let update_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let after = planner.route(dump.start, dump.goal, price);
        let Some(after) = after else {
            println!(
                "update price={price} cells={} update_ms={:.3} after=none",
                chosen.len(),
                update_ms
            );
            return;
        };
        let fresh = Planner::new(Dump {
            w: dump.w,
            h: dump.h,
            start: dump.start,
            goal: dump.goal,
            tiles: planner.tiles().to_vec(),
            shapes: dump.shapes.clone(),
        });
        let mut fresh = fresh;
        let fresh_route = fresh
            .route(dump.start, dump.goal, price)
            .expect("fresh route");
        println!(
            "update price={} cells={} update_ms={:.3} update_us_per_cell={:.2} old_turns={} old_energy={} turns={} energy={} fresh_turns={} fresh_energy={} consistent={}",
            price,
            chosen.len(),
            update_ms,
            update_ms * 1000.0 / chosen.len() as f64,
            before.0,
            before.1,
            after.turns,
            after.energy,
            fresh_route.turns,
            fresh_route.energy,
            ((after.turns, after.energy) == (fresh_route.turns, fresh_route.energy)) as u8
        );
    }
}
