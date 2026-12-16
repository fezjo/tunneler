use super::*;
use crate::wire::*;

/// Ticks between bot-plan broadcasts while the debug cheat is on.
pub(crate) const BOT_DEBUG_INTERVAL: u64 = 8;

/// A stamped input further ahead than this is dropped instead of queued.
const MAX_INPUT_AHEAD: u64 = 120;

/// What one sim step produced for the room to broadcast.
struct Stepped {
    buttons: Vec<u32>,
    lag: Vec<u32>,
    hash: Option<u32>,
    finished: Option<pb::Finished>,
}

impl Running {
    /// Apply this tick's stamped inputs, keeping the latest due one.
    fn apply_scheduled(&mut self) {
        let due = self.sim.tick + 1;
        for state in &mut self.slots {
            let count = state.scheduled.partition_point(|&(at, _)| at <= due);
            if count == 0 {
                continue;
            }
            state.desired = state
                .scheduled
                .drain(..count)
                .next_back()
                .expect("count > 0")
                .1;
        }
    }
}

impl Room {
    /// The host starting even though not everyone is ready.
    pub fn start_match(&mut self, id: u32) -> Outcome {
        if !self.host_in_lobby(id) || !self.can_start() {
            return Outcome::default();
        }
        self.start()
    }
    /// Record a player's latest desired input for each of their tanks. A
    /// stamped tick later than the next one is held until its tick; the latest
    /// input wins when more than one lands there.
    pub fn set_input_at(&mut self, id: u32, buttons: &[u32], tick: u64) {
        if self.is_detached(id) {
            return;
        }
        let Some((first, locals)) = self.slots_of(id) else {
            return;
        };
        let Some(run) = self.running.as_mut() else {
            return;
        };
        if tick > run.sim.tick + MAX_INPUT_AHEAD {
            return;
        }
        for k in 0..locals {
            let Some(state) = run.slots.get_mut(first + k) else {
                continue;
            };
            let value = buttons.get(k).copied().unwrap_or(0) & u32::from(BTN_PLAYER);
            let held = run.hold_ticks > 0;
            if tick <= run.sim.tick + 1 || held {
                state.desired = value;
                if tick == run.sim.tick + 1 {
                    state.scheduled.retain(|&(at, _)| at > tick);
                }
            }
            if tick == 0 {
                state.scheduled.clear();
            } else if tick > run.sim.tick + 1 && !held {
                let queue = &mut state.scheduled;
                match queue.binary_search_by_key(&tick, |&(at, _)| at) {
                    Ok(i) => queue[i].1 = value,
                    Err(i) => queue.insert(i, (tick, value)),
                }
            }
        }
    }
    /// Record a player's latest desired input for each of their tanks.
    #[cfg(test)]
    pub fn set_input(&mut self, id: u32, buttons: &[u32]) {
        self.set_input_at(id, buttons, 0);
    }
    /// Whether a player has stepped out of the running match.
    pub fn is_detached(&self, id: u32) -> bool {
        self.players.iter().any(|p| p.id == id && p.detached)
    }
    pub fn stop_tanks(&mut self, id: u32) {
        let Some((first, locals)) = self.slots_of(id) else {
            return;
        };
        if let Some(run) = self.running.as_mut() {
            for state in run.slots.iter_mut().skip(first).take(locals) {
                state.desired = 0;
                state.scheduled.clear();
            }
        }
    }
    /// A player stepping out of the running match to the lobby, or rejoining it.
    /// Leaving stops its tanks; rejoining catches the client up with a snapshot.
    pub fn set_match(&mut self, id: u32, in_match: bool) -> Outcome {
        if self.running.is_none() {
            // Nothing to rejoin: the match ended while this player was out. Put
            // them back in the lobby so a stale client resyncs.
            if !in_match {
                return Outcome::default();
            }
            if let Some(p) = self.players.iter_mut().find(|p| p.id == id) {
                p.detached = false;
            }
            return Outcome::direct(vec![
                match_stopped(),
                self.lobby_message(),
                self.bot_debug_message(),
            ]);
        }
        let Some(p) = self.players.iter_mut().find(|p| p.id == id) else {
            return Outcome::default();
        };
        p.detached = !in_match;
        if in_match {
            return Outcome::direct(self.catch_up());
        }
        self.stop_tanks(id);
        let mut was_paused = false;
        if let Some(run) = self.running.as_mut() {
            run.latencies.remove(&id);
            was_paused = std::mem::take(&mut run.paused);
            run.pause_silent = false;
        }
        let mut out = Outcome::direct(vec![self.lobby_message()]);
        if was_paused {
            out.all(paused(false, false));
        }
        out
    }
    /// The host ending the running match early. Everyone returns to the lobby
    /// with their seats, teams and colours, and must ready up again.
    pub fn stop_match(&mut self, id: u32) -> Outcome {
        if self.running.is_none() || self.host() != Some(id) {
            return Outcome::default();
        }
        self.reopen_lobby();
        let mut out = Outcome::broadcast_to_all(match_stopped());
        out.all(self.lobby_message());
        out.all(self.bot_debug_message());
        out
    }
    /// Cut a second off the between-round hold. Any player still in the match
    /// may skip it.
    pub fn skip_hold(&mut self, id: u32) -> Outcome {
        if self.is_detached(id) {
            return Outcome::default();
        }
        let Some(run) = self.running.as_mut().filter(|run| run.hold_ticks > 0) else {
            return Outcome::default();
        };
        run.hold_ticks = run.hold_ticks.saturating_sub(ROUND_SKIP_TICKS);
        Outcome::broadcast_to_all(round_hold(run.hold_ticks))
    }
    /// Pause or resume the match. Only the host may, and only while running.
    /// Every client is told, unless the pause is silent and hides the overlay.
    pub fn set_paused(&mut self, id: u32, paused: bool, silent: bool) -> Outcome {
        if self.host() != Some(id) {
            return Outcome::default();
        }
        let Some(run) = self.running.as_mut().filter(|run| run.paused != paused) else {
            return Outcome::default();
        };
        run.paused = paused;
        run.pause_silent = paused && silent;
        Outcome::broadcast_to_all(self::paused(paused, run.pause_silent))
    }
    /// Advance one authoritative tick. The inputs applied are the ones
    /// broadcast, so every client stays in lockstep with the server. A paused
    /// room stands still: no tick, no inputs, no hashes. Between rounds the room
    /// holds the next round while the round page counts down.
    pub fn tick(&mut self) -> Outcome {
        match &self.running {
            None => self.expire_lobby(),
            Some(run) if run.paused => Outcome::default(),
            Some(_) => self.advance(),
        }
    }

