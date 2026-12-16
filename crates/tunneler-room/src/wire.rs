use super::*;

pub(crate) fn paused(paused: bool, silent: bool) -> pb::ServerMessage {
    pb::ServerMessage {
        kind: Some(pb::server_message::Kind::Paused(pb::Paused {
            paused,
            silent,
        })),
    }
}
pub(crate) fn match_stopped() -> pb::ServerMessage {
    pb::ServerMessage {
        kind: Some(pb::server_message::Kind::MatchStopped(pb::MatchStopped {})),
    }
}

/// Broadcasts a player who stepped out of the match must not hear.
pub fn is_match_traffic(msg: &pb::ServerMessage) -> bool {
    matches!(
        msg.kind,
        Some(pb::server_message::Kind::Inputs(_))
            | Some(pb::server_message::Kind::Hash(_))
            | Some(pb::server_message::Kind::Snapshot(_))
            | Some(pb::server_message::Kind::Finished(_))
            | Some(pb::server_message::Kind::Paused(_))
            | Some(pb::server_message::Kind::RoundHold(_))
            | Some(pb::server_message::Kind::BotDebug(_))
    )
}

pub fn kicked() -> pb::ServerMessage {
    pb::ServerMessage {
        kind: Some(pb::server_message::Kind::Kicked(pb::Kicked {})),
    }
}
pub(crate) fn round_hold(ticks_left: u32) -> pb::ServerMessage {
    pb::ServerMessage {
        kind: Some(pb::server_message::Kind::RoundHold(pb::RoundHold {
            ticks_left,
        })),
    }
}
pub(crate) fn speed(speed: u32) -> pb::ServerMessage {
    pb::ServerMessage {
        kind: Some(pb::server_message::Kind::Speed(pb::Speed { speed })),
    }
}
pub(crate) fn bots_frozen(frozen: bool) -> pb::ServerMessage {
    pb::ServerMessage {
        kind: Some(pb::server_message::Kind::BotsFrozen(pb::BotsFrozen {
            frozen,
        })),
    }
}
pub fn error(message: impl Into<String>) -> pb::ServerMessage {
    pb::ServerMessage {
        kind: Some(pb::server_message::Kind::Error(pb::Error {
            message: message.into(),
        })),
    }
}
pub(crate) fn welcome(id: u32, room: &str, token: &str, ai: bool) -> pb::ServerMessage {
    pb::ServerMessage {
        kind: Some(pb::server_message::Kind::Welcome(pb::Welcome {
            id,
            room: room.to_string(),
            token: token.to_string(),
            build: tunneler_proto::SIM_BUILD.to_string(),
            ai,
        })),
    }
}

impl Room {
    pub(crate) fn latency_message(&self) -> pb::ServerMessage {
        self.latency_message_at(now_nanos())
    }

    pub(crate) fn latency_message_at(&self, now: u64) -> pb::ServerMessage {
        let run = self.running.as_ref();
        let slots = self.slot_count();
        let mut ms = vec![LATENCY_UNKNOWN; slots];
        let mut interp = vec![0; slots];
        let mut jitter = vec![0; slots];
        let mut slot = 0;
        for player in &self.players {
            if let Some(latency) = run.and_then(|run| run.latencies.get(&player.id)) {
                if now.saturating_sub(latency.at) <= LATENCY_STALE_MS * 1_000_000 {
                    for index in slot..slot + player.locals as usize {
                        ms[index] = latency.ms;
                        interp[index] = latency.interp;
                        jitter[index] = latency.jitter;
                    }
                }
            }
            slot += player.locals as usize;
        }
        let lag = run
            .map(|run| {
                (0..slots)
                    .map(|slot| run.sim.lag_ticks(slot) as u32)
                    .collect()
            })
            .unwrap_or_default();
        pb::ServerMessage {
            kind: Some(pb::server_message::Kind::Latency(pb::Latency {
                ms,
                interp,
                jitter,
                lag,
            })),
        }
    }

    pub(crate) fn bot_debug_message(&self) -> pb::ServerMessage {
        self.bot_debug_message_at(self.running.as_ref().map_or(0, |run| run.sim.tick))
    }

