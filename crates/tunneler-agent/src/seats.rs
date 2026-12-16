use std::io;

use tunneler_core::bot::Brain;
use tunneler_core::sim::Match;

use crate::host::Transport;
use crate::spawn::{Exit, Spawn};
use crate::text;

pub enum Seat {
    /// Index into the spawned players.
    Remote(usize),
    /// An in-process bot, which reads the whole match instead of a view.
    Brain(Box<dyn Brain>),
}

pub struct Seats {
    spawn: Spawn,
    seats: Vec<Seat>,
}

impl Seats {
    pub fn new(spawn: Spawn, seats: Vec<Seat>) -> Seats {
        Seats { spawn, seats }
    }

    /// Why each remote bot left the match, by seat.
    pub fn exits(&self) -> Vec<(usize, Exit)> {
        let exits = self.spawn.exits();
        let seat = |index| {
            self.seats
                .iter()
                .position(|s| matches!(s, Seat::Remote(i) if *i == index))
        };
        exits
            .into_iter()
            .filter_map(|(index, exit)| seat(index).map(|seat| (seat, exit)))
            .collect()
    }
}

impl Transport for Seats {
    fn begin_turn(&mut self) {
        self.spawn.begin_turn();
    }

    fn send(&mut self, player: usize, block: &str) -> io::Result<bool> {
        match self.seats.get(player) {
            Some(Seat::Remote(index)) => self.spawn.send(*index, block),
            Some(Seat::Brain(_)) => Ok(true),
            None => Ok(false),
        }
    }

    fn read(&mut self, player: usize, m: &Match) -> io::Result<Option<String>> {
        match self.seats.get_mut(player) {
            Some(Seat::Remote(index)) => self.spawn.read(*index, m),
            Some(Seat::Brain(bot)) => Ok(Some(text::from_buttons(bot.buttons(m)))),
            None => Ok(None),
        }
    }
}
