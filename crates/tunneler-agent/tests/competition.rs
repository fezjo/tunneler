use std::io;
use std::process::Command;

use prost::Message as _;
use tunneler_agent::{play, play_recorded, Options, Recorder, Transport};
use tunneler_core::config::GameConfig;
use tunneler_core::shape::Dir;
use tunneler_core::sim::Match;
use tunneler_core::world::Terrain;

struct Scripted {
    replies: Vec<&'static str>,
    sent: Vec<String>,
}

impl Scripted {
    fn new(replies: Vec<&'static str>) -> Scripted {
        Scripted {
            sent: vec![String::new(); replies.len()],
            replies,
        }
    }
}

impl Transport for Scripted {
    fn send(&mut self, player: usize, block: &str) -> io::Result<bool> {
        self.sent[player].push_str(block);
        Ok(true)
    }

    fn read(&mut self, player: usize, _m: &Match) -> io::Result<Option<String>> {
        Ok(Some(self.replies[player].to_string()))
    }
}

fn two_tanks(teams: u32, team_of_tank: Vec<u8>) -> Match {
    let mut config = GameConfig::faithful_original(1);
    config.teams = teams;
    config.team_of_tank = team_of_tank;
    let mut m = Match::new(config);
    m.paint_rect(Terrain::Empty, 480, 230, 80, 60);
    m.teleport(0, 510, 260);
    m.teleport(1, 540, 260);
    m
}

#[test]
fn a_move_applies_on_the_turn_it_is_sent() {
    let mut m = two_tanks(2, vec![0, 1]);
    m.tanks[0].dir = Dir::E;
    let start = m.tanks[0].x;
    let names = ["alpha".to_string(), "beta".to_string()];
    play(
        &mut m,
        &names,
        &Options {
            ticks_per_turn: 4,
            max_turns: 1,
            early_stop: false,
            cap_draw: false,
        },
        &mut Scripted::new(vec!["ACTION e 0", "ACTION w 0"]),
    )
    .unwrap();
    assert_eq!(m.tanks[0].x, start + 1);
    assert_eq!(m.tanks[0].dir, Dir::E);
}

#[test]
fn a_turn_block_uses_the_protocol_order() {
    let mut m = two_tanks(2, vec![0, 1]);
    let names = ["alpha".to_string(), "beta".to_string()];
    let mut transport = Scripted::new(vec!["ACTION e 0", "ACTION w 0"]);
    let opts = Options {
        ticks_per_turn: 4,
        max_turns: 2,
        early_stop: false,
        cap_draw: false,
    };
    play(&mut m, &names, &opts, &mut transport).unwrap();
    let sent = &transport.sent[0];
    assert!(sent.contains("INIT 1\nSIZE "));
    assert!(sent.contains("BASE 0 0 0\n"));
    assert_eq!(sent.matches("VIEW ").count(), 1, "VIEW is init-only");
    assert_eq!(sent.matches("ROUND ").count(), 1, "ROUND is per round");
    assert_eq!(sent.matches("WINS ").count(), 1, "WINS is per round");
    assert!(sent.matches("PLAYER ").count() >= 2);
    assert!(!sent.contains("TICK"));
    assert!(!sent.contains("HOME"));
    let turn = sent.find("TURN 1\n").unwrap();
    let round = sent.find("ROUND 0\n").unwrap();
    let wins = sent.find("WINS 0 0\n").unwrap();
    let respawns = sent.find("RESPAWNS ").unwrap();
    let player = sent.find("PLAYER 0 0 A ").unwrap();
    let terrain = sent.find("TERRAIN ").unwrap();
    assert!(turn < round && round < wins && wins < respawns);
    assert!(respawns < player && player < terrain);
}

#[test]
fn warnings_are_sent_before_the_next_turn() {
    let mut m = two_tanks(2, vec![0, 1]);
    let names = ["alpha".to_string(), "beta".to_string()];
    let mut transport = Scripted::new(vec!["WAT", "WAT"]);
    let opts = Options {
        ticks_per_turn: 4,
        max_turns: 2,
        early_stop: false,
        cap_draw: false,
    };
    play(&mut m, &names, &opts, &mut transport).unwrap();
    assert!(
        transport.sent[0].contains("WARN unknown tag WAT\nTURN 2\n"),
        "{}",
        transport.sent[0]
    );
}

