use super::*;
use crate::token::*;
use crate::wire::*;

const GOODBOY_NAME: &str = "GBOT";

fn count_teams(sizes: &mut [usize], teams: impl IntoIterator<Item = u32>) {
    for team in teams {
        if let Some(size) = sizes.get_mut(team as usize) {
            *size += 1;
        }
    }
}

impl Room {
    /// Assign every tank a team, walking the human slots then the AI seats and
    /// calling `team` with each slot's index.
    pub(crate) fn assign_teams(&mut self, team: impl Fn(usize) -> u32) {
        let mut slot = 0;
        for p in &mut self.players {
            for k in 0..p.locals as usize {
                p.teams[k] = team(slot);
                slot += 1;
            }
        }
        for seat in &mut self.bots {
            seat.team = team(slot);
            slot += 1;
        }
        for seat in &mut self.entrants {
            seat.team = team(slot);
            slot += 1;
        }
    }
    /// Add a newcomer or reattach a reconnecting player (matching `token`). A
    /// newcomer starts with one tank; `set_locals` grows it.
    #[cfg(test)]
    pub fn join(&mut self, token: Option<&str>) -> Result<(u32, Outcome), String> {
        self.join_as(token, 1)
    }
    /// Join with a chosen number of local tanks. Zero spectates: no slot is
    /// claimed and a running match is not disturbed.
    pub fn join_as(&mut self, token: Option<&str>, locals: u32) -> Result<(u32, Outcome), String> {
        let join_token = token.filter(|t| !t.is_empty());
        if let Some(token) = join_token {
            if let Some(p) = self.players.iter_mut().find(|p| p.token == token) {
                p.connected = true;
                p.detached = false;
                p.gone_at = None;
                let missed_match_end = std::mem::take(&mut p.missed_match_end);
                let id = p.id;
                let token = p.token.clone();
                if self.host_id.is_none()
                    || self.previous_host_token.as_deref() == Some(token.as_str())
                {
                    self.host_id = Some(id);
                    self.previous_host_token = None;
                }
                let mut out = Outcome::default();
                out.acting(welcome(id, &self.code, &token, self.factory.is_some()));
                if self.running.is_some() {
                    out.0
                        .extend(self.catch_up().into_iter().map(|m| (Recipients::Acting, m)));
                } else {
                    if missed_match_end {
                        out.acting(match_stopped());
                    }
                    out.acting(self.bot_debug_message());
                }
                out.all(self.lobby_message());
                return Ok((id, out));
            }
        }

        let taken = self.slot_count();
        if locals > 0 && taken >= MAX_TANKS {
            return Err("room is full".into());
        }

        let locals = (locals as usize).min(MAX_TANKS.saturating_sub(taken));
        let id = self.next_id;
        self.next_id += 1;
        let token = random_token();
        let names = (0..locals).map(|k| default_name(id, k)).collect();
        let mut used: Vec<u32> = self
            .players
            .iter()
            .filter(|p| p.connected)
            .flat_map(|p| p.teams.iter().copied())
            .chain(self.bots.iter().map(|b| b.team))
            .chain(self.entrants.iter().map(|b| b.team))
            .collect();
        let teams: Vec<u32> = (0..locals)
            .map(|k| match self.active_join_teams() {
                Some(count) => ((taken + k) as u32) % count,
                None => {
                    let team = (0..=taken as u32)
                        .find(|team| !used.contains(team))
                        .unwrap_or(taken as u32);
                    used.push(team);
                    team
                }
            })
            .collect();
        let colors = vec![AUTO_COLOR; locals];
        let at = self.human_slots();
        self.players.push(Player {
            id,
            names,
            ready: false,
            connected: true,
            token: token.clone(),
            locals: locals as u32,
            teams: teams.clone(),
            colors,
            detached: false,
            gone_at: None,
            missed_match_end: false,
        });

        if !teams.is_empty() {
            if let Some(run) = self.running.as_mut() {
                for (k, &team) in teams.iter().enumerate() {
                    run.insert_tank(at + k, team as u8, AUTO_COLOR as u8);
                }
                self.refresh_bots();
            }
        }

        if self.host_id.is_none()
            || (join_token.is_some() && join_token == self.previous_host_token.as_deref())
        {
            self.host_id = Some(id);
            self.previous_host_token = None;
        }

        let mut out = Outcome::default();
        out.acting(welcome(id, &self.code, &token, self.factory.is_some()));
        if let Some(run) = &self.running {
            out.all(self.snapshot_message());
            out.all(self.lobby_message());
            if run.paused {
                out.all(paused(true, run.pause_silent));
            }
            if run.hold_ticks > 0 {
                out.all(round_hold(run.hold_ticks));
            }
            out.all(self.bot_debug_message());
        } else {
            out.acting(self.bot_debug_message());
            out.all(self.lobby_message());
        }
        Ok((id, out))
    }
    /// The host removing a player from the running match. Its tanks leave with
    /// it, and the seats after it shift down.
    pub(crate) fn kick(&mut self, id: u32, target: u32) -> Outcome {
        if self.running.is_none() || self.host() != Some(id) || target == id {
            return Outcome::default();
        }
        let Some(index) = self.players.iter().position(|p| p.id == target) else {
            return Outcome::default();
        };
        let Some((first, locals)) = self.slots_of(target) else {
            return Outcome::default();
        };
        let token = self.players[index].token.clone();
        if let Some(run) = self.running.as_mut() {
            for _ in 0..locals {
                run.remove_tank(first);
            }
        }
        self.players.remove(index);
        if self.previous_host_token.as_deref() == Some(token.as_str()) {
            self.previous_host_token = None;
        }
        self.refresh_bots();
        let mut out = self.lobby_or_snapshot();
        out.one(target, kicked());
        out
    }
    pub fn leave(&mut self, id: u32) -> Outcome {
        let Some(pos) = self.players.iter().position(|p| p.id == id) else {
            return Outcome::default();
        };
        let was_host = self.host_id == Some(id);
        let host_token = self.players[pos].token.clone();
        self.players[pos].connected = false;
        self.players[pos].ready = false;
        self.stop_tanks(id);
        if let Some(run) = self.running.as_mut() {
            run.latencies.remove(&id);
        }
        if self.running.is_none() {
            self.players[pos].gone_at = Some(now_nanos());
        }
        if was_host {
            self.previous_host_token = Some(host_token);
            self.host_id = self.players.iter().find(|p| p.connected).map(|p| p.id);
        }
        if self.is_empty() {
            self.bot_debug = false;
        }
        self.lobby_update()
    }
    pub fn set_ready(&mut self, id: u32, ready: bool) -> Outcome {
        let Some(p) = self.players.iter_mut().find(|p| p.id == id) else {
            return Outcome::default();
        };
        p.ready = ready;
        self.lobby_update()
    }
    /// The player a lobby edit concerns: self, anyone when the host asks, else
    /// nobody (`None` denies the edit).
    pub(crate) fn target(&self, id: u32, player: u32) -> Option<u32> {
        if player == 0 || player == id {
            Some(id)
        } else if self.host() == Some(id) {
            Some(player)
        } else {
            None
        }
    }
    /// A player setting the team and colour of each of its own tanks, or the
    /// host setting someone else's (`player`).
    pub fn configure(&mut self, id: u32, player: u32, teams: &[u32], colors: &[u32]) -> Outcome {
        let Some(target) = self.target(id, player) else {
            return Outcome::default();
        };
        let count = self.active_teams();
        let Some(p) = self.players.iter_mut().find(|p| p.id == target) else {
            return Outcome::default();
        };
        for k in 0..p.locals as usize {
            if let Some(&team) = teams.get(k) {
                p.teams[k] = team.min(count - 1);
            }
            if let Some(&color) = colors.get(k) {
                p.colors[k] = color.min(AUTO_COLOR);
            }
        }
        if self.running.is_none() {
            return self.lobby_update();
        }
        let Some((first, _)) = self.slots_of(target) else {
            return Outcome::default();
        };
        let seats: Vec<(u8, u8)> = self
            .players
            .iter()
            .find(|p| p.id == target)
            .map(|p| {
                p.teams
                    .iter()
                    .zip(p.colors.iter())
                    .map(|(&team, &color)| (team as u8, color.min(AUTO_COLOR) as u8))
                    .collect()
            })
            .unwrap_or_default();
        if let Some(run) = self.running.as_mut() {
            for (k, &(team, color)) in seats.iter().enumerate() {
                let slot = first + k;
                run.sim.set_team(slot, team);
                if let Some(cell) = run.sim.config.colors.get_mut(slot) {
                    *cell = color;
                }
            }
        }
        self.lobby_or_snapshot()
    }
    /// The host picking how many teams the tanks are split into. A tank on a
    /// team that no longer exists moves to the smallest remaining team.
    pub fn set_team_count(&mut self, id: u32, teams: u32) -> Outcome {
        if !self.host_in_lobby(id) {
            return Outcome::default();
        }
        let teams = teams.clamp(MIN_TANKS as u32, MAX_TANKS as u32);
        self.teams = Some(teams);
        self.fit_teams(teams);
        self.lobby_update()
    }
    pub(crate) fn fit_teams(&mut self, teams: u32) {
        let mut sizes = self.team_sizes(teams, |_, _| false);
        let mut move_team = |team: &mut u32| {
            if *team >= teams {
                let pick = Self::smallest_team(&sizes);
                *team = pick as u32;
                sizes[pick] += 1;
            }
        };
        for p in &mut self.players {
            for team in &mut p.teams {
                move_team(team);
            }
        }
        for seat in self.bots.iter_mut().chain(self.entrants.iter_mut()) {
            move_team(&mut seat.team);
        }
    }
    /// The host picking how many AI tanks the room fields. The AI tanks follow
    /// every human tank; a newly added one joins the smallest team.
    pub fn set_bots(&mut self, id: u32, count: u32) -> Outcome {
        if self.factory.is_none() || self.host() != Some(id) {
            return Outcome::default();
        }
        let max = MAX_TANKS.saturating_sub(self.human_slots() + self.entrants.len()) as u32;
        let old = self.bots.len();
        let added = count.min(max) as usize;
        let mut sizes = self.team_sizes(self.active_teams(), |_, _| false);
        if added > old {
            let mut used = self.slot_names();
            for _ in old..added {
                let name = unique_name(GOODBOY_NAME, &mut used);
                self.bots.push(Seat {
                    team: 0,
                    color: AUTO_COLOR,
                    name,
                    driver: Driver::Goodboy,
                    source: String::new(),
                });
            }
            sizes.resize(self.active_teams() as usize, 0);
            for seat in &mut self.bots[old..] {
                let pick = Self::smallest_team(&sizes);
                seat.team = pick as u32;
                sizes[pick] += 1;
            }
        } else {
            self.bots.truncate(added);
            if self.running.is_none() && self.teams.is_none() {
                self.fit_teams(self.active_teams());
            }
        }
        let human = self.human_slots();
        if let Some(run) = self.running.as_mut() {
            for k in old..added {
                let seat = &self.bots[k];
                run.insert_tank(human + k, seat.team as u8, seat.color as u8);
            }
            for _ in added..old {
                run.remove_tank(human + added);
            }
            self.refresh_bots();
            return self.lobby_or_snapshot();
        }
        self.lobby_update()
    }
    /// The host setting one computer tank's team and colour. In-process seats
    /// come first, then the outside ones.
    pub fn configure_bot(&mut self, id: u32, index: u32, team: u32, color: u32) -> Outcome {
        if self.host() != Some(id) {
            return Outcome::default();
        }
        let count = self.active_teams();
        let team = team.min(count - 1);
        let color = color.min(AUTO_COLOR);
        let index = index as usize;
        let first = self.human_slots();
        let (seat, slot) = if index < self.bots.len() {
            (self.bots.get_mut(index), first + index)
        } else {
            let external = index - self.bots.len();
            (
                self.entrants.get_mut(external),
                first + self.bots.len() + external,
            )
        };
        let Some(seat) = seat else {
            return Outcome::default();
        };
        seat.team = team;
        seat.color = color;
        if let Some(run) = self.running.as_mut() {
            run.sim.set_team(slot, team as u8);
            if let Some(cell) = run.sim.config.colors.get_mut(slot) {
                *cell = color as u8;
            }
            return self.lobby_or_snapshot();
        }
        self.lobby_update()
    }