    pub(crate) fn bot_debug_message_at(&self, tick: u64) -> pb::ServerMessage {
        let mut bots = Vec::new();
        if let (true, Some(run)) = (self.bot_debug, &self.running) {
            for (slot, overlay) in run.ai.debug() {
                bots.push(pb::BotPlan::from_overlay(slot, &overlay, (0, 0)));
            }
            let first = self.human_slots() + self.bots.len();
            for (index, overlay) in run.external_overlays.iter().enumerate() {
                let slot = first + index;
                let Some(tank) = run.sim.tanks.get(slot) else {
                    break;
                };
                let base = run.sim.base_centers[tank.team as usize];
                bots.push(pb::BotPlan::from_overlay(slot, overlay, base));
            }
        }
        pb::ServerMessage {
            kind: Some(pb::server_message::Kind::BotDebug(pb::BotDebug {
                enabled: self.bot_debug,
                bots,
                tick,
            })),
        }
    }

    pub(crate) fn options_changed(&self) -> pb::ServerMessage {
        pb::ServerMessage {
            kind: Some(pb::server_message::Kind::Options(self.options_message())),
        }
    }
    /// A roster or team edit while running replaces the match state; in the
    /// lobby it just refreshes the board.
    pub(crate) fn lobby_or_snapshot(&mut self) -> Outcome {
        let Some(run) = &self.running else {
            return self.lobby_update();
        };
        let mut out = Outcome::broadcast_to_all(self.snapshot_message());
        out.all(self.lobby_message());
        if run.hold_ticks > 0 {
            out.all(round_hold(run.hold_ticks));
        }
        out
    }
    pub(crate) fn snapshot_message(&self) -> pb::ServerMessage {
        self.snapshot(false)
    }
    /// The 5 s timer snapshot. A client that already follows the input stream
    /// ignores it; only one that has fallen behind adopts it.
    pub(crate) fn periodic_snapshot(&self) -> pb::ServerMessage {
        self.snapshot(true)
    }
    fn snapshot(&self, periodic: bool) -> pb::ServerMessage {
        let run = self.running.as_ref().expect("snapshot only while running");
        pb::ServerMessage {
            kind: Some(pb::server_message::Kind::Snapshot(pb::Snapshot {
                config: Some(pb::Config::from(&run.sim.config)),
                tick: run.sim.tick,
                state: tunneler_core::state::encode_state(&run.sim),
                compressed: false,
                speed: run.speed,
                bots_frozen: run.bots_frozen,
                restore: false,
                periodic,
            })),
        }
    }
    pub(crate) fn restored_snapshot(&mut self) -> pb::ServerMessage {
        let mut message = self.snapshot_message();
        if let Some(pb::server_message::Kind::Snapshot(snapshot)) = &mut message.kind {
            snapshot.restore = true;
        }
        message
    }
    pub(crate) fn lobby_message(&self) -> pb::ServerMessage {
        let players = self
            .players
            .iter()
            .map(|p| pb::Player {
                id: p.id,
                names: p.names.clone(),
                ready: p.ready,
                connected: p.connected,
                locals: p.locals,
                teams: p.teams.clone(),
                colors: p.colors.clone(),
                detached: p.detached,
            })
            .collect();
        pb::ServerMessage {
            kind: Some(pb::server_message::Kind::Lobby(pb::Lobby {
                players,
                teams: self.active_teams(),
                host: self.host_id.unwrap_or(0),
                options: Some(self.options_message()),
                bots: self
                    .bots
                    .iter()
                    .chain(self.entrants.iter())
                    .map(|seat| pb::Bot {
                        team: seat.team,
                        color: seat.color,
                        name: seat.name.clone(),
                        source: seat.source.clone(),
                        driver: pb::Driver::from(seat.driver) as i32,
                    })
                    .collect(),
            })),
        }
    }
    pub(crate) fn options_message(&self) -> pb::Options {
        pb::Options::from(&self.config)
    }
}

pub fn is_periodic_snapshot(msg: &pb::ServerMessage) -> bool {
    matches!(&msg.kind, Some(pb::server_message::Kind::Snapshot(s)) if s.periodic)
}