#[test]
fn a_message_reaches_the_team_on_the_next_turn() {
    let mut m = two_tanks(1, vec![0, 0]);
    let names = ["alpha".to_string(), "beta".to_string()];
    let mut transport = Scripted::new(vec!["SAY 1 attack 3 4", "ACTION e 0"]);
    play(
        &mut m,
        &names,
        &Options {
            ticks_per_turn: 4,
            max_turns: 2,
            early_stop: false,
            cap_draw: false,
        },
        &mut transport,
    )
    .unwrap();
    assert!(
        !transport.sent[0].contains("MSG"),
        "the sender echoes itself"
    );
    assert!(
        transport.sent[1].contains("MSG 1 attack 3 4"),
        "{}",
        transport.sent[1]
    );
}

fn starter() -> Option<String> {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let route = format!("{root}/route/python");
    let built = std::path::Path::new(&route)
        .join("tunneler_route.so")
        .exists();
    built.then(|| format!("PYTHONPATH={route} python3 {root}/proboj/bots/pynimal.py"))
}

#[test]
fn two_starter_bots_play_a_short_match() {
    let Some(bot) = starter() else { return };
    let output = Command::new(env!("CARGO_BIN_EXE_tunneler-proboj"))
        .args([
            "--spawn",
            "--player",
            &format!("alpha={bot}"),
            "--player",
            &format!("beta={bot}"),
            "--seed",
            "3",
            "--turns",
            "20",
        ])
        .output()
        .expect("failed to run the server");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = stdout.lines().collect();
    let stderr = String::from_utf8_lossy(&output.stderr);
    for name in ["alpha", "beta"] {
        assert!(
            !stderr.contains(&format!("bot {name} ")),
            "{name} dropped: {stderr}"
        );
    }
    assert_eq!(lines.len(), 2, "{stdout}");
    assert!(lines[0].starts_with("alpha "), "{stdout}");
    assert!(lines[1].starts_with("beta "), "{stdout}");
}

#[test]
fn a_starter_bot_leaves_its_base() {
    let Some(bot) = starter() else { return };
    let players = vec![
        ("alpha".to_string(), bot.clone()),
        ("beta".to_string(), bot.clone()),
    ];
    let names: Vec<String> = players.iter().map(|(name, _)| name.clone()).collect();
    let mut config = GameConfig::default_match(3);
    config.teams = 2;
    config.team_of_tank = vec![0, 1];
    let mut m = Match::new(config);
    let mut transport =
        tunneler_agent::spawn::Spawn::new(&players, std::time::Duration::from_secs(1)).unwrap();
    play(
        &mut m,
        &names,
        &Options {
            ticks_per_turn: 4,
            max_turns: 300,
            early_stop: false,
            cap_draw: false,
        },
        &mut transport,
    )
    .unwrap();
    assert!(
        (m.tanks[0].x - m.base_centers[0].0).abs() > tunneler_core::map::BASE_HALF
            || (m.tanks[0].y - m.base_centers[0].1).abs() > tunneler_core::map::BASE_HALF,
        "the starter never left its base"
    );
    assert!(
        (m.tanks[1].x - m.base_centers[1].0).abs() > tunneler_core::map::BASE_HALF
            || (m.tanks[1].y - m.base_centers[1].1).abs() > tunneler_core::map::BASE_HALF,
        "the starter never left its base"
    );
}

#[test]
fn an_outside_seat_gets_one_turn_and_leaves_its_base() {
    let Some(bot) = starter() else { return };
    let mut config = GameConfig::default_match(3);
    config.teams = 2;
    config.team_of_tank = vec![0, 1];
    let mut m = Match::new(config);
    let seats = vec![(1, "alpha".to_string(), bot.clone())];
    let mut external =
        tunneler_agent::external::External::new(&m, &seats, 4, std::time::Duration::from_secs(1))
            .unwrap();

    let mut saw_timing = false;
    for _ in 0..300 {
        let turn = external.turn(&m).unwrap();
        saw_timing |= turn
            .overlays
            .iter()
            .any(|(_, overlay)| overlay.text.iter().any(|line| line.starts_with("dec max8")));
        for (slot, buttons) in turn.inputs {
            m.set_input_direct(slot, buttons);
        }
        for _ in 0..4 {
            m.step();
        }
    }
    assert!(saw_timing, "the outside seat got no server timing line");
    let (bx, by) = m.base_centers[1];
    assert!(
        (m.tanks[1].x - bx).abs() > tunneler_core::map::BASE_HALF
            || (m.tanks[1].y - by).abs() > tunneler_core::map::BASE_HALF,
        "the outside seat never left its base"
    );
}

