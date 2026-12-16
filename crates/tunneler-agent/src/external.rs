use std::io;
use std::time::Duration;

use tunneler_core::bot::{BotOverlay, Decisions};
use tunneler_core::sim::Match;

use crate::host::{Host, Transport};
use crate::spawn::Spawn;
use crate::text;

const UNCAPPED_TURNS: u32 = 1_000_000;

/// One outside seat's input and debug overlay for the coming turn.
pub struct Turn {
    pub inputs: Vec<(usize, u8)>,
    pub overlays: Vec<(usize, BotOverlay)>,
}

/// One process per outside seat. The server calls `turn` once per bot turn and
/// applies the buttons for the next `ticks_per_turn` ticks.
pub struct External {
    spawn: Spawn,
    host: Host,
    slots: Vec<usize>,
    timings: Vec<Decisions>,
}

/// Reads through `Spawn`, keeping when each reply arrived.
struct Timed<'a> {
    spawn: &'a mut Spawn,
    arrived_us: Vec<Option<u32>>,
}

impl Transport for Timed<'_> {
    fn begin_turn(&mut self) {
        self.spawn.begin_turn();
    }

    fn send(&mut self, seat: usize, block: &str) -> io::Result<bool> {
        self.spawn.send(seat, block)
    }

    fn read(&mut self, seat: usize, _: &Match) -> io::Result<Option<String>> {
        let Some((block, us)) = self.spawn.read_turn_timed(seat)? else {
            return Ok(None);
        };
        self.arrived_us[seat] = Some(us);
        Ok(Some(block))
    }
}

impl External {
    /// `seats`: `(slot, name, command)` in seat order.
    pub fn new(
        m: &Match,
        seats: &[(usize, String, String)],
        ticks_per_turn: u32,
        timeout: Duration,
    ) -> io::Result<External> {
        let players: Vec<(String, String)> = seats
            .iter()
            .map(|(_, name, command)| (name.clone(), command.clone()))
            .collect();
        let mut spawn = Spawn::new(&players, timeout)?;
        let slots: Vec<usize> = seats.iter().map(|(slot, _, _)| *slot).collect();
        let mut timed = Timed {
            spawn: &mut spawn,
            arrived_us: Vec::new(),
        };
        let host = Host::new(
            m,
            &slots,
            ticks_per_turn,
            &text::init(m, UNCAPPED_TURNS),
            &mut timed,
        )?;
        Ok(External {
            spawn,
            host,
            timings: vec![Decisions::new(); slots.len()],
            slots,
        })
    }

    /// The tanks the seats play, in seat order.
    pub fn set_slots(&mut self, slots: &[usize]) {
        self.host.set_slots(slots);
        self.slots = slots.to_vec();
    }

    /// One turn for every seat. Views go out together, then replies share the
    /// turn deadline. A gone seat's tank stays inert and is not brought back.
    pub fn turn(&mut self, m: &Match) -> io::Result<Turn> {
        let mut timed = Timed {
            spawn: &mut self.spawn,
            arrived_us: vec![None; self.slots.len()],
        };
        let replies = self.host.turn(m, &mut timed)?;
        let mut inputs = Vec::with_capacity(replies.len());
        let mut overlays = Vec::with_capacity(replies.len());
        for (index, reply) in replies.into_iter().enumerate() {
            let slot = self.slots[index];
            let buttons = reply.buttons();
            let mut overlay = reply.overlay;
            if let Some((think, decide)) = reply.timing {
                overlay.text.insert(
                    0,
                    format!(
                        "bot think {:.2}ms decide {:.2}ms",
                        f64::from(think) / 1000.0,
                        f64::from(decide) / 1000.0
                    ),
                );
            }
            if let Some(us) = timed.arrived_us[index] {
                self.timings[index].record(us);
                overlay.text.retain(|line| !line.starts_with("dec "));
                overlay.text.insert(0, self.timings[index].overlay_line());
                overlay.text.truncate(text::MAX_DEBUG_TEXT);
            }
            inputs.push((slot, buttons));
            overlays.push((slot, overlay));
        }
        Ok(Turn { inputs, overlays })
    }
}