    /// Feed each human slot the rewind its reported latency asks for.
    fn update_lag(&mut self) {
        let Some(run) = self.running.as_mut() else {
            return;
        };
        let step_ms = 1000.0 / TICKS_PER_SECOND as f64;
        let now = now_nanos();
        let mut slot = 0;
        for player in &self.players {
            let lag = match run.latencies.get(&player.id) {
                Some(latency) if now.saturating_sub(latency.at) <= LATENCY_STALE_MS * 1_000_000 => {
                    // The shooter sees the round-trip tail, not just p50.
                    ((latency.ms.saturating_add(latency.jitter) as f64 * 0.5) / step_ms
                        + latency.interp as f64)
                        .round() as u8
                }
                _ => 0,
            };
            for _ in 0..player.locals {
                run.sim.set_lag(slot, lag);
                slot += 1;
            }
        }
    }

    /// Let the in-process bots fill their slots' inputs, and silence the
    /// outside seats while a round winds down.
    fn drive_bots(&mut self) {
        let bot_slots = self.bot_slots();
        let first_external = self.human_slots() + self.bots.len();
        let Some(run) = self.running.as_mut() else {
            return;
        };
        if run.sim.round_end > 0 {
            for state in run.slots.iter_mut().skip(first_external) {
                state.desired = 0;
            }
        }
        if run.bots_frozen {
            run.ai.observe(&mut run.sim);
            // `ai.observe` zeroes the tanks; `desired` is what clients receive.
            for &slot in &bot_slots {
                run.slots[slot as usize].desired = 0;
            }
            for state in run.slots.iter_mut().skip(first_external) {
                state.desired = 0;
            }
        } else {
            let mut desired = run.buttons();
            run.ai.fill(&run.sim, &mut desired);
            for (state, value) in run.slots.iter_mut().zip(desired) {
                state.desired = value;
            }
        }
    }

    /// Apply the due inputs and step the sim once.
    fn step_sim(&mut self) -> Option<Stepped> {
        let run = self.running.as_mut()?;
        let direct = run.sim.config.bot_mask();
        run.apply_scheduled();
        let buttons = run.buttons();
        let lag: Vec<u32> = (0..buttons.len())
            .map(|slot| run.sim.lag_ticks(slot) as u32)
            .collect();
        for (slot, &b) in buttons.iter().enumerate() {
            if direct >> slot & 1 == 1 {
                run.sim.set_input_direct(slot, b as u8);
            } else {
                run.sim.set_input(slot, b as u8);
            }
        }
        let was_ending = run.sim.round_end > 0;
        run.sim.step();
        let hash = if run.sim.tick.is_multiple_of(HASH_INTERVAL) {
            let value = run.sim.hash() as u32;
            Some(value)
        } else {
            None
        };
        // A round that wins the match still winds down first, so the death
        // explosion and the free-control seconds reach the clients before the
        // match is called.
        let match_over = run.sim.over && run.sim.round_end == 0;
        // The wind-down just ended on this tick: hold the reset round for the
        // round page. The last round's summary is the end screen, not a hold.
        if was_ending && run.sim.round_end == 0 && !match_over {
            run.hold_ticks = ROUND_HOLD_TICKS;
            for state in &mut run.slots {
                state.held_fire = state.desired & FIRE_BIT != 0;
                state.scheduled.clear();
            }
        }
        let finished = match_over.then(|| {
            let round_wins = run.sim.round_wins.clone();
            let winner = round_wins
                .iter()
                .position(|&w| w >= run.sim.config.rules.rounds_to_win)
                .map(|w| w as u32)
                .unwrap_or(u32::MAX);
            pb::Finished { round_wins, winner }
        });
        Some(Stepped {
            buttons,
            lag,
            hash,
            finished,
        })
    }