    /// The host replacing the computer seats from the server's entrant catalog:
    /// `goodboy` in-process seats, then the named ones that run outside the
    /// room. A seat that stays keeps its team, colour and name.
    pub fn set_seats(&mut self, id: u32, goodboy: u32, external: &[String]) -> Outcome {
        if !self.host_in_lobby(id) {
            return Outcome::default();
        }
        let goodboy = if self.factory.is_some() { goodboy } else { 0 };
        let room = MAX_TANKS.saturating_sub(self.human_slots());
        let external = &external[..external.len().min(room)];
        let goodboy = (goodboy as usize).min(room.saturating_sub(external.len()));
        let target: Vec<(Driver, String)> = (0..goodboy)
            .map(|_| (Driver::Goodboy, String::new()))
            .chain(external.iter().map(|name| (Driver::External, name.clone())))
            .collect();
        let old: Vec<Seat> = self.bots.iter().chain(&self.entrants).cloned().collect();
        let mut taken = vec![false; old.len()];
        let mut used: Vec<String> = self
            .players
            .iter()
            .flat_map(|p| p.names.iter().cloned())
            .collect();
        let mut next: Vec<Seat> = Vec::new();
        let mut fresh = vec![false; target.len()];
        for (index, (driver, source)) in target.iter().enumerate() {
            let found = old.iter().enumerate().position(|(slot, seat)| {
                !taken[slot] && seat.driver == *driver && seat.source == *source
            });
            if let Some(found) = found {
                taken[found] = true;
                used.push(old[found].name.clone());
                next.push(old[found].clone());
            } else {
                let label = match driver {
                    Driver::Human | Driver::External => source.as_str(),
                    Driver::Goodboy => GOODBOY_NAME,
                };
                let name = unique_name(label, &mut used);
                fresh[index] = true;
                next.push(Seat {
                    team: 0,
                    color: AUTO_COLOR,
                    name,
                    driver: *driver,
                    source: source.clone(),
                });
            }
        }

        let total = self.human_slots() + next.len();
        let teams = self.teams.map_or(total, |teams| teams as usize);
        let mut sizes = vec![0usize; teams];
        count_teams(
            &mut sizes,
            self.players.iter().flat_map(|p| p.teams.iter().copied()),
        );
        let kept = next.iter().zip(&fresh).filter(|(_, &fresh)| !fresh);
        count_teams(&mut sizes, kept.map(|(seat, _)| seat.team));
        for index in (0..next.len()).filter(|&index| fresh[index]) {
            let team = Self::smallest_team(&sizes);
            next[index].team = team as u32;
            sizes[team] += 1;
        }

        self.bots = next[..goodboy].to_vec();
        self.entrants = next[goodboy..].to_vec();
        self.fit_teams(self.team_count());
        self.lobby_update()
    }
    /// Tank count per team, leaving out the tanks `skip` names by player id and
    /// slot.
    pub(crate) fn team_sizes(&self, teams: u32, skip: impl Fn(u32, usize) -> bool) -> Vec<usize> {
        let mut sizes = vec![0usize; teams as usize];
        let humans = self.players.iter().flat_map(|p| {
            let id = p.id;
            let skip = &skip;
            p.teams
                .iter()
                .enumerate()
                .filter(move |&(k, _)| !skip(id, k))
                .map(|(_, &team)| team)
        });
        count_teams(&mut sizes, humans);
        count_teams(
            &mut sizes,
            self.bots.iter().chain(&self.entrants).map(|seat| seat.team),
        );
        sizes
    }
    pub(crate) fn smallest_team(sizes: &[usize]) -> usize {
        (0..sizes.len()).min_by_key(|&t| sizes[t]).unwrap_or(0)
    }
    /// The host spreading the tanks over the teams at random.
    pub fn randomize_teams(&mut self, id: u32) -> Outcome {
        if !self.host_in_lobby(id) {
            return Outcome::default();
        }
        let tanks = self.slot_count();
        if tanks == 0 {
            return Outcome::default();
        }
        let teams = self.team_count();
        let mut rng = time_rng();
        let mut order: Vec<usize> = (0..tanks).collect();
        for i in (1..tanks).rev() {
            order.swap(i, rng.below((i + 1) as u32) as usize);
        }
        let mut assigned = vec![0u32; tanks];
        let offset = rng.below(teams) as usize;
        for (rank, &slot) in order.iter().enumerate() {
            assigned[slot] = ((rank + offset) % teams as usize) as u32;
        }
        self.assign_teams(|slot| assigned[slot]);
        self.lobby_update()
    }
    /// A client changing how many local tanks it drives.
    pub fn set_locals(&mut self, id: u32, locals: u32) -> Outcome {
        if self.running.is_some() {
            return Outcome::default();
        }
        let others: usize = self
            .players
            .iter()
            .filter(|p| p.id != id)
            .map(|p| p.locals as usize)
            .sum::<usize>()
            + self.bots.len()
            + self.entrants.len();
        let most = MAX_TANKS.saturating_sub(others);
        let locals = (locals as usize).min(most);
        let Some(p) = self.players.iter_mut().find(|p| p.id == id) else {
            return Outcome::default();
        };
        let old = p.locals as usize;
        p.locals = locals as u32;
        p.teams.resize(locals, 0);
        p.colors.resize(locals, AUTO_COLOR);
        p.names.truncate(locals);
        for k in p.names.len()..locals {
            p.names.push(default_name(id, k));
        }
        if locals > old {
            self.fill_new_teams(id, old);
        } else if self.teams.is_none() {
            self.fit_teams(self.team_count());
        }
        self.lobby_update()
    }
    /// Rename one local tank of a player. Anyone may rename its own tanks; the
    /// host may rename anyone's.
    pub fn set_name(&mut self, id: u32, player: u32, slot: u32, name: &str) -> Outcome {
        let Some(target) = self.target(id, player) else {
            return Outcome::default();
        };
        let Some(p) = self.players.iter_mut().find(|p| p.id == target) else {
            return Outcome::default();
        };
        let Some(cell) = p.names.get_mut(slot as usize) else {
            return Outcome::default();
        };
        *cell = clean_name(name, target, slot as usize);
        Outcome::broadcast_to_all(self.lobby_message())
    }
    /// The host appointing another connected player as host. An appointment
    /// cancels the departed host's claim.
    pub fn set_host(&mut self, id: u32, target: u32) -> Outcome {
        if self.host() != Some(id) {
            return Outcome::default();
        }
        if !self.players.iter().any(|p| p.id == target && p.connected) {
            return Outcome::default();
        }
        self.host_id = Some(target);
        self.previous_host_token = None;
        Outcome::broadcast_to_all(self.lobby_message())
    }
    /// The host telling everyone the lobby moved to another room.
    pub fn room_moved(&self, id: u32, moved: &pb::RoomMoved) -> Outcome {
        if !self.host_in_lobby(id) {
            return Outcome::default();
        }
        Outcome::broadcast_to_all(pb::ServerMessage {
            kind: Some(pb::server_message::Kind::RoomMoved(moved.clone())),
        })
    }
    pub(crate) fn fill_new_teams(&mut self, id: u32, from: usize) {
        let mut sizes = self.team_sizes(self.active_teams(), |pid, k| pid == id && k >= from);
        let Some(p) = self.players.iter_mut().find(|p| p.id == id) else {
            return;
        };
        for k in from..p.teams.len() {
            let team = Self::smallest_team(&sizes);
            p.teams[k] = team as u32;
            sizes[team] += 1;
        }
    }
    /// Drop the finished match and reopen the lobby, keeping every seat with its
    /// team and colour; disconnected players start their grace period. Ready flags clear
    /// so the next match needs everyone to ready up.
    pub(crate) fn reopen_lobby(&mut self) {
        self.end_match();
        self.config.rules.seed = now_nanos() & 0xffff_ffff;
        if self.teams.is_none() {
            self.fit_teams(self.team_count());
        }
        for p in &mut self.players {
            p.detached = false;
            p.ready = false;
            if !p.connected {
                p.gone_at = Some(now_nanos());
                p.missed_match_end = true;
            }
        }
    }
    /// Drop the lobby seats whose grace period ran out.
    pub(crate) fn expire_lobby(&mut self) -> Outcome {
        let deadline = now_nanos().saturating_sub(LOBBY_GRACE_MS * 1_000_000);
        let expired = |p: &Player| p.gone_at.is_some_and(|at| at <= deadline);
        if !self.players.iter().any(expired) {
            return Outcome::default();
        }
        self.players.retain(|p| !expired(p));
        if self.teams.is_none() {
            self.fit_teams(self.team_count());
        }
        Outcome::broadcast_to_all(self.lobby_message())
    }
    pub(crate) fn ready_check(&mut self) -> Outcome {
        if self.running.is_some() {
            return Outcome::default();
        }
        let mut seated = self
            .players
            .iter()
            .filter(|p| p.connected && p.locals > 0)
            .peekable();
        if !self.can_start() || seated.peek().is_none() || !seated.all(|p| p.ready) {
            return Outcome::default();
        }
        self.start()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::*;

    #[test]
    fn a_room_without_ai_offers_and_seats_no_bots() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, out) = room.join(None).unwrap();
        let Some(pb::server_message::Kind::Welcome(welcome)) = &out.to_acting()[0].kind else {
            panic!("expected a welcome");
        };
        assert!(!welcome.ai);
        room.set_bots(host, 1);
        room.set_seats(host, 1, &[]);
        assert!(room.bots.is_empty());
    }

    #[test]
    fn a_spectator_needs_no_seat_and_no_ready() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        let (c, _) = room.join_as(None, 0).unwrap();
        assert_eq!(room.slot_count(), 2, "a spectator claims no tank slot");
        assert_eq!(room.players()[2].locals, 0);
        assert_eq!(room.slots_of(c), Some((2, 0)));

        room.set_ready(a, true);
        room.set_ready(b, true);
        assert_eq!(
            room.phase(),
            Phase::Running,
            "the spectator's untouched ready flag does not block the start"
        );
    }

    #[test]
    fn a_client_can_switch_to_spectating() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        let (c, _) = room.join(None).unwrap();
        room.set_locals(c, 0);
        assert_eq!(room.slot_count(), 2);
        assert_eq!(room.players()[2].locals, 0);

        room.set_ready(a, true);
        room.set_ready(b, true);
        assert_eq!(room.phase(), Phase::Running);
    }

    #[test]
    fn a_spectator_joins_a_running_match_without_a_tank() {
        let mut room = started_room(2);
        let before = room.slot_count();
        room.join_as(None, 0).unwrap();
        assert_eq!(room.slot_count(), before);
        assert_eq!(room.sim().unwrap().tanks.len(), before);
    }

    #[test]
    fn bots_join_the_slots_and_teams() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.set_bots(host, 2);
        assert_eq!(room.slot_count(), 3);
        room.start_match(host);
        let sim = room.sim().unwrap();
        assert_eq!(sim.tanks.len(), 3);
        assert_eq!(sim.config.bot_mask(), 0b110);
    }

    /// An outside seat is a full tank in the match, but the in-process bot must
    /// not also drive it, and the client must not run it from `config.bots`.
    #[test]
    fn outside_seats_are_driven_by_their_inputs_only() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.set_seats(host, 1, &["bot1".into(), "bot1".into()]);
        assert_eq!(room.external_seats().len(), 2);
        assert_eq!(room.slot_names()[1], "GBOT");
        assert_eq!(room.slot_names()[2], "bot1");
        assert_eq!(
            room.slot_names()[3],
            "bot1-2",
            "duplicate names get a suffix"
        );

        room.set_seats(host, 1, &["bot1".into()]);
        assert_eq!(room.slot_names()[2], "bot1", "reselecting keeps the name");
        room.set_seats(host, 1, &["bot1".into(), "bot1".into()]);

        room.set_ready(host, true);
        assert_eq!(room.phase(), Phase::Running);
        let sim = room.sim().unwrap();
        assert_eq!(
            sim.config.bot_mask(),
            0b1110,
            "outside seats take direct input like the in-process seat"
        );
        assert_eq!(
            sim.config.team_of_tank,
            vec![0, 1, 2, 3],
            "a free-for-all gives every seat its own team"
        );

        let slot = room.external_seats()[0].0;
        let start = room.sim().unwrap().tanks[slot].x;
        room.set_external_input(0, tunneler_core::input::BTN_RIGHT);
        for _ in 0..64 {
            room.tick();
        }
        assert!(
            room.sim().unwrap().tanks[slot].x > start,
            "the outside seat ignored its input"
        );
    }

    /// A browser-hosted room has no catalog, so `SetEntrants` seats the
    /// in-process bots instead of silently doing nothing.
    #[test]
    fn a_peer_room_seats_set_entrants_as_in_process_bots() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.handle(
            host,
            &pb::ClientMessage {
                kind: Some(pb::client_message::Kind::SetEntrants(pb::SetEntrants {
                    names: vec!["goodboy".into(), "goodboy".into()],
                })),
            },
        );
        assert_eq!(room.slot_count(), 3);
        room.set_ready(host, true);
        let config = &room.sim().unwrap().config;
        assert_eq!(
            config.drivers,
            vec![Driver::Human, Driver::Goodboy, Driver::Goodboy]
        );
    }

    #[test]
    fn reseating_keeps_a_seats_team_and_colour() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.set_seats(host, 1, &[]);
        room.configure_bot(host, 0, 0, 3);

        room.set_seats(host, 2, &[]);
        assert_eq!(room.bots[0].team, 0);
        assert_eq!(room.bots[0].color, 3, "the first seat keeps its colour");
    }

    #[test]
    fn a_bot_can_be_moved_and_recoloured() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.set_bots(host, 2);
        room.set_team_count(host, 2);
        room.configure_bot(host, 1, 0, 3);
        room.start_match(host);
        let sim = room.sim().unwrap();
        // Slots 1 and 2 are the bots; the second one now wears team 0, colour 3.
        assert_eq!(sim.config.team_of_tank[2], 0);
        assert_eq!(sim.config.colors[2], 3);
    }

    #[test]
    fn bots_are_capped_at_the_tank_limit() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.set_bots(host, 99);
        assert_eq!(room.slot_count(), MAX_TANKS);
        assert!(room.join(None).is_err(), "a full room should refuse a join");
    }

    #[test]
    fn starts_only_when_everyone_is_ready() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        room.set_ready(a, true);
        assert_eq!(room.phase(), Phase::Lobby, "one player is not enough");
        let (b, out) = room.join(None).unwrap();
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::Lobby(_))
        ));
        room.set_ready(a, true);
        room.set_ready(b, false);
        assert_eq!(room.phase(), Phase::Lobby);
        room.set_ready(b, true);
        assert_eq!(room.phase(), Phase::Running);
    }

    #[test]
    fn a_room_with_only_bots_waits_in_the_lobby() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        room.set_bots(host, 2);
        room.leave(host);
        assert_eq!(room.phase(), Phase::Lobby);
    }

    #[test]
    fn a_player_sees_a_welcome_with_a_token() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (_, out) = room.join(None).unwrap();
        match &out.to_acting()[0].kind {
            Some(pb::server_message::Kind::Welcome(w)) => {
                assert_eq!(w.room, "TEST");
                assert!(!w.token.is_empty());
            }
            other => panic!("expected welcome, got {other:?}"),
        }
    }

    #[test]
    fn reconnecting_with_a_token_reuses_the_same_slot() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, out) = room.join(None).unwrap();
        let a_token = welcome_token(&out);
        let (b, _) = room.join(None).unwrap();
        room.set_ready(a, true);
        room.set_ready(b, true);
        assert_eq!(room.phase(), Phase::Running);

        room.leave(a);
        assert_eq!(room.players().iter().filter(|p| p.connected).count(), 1);

        let (again, out) = room.join(Some(&a_token)).unwrap();
        assert_eq!(again, a);
        assert_eq!(room.players().iter().filter(|p| p.connected).count(), 2);
        assert!(matches!(
            out.to_acting()[0].kind,
            Some(pb::server_message::Kind::Welcome(_))
        ));
        assert!(matches!(
            out.to_acting()[1].kind,
            Some(pb::server_message::Kind::Snapshot(_))
        ));
    }

    #[test]
    fn a_lobby_player_keeps_its_seat_across_a_dropped_socket() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        let (guest, out) = room.join(None).unwrap();
        let token = welcome_token(&out);
        room.set_name(guest, 0, 0, "ZED");
        room.set_ready(guest, true);

        room.leave(guest);
        assert_eq!(room.host(), Some(host));
        assert!(!room.players()[1].ready);

        let (again, _) = room.join(Some(&token)).unwrap();
        assert_eq!(again, guest);
        assert_eq!(room.players().len(), 2);
        assert_eq!(room.players()[1].names[0], "ZED");
        assert!(room.players()[1].connected);
    }

    #[test]
    fn a_lobby_seat_expires_after_the_grace_period() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        let (guest, _) = room.join(None).unwrap();
        room.leave(guest);
        room.tick();
        assert_eq!(room.players().len(), 2, "the seat is held during the grace");

        room.players[1].gone_at = Some(0);
        room.tick();
        assert_eq!(room.players().len(), 1);
        assert_eq!(room.players()[0].id, host);
    }

    #[test]
    fn a_joiner_lands_in_a_team_the_board_shows_while_a_dropped_seat_is_held() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        room.join(None).unwrap();
        room.join(None).unwrap();
        let (gone, _) = room.join(None).unwrap();
        room.leave(gone);
        let (fresh, _) = room.join(None).unwrap();
        let player = room.players().iter().find(|p| p.id == fresh).unwrap();
        assert!(player.teams[0] < room.team_count());
    }

    #[test]
    fn a_dropped_lobby_seat_does_not_let_a_match_start_short() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        let (guest, _) = room.join(None).unwrap();
        room.leave(guest);
        room.set_ready(host, true);
        assert_eq!(room.phase(), Phase::Lobby);
        assert!(room.start_match(host).to_all().is_empty());
        assert_eq!(room.phase(), Phase::Lobby);
    }

    #[test]
    fn a_lobby_reconnect_is_not_told_a_match_stopped() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        room.join(None).unwrap();
        let (guest, out) = room.join(None).unwrap();
        let token = welcome_token(&out);
        room.leave(guest);
        let (_, out) = room.join(Some(&token)).unwrap();
        assert!(!out
            .to_acting()
            .iter()
            .any(|m| matches!(m.kind, Some(pb::server_message::Kind::MatchStopped(_)))));
    }

    #[test]
    fn a_player_reconnecting_after_the_match_ended_is_told_so() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let guest = room.players()[1].id;
        let token = room.players()[1].token.clone();
        room.leave(guest);
        room.stop_match(host);

        let (again, out) = room.join(Some(&token)).unwrap();
        assert_eq!(again, guest);
        assert!(matches!(
            out.to_acting()[1].kind,
            Some(pb::server_message::Kind::MatchStopped(_))
        ));
    }

    #[test]
    fn a_splitscreen_host_owns_consecutive_slots() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(4));
        let (host, _) = room.join(None).unwrap();
        room.set_locals(host, 2);
        let (friend, _) = room.join(None).unwrap();
        assert_eq!(room.slot_count(), 3);
        room.set_ready(host, true);
        room.set_ready(friend, true);
        assert_eq!(room.sim().unwrap().config.teams, 3);

        room.set_input(host, &[1, 2]);
        room.set_input(friend, &[3]);
        let out = room.tick();
        let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone() else {
            panic!("expected inputs");
        };
        assert_eq!(
            inputs.buttons,
            vec![1, 2, 3],
            "each local tank gets its own input value"
        );
    }

    #[test]
    fn a_reconnect_keeps_a_hosts_extra_tanks() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(4));
        let (host, out) = room.join(None).unwrap();
        let token = welcome_token(&out);
        room.set_locals(host, 3);
        let (friend, _) = room.join(None).unwrap();
        room.set_ready(host, true);
        room.set_ready(friend, true);
        room.leave(host);

        let (again, _) = room.join(Some(&token)).unwrap();
        assert_eq!(again, host);
        assert_eq!(
            room.slot_count(),
            4,
            "the rejoining host still owns its three tanks"
        );
    }

    #[test]
    fn a_leaving_player_stops_all_of_its_tanks() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(4));
        let (host, _) = room.join(None).unwrap();
        room.set_locals(host, 2);
        let (friend, _) = room.join(None).unwrap();
        room.set_ready(host, true);
        room.set_ready(friend, true);
        room.set_input(host, &[8, 8]);
        room.set_input(friend, &[4]);
        room.leave(host);

        let out = room.tick();
        let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone() else {
            panic!("expected inputs");
        };
        assert_eq!(inputs.buttons, vec![0, 0, 4]);
    }

    #[test]
    fn a_new_match_gets_a_new_seed() {
        let mut room = started_room(2);
        let first = room.sim().unwrap().config.rules.seed;
        let host = room.players()[0].id;
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();

        room.stop_match(host);
        assert_ne!(room.config.rules.seed, first);
        for id in ids {
            room.set_ready(id, true);
        }
        assert_eq!(room.phase(), Phase::Running);
        assert_eq!(
            room.sim().unwrap().config.rules.seed,
            room.config.rules.seed
        );
        assert_ne!(room.sim().unwrap().config.rules.seed, first);
    }

    /// A seat held open for a reconnect survives the lobby but not the next
    /// match, which would otherwise field an idle ghost tank.
    #[test]
    fn a_disconnected_seat_does_not_survive_into_the_next_match() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let ghost = room.players()[1].id;
        room.leave(ghost);
        assert!(room.players().iter().any(|p| p.id == ghost));

        room.stop_match(host);
        assert_eq!(room.phase(), Phase::Lobby);
        assert_eq!(room.slot_count(), 2, "the lobby holds the seat");

        room.set_ready(host, true);
        let (joiner, _) = room.join(None).unwrap();
        room.set_ready(joiner, true);
        assert_eq!(room.phase(), Phase::Running);
        assert_eq!(
            room.sim().unwrap().tanks.len(),
            2,
            "only the connected players field tanks"
        );
    }

    #[test]
    fn the_host_kicks_a_player_and_its_tanks_leave() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        let (ghost, _) = room.join_as(None, 2).unwrap();
        let (last, _) = room.join(None).unwrap();
        room.set_bots(host, 1);
        for id in [host, ghost, last] {
            room.set_ready(id, true);
        }
        assert_eq!(room.phase(), Phase::Running);
        room.leave(ghost);
        assert_eq!(room.sim().unwrap().tanks.len(), 5);

        let mut kick = cheat(pb::CheatOp::RoomKick);
        kick.slot = ghost;
        let out = room.cheat(host, &kick);

        assert_eq!(room.players().len(), 2);
        assert_eq!(room.sim().unwrap().tanks.len(), 3);
        assert_eq!(room.slots_of(last), Some((1, 1)));
        assert_eq!(room.bot_slots(), vec![2]);
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::Snapshot(_))
        ));
        assert!(matches!(
            out.to_one(ghost)[0].kind,
            Some(pb::server_message::Kind::Kicked(_))
        ));
    }

    #[test]
    fn only_the_host_may_kick() {
        let mut room = started_room(3);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();
        let mut kick = cheat(pb::CheatOp::RoomKick);
        kick.slot = ids[2];

        let ignored = room.cheat(ids[1], &kick);
        assert!(ignored.0.is_empty());
        assert_eq!(room.players().len(), 3);
    }

    #[test]
    fn a_kicked_previous_host_cannot_reclaim_the_role() {
        let mut room = started_room(2);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();
        let token = room.players()[0].token.clone();
        room.leave(ids[0]);
        assert_eq!(room.host(), Some(ids[1]));

        let mut kick = cheat(pb::CheatOp::RoomKick);
        kick.slot = ids[0];
        room.cheat(ids[1], &kick);
        let (returned, _) = room.join(Some(&token)).unwrap();
        assert_ne!(returned, ids[1]);
        assert_eq!(room.host(), Some(ids[1]));
    }

    #[test]
    fn players_pick_each_tanks_team_and_colour() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        room.set_team_count(a, 2);
        room.configure(a, 0, &[0], &[3]);
        room.configure(b, 0, &[1], &[5]);
        room.set_ready(a, true);
        room.set_ready(b, true);

        let config = room.sim().unwrap().config.clone();
        assert_eq!(config.teams, 2);
        assert_eq!(config.team_of_tank, vec![0, 1]);
        assert_eq!(
            config.colors,
            vec![3, 5],
            "the chosen colours reach the sim"
        );
    }

    #[test]
    fn the_host_can_move_anyones_team_but_a_guest_cannot() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        room.set_team_count(a, 2);
        // Both start on their own team.
        assert_eq!(room.players()[0].teams, vec![0]);
        assert_eq!(room.players()[1].teams, vec![1]);

        room.configure(a, b, &[0], &[1]);
        assert_eq!(room.players()[1].teams, vec![0], "the host moved b");

        // A guest cannot move a.
        let ignored = room.configure(b, a, &[1], &[0]);
        assert!(
            ignored.to_all().is_empty(),
            "a guest cannot move someone else"
        );
        assert_eq!(room.players()[0].teams, vec![0], "a stayed put");

        // The host can still move itself the normal way.
        room.configure(a, 0, &[1], &[0]);
        assert_eq!(room.players()[0].teams, vec![1]);
    }

    #[test]
    fn the_host_can_rename_anyone_but_a_guest_cannot() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        room.set_locals(b, 2);
        assert_eq!(room.players()[1].names, vec!["PLAYER 2", "PLAYER 2 2"]);

        room.set_name(a, b, 1, "HOSTED");
        assert_eq!(
            room.players()[1].names,
            vec!["PLAYER 2", "HOSTED"],
            "the host renamed b's second tank, leaving the first"
        );

        let ignored = room.set_name(b, a, 0, "NOPE");
        assert!(
            ignored.to_all().is_empty(),
            "a guest cannot rename someone else"
        );
        assert_eq!(room.players()[0].names, vec!["PLAYER 1"]);

        room.set_name(b, 0, 0, "ME");
        assert_eq!(room.players()[1].names, vec!["ME", "HOSTED"], "self rename");
    }

    #[test]
    fn a_guest_cannot_set_the_team_count() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        room.set_team_count(a, 2);
        let ignored = room.set_team_count(b, 2);
        assert!(ignored.to_all().is_empty(), "only the host sets the teams");
    }

    #[test]
    fn empty_teams_do_not_block_the_start() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let ids: Vec<u32> = (0..3).map(|_| room.join(None).unwrap().0).collect();
        room.set_team_count(ids[0], 3);
        for id in &ids {
            room.configure(*id, 0, &[0], &[0]);
        }
        for id in &ids {
            room.set_ready(*id, true);
        }
        assert_eq!(room.phase(), Phase::Running);
        let config = &room.sim().unwrap().config;
        assert_eq!(config.teams, 3);
        assert_eq!(config.team_of_tank, vec![0, 0, 0]);
    }

    #[test]
    fn more_teams_than_tanks_hold_the_start() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.set_bots(host, 1);
        room.set_team_count(host, 3);
        assert_eq!(room.team_count(), 3, "three teams, two tanks");

        room.set_ready(host, true);
        assert_eq!(room.phase(), Phase::Lobby);
        assert!(room.start_match(host).to_all().is_empty());

        room.set_bots(host, 2);
        assert_eq!(room.phase(), Phase::Running);
    }

    #[test]
    fn shuffling_teams_spreads_the_tanks_evenly() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        room.set_locals(host, 3);
        room.set_bots(host, 6);
        room.set_team_count(host, 4);
        let mut seen: Vec<Vec<u32>> = Vec::new();
        for _ in 0..20 {
            room.randomize_teams(host);
            let sizes = room.team_sizes(room.active_teams(), |_, _| false);
            let (min, max) = (sizes.iter().min(), sizes.iter().max());
            assert!(max.unwrap() - min.unwrap() <= 1, "{sizes:?}");
            let teams: Vec<u32> = room
                .players()
                .iter()
                .flat_map(|p| p.teams.iter().copied())
                .chain(room.bots.iter().map(|b| b.team))
                .collect();
            if seen.iter().all(|previous| previous != &teams) {
                seen.push(teams);
            }
        }
        assert!(
            seen.len() > 1,
            "the shuffle should not always deal the same teams"
        );
    }

    #[test]
    fn adding_a_bot_keeps_the_existing_seats() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.set_team_count(host, 2);
        room.set_bots(host, 1);
        room.configure_bot(host, 0, 0, 3);

        room.set_bots(host, 2);
        assert_eq!(room.bots[0].team, 0);
        assert_eq!(room.bots[0].color, 3);
        assert_eq!(room.bots[1].team, 1);
    }

    #[test]
    fn a_free_for_all_leave_keeps_team_indices_in_range() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let ids: Vec<u32> = (0..3).map(|_| room.join(None).unwrap().0).collect();
        room.leave(ids[1]);
        let left: Vec<u32> = room.players().iter().map(|p| p.id).collect();
        for id in &left {
            room.set_ready(*id, true);
        }
        assert_eq!(room.phase(), Phase::Running);
        let mut teams = room.sim().unwrap().config.team_of_tank.clone();
        teams.sort();
        assert_eq!(teams, vec![0, 1]);
    }

    #[test]
    fn shrinking_a_free_for_all_local_roster_keeps_teams_in_range() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        room.set_locals(host, 3);
        room.configure(host, 0, &[2], &[0]);
        room.set_locals(host, 1);
        let (guest, _) = room.join(None).unwrap();

        room.set_ready(host, true);
        room.set_ready(guest, true);
        assert_eq!(room.phase(), Phase::Running);
        let mut teams = room.sim().unwrap().config.team_of_tank.clone();
        teams.sort();
        assert_eq!(teams, vec![0, 1]);
    }

    #[test]
    fn removing_a_bot_keeps_free_for_all_teams_in_range() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        room.set_bots(host, 2);
        room.configure_bot(host, 0, 2, 0);
        room.set_bots(host, 1);

        room.set_ready(host, true);
        assert_eq!(room.phase(), Phase::Running);
        let mut teams = room.sim().unwrap().config.team_of_tank.clone();
        teams.sort();
        assert_eq!(teams, vec![0, 1]);
    }

    #[test]
    fn a_new_bot_lands_on_an_empty_team() {
        let mut room = ai_room();
        let (host, _) = room.join(None).unwrap();
        let (guest, _) = room.join(None).unwrap();
        room.set_bots(host, 1);
        room.set_team_count(host, 3);
        room.configure(host, guest, &[0], &[0]);
        room.configure_bot(host, 0, 1, 0);

        room.set_bots(host, 2);
        assert_eq!(room.bots[0].team, 1);
        assert_eq!(room.bots[1].team, 2);
    }

    #[test]
    fn changing_the_team_count_keeps_seated_teams() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        room.join(None).unwrap();
        room.configure(a, 0, &[1], &[0]);
        room.configure(b, 0, &[1], &[0]);

        room.set_team_count(a, 3);
        assert_eq!(
            room.players()
                .iter()
                .map(|p| p.teams[0])
                .collect::<Vec<_>>(),
            vec![1, 1, 2]
        );

        room.set_team_count(a, 2);
        assert_eq!(
            room.players()
                .iter()
                .map(|p| p.teams[0])
                .collect::<Vec<_>>(),
            vec![1, 1, 0],
            "only the team that no longer exists moves"
        );
    }

    #[test]
    fn the_host_moves_on_and_reclaims_on_return() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, out) = room.join(None).unwrap();
        let a_token = welcome_token(&out);
        let (b, _) = room.join(None).unwrap();
        assert_eq!(room.host(), Some(a));

        room.leave(a);
        assert_eq!(room.host(), Some(b), "the other player takes over");

        let (again, _) = room.join(Some(&a_token)).unwrap();
        assert_eq!(again, a);
        assert_eq!(room.host(), Some(a), "the returning host reclaims");
    }

    #[test]
    fn the_host_can_appoint_another_host() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();

        let out = room.set_host(a, b);
        assert_eq!(room.host(), Some(b));
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::Lobby(_))
        ));
        assert!(
            room.set_team_count(a, 2).to_all().is_empty(),
            "the old host lost its power"
        );
        assert!(
            room.set_host(b, a).to_all().len() == 1,
            "the new host may appoint again"
        );
    }

    #[test]
    fn a_client_resizes_its_local_tanks() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        assert_eq!(room.slot_count(), 2);

        room.set_locals(a, 3);
        assert_eq!(room.slot_count(), 4);
        let a_player = room.players().iter().find(|p| p.id == a).unwrap();
        assert_eq!(a_player.locals, 3);
        assert_eq!(a_player.teams.len(), 3);

        room.set_locals(b, 99);
        assert_eq!(room.slot_count(), MAX_TANKS, "the room caps at MAX_TANKS");
    }

    #[test]
    fn the_host_can_start_before_everyone_is_ready() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();

        assert!(
            room.start_match(b).to_all().is_empty(),
            "only the host starts"
        );
        assert_eq!(room.phase(), Phase::Lobby);
        room.set_ready(a, true);
        room.start_match(a);
        assert_eq!(room.phase(), Phase::Running, "b was never ready");
    }

    #[test]
    fn a_guest_cannot_start_a_match() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();
        assert!(room.start_match(b).to_all().is_empty());
        assert_eq!(room.phase(), Phase::Lobby);
    }

    #[test]
    fn a_newcomer_joins_a_running_match() {
        let mut room = started_room(2);
        let (id, out) = room.join(None).unwrap();
        assert_eq!(room.slot_count(), 3);
        assert_eq!(room.sim().unwrap().tanks.len(), 3);
        assert!(matches!(
            &out.to_acting()[0].kind,
            Some(pb::server_message::Kind::Welcome(_))
        ));
        assert!(out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Snapshot(_)))));
        room.set_input(id, &[BTN_FIRE as u32]);
        assert_eq!(room.run().slots[2].desired, BTN_FIRE as u32);
        assert!(
            room.sim().unwrap().tanks[2].team < 2,
            "a live join must stay inside the bases the map has"
        );
    }

    #[test]
    fn bots_can_be_added_and_removed_mid_match() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        room.set_bots(host, 2);
        assert_eq!(room.slot_count(), 4);
        assert_eq!(room.sim().unwrap().tanks.len(), 4);
        assert_eq!(room.sim().unwrap().config.bot_mask(), 0b1100);
        room.set_bots(host, 0);
        assert_eq!(room.slot_count(), 2);
        assert_eq!(room.sim().unwrap().tanks.len(), 2);
        assert_eq!(room.sim().unwrap().config.bot_mask(), 0);
    }

    #[test]
    fn freezing_bots_stops_the_outside_seats() {
        let mut room = Room::new("TEST".into(), GameConfig::default_match(1));
        let (host, _) = room.join(None).unwrap();
        room.join(None).unwrap();
        room.set_seats(host, 0, &["bot".to_string()]);
        room.start_match(host);
        assert!(room.external_turn_due(4));
        room.set_external_input(0, tunneler_core::input::BTN_DOWN);

        let mut freeze = cheat(pb::CheatOp::SimFreezeBots);
        freeze.value = 1;
        room.cheat(host, &freeze);
        assert!(!room.external_turn_due(4));
        room.advance();
        let slot = room.human_slots() + room.bots.len();
        assert_eq!(room.run().slots[slot].desired, 0);
    }

    #[test]
    fn a_proboj_room_gives_three_respawns_per_bot() {
        let mut room = Room::new_proboj("TEST".into(), GameConfig::proboj_match(1));
        let (host, _) = room.join_as(None, 3).unwrap();
        let (guest, _) = room.join_as(None, 3).unwrap();
        room.configure(host, host, &[0, 0, 0], &[AUTO_COLOR; 3]);
        room.configure(host, guest, &[1, 1, 1], &[AUTO_COLOR; 3]);
        room.start_match(host);
        assert_eq!(room.sim().unwrap().config.rules.respawns_per_team, 9);
    }

    #[test]
    fn a_tank_can_change_team_mid_match() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let other = room.players()[1].id;
        room.configure(host, 0, &[1], &[AUTO_COLOR]);
        let sim = room.sim().unwrap();
        assert_eq!(sim.tanks[0].team, 1);
        assert_eq!(sim.config.team_of_tank[0], 1);
        room.configure(host, other, &[0], &[AUTO_COLOR]);
        let sim = room.sim().unwrap();
        assert_eq!(sim.tanks[1].team, 0);
    }

    #[test]
    fn the_team_count_is_frozen_while_running() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        assert!(room.set_team_count(host, 3).to_all().is_empty());
        assert_eq!(room.team_count(), 2);
    }

    #[test]
    fn a_finished_free_for_all_match_returns_to_free_for_all() {
        let mut room = started_room(3);
        let host = room.host().unwrap();
        room.stop_match(host);
        assert_eq!(room.phase(), Phase::Lobby);
        assert_eq!(room.teams, None);
        let (id, _) = room.join(None).unwrap();
        let player = room.players().iter().find(|p| p.id == id).unwrap();
        assert_eq!(player.teams, vec![3]);
    }

    #[test]
    fn a_live_team_cannot_outgrow_the_next_free_for_all_match() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        let (guest, _) = room.join(None).unwrap();
        room.set_bots(host, 1);
        room.set_ready(host, true);
        room.set_ready(guest, true);
        assert_eq!(room.phase(), Phase::Running);
        room.set_bots(host, 0);
        room.configure(guest, 0, &[2], &[AUTO_COLOR]);
        room.stop_match(host);
        let player = room.players().iter().find(|p| p.id == guest).unwrap();
        assert!(player.teams[0] < 2, "the lobby must fit the team back in");
        room.set_ready(host, true);
        room.set_ready(guest, true);
        assert_eq!(room.phase(), Phase::Running);
        assert_eq!(room.sim().unwrap().config.teams, 2);
    }

    #[test]
    fn only_the_host_announces_a_room_move_and_only_from_the_lobby() {
        let moved = pb::RoomMoved {
            room: "NEW".into(),
            peer: true,
        };
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let guest = room.players()[1].id;
        assert!(room.room_moved(host, &moved).0.is_empty());
        room.stop_match(host);
        assert!(room.room_moved(guest, &moved).0.is_empty());

        let out = room.room_moved(host, &moved);
        assert_eq!(out.0.len(), 1);
        assert!(matches!(
            &out.to_all()[0].kind,
            Some(pb::server_message::Kind::RoomMoved(m)) if *m == moved
        ));
    }
}
