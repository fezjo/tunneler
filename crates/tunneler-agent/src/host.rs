use std::io;

use tunneler_core::input::Input;
use tunneler_core::sim::Match;

use crate::text::{self, Reply, Say, SayTarget};
use crate::view::{discover, observe, player_slot, update, Message, SeatView, Team, Update};

/// Carries each seat's turn block to its bot and the reply back, indexed like
/// the host's seats.
pub trait Transport {
    fn begin_turn(&mut self) {}
    /// `false` once the seat is gone.
    fn send(&mut self, seat: usize, block: &str) -> io::Result<bool>;
    /// `None` once the seat is gone or missed its turn.
    fn read(&mut self, seat: usize, m: &Match) -> io::Result<Option<String>>;
}

/// A teammate message the host accepted this turn. `to` is the receiving tank,
/// or none when it went to every teammate.
pub struct Said {
    pub from: usize,
    pub to: Option<usize>,
    pub text: String,
}

struct Seat {
    slot: usize,
    inbox: Vec<Message>,
    warnings: Vec<String>,
    dead: bool,
}

/// The per-turn protocol with the bots of some tanks: views out, replies in,
/// teammate messages routed. The caller applies the replies and steps the match.
pub struct Host {
    seats: Vec<Seat>,
    teams: Vec<Team>,
    ticks_per_turn: u32,
    turn: u32,
    last_round: u32,
    said: Vec<Said>,
}

impl Host {
    /// Sends `init` to every seat. `slots` are the tanks the seats play.
    pub fn new(
        m: &Match,
        slots: &[usize],
        ticks_per_turn: u32,
        init: &str,
        transport: &mut dyn Transport,
    ) -> io::Result<Host> {
        let mut seats = Vec::with_capacity(slots.len());
        for (index, &slot) in slots.iter().enumerate() {
            seats.push(Seat {
                slot,
                inbox: Vec::new(),
                warnings: Vec::new(),
                dead: !transport.send(index, init)?,
            });
        }
        Ok(Host {
            seats,
            teams: (0..m.config.teams)
                .map(|team| Team::new(m, team as u8))
                .collect(),
            ticks_per_turn,
            turn: 0,
            last_round: u32::MAX,
            said: Vec::new(),
        })
    }

    /// The seats keep playing after tanks join or leave ahead of them.
    pub fn set_slots(&mut self, slots: &[usize]) {
        for (seat, &slot) in self.seats.iter_mut().zip(slots) {
            seat.slot = slot;
        }
    }

    /// One reply per seat. A gone seat gets an idle one, and so does every seat
    /// while a round is ending.
    pub fn turn(&mut self, m: &Match, transport: &mut dyn Transport) -> io::Result<Vec<Reply>> {
        self.turn += 1;
        self.said.clear();
        let round_first = m.round != self.last_round && m.round_end == 0;
        if round_first {
            self.last_round = m.round;
        }
        for team in 0..self.teams.len() {
            discover(m, &mut self.teams, team);
        }
        let updates: Vec<Update> = self
            .teams
            .iter_mut()
            .map(|team| update(m, team, self.ticks_per_turn))
            .collect();
        let mut blocks = Vec::with_capacity(self.seats.len());
        for seat in &mut self.seats {
            if seat.dead {
                blocks.push(None);
                continue;
            }
            let team = m.tanks[seat.slot].team as usize;
            let view = observe(
                m,
                &self.teams[team],
                &updates[team],
                &mut seat.inbox,
                SeatView {
                    slot: seat.slot,
                    turn: self.turn,
                    round_first,
                    ticks_per_turn: self.ticks_per_turn,
                    warnings: std::mem::take(&mut seat.warnings),
                },
            );
            blocks.push(Some(text::turn(&view)));
        }
        for (index, block) in blocks.iter().enumerate() {
            if let Some(block) = block {
                self.seats[index].dead = !transport.send(index, block)?;
            }
        }
        transport.begin_turn();
        let mut replies = Vec::with_capacity(self.seats.len());
        for index in 0..self.seats.len() {
            let mut reply = Reply::default();
            if !self.seats[index].dead {
                match transport.read(index, m)? {
                    Some(block) => reply = text::reply(&block),
                    None => self.seats[index].dead = true,
                }
            }
            self.seats[index].warnings.append(&mut reply.warnings);
            self.route(m, index, std::mem::take(&mut reply.says));
            self.seats[index].warnings.truncate(text::MAX_WARNINGS);
            if m.round_end > 0 {
                reply.input = Input::default();
            }
            reply.gone = self.seats[index].dead;
            replies.push(reply);
        }
        Ok(replies)
    }

    /// The messages accepted in the latest turn.
    pub fn said(&self) -> &[Said] {
        &self.said
    }

    fn route(&mut self, m: &Match, from: usize, says: Vec<Say>) {
        let slot = self.seats[from].slot;
        for say in says {
            let targets: Vec<usize> = match &say.target {
                SayTarget::All => (0..self.seats.len())
                    .filter(|&other| {
                        other != from && m.tanks[self.seats[other].slot].team == m.tanks[slot].team
                    })
                    .collect(),
                SayTarget::Player(number) => match player_slot(m, slot, *number) {
                    Some(target) if target != slot => self
                        .seats
                        .iter()
                        .position(|seat| seat.slot == target)
                        .into_iter()
                        .collect(),
                    _ => {
                        self.seats[from]
                            .warnings
                            .push(format!("SAY target {number} is not a teammate"));
                        continue;
                    }
                },
                SayTarget::Invalid(target) => {
                    self.seats[from]
                        .warnings
                        .push(format!("SAY invalid target {target}"));
                    continue;
                }
            };
            let to = match (&say.target, targets.first()) {
                (SayTarget::Player(_), Some(&seat)) => Some(self.seats[seat].slot),
                (SayTarget::Player(_), None) => continue,
                _ => None,
            };
            self.said.push(Said {
                from: slot,
                to,
                text: say.text.clone(),
            });
            for other in targets {
                if !self.seats[other].dead {
                    self.seats[other].inbox.push(Message {
                        from: slot,
                        text: say.text.clone(),
                    });
                }
            }
        }
    }
}
