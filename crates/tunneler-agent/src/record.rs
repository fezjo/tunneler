use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

use crate::host::Said;
use tunneler_core::bot::BotOverlay;
use tunneler_core::sim::{KillEvent, Match};
use tunneler_core::state::encode_state;
use tunneler_proto::encode;
use tunneler_proto::pb;

pub trait Tap {
    fn start(&mut self, _m: &Match) {}
    fn tick(&mut self, _m: &Match) {}
    fn turn(&mut self, _m: &Match, _overlays: &[&BotOverlay], _said: &[Said]) {}
}

impl Tap for () {}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub struct Recorder {
    config: Vec<u8>,
    state: Vec<u8>,
    start: u64,
    tanks: usize,
    names: Vec<String>,
    ticks: Vec<u8>,
    plans: Vec<pb::BotDebug>,
    last_plans: Vec<pb::BotPlan>,
    says: Vec<pb::BotSay>,
    pub setup: Option<String>,
    pub filtered: Option<Filtered>,
    pub kills: Vec<KillEvent>,
    seen_kills: usize,
}

pub struct Filtered {
    pub round: u32,
    pub direct: u32,
}

impl Recorder {
    pub fn new(names: &[String]) -> Recorder {
        Recorder {
            config: Vec::new(),
            state: Vec::new(),
            start: 0,
            tanks: names.len(),
            names: names.to_vec(),
            ticks: Vec::new(),
            plans: Vec::new(),
            last_plans: Vec::new(),
            says: Vec::new(),
            setup: None,
            filtered: None,
            kills: Vec::new(),
            seen_kills: 0,
        }
    }

    pub fn tanks(&self) -> usize {
        self.tanks
    }

    pub fn is_empty(&self) -> bool {
        self.ticks.is_empty()
    }

    pub fn push(&mut self, buttons: &[u32]) {
        self.ticks.extend(buttons.iter().map(|&b| b as u8));
    }

    pub fn block(&self) -> String {
        let ticks = self.ticks.len() / self.tanks.max(1);
        let mut head = String::from("OBSERVE 1\n");
        if let Some(filtered) = &self.filtered {
            head.push_str("INPUT_MODE filter\n");
            if filtered.direct != 0 {
                head.push_str(&format!("DIRECT {}\n", filtered.direct));
            }
            head.push_str(&format!("ROUND {}\n", filtered.round));
        }
        let names: String = std::iter::once(format!("NAMES {}\n", self.names.len()))
            .chain(self.names.iter().map(|name| format!("NAME {name}\n")))
            .collect();
        let kills = if self.kills.is_empty() {
            String::new()
        } else {
            let marks: Vec<String> = self
                .kills
                .iter()
                .map(|k| format!("{} {} {} {}", k.tick, k.killer, k.victim, u8::from(k.mine)))
                .collect();
            format!("KILLS {} {}\n", self.kills.len(), marks.join(" "))
        };
        let plans = if self.plans.is_empty() {
            String::new()
        } else {
            let log = pb::BotPlanLog {
                turns: self.plans.clone(),
            };
            format!("PLANS {}\n", base64(&encode(&log)))
        };
        let says = if self.says.is_empty() {
            String::new()
        } else {
            let log = pb::BotSayLog {
                says: self.says.clone(),
            };
            format!("SAYS {}\n", base64(&encode(&log)))
        };
        let setup = self
            .setup
            .as_ref()
            .map_or(String::new(), |setup| format!("SETUP {setup}\n"));
        format!(
            "{head}TANKS {}\nSTART {}\nTICKS {}\nCONFIG {}\nSTATE {}\n{setup}{names}{kills}{plans}{says}INPUTS {}\n.\n",
            self.tanks,
            self.start,
            ticks,
            base64(&self.config),
            base64(&self.state),
            base64(&self.ticks),
        )
    }

    pub fn write(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, self.block())
    }

    pub fn append(&self, path: &Path) -> io::Result<()> {
        let mut file = OpenOptions::new().create(true).append(true).open(path)?;
        file.write_all(self.block().as_bytes())
    }
}

impl Tap for Recorder {
    fn start(&mut self, m: &Match) {
        self.config = encode(&pb::Config::from(&m.config));
        self.state = encode_state(m);
        self.start = m.tick;
        self.tanks = m.tanks.len();
        self.ticks.clear();
        self.plans.clear();
        self.last_plans.clear();
        self.says.clear();
        self.kills.clear();
        self.seen_kills = 0;
    }

    fn turn(&mut self, m: &Match, overlays: &[&BotOverlay], said: &[Said]) {
        self.says.extend(said.iter().map(|say| pb::BotSay {
            tick: m.tick,
            from: say.from as u32,
            to: say.to.map(|to| to as u32),
            text: say.text.clone(),
        }));
        if self.last_plans.is_empty() {
            self.last_plans = (0..overlays.len())
                .map(|slot| pb::BotPlan::from_overlay(slot, &BotOverlay::default(), (0, 0)))
                .collect();
        }
        let mut changed = Vec::new();
        for (slot, overlay) in overlays.iter().enumerate() {
            let base = m.base_centers[m.tanks[slot].team as usize];
            let plan = pb::BotPlan::from_overlay(slot, overlay, base);
            if self.last_plans[slot] != plan {
                self.last_plans[slot] = plan.clone();
                changed.push(plan);
            }
        }
        if !changed.is_empty() {
            self.plans.push(pb::BotDebug {
                enabled: true,
                bots: changed,
                tick: m.tick,
            });
        }
    }

    fn tick(&mut self, m: &Match) {
        self.ticks.extend(m.tanks.iter().map(|tank| tank.buttons));
        if m.kill_events.len() < self.seen_kills {
            self.seen_kills = 0;
        }
        self.kills
            .extend_from_slice(&m.kill_events[self.seen_kills..]);
        self.seen_kills = m.kill_events.len();
    }
}