    /// Advance one tick regardless of the pause, for a host's debug stepping.
    pub(crate) fn advance(&mut self) -> Outcome {
        let Some(run) = self.running.as_mut() else {
            return Outcome::default();
        };
        if run.hold_ticks > 0 && run.sim.over {
            run.hold_ticks = 0;
        }
        if run.hold_ticks > 0 {
            return self.tick_hold();
        }
        let tick = run.sim.tick + 1;
        self.update_lag();
        self.drive_bots();
        let debug = (self.bot_debug && tick.is_multiple_of(BOT_DEBUG_INTERVAL))
            .then(|| self.bot_debug_message_at(tick));
        let Some(stepped) = self.step_sim() else {
            return Outcome::default();
        };

        let mut out = Outcome::broadcast_to_all(pb::ServerMessage {
            kind: Some(pb::server_message::Kind::Inputs(pb::Inputs {
                tick,
                buttons: stepped.buttons,
                lag: stepped.lag,
            })),
        });
        if let Some(value) = stepped.hash {
            out.all(pb::ServerMessage {
                kind: Some(pb::server_message::Kind::Hash(pb::Hash { tick, value })),
            });
        }
        if tick.is_multiple_of(SNAPSHOT_EVERY) {
            let snapshot = self.periodic_snapshot();
            out.all(snapshot);
        }
        if let Some(debug) = debug {
            out.all(debug);
        }
        if tick.is_multiple_of(LATENCY_INTERVAL) {
            if let Some(host) = self.host() {
                out.one(host, self.latency_message());
            }
        }
        if let Some(finished) = stepped.finished {
            out.all(pb::ServerMessage {
                kind: Some(pb::server_message::Kind::Finished(finished)),
            });
            let stepped_out: Vec<u32> = self
                .players
                .iter()
                .filter(|p| p.detached)
                .map(|p| p.id)
                .collect();
            self.reopen_lobby();
            out.all(self.bot_debug_message());
            out.all(self.lobby_message());
            for id in stepped_out {
                out.one(id, match_stopped());
            }
        }
        out
    }
    /// One tick of the between-round hold: the sim stands still and the room
    /// reports the remaining ticks so every client counts down together. A fire
    /// press from any player cuts a second off.
    pub(crate) fn tick_hold(&mut self) -> Outcome {
        let Some(run) = self.running.as_mut() else {
            return Outcome::default();
        };
        for state in &mut run.slots {
            let fire = state.desired & FIRE_BIT != 0;
            if fire && !state.held_fire {
                run.hold_ticks = run.hold_ticks.saturating_sub(ROUND_SKIP_TICKS);
            }
            state.held_fire = fire;
        }
        run.hold_ticks = run.hold_ticks.saturating_sub(1);
        Outcome::broadcast_to_all(round_hold(run.hold_ticks))
    }
    /// The messages that bring one client up to date with the live match: the
    /// state, the authoritative pause, the round page and the bot plans.
    pub(crate) fn catch_up(&mut self) -> Vec<pb::ServerMessage> {
        let Some(run) = self.running.as_ref() else {
            return Vec::new();
        };
        let mut messages = vec![
            self.snapshot_message(),
            paused(run.paused, run.pause_silent),
        ];
        if run.hold_ticks > 0 {
            messages.push(round_hold(run.hold_ticks));
        }
        messages.push(self.bot_debug_message());
        messages
    }
    /// Catch a client up with the live match. When no match is running the
    /// client is stale, so put it back in the lobby and tell it the match ended.
    pub fn resync(&mut self, id: u32) -> Outcome {
        if self.running.is_some() {
            return Outcome::direct(self.catch_up());
        }
        if let Some(p) = self.players.iter_mut().find(|p| p.id == id) {
            p.detached = false;
        }
        Outcome::direct(vec![match_stopped(), self.lobby_message()])
    }
    pub(crate) fn start(&mut self) -> Outcome {
        self.match_serial += 1;
        self.players.retain(|p| p.connected);
        let teams = self.team_count();
        if self.teams.is_none() {
            self.fit_teams(teams);
        }
        let mut team_of_tank = Vec::new();
        let mut colors = Vec::new();
        for p in &mut self.players {
            p.detached = false;
            for k in 0..p.locals as usize {
                team_of_tank.push(p.teams.get(k).copied().unwrap_or(0) as u8);
                colors.push(p.colors.get(k).copied().unwrap_or(0) as u8);
            }
        }
        let mut config = self.config.clone();
        config.teams = teams;
        for seat in self.bots.iter().chain(self.entrants.iter()) {
            team_of_tank.push(seat.team as u8);
            colors.push(seat.color as u8);
        }
        config.team_of_tank = team_of_tank;
        config.colors = colors;
        config.drivers = self.drivers();
        if self.proboj {
            let teams = config
                .team_of_tank
                .iter()
                .copied()
                .max()
                .map_or(1, |team| team as usize + 1);
            let mut sizes = vec![0u32; teams];
            for &team in &config.team_of_tank {
                sizes[team as usize] += 1;
            }
            let respawns = 3 * sizes.into_iter().max().unwrap_or(0).max(1);
            config.rules.respawns_per_team = respawns;
            self.config.rules.respawns_per_team = respawns;
        }
        let wire = pb::Config::from(&config);
        let sim = Match::new(config);
        let ai = Bots::from_config(sim.config(), &sim, self.factory);
        let was_paused = self.running.as_ref().is_some_and(|run| run.paused);
        self.running = Some(Running::new(sim, ai, teams));
        let mut out = Outcome::broadcast_to_all(pb::ServerMessage {
            kind: Some(pb::server_message::Kind::Start(pb::Start {
                config: Some(wire),
            })),
        });
        out.all(self.bot_debug_message());
        if was_paused {
            out.all(paused(false, false));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::*;

    #[test]
    fn stepping_a_paused_match_still_offers_outside_turns() {
        let mut room = started_room(2);
        room.run_mut().paused = true;
        assert!(!room.external_turn_due(4));
        assert!(room.external_step_due(4));
        room.run_mut().bots_frozen = true;
        assert!(!room.external_step_due(4));
    }

    #[test]
    fn a_bot_tank_drives_itself() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.set_bots(host, 1);
        room.start_match(host);
        let mut pressed = false;
        for _ in 0..720 {
            room.set_input(host, &[0]);
            let out = room.tick();
            let Some(pb::server_message::Kind::Inputs(inputs)) = &out.to_all()[0].kind else {
                panic!("expected inputs");
            };
            if inputs.buttons.get(1).copied().unwrap_or(0) != 0 {
                pressed = true;
                break;
            }
        }
        assert!(pressed, "the bot never pressed a button");
    }

    #[test]
    fn an_outside_bot_turns_the_moment_it_changes_direction() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        room.set_seats(host, 0, &["bot".into()]);
        room.set_ready(host, true);
        let slot = room.external_seats()[0].0;
        use tunneler_core::input::{BTN_DOWN, BTN_LEFT, BTN_UP};
        let (nw, sw) = (BTN_UP | BTN_LEFT, BTN_DOWN | BTN_LEFT);
        for buttons in [nw, sw] {
            room.set_external_input(0, buttons);
            for _ in 0..4 {
                room.set_input(host, &[0]);
                room.tick();
            }
        }
        assert_eq!(room.sim().unwrap().tanks[slot].dir, Dir::SW);
    }