/// Replace a raw snapshot's state with its zlib form when that is smaller.
pub fn deflate_snapshot(mut msg: pb::ServerMessage, level: u8) -> pb::ServerMessage {
    if let Some(pb::server_message::Kind::Snapshot(snapshot)) = &mut msg.kind {
        if snapshot.compressed {
            return msg;
        }
        let deflated = miniz_oxide::deflate::compress_to_vec_zlib(&snapshot.state, level);
        if deflated.len() < snapshot.state.len() {
            snapshot.state = deflated;
            snapshot.compressed = true;
        }
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::*;

    /// A player who stepped out of the match must not be told the between-round
    /// timer, or the client draws it over the lobby.
    #[test]
    fn the_round_hold_is_match_traffic() {
        let msg = |kind| pb::ServerMessage { kind: Some(kind) };
        assert!(is_match_traffic(&msg(pb::server_message::Kind::RoundHold(
            pb::RoundHold { ticks_left: 3 }
        ))));
        assert!(!is_match_traffic(&msg(pb::server_message::Kind::Lobby(
            pb::Lobby::default()
        ))));
    }

    #[test]
    fn an_outside_overlay_is_moved_to_world_coordinates() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        room.set_seats(host, 0, &["alpha".to_string()]);
        room.set_ready(host, true);
        assert_eq!(room.phase(), Phase::Running);
        let mut debug = cheat(pb::CheatOp::SimBotDebug);
        debug.value = 1;
        room.cheat(host, &debug);

        room.set_external_overlay(
            0,
            BotOverlay {
                long_route: vec![(0, 0), (1, 2)],
                short_route: vec![(3, 4)],
                target: Some((-1, -2)),
                points: vec![
                    tunneler_core::bot::BotPoint {
                        x: 5,
                        y: 6,
                        rgba: 0x11223344,
                    },
                    tunneler_core::bot::BotPoint {
                        x: i32::MAX,
                        y: i32::MIN,
                        rgba: 1,
                    },
                ],
                text: vec!["hello".into()],
            },
        );
        let slot = room.external_seats()[0].0;
        let sim = room.sim().unwrap();
        let base = sim.base_centers[sim.tanks[slot].team as usize];
        let Some(pb::server_message::Kind::BotDebug(debug)) = room.bot_debug_message().kind else {
            panic!("no bot debug message");
        };
        assert_eq!(debug.tick, room.run().sim.tick);
        let plan = debug
            .bots
            .iter()
            .find(|plan| plan.slot == slot as u32)
            .unwrap();
        assert_eq!(plan.long_route, [base.0, base.1, base.0 + 1, base.1 + 2]);
        assert_eq!(plan.short_route, [base.0 + 3, base.1 + 4]);
        assert_eq!(
            (plan.target_x, plan.target_y),
            (Some(base.0 - 1), Some(base.1 - 2))
        );
        assert_eq!(plan.points[0].x, base.0 + 5);
        assert_eq!(plan.points[0].y, base.1 + 6);
        assert_eq!(plan.points[0].rgba, 0x11223344);
        assert_eq!(plan.points.len(), 2);
        assert_eq!(plan.text, ["hello"]);
    }

    #[test]
    fn a_debug_message_carries_the_tick_its_plans_describe() {
        let mut room = bot_room();
        let host = room.host().unwrap();
        let mut debug = cheat(pb::CheatOp::SimBotDebug);
        debug.value = 1;
        room.cheat(host, &debug);

        let mut seen = false;
        for _ in 0..crate::match_loop::BOT_DEBUG_INTERVAL {
            for message in room.tick().to_all() {
                if let Some(pb::server_message::Kind::BotDebug(debug)) = &message.kind {
                    assert_eq!(debug.tick, room.run().sim.tick);
                    assert!(!debug.bots.is_empty());
                    seen = true;
                }
            }
        }
        assert!(seen, "no bot debug message in one interval");
    }

    #[test]
    fn a_catch_up_carries_the_pause_state() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let guest = room.players().iter().find(|p| p.id != host).unwrap().id;
        room.set_paused(host, true, false);
        let resync = room.resync(guest);
        assert!(
            resync.to_acting().iter().any(|message| matches!(
                message.kind,
                Some(pb::server_message::Kind::Paused(ref paused)) if paused.paused
            )),
            "a client resyncing into a paused match is told it is paused"
        );
        room.set_match(guest, false);
        let rejoin = room.set_match(guest, true);
        assert!(
            rejoin.to_acting().iter().any(|message| matches!(
                message.kind,
                Some(pb::server_message::Kind::Paused(ref paused)) if !paused.paused
            )),
            "leaving a paused match resumes the room, and the rejoin says so"
        );
    }

    #[test]
    fn a_latency_report_rides_with_each_tick() {
        let mut room = started_room(2);
        let guest = room.players()[1].id;
        room.handle(guest, &latency_report(150));
        let out = room.tick();
        let Some(pb::server_message::Kind::Inputs(inputs)) = out.to_all()[0].kind.clone() else {
            panic!("expected inputs");
        };
        assert_eq!(inputs.lag.len(), 2);
        assert!(inputs.lag[1] >= 6, "guest rewind was {}", inputs.lag[1]);
        assert_eq!(inputs.lag[0], 0, "the host reported no latency");
    }

    #[test]
    fn latency_reports_reach_the_host_twice_in_two_seconds() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (host, _) = room.join(None).unwrap();
        let (guest, _) = room.join(None).unwrap();
        room.set_locals(guest, 2);
        room.set_bots(host, 1);
        room.set_ready(host, true);
        room.set_ready(guest, true);
        assert_eq!(room.phase(), Phase::Running);

        room.handle(host, &latency_report(12));
        room.handle(guest, &latency_report(34));

        let mut messages = Vec::new();
        for _ in 0..2 * TICKS_PER_SECOND {
            let out = room.tick();
            assert!(
                out.to_all().iter().all(|message| !matches!(
                    &message.kind,
                    Some(pb::server_message::Kind::Latency(_))
                )),
                "the array goes only to the host"
            );
            messages.extend(latency_messages(&out, host));
        }
        assert_eq!(messages.len(), 2, "one latency message per second");
        let last = messages.last().unwrap();
        assert_eq!(last.len(), room.slot_count());

        let (host_first, host_locals) = room.slots_of(host).unwrap();
        let (guest_first, guest_locals) = room.slots_of(guest).unwrap();
        assert_eq!(host_locals, 1);
        assert_eq!(guest_locals, 2);
        for value in &last[host_first..host_first + host_locals] {
            assert_eq!(*value, 12);
        }
        for value in &last[guest_first..guest_first + guest_locals] {
            assert_eq!(*value, 34);
        }
        for slot in room.bot_slots() {
            assert_eq!(last[slot as usize], LATENCY_UNKNOWN);
        }
    }

    #[test]
    fn an_unknown_latency_leaves_the_slot_blank() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let guest = room
            .players()
            .iter()
            .map(|p| p.id)
            .find(|id| *id != host)
            .unwrap();
        room.handle(host, &latency_report(LATENCY_UNKNOWN));
        room.handle(guest, &latency_report(34));

        let mut last = Vec::new();
        for _ in 0..TICKS_PER_SECOND {
            last.extend(latency_messages(&room.tick(), host));
        }
        assert_eq!(last.len(), 1);
        let (host_first, host_locals) = room.slots_of(host).unwrap();
        let (guest_first, guest_locals) = room.slots_of(guest).unwrap();
        for value in &last[0][host_first..host_first + host_locals] {
            assert_eq!(*value, LATENCY_UNKNOWN);
        }
        for value in &last[0][guest_first..guest_first + guest_locals] {
            assert_eq!(*value, 34);
        }
    }

    #[test]
    fn a_stale_latency_report_is_dropped() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let guest = room
            .players()
            .iter()
            .map(|p| p.id)
            .find(|id| *id != host)
            .unwrap();
        room.handle(guest, &latency_report(34));

        let late = now_nanos() + (LATENCY_STALE_MS + 1) * 1_000_000;
        let message = room.latency_message_at(late);
        let Some(pb::server_message::Kind::Latency(latency)) = message.kind else {
            panic!("expected a latency message");
        };
        let (guest_first, guest_locals) = room.slots_of(guest).unwrap();
        for value in &latency.ms[guest_first..guest_first + guest_locals] {
            assert_eq!(*value, LATENCY_UNKNOWN);
        }
    }
}
