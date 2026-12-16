use std::fs;
use std::path::{Path, PathBuf};

use tunneler_route::{parse_dump, Dump, Planner};

#[derive(Default)]
struct RouteCase {
    price: u64,
    turns: u64,
    energy: u64,
    windows: Vec<WindowCase>,
}

struct WindowCase {
    at: (i32, i32),
    radius: i32,
    turns: u64,
    energy: u64,
}

struct StoneCase {
    price: u64,
    at: (i32, i32),
    turns: u64,
    energy: u64,
}

#[derive(Default)]
struct Fixture {
    map: String,
    start: (i32, i32),
    goal: (i32, i32),
    routes: Vec<RouteCase>,
    dirt: Vec<(i32, i32)>,
    dirt_price: u64,
    dirt_update: Option<(usize, u64, u64)>,
    stone_on: Option<StoneCase>,
    stone_off: Option<StoneCase>,
}

fn parse(text: &str) -> Fixture {
    let mut fixture = Fixture::default();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let Some((head, rest)) = parts.split_first() else {
            continue;
        };
        let number = |at: usize| rest[at].parse::<u64>().unwrap();
        let coord = |at: usize| (rest[at].parse().unwrap(), rest[at + 1].parse().unwrap());
        match *head {
            "map" => fixture.map = rest[0].to_string(),
            "start" => fixture.start = coord(0),
            "goal" => fixture.goal = coord(0),
            "price" => fixture.routes.push(RouteCase {
                price: number(0),
                ..RouteCase::default()
            }),
            "turns" => fixture.routes.last_mut().unwrap().turns = number(0),
            "energy" => fixture.routes.last_mut().unwrap().energy = number(0),
            "window" => fixture.routes.last_mut().unwrap().windows.push(WindowCase {
                at: coord(0),
                radius: rest[2].parse().unwrap(),
                turns: number(3),
                energy: number(4),
            }),
            "dirt" => {
                fixture.dirt.push(coord(0));
                fixture.dirt_price = fixture.routes.last().unwrap().price;
            }
            "dirt_update" => {
                fixture.dirt_update = Some((rest[0].parse().unwrap(), number(2), number(3)));
            }
            "stone_on_route" => {
                fixture.stone_on = Some(StoneCase {
                    price: fixture.routes.last().unwrap().price,
                    at: coord(0),
                    turns: number(3),
                    energy: number(4),
                });
            }
            "stone_off_route" => {
                fixture.stone_off = Some(StoneCase {
                    price: fixture.routes.last().unwrap().price,
                    at: coord(0),
                    turns: number(3),
                    energy: number(4),
                });
            }
            other => panic!("unknown golden line {other:?}"),
        }
    }
    fixture
}

fn dump_with(dump: &Dump, cells: &[(i32, i32)], code: u8) -> Dump {
    let mut tiles = dump.tiles.clone();
    for &(x, y) in cells {
        tiles[y as usize * dump.w + x as usize] = code;
    }
    Dump {
        tiles,
        ..dump.clone()
    }
}

fn route_cost(
    planner: &mut Planner,
    start: (i32, i32),
    goal: (i32, i32),
    price: u64,
) -> (u64, u64) {
    let route = planner
        .route(start, goal, price)
        .unwrap_or_else(|| panic!("no route at price {price}"));
    (route.turns, route.energy)
}

fn check(path: &Path) {
    let text = fs::read_to_string(path).unwrap();
    let fixture = parse(&text);
    let map_path = path.with_file_name(&fixture.map);
    let bytes = fs::read(&map_path).unwrap();
    let dump = parse_dump(&bytes).unwrap();
    let name = &fixture.map;

    for case in &fixture.routes {
        let mut planner = Planner::from_bytes(&bytes).unwrap();
        let route = planner
            .route(fixture.start, fixture.goal, case.price)
            .unwrap_or_else(|| panic!("{name} price {}: no route", case.price));
        assert_eq!(
            (route.turns, route.energy),
            (case.turns, case.energy),
            "{name} price {}: route",
            case.price
        );
        assert_eq!(
            planner.path_cost(&route.path, case.price),
            (route.turns, route.energy),
            "{name} price {}: route path cost",
            case.price
        );
        for window in &case.windows {
            let window_route = planner
                .window(window.at, case.price, &route.path, window.radius)
                .unwrap_or_else(|| panic!("{name}: no window at {:?}", window.at));
            assert_eq!(
                (window_route.turns, window_route.energy),
                (window.turns, window.energy),
                "{name} price {}: window {:?}",
                case.price,
                window.at
            );
            assert_eq!(
                planner.path_cost(&window_route.path, case.price),
                (window_route.turns, window_route.energy),
                "{name} price {}: window path cost {:?}",
                case.price,
                window.at
            );
        }
    }

    if let Some((count, turns, energy)) = fixture.dirt_update {
        assert_eq!(count, fixture.dirt.len(), "{name}: dirt cell count");
        let mut planner = Planner::from_bytes(&bytes).unwrap();
        route_cost(
            &mut planner,
            fixture.start,
            fixture.goal,
            fixture.dirt_price,
        );
        planner.update_terrain_dig(&fixture.dirt).unwrap();
        assert_eq!(
            route_cost(
                &mut planner,
                fixture.start,
                fixture.goal,
                fixture.dirt_price
            ),
            (turns, energy),
            "{name}: incremental dirt"
        );
        let mut fresh = Planner::new(dump_with(&dump, &fixture.dirt, 0));
        assert_eq!(
            route_cost(&mut fresh, fixture.start, fixture.goal, fixture.dirt_price),
            (turns, energy),
            "{name}: fresh dirt"
        );
    }

    if let Some(case) = &fixture.stone_on {
        let mut planner = Planner::from_bytes(&bytes).unwrap();
        let before = planner
            .route(fixture.start, fixture.goal, case.price)
            .unwrap_or_else(|| panic!("{name}: no route before the stone"));
        planner.update_terrain_stone(&[case.at]).unwrap();
        assert!(
            !planner.route_valid(&before.path),
            "{name}: stone on the route left it valid"
        );
        assert_eq!(
            route_cost(&mut planner, fixture.start, fixture.goal, case.price),
            (case.turns, case.energy),
            "{name}: stone on the route"
        );
        let mut fresh = Planner::new(dump_with(&dump, &[case.at], 3));
        assert_eq!(
            route_cost(&mut fresh, fixture.start, fixture.goal, case.price),
            (case.turns, case.energy),
            "{name}: fresh stone on the route"
        );
    }

    if let Some(case) = &fixture.stone_off {
        let mut planner = Planner::from_bytes(&bytes).unwrap();
        let before = planner
            .route(fixture.start, fixture.goal, case.price)
            .unwrap_or_else(|| panic!("{name}: no route before the stone"));
        planner.update_terrain_stone(&[case.at]).unwrap();
        assert!(
            planner.route_valid(&before.path),
            "{name}: stone off the route invalidated it"
        );
        assert_eq!(
            route_cost(&mut planner, fixture.start, fixture.goal, case.price),
            (case.turns, case.energy),
            "{name}: stone off the route"
        );
    }
}

#[test]
fn golden_fixtures() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures");
    let mut goldens: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "golden"))
        .collect();
    goldens.sort();
    assert!(!goldens.is_empty(), "no golden files in {}", dir.display());
    for golden in goldens {
        check(&golden);
    }
}