fn field<'a>(block: &'a str, key: &str) -> &'a str {
    block
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(' '))
        .unwrap_or_default()
}

fn unbase64(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = acc << 6 | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

#[test]
fn a_recording_replays_to_the_same_match() {
    let mut m = two_tanks(2, vec![0, 1]);
    let names = ["alpha".to_string(), "beta".to_string()];
    let opts = Options {
        ticks_per_turn: 4,
        max_turns: 5,
        early_stop: false,
        cap_draw: false,
    };
    let mut record = Recorder::new(&names);
    play_recorded(
        &mut m,
        &names,
        &opts,
        &mut Scripted::new(vec!["ACTION e 0", "ACTION w 0"]),
        &mut record,
    )
    .unwrap();
    let expected = m.hash();

    let block = record.block();
    let tanks: usize = field(&block, "TANKS").parse().unwrap();
    let start: u64 = field(&block, "START").parse().unwrap();
    let ticks: usize = field(&block, "TICKS").parse().unwrap();
    let config = tunneler_proto::config_from_bytes(&unbase64(field(&block, "CONFIG"))).unwrap();
    let state = unbase64(field(&block, "STATE"));
    let inputs = unbase64(field(&block, "INPUTS"));
    assert_eq!(start, 0, "the recording must start at the first tick");
    assert_eq!(
        ticks as u64, m.tick,
        "the recording must cover the whole match"
    );

    let mut replay = Match::new(config);
    tunneler_core::state::restore_state(&mut replay, &state).unwrap();
    for tick in 0..ticks {
        for slot in 0..tanks {
            replay.set_input_direct(slot, inputs[tick * tanks + slot]);
        }
        replay.step();
    }

    assert_eq!(replay.tick, start + ticks as u64);
    assert_eq!(replay.hash(), expected);
}

struct Counting {
    turns: i32,
}

impl Transport for Counting {
    fn send(&mut self, _player: usize, _block: &str) -> io::Result<bool> {
        Ok(true)
    }

    fn begin_turn(&mut self) {
        self.turns += 1;
    }

    fn read(&mut self, player: usize, _m: &Match) -> io::Result<Option<String>> {
        Ok(Some(match player {
            0 => format!("ACTION e 0\nDBG_TARGET {} 0", self.turns),
            _ => "ACTION w 0".to_string(),
        }))
    }
}

#[test]
fn a_recording_keeps_only_the_plans_that_change() {
    let mut m = two_tanks(2, vec![0, 1]);
    let names = ["alpha".to_string(), "beta".to_string()];
    let opts = Options {
        ticks_per_turn: 4,
        max_turns: 5,
        early_stop: false,
        cap_draw: false,
    };
    let mut record = Recorder::new(&names);
    play_recorded(
        &mut m,
        &names,
        &opts,
        &mut Counting { turns: 0 },
        &mut record,
    )
    .unwrap();

    let block = record.block();
    let log = tunneler_proto::pb::BotPlanLog::decode(unbase64(field(&block, "PLANS")).as_slice())
        .unwrap();
    assert_eq!(log.turns.len(), 5);
    assert_eq!(log.turns[0].bots.len(), 1);
    for (index, turn) in log.turns.iter().enumerate().skip(1) {
        assert_eq!(turn.tick, 4 * index as u64);
        assert_eq!(turn.bots.len(), 1);
        assert_eq!(turn.bots[0].slot, 0);
    }
    let base = m.base_centers[0];
    assert_eq!(log.turns[2].bots[0].target_x, Some(base.0 + 3));
}

#[test]
fn bots_without_debug_output_leave_no_plans_line() {
    let mut m = two_tanks(2, vec![0, 1]);
    let names = ["alpha".to_string(), "beta".to_string()];
    let opts = Options {
        ticks_per_turn: 4,
        max_turns: 5,
        early_stop: false,
        cap_draw: false,
    };
    let mut record = Recorder::new(&names);
    play_recorded(
        &mut m,
        &names,
        &opts,
        &mut Scripted::new(vec!["ACTION e 0", "ACTION w 0"]),
        &mut record,
    )
    .unwrap();
    assert!(!record.block().contains("PLANS"));
}

#[test]
fn a_recording_keeps_the_messages_bots_sent() {
    let mut m = two_tanks(1, vec![0, 0]);
    let names = ["alpha".to_string(), "beta".to_string()];
    let opts = Options {
        ticks_per_turn: 4,
        max_turns: 2,
        early_stop: false,
        cap_draw: false,
    };
    let mut record = Recorder::new(&names);
    play_recorded(
        &mut m,
        &names,
        &opts,
        &mut Scripted::new(vec!["SAY 1 hello\nSAY 7 nobody", "SAY all hi"]),
        &mut record,
    )
    .unwrap();

    let block = record.block();
    let log =
        tunneler_proto::pb::BotSayLog::decode(unbase64(field(&block, "SAYS")).as_slice()).unwrap();
    let says: Vec<_> = log
        .says
        .iter()
        .map(|say| (say.tick, say.from, say.to, say.text.as_str()))
        .collect();
    assert_eq!(
        says,
        [
            (0, 0, Some(1), "hello"),
            (0, 1, None, "hi"),
            (4, 0, Some(1), "hello"),
            (4, 1, None, "hi"),
        ]
    );
}

#[test]
fn a_recording_lists_the_kills_of_the_match() {
    let mut m = two_tanks(2, vec![0, 1]);
    m.tanks[0].dir = Dir::E;
    m.tanks[1].shield = 1;
    let names = ["alpha".to_string(), "beta".to_string()];
    let opts = Options {
        ticks_per_turn: 4,
        max_turns: 30,
        early_stop: false,
        cap_draw: false,
    };
    let mut record = Recorder::new(&names);
    play_recorded(
        &mut m,
        &names,
        &opts,
        &mut Scripted::new(vec!["ACTION e 1", "ACTION none 0"]),
        &mut record,
    )
    .unwrap();

    let event = m.kill_events[0];
    let expected = format!("1 {} {} {} 0", event.tick, event.killer, event.victim);
    assert_eq!(field(&record.block(), "KILLS"), expected);
}

struct Dropping {
    turns: i32,
}

impl Transport for Dropping {
    fn send(&mut self, _player: usize, _block: &str) -> io::Result<bool> {
        Ok(true)
    }

    fn begin_turn(&mut self) {
        self.turns += 1;
    }

    fn read(&mut self, player: usize, _m: &Match) -> io::Result<Option<String>> {
        if player == 1 && self.turns > 2 {
            return Ok(None);
        }
        Ok(Some("ACTION none 0".to_string()))
    }
}

#[test]
fn a_seat_that_drops_is_recorded_as_retired_from_then_on() {
    let mut m = two_tanks(2, vec![0, 1]);
    let names = ["alpha".to_string(), "beta".to_string()];
    let opts = Options {
        ticks_per_turn: 4,
        max_turns: 6,
        early_stop: false,
        cap_draw: false,
    };
    let mut record = Recorder::new(&names);
    play_recorded(
        &mut m,
        &names,
        &opts,
        &mut Dropping { turns: 0 },
        &mut record,
    )
    .unwrap();

    let inputs = unbase64(field(&record.block(), "INPUTS"));
    let beta = |tick: usize| inputs[tick * 2 + 1];
    assert_eq!(
        beta(0) & 0x80,
        0,
        "a seat that is still there is not retired"
    );
    assert_eq!(beta(7) & 0x80, 0, "turn two is its last");
    assert_ne!(beta(8) & 0x80, 0, "from the turn it is gone it is");
    assert_ne!(beta(23) & 0x80, 0, "and stays so");
    assert_eq!(inputs[0] & 0x80, 0, "the other seat is untouched");
}