    #[test]
    fn server_and_clients_replay_to_the_same_hash() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(9));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        room.set_ready(a, true);
        room.set_ready(b, true);

        // A client ticks only when the server tells it to, applying exactly the
        // broadcast inputs.
        let config = room.sim().unwrap().config.clone();
        let mut client = Match::new(config);

        room.set_input(a, &[8]); // right
        room.set_input(b, &[4]); // left
        for _ in 0..400 {
            room.set_input(a, &[8]);
            let out = room.tick();
            let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone()
            else {
                panic!("expected inputs");
            };
            for (slot, &button) in inputs.buttons.iter().enumerate() {
                client.set_input(slot, button as u8);
            }
            client.step();
        }
        assert_eq!(room.sim().unwrap().hash(), client.hash());
    }

    #[test]
    fn a_client_restores_from_a_snapshot_and_keeps_up() {
        let mut room = started_room(2);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();

        let mut snapshot = None;
        let mut following = Vec::new();
        for _ in 0..400 {
            room.set_input(ids[0], &[8]);
            room.set_input(ids[1], &[4]);
            let out = room.tick();
            for (_, msg) in out.0 {
                match msg.kind {
                    Some(pb::server_message::Kind::Snapshot(s)) if snapshot.is_none() => {
                        snapshot = Some(s);
                    }
                    Some(pb::server_message::Kind::Inputs(i)) if snapshot.is_some() => {
                        following.push(i.buttons);
                    }
                    _ => {}
                }
            }
        }

        let snap = snapshot.expect("a periodic snapshot");
        assert!(snap.periodic, "the timer snapshot is marked periodic");
        let state = if snap.compressed {
            miniz_oxide::inflate::decompress_to_vec_zlib(&snap.state).expect("zlib snapshot")
        } else {
            snap.state
        };
        let mut client = Match::new(snap.config.unwrap().to_core().unwrap());
        tunneler_core::state::restore_state(&mut client, &state).unwrap();
        for buttons in following {
            for (slot, &b) in buttons.iter().enumerate() {
                client.set_input(slot, b as u8);
            }
            client.step();
        }
        assert_eq!(client.hash(), room.sim().unwrap().hash());
    }

    /// A client that restores from a snapshot taken while a round is winding
    /// down must run through the round reset in step with the server, so the
    /// codec has to carry the round books that `hash` skips.
    #[test]
    fn a_client_replays_a_round_end_from_a_snapshot() {
        let mut room = started_room(2);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();
        kill_tank(&mut room, ids[0], 1);
        room.tick();
        assert!(
            room.sim().unwrap().round_end > 0,
            "the round is winding down"
        );

        let config = room.sim().unwrap().config.clone();
        let mut client = Match::new(config);
        let state = tunneler_core::state::encode_state(room.sim().unwrap());
        tunneler_core::state::restore_state(&mut client, &state).unwrap();

        for _ in 0..400 {
            room.set_input(ids[0], &[8]);
            room.set_input(ids[1], &[0]);
            for msg in room.tick().to_all() {
                if let Some(pb::server_message::Kind::Inputs(i)) = &msg.kind {
                    for (slot, &b) in i.buttons.iter().enumerate() {
                        client.set_input(slot, b as u8);
                    }
                    client.step();
                }
            }
        }
        assert_eq!(client.hash(), room.sim().unwrap().hash());
    }

    #[test]
    fn inputs_from_and_teams_scale_with_the_roster() {
        let room = started_room(3);
        assert_eq!(room.slot_count(), 3);
        assert_eq!(room.sim().unwrap().config.teams, 3);
    }

    #[test]
    fn a_stamped_input_waits_for_its_tick() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.set_input_at(host, &[8], 3);

        for step in 0..3 {
            let out = room.tick();
            let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone()
            else {
                panic!("expected inputs");
            };
            assert_eq!(inputs.buttons[0], if step == 2 { 8 } else { 0 });
        }
    }

    #[test]
    fn a_player_cannot_set_the_retired_bit_on_their_tank() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.set_input(host, &[8 | 128]);
        let out = room.tick();
        let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone() else {
            panic!("expected inputs");
        };
        assert_eq!(
            inputs.buttons[0], 8,
            "only the five player buttons get through"
        );
    }

    #[test]
    fn a_same_tick_input_replaces_the_queued_one() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.set_input_at(host, &[8], 3);
        room.tick();
        room.tick();
        room.set_input_at(host, &[0], 3);
        let out = room.tick();
        let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone() else {
            panic!("expected inputs");
        };
        assert_eq!(inputs.buttons[0], 0, "the older queued input won");
    }

    #[test]
    fn a_far_future_input_is_dropped() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let at = room.sim().unwrap().tick;
        room.set_input_at(host, &[8], at + 1000);
        assert!(room.run().slots[0].scheduled.is_empty());
        assert_eq!(room.run().slots[0].desired, 0);
    }

    #[test]
    fn stamped_taps_keep_their_length_when_they_arrive_together() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.set_input_at(host, &[8], 2);
        room.set_input_at(host, &[0], 4);

        let mut seen = Vec::new();
        for _ in 0..4 {
            let out = room.tick();
            let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone()
            else {
                panic!("expected inputs");
            };
            seen.push(inputs.buttons[0]);
        }
        assert_eq!(seen, vec![0, 8, 8, 0]);
    }

    #[test]
    fn a_scheduled_input_survives_a_mid_match_join() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let at = room.sim().unwrap().tick + 5;
        room.set_input_at(host, &[FIRE_BIT], at);
        room.join_as(None, 1).unwrap();

        let mut seen = Vec::new();
        for _ in 0..5 {
            let out = room.tick();
            let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone()
            else {
                panic!("expected inputs");
            };
            seen.push(inputs.buttons[0]);
        }
        assert_eq!(seen, vec![0, 0, 0, 0, FIRE_BIT]);
    }

    #[test]
    fn a_late_stamped_input_applies_on_the_next_tick() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        for _ in 0..4 {
            room.tick();
        }
        room.set_input_at(host, &[8], 2);
        let out = room.tick();
        let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone() else {
            panic!("expected inputs");
        };
        assert_eq!(inputs.buttons[0], 8);
    }

    /// Stepping out of a running match to the lobby keeps the player's seat and
    /// standings, stops its tanks, and rejoining catches it up from a snapshot.
    #[test]
    fn a_player_steps_out_of_the_match_and_rejoins() {
        let mut room = started_room(2);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();
        room.set_input(ids[0], &[8]);
        room.set_input(ids[1], &[4]);

        let left = room.set_match(ids[0], false);
        assert!(room.is_detached(ids[0]));
        assert!(matches!(
            left.to_acting()[0].kind,
            Some(pb::server_message::Kind::Lobby(_))
        ));

        // The player's later inputs are ignored and its tank stands still.
        room.set_input(ids[0], &[8]);
        let out = room.tick();
        let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone() else {
            panic!("expected inputs");
        };
        assert_eq!(inputs.buttons, vec![0, 4]);

        let back = room.set_match(ids[0], true);
        assert!(!room.is_detached(ids[0]));
        assert!(matches!(
            back.to_acting()[0].kind,
            Some(pb::server_message::Kind::Snapshot(_))
        ));
    }

    /// The host ending a running match sends everyone back to the lobby: the
    /// sim is gone, no one is detached, and all must ready up again.
    #[test]
    fn the_host_stops_the_match_and_everyone_returns_to_the_lobby() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let other = room.players()[1].id;
        room.set_match(other, false);

        let ignored = room.stop_match(other);
        assert!(ignored.to_all().is_empty(), "a guest cannot stop the match");
        assert_eq!(room.phase(), Phase::Running);

        let out = room.stop_match(host);
        assert_eq!(room.phase(), Phase::Lobby);
        assert!(room.sim().is_none());
        assert!(!room.is_detached(other), "a detached player is pulled back");
        assert!(room.players().iter().all(|p| !p.ready));
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::MatchStopped(_))
        ));
        assert!(matches!(
            out.to_all()[1].kind,
            Some(pb::server_message::Kind::Lobby(_))
        ));
    }

    /// The host pausing then stepping out must not freeze the match for the
    /// players who stay; there would be no one left to unpause it.
    #[test]
    fn stepping_out_of_a_paused_match_resumes_it() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.set_paused(host, true, false);
        assert!(room.run().paused);

        let out = room.set_match(host, false);
        assert!(!room.run().paused);
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::Paused(p)) if !p.paused
        ));
    }

    /// A player rejoining a paused match is told, so its screen is not a frozen
    /// game with no pause overlay.
    #[test]
    fn rejoining_a_paused_match_restores_the_pause() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let other = room.players()[1].id;
        room.set_match(other, false);
        room.set_paused(host, true, false);

        let back = room.set_match(other, true);
        assert!(matches!(
            back.to_acting()[0].kind,
            Some(pb::server_message::Kind::Snapshot(_))
        ));
        assert!(matches!(
            back.to_acting()[1].kind,
            Some(pb::server_message::Kind::Paused(p)) if p.paused
        ));
    }

    #[test]
    fn a_silent_pause_stays_hidden_for_a_rejoining_client() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let other = room.players()[1].id;
        room.set_match(other, false);
        let paused = room.set_paused(host, true, true);
        assert!(matches!(
            paused.to_all()[0].kind,
            Some(pb::server_message::Kind::Paused(ref p)) if p.paused && p.silent
        ));

        let back = room.set_match(other, true);
        assert!(back.to_acting().iter().any(|message| matches!(
            message.kind,
            Some(pb::server_message::Kind::Paused(ref p)) if p.paused && p.silent
        )));

        room.set_match(other, false);
        assert!(!room.run().paused);
        assert!(!room.run().pause_silent);
    }

    #[test]
    fn only_players_in_the_match_can_cut_a_second_off_the_round_hold() {
        let mut room = started_room(2);
        let guest = room.players()[1].id;
        room.run_mut().hold_ticks = ROUND_HOLD_TICKS;

        let out = room.handle(
            guest,
            &pb::ClientMessage {
                kind: Some(pb::client_message::Kind::SkipHold(pb::SkipHold {})),
            },
        );

        assert_eq!(room.run().hold_ticks, ROUND_HOLD_TICKS - ROUND_SKIP_TICKS);
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::RoundHold(ref hold))
                if hold.ticks_left == ROUND_HOLD_TICKS - ROUND_SKIP_TICKS
        ));

        let host = room.players()[0].id;
        room.set_match(host, false);
        room.run_mut().hold_ticks = ROUND_HOLD_TICKS;
        let ignored = room.handle(
            host,
            &pb::ClientMessage {
                kind: Some(pb::client_message::Kind::SkipHold(pb::SkipHold {})),
            },
        );
        assert_eq!(room.run().hold_ticks, ROUND_HOLD_TICKS);
        assert!(ignored.to_all().is_empty());
    }

    #[test]
    fn only_the_host_may_pause_and_a_paused_room_stands_still() {
        let mut room = started_room(2);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();
        room.set_input(ids[0], &[8]);
        room.tick();
        let tick_before = room.run().sim.tick;
        let hash_before = room.sim().unwrap().hash();

        let ignored = room.set_paused(ids[1], true, false);
        assert!(ignored.to_all().is_empty(), "a guest cannot pause");

        let paused = room.set_paused(ids[0], true, false);
        assert!(matches!(
            paused.to_all()[0].kind,
            Some(pb::server_message::Kind::Paused(p)) if p.paused
        ));
        let stalled = room.tick();
        assert!(
            stalled.to_all().is_empty(),
            "a paused room broadcasts nothing"
        );
        assert_eq!(room.run().sim.tick, tick_before);
        assert_eq!(room.sim().unwrap().hash(), hash_before);

        let resumed = room.set_paused(ids[0], false, false);
        assert!(matches!(
            resumed.to_all()[0].kind,
            Some(pb::server_message::Kind::Paused(p)) if !p.paused
        ));
        room.tick();
        assert_eq!(room.run().sim.tick, tick_before + 1);
    }

    #[test]
    fn a_round_holds_the_next_round_for_the_round_page() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        kill_tank(&mut room, host, 1);

        let hold = tick_into_hold(&mut room);
        assert_eq!(hold, ROUND_HOLD_TICKS);
        let sim_tick = room.sim().unwrap().tick;
        let server_tick = room.run().sim.tick;

        let out = room.tick();
        match out.to_all()[0].kind {
            Some(pb::server_message::Kind::RoundHold(h)) => assert_eq!(h.ticks_left, hold - 1),
            ref other => panic!("expected a round hold, got {other:?}"),
        }
        assert_eq!(
            room.sim().unwrap().tick,
            sim_tick,
            "the sim stands still on the hold"
        );
        assert_eq!(
            room.run().sim.tick,
            server_tick,
            "the tick number stands still too"
        );
    }

    #[test]
    fn a_fire_press_skips_a_second_of_the_round_page() {
        let mut room = started_room(2);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();
        kill_tank(&mut room, ids[0], 1);
        let hold = tick_into_hold(&mut room);

        room.set_input(ids[0], &[BTN_FIRE as u32]);
        room.tick();
        assert_eq!(room.run().hold_ticks, hold - ROUND_SKIP_TICKS - 1);
        room.tick();
        assert_eq!(
            room.run().hold_ticks,
            hold - ROUND_SKIP_TICKS - 2,
            "a held trigger skips only once"
        );
    }

    #[test]
    fn the_round_page_releases_the_next_round() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        kill_tank(&mut room, host, 1);
        tick_into_hold(&mut room);

        room.run_mut().hold_ticks = 1;
        let last = room.tick();
        assert!(matches!(
            last.to_all()[0].kind,
            Some(pb::server_message::Kind::RoundHold(h)) if h.ticks_left == 0
        ));
        let resumed = room.tick();
        assert!(matches!(
            resumed.to_all()[0].kind,
            Some(pb::server_message::Kind::Inputs(_))
        ));
        assert_eq!(room.run().hold_ticks, 0);
    }

    #[test]
    fn stopping_a_match_ends_its_serial() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let serial = room.match_serial();
        room.stop_match(host);
        assert_ne!(room.match_serial(), serial);
    }

    /// The round that wins the match still winds down: the death explosion and
    /// the free-control seconds reach the clients before the lobby reopens.
    #[test]
    fn the_last_round_winds_down_before_the_lobby_reopens() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let end = room.sim().unwrap().tuning.round_end_ticks;
        let to_win = room.sim().unwrap().config.rules.rounds_to_win;
        room.run_mut().sim.round_wins[0] = to_win - 1;
        kill_tank(&mut room, host, 1);

        room.tick();
        assert_eq!(room.phase(), Phase::Running, "the last round winds down");

        for _ in 0..end - 1 {
            let out = room.tick();
            assert_eq!(room.phase(), Phase::Running);
            assert!(matches!(
                out.to_all()[0].kind,
                Some(pb::server_message::Kind::Inputs(_))
            ));
            assert!(
                !out.to_all()
                    .iter()
                    .any(|m| matches!(m.kind, Some(pb::server_message::Kind::Finished(_)))),
                "the match is not finished while the round winds down"
            );
        }

        let out = room.tick();
        assert!(out
            .to_all()
            .iter()
            .any(|m| matches!(m.kind, Some(pb::server_message::Kind::Finished(_)))));
        assert_eq!(room.phase(), Phase::Lobby);
    }

    #[test]
    fn a_finished_match_reopens_the_lobby() {
        let mut room = started_room(2);
        let host = room.players()[0].id;

        let mut win = cheat(pb::CheatOp::TeamWinMatch);
        win.team = 0;
        room.cheat(host, &win);
        room.tick();

        assert_eq!(room.phase(), Phase::Lobby);
        assert!(room.sim().is_none());
        assert!(room.players().iter().all(|p| !p.ready));
        assert!(room.join(None).is_ok(), "the lobby accepts players again");

        for id in room.players().iter().map(|p| p.id).collect::<Vec<_>>() {
            room.set_ready(id, true);
        }
        assert_eq!(
            room.phase(),
            Phase::Running,
            "the lobby can start a new match"
        );
    }

    #[test]
    fn a_finished_match_tells_the_players_who_stepped_out() {
        let mut room = started_room(2);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();
        room.set_match(ids[1], false);

        let mut win = cheat(pb::CheatOp::TeamWinMatch);
        win.team = 0;
        room.cheat(ids[0], &win);
        let out = room.tick();

        assert_eq!(room.phase(), Phase::Lobby);
        assert!(out
            .to_one(ids[1])
            .iter()
            .any(|msg| matches!(msg.kind, Some(pb::server_message::Kind::MatchStopped(_)))));
        assert!(out.to_one(ids[0]).is_empty());
    }

    #[test]
    fn rejoining_after_the_match_ended_returns_to_the_lobby() {
        let mut room = started_room(2);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();
        room.set_match(ids[1], false);

        let mut win = cheat(pb::CheatOp::TeamWinMatch);
        win.team = 0;
        room.cheat(ids[0], &win);
        room.tick();
        assert_eq!(room.phase(), Phase::Lobby);

        let out = room.set_match(ids[1], true);
        assert!(!room.is_detached(ids[1]));
        assert!(matches!(
            out.to_acting()[0].kind,
            Some(pb::server_message::Kind::MatchStopped(_))
        ));
        assert!(matches!(
            out.to_acting()[1].kind,
            Some(pb::server_message::Kind::Lobby(_))
        ));
    }

    /// A stale client may resync in the lobby; the room must answer with the
    /// lobby instead of panicking on the missing match.
    #[test]
    fn a_resync_in_the_lobby_returns_the_client_to_the_lobby() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (id, _) = room.join(None).unwrap();

        let out = room.resync(id);
        assert!(matches!(
            out.to_acting()[0].kind,
            Some(pb::server_message::Kind::MatchStopped(_))
        ));
        assert!(matches!(
            out.to_acting()[1].kind,
            Some(pb::server_message::Kind::Lobby(_))
        ));
    }

    #[test]
    fn a_resync_while_running_returns_a_snapshot() {
        let mut room = started_room(2);
        let id = room.players()[0].id;

        let out = room.resync(id);
        assert!(matches!(
            out.to_acting()[0].kind,
            Some(pb::server_message::Kind::Snapshot(_))
        ));
    }

    #[test]
    fn a_latency_report_sets_the_hit_rewind() {
        let mut room = started_room(2);
        let guest = room.players()[1].id;
        room.handle(guest, &latency_report(150));
        room.tick();
        let (slot, _) = room.slots_of(guest).unwrap();
        let lag = room.sim().unwrap().lag_ticks(slot);
        assert!((6..=8).contains(&lag), "rewind was {lag} ticks");
    }

    #[test]
    fn a_latency_report_rewinds_the_jitter_tail() {
        let mut room = started_room(2);
        let guest = room.players()[1].id;
        room.handle(
            guest,
            &pb::ClientMessage {
                kind: Some(pb::client_message::Kind::LatencyReport(pb::LatencyReport {
                    ms: 100,
                    interp: 2,
                    jitter: 100,
                })),
            },
        );
        room.tick();
        let (slot, _) = room.slots_of(guest).unwrap();
        let lag = room.sim().unwrap().lag_ticks(slot);
        assert!(lag >= 9, "rewind was {lag} ticks");
    }

    #[test]
    fn an_absurd_latency_report_caps_the_rewind() {
        let mut room = started_room(2);
        let guest = room.players()[1].id;
        room.handle(
            guest,
            &pb::ClientMessage {
                kind: Some(pb::client_message::Kind::LatencyReport(pb::LatencyReport {
                    ms: u32::MAX - 1,
                    interp: u32::MAX,
                    jitter: u32::MAX,
                })),
            },
        );
        room.tick();
        let (slot, _) = room.slots_of(guest).unwrap();
        let capped = tunneler_core::sim::MAX_LAG_TICKS;
        assert_eq!(room.sim().unwrap().lag_ticks(slot) as usize, capped);
    }

    #[test]
    fn a_report_without_interpolation_does_not_rewind() {
        let mut room = started_room(2);
        let guest = room.players()[1].id;
        room.handle(
            guest,
            &pb::ClientMessage {
                kind: Some(pb::client_message::Kind::LatencyReport(pb::LatencyReport {
                    ms: 100,
                    interp: 0,
                    jitter: 0,
                })),
            },
        );
        room.tick();
        let (slot, _) = room.slots_of(guest).unwrap();
        let lag = room.sim().unwrap().lag_ticks(slot);
        assert_eq!(lag, 4, "an interpolation-off client rewound {lag} ticks");
    }

    #[test]
    fn a_round_hold_does_not_queue_future_inputs() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.run_mut().hold_ticks = ROUND_HOLD_TICKS;
        let at = room.sim().unwrap().tick;
        room.set_input_at(host, &[8], at + 10);
        assert_eq!(
            room.run().slots[0].desired,
            8,
            "the hold sees the current button"
        );
        assert!(
            room.run().slots[0].scheduled.is_empty(),
            "a held tick must not replay into the next round"
        );
    }
}
