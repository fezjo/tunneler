use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use tunneler_agent::record::{Filtered, Recorder, Tap};
use tunneler_proto::pb;
use tunneler_room::is_periodic_snapshot;

use crate::room::{Outcome, Room};

const MAX_FILES: usize = 100_000;

/// Writes every round the room plays to `match-<unix ms>-<room>.tun`, one file
/// per match, one block per round.
pub struct MatchRecorder {
    dir: PathBuf,
    code: String,
    serial: u32,
    file: Option<PathBuf>,
    round: Option<Recorder>,
    writer: Option<mpsc::Sender<(PathBuf, Recorder)>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl MatchRecorder {
    pub fn new(dir: PathBuf, code: String) -> Self {
        let (writer, rounds) = mpsc::channel();
        let name = code.clone();
        MatchRecorder {
            dir,
            code,
            writer: Some(writer),
            thread: Some(thread::spawn(move || write_rounds(name, rounds))),
            serial: 0,
            file: None,
            round: None,
        }
    }

    pub fn observe(&mut self, room: &Room, outcome: &Outcome) {
        let Some(sim) = room.sim() else {
            self.finish();
            return;
        };
        if room.match_serial() != self.serial {
            self.finish();
            self.serial = room.match_serial();
            self.file = None;
        }
        let mut inputs = outcome.0.iter().filter_map(|(_, msg)| match &msg.kind {
            Some(pb::server_message::Kind::Inputs(inputs)) => Some(&inputs.buttons),
            _ => None,
        });
        let (first, second) = (inputs.next(), inputs.next());
        let edited = outcome.0.iter().any(|(_, msg)| {
            matches!(&msg.kind, Some(pb::server_message::Kind::MapEdit(_)))
                || matches!(&msg.kind, Some(pb::server_message::Kind::Snapshot(_)))
                    && !is_periodic_snapshot(msg)
        });
        if edited || second.is_some() {
            self.finish();
        }
        if let (Some(round), Some(buttons)) = (self.round.as_mut(), first) {
            if buttons.len() == round.tanks() {
                round.push(buttons);
            } else {
                self.finish();
            }
        }
        if let Some(round) = self.round.as_mut() {
            if round.kills.len() != sim.kill_events.len() {
                round.kills = sim.kill_events.clone();
            }
        }
        if self.round.is_some() && (sim.round_end > 0 || sim.over) {
            self.finish();
        } else if self.round.is_none() && sim.round_end == 0 && !sim.over {
            let mut round = Recorder::new(&room.slot_names());
            round.start(sim);
            round.filtered = Some(Filtered {
                round: sim.round,
                direct: sim.config.bot_mask(),
            });
            self.round = Some(round);
        }
    }

    fn finish(&mut self) {
        let Some(round) = self.round.take().filter(|round| !round.is_empty()) else {
            return;
        };
        let path = self.file.get_or_insert_with(|| {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_millis());
            self.dir.join(format!("match-{now}-{}.tun", self.code))
        });
        if let Some(writer) = &self.writer {
            let _ = writer.send((path.clone(), round));
        }
    }
}

impl Drop for MatchRecorder {
    fn drop(&mut self) {
        self.finish();
        self.writer = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn write_rounds(code: String, rounds: mpsc::Receiver<(PathBuf, Recorder)>) {
    for (path, round) in rounds {
        if !path.exists() {
            if let Some(dir) = path.parent() {
                let _ = fs::create_dir_all(dir);
                prune(dir);
            }
        }
        if let Err(error) = round.append(&path) {
            tracing::warn!(room = %code, "recording: {error}");
        }
    }
}

fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<_> = entries
        .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
        .filter(|name| name.starts_with("match-") && name.ends_with(".tun"))
        .collect();
    names.sort();
    let excess = (names.len() + 1).saturating_sub(MAX_FILES);
    for name in names.iter().take(excess) {
        let _ = fs::remove_file(dir.join(name));
    }
}

#[cfg(test)]
mod tests {
    use prost::Message;
    use tunneler_core::config::GameConfig;
    use tunneler_core::input::{BTN_DOWN, BTN_LEFT, BTN_UP};
    use tunneler_core::sim::Match;
    use tunneler_core::state::restore_state;

    use super::*;

    const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn blocks(dir: &PathBuf) -> Vec<String> {
        let files: Vec<_> = fs::read_dir(dir).unwrap().collect();
        assert_eq!(files.len(), 1, "one file per match");
        let text = fs::read_to_string(files[0].as_ref().unwrap().path()).unwrap();
        text.split("\n.\n")
            .filter(|b| !b.is_empty())
            .map(String::from)
            .collect()
    }

    fn line<'a>(block: &'a str, key: &str) -> &'a str {
        let prefix = format!("{key} ");
        block.lines().find_map(|l| l.strip_prefix(&prefix)).unwrap()
    }

    fn unbase64(text: &str) -> Vec<u8> {
        let digit = |c: u8| B64.iter().position(|&b| b == c).unwrap() as u32;
        text.trim_end_matches('=')
            .as_bytes()
            .chunks(4)
            .flat_map(|chunk| {
                let n = chunk.iter().fold(0, |n, &c| n << 6 | digit(c)) << (6 * (4 - chunk.len()));
                (0..chunk.len() - 1).map(move |i| (n >> (16 - 8 * i)) as u8)
            })
            .collect()
    }

    fn replay(block: &str) -> u64 {
        let config = pb::Config::decode(unbase64(line(block, "CONFIG")).as_slice()).unwrap();
        let mut sim = Match::new(config.to_core().unwrap());
        restore_state(&mut sim, &unbase64(line(block, "STATE"))).unwrap();
        let direct: u32 = block
            .lines()
            .find_map(|l| l.strip_prefix("DIRECT "))
            .map_or(0, |mask| mask.parse().unwrap());
        let tanks: usize = line(block, "TANKS").parse().unwrap();
        for tick in unbase64(line(block, "INPUTS")).chunks(tanks) {
            for (slot, &buttons) in tick.iter().enumerate() {
                if direct >> slot & 1 == 1 {
                    sim.set_input_direct(slot, buttons);
                } else {
                    sim.set_input(slot, buttons);
                }
            }
            sim.step();
        }
        sim.hash()
    }

    #[test]
    fn a_match_is_recorded_round_by_round() {
        let dir = std::env::temp_dir().join(format!("tunneler-rec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut recorder = MatchRecorder::new(dir.clone(), "TEST".into());
        let mut room = Room::new("TEST".into(), GameConfig::default_match(1))
            .with_ai(Some(tunneler_goodboy::brain));
        let (host, _) = room.join_as(None, 1).unwrap();
        room.set_bots(host, 1);
        let started = room.start_match(host);
        recorder.observe(&room, &started);

        let mut step = |room: &mut Room| {
            let out = room.tick();
            recorder.observe(room, &out);
            out.0
                .iter()
                .any(|(_, msg)| matches!(msg.kind, Some(pb::server_message::Kind::Inputs(_))))
        };
        for _ in 0..30 {
            step(&mut room);
        }
        let win = pb::Cheat {
            op: pb::CheatOp::TeamWinRound as i32,
            ..Default::default()
        };
        room.cheat(host, &win);
        while room.sim().unwrap().round == 0 || room.sim().unwrap().round_end > 0 {
            step(&mut room);
        }
        let mut played = 0;
        while played < 20 {
            played += usize::from(step(&mut room));
        }
        let hash = room.sim().unwrap().hash();
        let stopped = room.stop_match(host);
        recorder.observe(&room, &stopped);

        drop(recorder);
        let blocks = blocks(&dir);
        assert_eq!(blocks.len(), 2);
        assert_eq!(line(&blocks[0], "ROUND"), "0");
        assert_eq!(line(&blocks[0], "START"), "0");
        assert_eq!(line(&blocks[0], "DIRECT"), "2");
        assert_eq!(line(&blocks[1], "ROUND"), "1");
        assert_eq!(line(&blocks[1], "TICKS"), "20");
        assert_ne!(line(&blocks[1], "START"), "0");
        assert_eq!(
            replay(&blocks[1]),
            hash,
            "the recorded round replays exactly"
        );
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_outside_bot_round_replays_exactly() {
        let dir = std::env::temp_dir().join(format!("tunneler-rec-ext-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut recorder = MatchRecorder::new(dir.clone(), "TEST".into());
        let mut room = Room::new("TEST".into(), GameConfig::default_match(1));
        let (host, _) = room.join_as(None, 1).unwrap();
        room.set_seats(host, 0, &["bot".to_string()]);
        let started = room.start_match(host);
        recorder.observe(&room, &started);
        let win = pb::Cheat {
            op: pb::CheatOp::TeamWinRound as i32,
            ..Default::default()
        };
        room.cheat(host, &win);
        while room.sim().unwrap().round == 0 || room.sim().unwrap().round_end > 0 {
            let out = room.tick();
            recorder.observe(&room, &out);
        }
        let (nw, sw) = (BTN_UP | BTN_LEFT, BTN_DOWN | BTN_LEFT);
        let mut played = 0;
        while played < 40 {
            room.set_external_input(0, if played / 4 % 2 == 0 { nw } else { sw });
            let out = room.tick();
            recorder.observe(&room, &out);
            played += out
                .0
                .iter()
                .filter(|(_, msg)| matches!(msg.kind, Some(pb::server_message::Kind::Inputs(_))))
                .count();
        }
        let hash = room.sim().unwrap().hash();
        let stopped = room.stop_match(host);
        recorder.observe(&room, &stopped);

        drop(recorder);
        let blocks = blocks(&dir);
        assert_eq!(replay(&blocks[1]), hash);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_cheat_that_changes_the_sim_starts_a_new_block() {
        let dir = std::env::temp_dir().join(format!("tunneler-rec-cheat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut recorder = MatchRecorder::new(dir.clone(), "TEST".into());
        let mut room = Room::new("TEST".into(), GameConfig::default_match(1))
            .with_ai(Some(tunneler_goodboy::brain));
        let (host, _) = room.join_as(None, 1).unwrap();
        room.set_bots(host, 1);
        let started = room.start_match(host);
        recorder.observe(&room, &started);
        for _ in 0..10 {
            let out = room.tick();
            recorder.observe(&room, &out);
        }
        let jump = pb::Cheat {
            op: pb::CheatOp::SimStepTicks as i32,
            value: 5,
            ..Default::default()
        };
        let out = room.cheat(host, &jump);
        recorder.observe(&room, &out);
        for _ in 0..10 {
            let out = room.tick();
            recorder.observe(&room, &out);
        }
        let hash = room.sim().unwrap().hash();
        let stopped = room.stop_match(host);
        recorder.observe(&room, &stopped);

        drop(recorder);
        let blocks = blocks(&dir);
        assert_eq!(replay(blocks.last().unwrap()), hash);
        fs::remove_dir_all(dir).ok();
    }
}
