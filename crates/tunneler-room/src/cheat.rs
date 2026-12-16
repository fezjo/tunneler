use super::*;
use crate::wire::*;

impl Room {
    /// Apply a host cheat to the authoritative match. A restart broadcasts a new
    /// `Start`; speed, options and the bot flags broadcast their own message;
    /// other state changes broadcast a fresh snapshot so every client adopts the
    /// new state.
    pub fn cheat(&mut self, id: u32, cheat: &pb::Cheat) -> Outcome {
        if self.running.is_none() || self.host() != Some(id) {
            return Outcome::default();
        }
        let Ok(op) = pb::CheatOp::try_from(cheat.op) else {
            return Outcome::default();
        };
        match op {
            pb::CheatOp::MatchRestart => {
                let seed = cheat.seed & tunneler_core::config::MAX_SEED;
                if seed != 0 {
                    self.config.rules.seed = seed;
                }
                self.start()
            }
            pb::CheatOp::MatchImportConfig => self.import_config(&cheat.state),
            pb::CheatOp::RoomKick => self.kick(id, cheat.slot),
            pb::CheatOp::SimBotDebug => {
                self.bot_debug = cheat.value != 0;
                Outcome::broadcast_to_all(self.bot_debug_message())
            }
            pb::CheatOp::SimStepTicks => self.step_ticks(id, cheat.value),
            _ => self.run_cheat(op, cheat),
        }
    }

    fn step_ticks(&mut self, id: u32, value: i32) -> Outcome {
        self.step_ticks_with(id, value, |_| {})
    }

    /// Step the paused match, calling `before` before each tick. The caller uses
    /// it to feed outside bots the same views they get from a normal tick.
    pub fn step_ticks_with(
        &mut self,
        id: u32,
        value: i32,
        mut before: impl FnMut(&mut Room),
    ) -> Outcome {
        if self.running.is_none() || self.host() != Some(id) {
            return Outcome::default();
        }
        let mut out = Outcome::default();
        for _ in 0..value.clamp(1, 600) {
            before(self);
            if self.running.is_none() {
                break;
            }
            let next = self.advance();
            out.0.extend(
                next.0
                    .into_iter()
                    .filter(|(_, msg)| !is_periodic_snapshot(msg)),
            );
            if self.running.is_none() {
                break;
            }
        }
        if self.running.is_some() {
            out.all(self.restored_snapshot());
        }
        out
    }

    fn run_cheat(&mut self, op: pb::CheatOp, cheat: &pb::Cheat) -> Outcome {
        let Some(run) = self.running.as_mut() else {
            return Outcome::default();
        };
        match op {
            pb::CheatOp::SimSetSpeed => {
                run.speed = cheat.value.clamp(MIN_SPEED as i32, MAX_SPEED as i32) as u32;
                return Outcome::broadcast_to_all(speed(run.speed));
            }
            pb::CheatOp::RoomPredictLocal | pb::CheatOp::RoomInterpolateRemote => {
                let on = cheat.value != 0;
                if op == pb::CheatOp::RoomPredictLocal {
                    run.sim.config.rules.predict_local = on;
                    self.config.rules.predict_local = on;
                } else {
                    run.sim.config.rules.interpolate_remote = on;
                    self.config.rules.interpolate_remote = on;
                }
                return Outcome::broadcast_to_all(self.options_changed());
            }
            pb::CheatOp::SimFreezeBots => {
                run.bots_frozen = cheat.value != 0;
                return Outcome::broadcast_to_all(bots_frozen(run.bots_frozen));
            }
            pb::CheatOp::SimRestoreSnapshot => {
                let mut restored = run.sim.clone();
                if tunneler_core::state::restore_state(&mut restored, &cheat.state).is_err() {
                    return Outcome::default();
                }
                run.sim = restored;
                run.hold_ticks = 0;
                let (speed_now, frozen) = (run.speed, run.bots_frozen);
                self.refresh_bots();
                let mut out = Outcome::broadcast_to_all(self.restored_snapshot());
                out.all(speed(speed_now));
                out.all(bots_frozen(frozen));
                return out;
            }
            _ => {}
        }
        let round_op = matches!(
            op,
            pb::CheatOp::MatchNextRound
                | pb::CheatOp::MatchSkipRoundHold
                | pb::CheatOp::TeamWinRound
        );
        let held = op == pb::CheatOp::MatchNextRound && run.hold_ticks > 0;
        let rules = run.sim.config.rules.clone();
        if !held && !apply_cheat(&mut run.sim, cheat) {
            return Outcome::default();
        }
        if round_op {
            run.hold_ticks = 0;
        }
        let sim = &run.sim;
        if sim.config.rules != rules {
            self.config.rules = Rules {
                world_w: self.config.rules.world_w,
                world_h: self.config.rules.world_h,
                ..sim.config.rules.clone()
            };
        }
        let map_edit = matches!(
            op,
            pb::CheatOp::MapClearDirt
                | pb::CheatOp::MapPaintRect
                | pb::CheatOp::MapPaintLine
                | pb::CheatOp::MapPaintTurret
        );
        let map_tick = sim.tick;
        let message = if map_edit {
            let mut edit = cheat.clone();
            edit.tick = map_tick;
            pb::ServerMessage {
                kind: Some(pb::server_message::Kind::MapEdit(edit)),
            }
        } else {
            self.snapshot_message()
        };
        let mut out = Outcome::broadcast_to_all(message);
        if round_op {
            out.all(round_hold(0));
        }
        out
    }

    /// Replace the room's rules and the seats' teams and colours from a copied
    /// configuration, then restart. The room keeps its own players and bots.
    fn import_config(&mut self, bytes: &[u8]) -> Outcome {
        let Ok(wire) = tunneler_proto::decode_config(bytes) else {
            return Outcome::default();
        };
        let Ok(mut config) = wire.to_core() else {
            return Outcome::default();
        };
        let slots = self.slot_count();
        if slots < MIN_TANKS {
            return Outcome::default();
        }
        if import::import_error(&wire).is_some() {
            return Outcome::default();
        }
        let tanks = import::imported_tanks(&wire);
        let most = (0..tanks)
            .map(|slot| wire.team_of_tank.get(slot).copied().unwrap_or(slot as u32))
            .max()
            .map_or(0, |team| team as usize + 1);
        let teams = wire
            .teams
            .max(most as u32)
            .max(MIN_TANKS as u32)
            .min(MAX_TANKS as u32)
            .min(slots as u32);

        config.rules.predict_local = self.config.rules.predict_local;
        config.rules.interpolate_remote = self.config.rules.interpolate_remote;
        self.config = config;
        self.teams = Some(teams);

        let team_at = |slot: usize| {
            (slot < tanks).then(|| {
                wire.team_of_tank
                    .get(slot)
                    .copied()
                    .unwrap_or(slot as u32)
                    .min(teams - 1)
            })
        };
        let color_at = |slot: usize| {
            (slot < tanks).then(|| {
                wire.colors
                    .get(slot)
                    .copied()
                    .unwrap_or(AUTO_COLOR)
                    .min(AUTO_COLOR)
            })
        };
        let mut slot = 0;
        for player in &mut self.players {
            for k in 0..player.locals as usize {
                if let Some(team) = team_at(slot) {
                    player.teams[k] = team;
                }
                if let Some(color) = color_at(slot) {
                    player.colors[k] = color;
                }
                slot += 1;
            }
        }
        for seat in self.bots.iter_mut().chain(self.entrants.iter_mut()) {
            if let Some(team) = team_at(slot) {
                seat.team = team;
            }
            if let Some(color) = color_at(slot) {
                seat.color = color;
            }
            slot += 1;
        }
        self.fit_teams(teams);
        self.start()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::*;

    #[test]
    fn only_the_host_may_cheat() {
        let mut room = started_room(2);
        let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();

        let ignored = room.cheat(ids[1], &cheat(pb::CheatOp::TankSetGod));
        assert!(ignored.to_all().is_empty());
        assert!(!room.sim().unwrap().god(0));

        let mut god_on = cheat(pb::CheatOp::TankSetGod);
        god_on.value = 1;
        let applied = room.cheat(ids[0], &god_on);
        assert!(room.sim().unwrap().god(0));
        assert!(matches!(
            applied.to_all()[0].kind,
            Some(pb::server_message::Kind::Snapshot(_))
        ));
    }

    #[test]
    fn the_host_imports_a_copied_configuration() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let guest = room.players()[1].id;
        let mut setup = GameConfig::faithful_original(77);
        setup.rules.world_w = 800;
        setup.rules.world_h = 600;
        setup.rules.map_family = MapFamily::Maze;
        setup.rules.friendly_fire = FriendlyFire::On;
        setup.rules.respawns_per_team = 3;
        setup.teams = 2;
        setup.team_of_tank = vec![1, 0];
        setup.colors = vec![5, 6];
        room.config.rules.predict_local = true;
        room.config.rules.interpolate_remote = true;
        let mut import = cheat(pb::CheatOp::MatchImportConfig);
        import.state = tunneler_proto::encode(&pb::Config::from(&setup));

        assert!(room.cheat(guest, &import).to_all().is_empty());
        assert_eq!(room.sim().unwrap().config.rules.seed, 1);
        let out = room.cheat(host, &import);

        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::Start(_))
        ));
        let sim = room.sim().unwrap();
        assert_eq!(sim.config.rules.seed, 77);
        assert_eq!(sim.config.rules.world_w, 800);
        assert_eq!(sim.config.rules.world_h, 600);
        assert_eq!(sim.config.rules.map_family, MapFamily::Maze);
        assert_eq!(sim.config.rules.friendly_fire, FriendlyFire::On);
        assert_eq!(sim.config.rules.respawns_per_team, 3);
        assert_eq!(sim.config.team_of_tank, vec![1, 0]);
        assert_eq!(sim.config.colors, vec![5, 6]);
        assert!(
            sim.config.rules.predict_local,
            "the room keeps its render options"
        );
        assert!(sim.config.rules.interpolate_remote);
    }

    #[test]
    fn an_import_recolours_the_room_bots_and_clamps_extra_teams() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.set_bots(host, 1);
        let name = room.bots[0].name.clone();
        let mut setup = GameConfig::faithful_original(8);
        setup.teams = 8;
        setup.team_of_tank = vec![3, 0, 2];
        setup.colors = vec![7, 8, 9];
        let mut import = cheat(pb::CheatOp::MatchImportConfig);
        import.state = tunneler_proto::encode(&pb::Config::from(&setup));

        room.cheat(host, &import);

        let sim = room.sim().unwrap();
        assert_eq!(sim.config.teams, 3);
        assert_eq!(sim.config.team_of_tank, vec![2, 0, 2]);
        assert_eq!(sim.config.colors, vec![7, 8, 9]);
        assert_eq!(room.bot_slots(), vec![2]);
        assert_eq!(room.bots[0].name, name);
        assert_eq!(room.bots[0].driver, Driver::Goodboy);
    }

    #[test]
    fn the_host_freezes_the_bots() {
        let mut room = bot_room();
        let host = room.host().unwrap();
        let bot = room.bot_slots()[0] as usize;
        let mut freeze = cheat(pb::CheatOp::SimFreezeBots);
        freeze.value = 1;
        let out = room.cheat(host, &freeze);
        assert!(room.run().bots_frozen);
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::BotsFrozen(ref frozen)) if frozen.frozen
        ));
        for _ in 0..10 {
            room.tick();
            assert_eq!(room.run().slots[bot].desired, 0);
        }
        freeze.value = 0;
        room.cheat(host, &freeze);
        assert!(!room.run().bots_frozen);
    }

    #[test]
    fn bot_debug_stays_on_across_matches() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let mut debug = cheat(pb::CheatOp::SimBotDebug);
        debug.value = 1;
        room.cheat(host, &debug);

        let restarted = room.cheat(host, &cheat(pb::CheatOp::MatchRestart));
        assert!(room.bot_debug, "a restart keeps the plans");
        assert!(
            restarted.to_all().iter().any(|message| matches!(
                message.kind,
                Some(pb::server_message::Kind::BotDebug(ref debug)) if debug.enabled
            )),
            "a new match tells every client the plans are still on"
        );

        room.stop_match(host);
        assert!(room.bot_debug, "reopening the lobby keeps the plans");
        for id in room.players().iter().map(|p| p.id).collect::<Vec<_>>() {
            room.leave(id);
        }
        assert!(!room.bot_debug, "an empty room drops the plans");
    }

    #[test]
    fn the_host_sets_the_simulation_speed() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let mut speed = cheat(pb::CheatOp::SimSetSpeed);
        speed.value = 4_000_000;
        let out = room.cheat(host, &speed);
        assert_eq!(room.speed(), 4_000_000);
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::Speed(ref set)) if set.speed == 4_000_000
        ));
        speed.value = 5_000;
        room.cheat(host, &speed);
        assert_eq!(room.speed(), 5_000, "1/200 is a legal debug setting");
        speed.value = 1;
        room.cheat(host, &speed);
        assert_eq!(room.speed(), MIN_SPEED);
        speed.value = 100_000_000;
        room.cheat(host, &speed);
        assert_eq!(room.speed(), MAX_SPEED);
        room.cheat(host, &cheat(pb::CheatOp::MatchRestart));
        assert_eq!(
            room.speed(),
            SPEED_SCALE,
            "a fresh match starts at normal speed"
        );
    }

    #[test]
    fn the_host_steps_a_paused_match() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        room.set_paused(host, true, false);
        let before = room.run().sim.tick;
        let mut step = cheat(pb::CheatOp::SimStepTicks);
        step.value = 5;
        let out = room.cheat(host, &step);
        assert_eq!(room.run().sim.tick, before + 5);
        assert!(room.run().paused);
        let inputs = out
            .to_all()
            .iter()
            .filter(|message| matches!(message.kind, Some(pb::server_message::Kind::Inputs(_))))
            .count();
        assert_eq!(inputs, 5);
        assert!(matches!(
            out.to_all().last().map(|message| &message.kind),
            Some(Some(pb::server_message::Kind::Snapshot(snapshot))) if snapshot.restore
        ));
    }

    #[test]
    fn stepping_past_a_periodic_snapshot_sends_only_the_restored_one() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let mut step = cheat(pb::CheatOp::SimStepTicks);
        step.value = 600;
        let out = room.cheat(host, &step);
        assert!(room.run().sim.tick >= 360);
        assert!(!out.0.iter().any(|(_, msg)| is_periodic_snapshot(msg)));
    }

    #[test]
    fn a_restart_from_a_paused_match_resumes_everyone() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        room.set_paused(host, true, false);
        let out = room.cheat(host, &cheat(pb::CheatOp::MatchRestart));
        assert!(!room.run().paused);
        assert!(
            out.to_all().iter().any(|message| matches!(
                message.kind,
                Some(pb::server_message::Kind::Paused(ref paused)) if !paused.paused
            )),
            "the clients must be told the new match is not paused"
        );
    }

    #[test]
    fn the_host_restores_a_snapshot_for_everyone() {
        let mut room = bot_room();
        let host = room.host().unwrap();
        for _ in 0..20 {
            room.tick();
        }
        let saved = room.run().sim.tick;
        let state = tunneler_core::state::encode_state(room.sim().unwrap());
        for _ in 0..20 {
            room.tick();
        }
        assert!(room.run().sim.tick > saved);
        let mut restore = cheat(pb::CheatOp::SimRestoreSnapshot);
        restore.state = state;
        let out = room.cheat(host, &restore);
        assert_eq!(room.run().sim.tick, saved);
        assert_eq!(room.sim().unwrap().tick, saved);
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::Snapshot(ref snap)) if snap.tick == saved && snap.restore
        ));
    }

    #[test]
    fn the_win_round_cheat_scores_for_the_named_team() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.run_mut().hold_ticks = ROUND_HOLD_TICKS;

        let mut win = cheat(pb::CheatOp::TeamWinRound);
        win.team = 1;
        let out = room.cheat(host, &win);

        let sim = room.sim().unwrap();
        assert_eq!(sim.round_wins, vec![0, 1]);
        assert!(sim.round_end > 0);
        assert_eq!(
            room.run().hold_ticks,
            0,
            "the round page yields to the cheat"
        );
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::Snapshot(_))
        ));
        assert!(out.to_all().iter().any(|message| matches!(
            &message.kind,
            Some(pb::server_message::Kind::RoundHold(hold)) if hold.ticks_left == 0
        )));
    }

    #[test]
    fn a_seed_that_masks_to_zero_is_ignored() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let before = room.sim().unwrap().config().rules.seed;
        let mut seed = cheat(pb::CheatOp::MapSeed);
        seed.seed = 1 << 53;
        room.cheat(host, &seed);
        assert_eq!(room.sim().unwrap().config().rules.seed, before);
    }

    #[test]
    fn world_cheats_survive_a_restart() {
        let mut room = started_room(2);
        let host = room.players()[0].id;

        let mut stain = cheat(pb::CheatOp::RuleStainMode);
        stain.value = 3;
        room.cheat(host, &stain);
        let mut fire = cheat(pb::CheatOp::RuleFriendlyFire);
        fire.value = 2;
        room.cheat(host, &fire);
        let mut mines = cheat(pb::CheatOp::RuleMines);
        mines.value = 1;
        room.cheat(host, &mines);
        let mut hints = cheat(pb::CheatOp::RuleMineHints);
        hints.value = 0;
        room.cheat(host, &hints);
        let mut homebase = cheat(pb::CheatOp::RuleHomebaseDamage);
        homebase.value = 1;
        room.cheat(host, &homebase);
        let mut proportional = cheat(pb::CheatOp::RuleProportionalDigging);
        proportional.value = 1;
        room.cheat(host, &proportional);
        let mut family = cheat(pb::CheatOp::MapFamily);
        family.value = 2;
        room.cheat(host, &family);
        let mut symmetry = cheat(pb::CheatOp::MapSymmetry);
        symmetry.value = 2;
        room.cheat(host, &symmetry);
        let mut complexity = cheat(pb::CheatOp::MapComplexity);
        complexity.value = 40;
        room.cheat(host, &complexity);
        let mut water = cheat(pb::CheatOp::MapWater);
        water.value = 1;
        room.cheat(host, &water);
        let mut lava = cheat(pb::CheatOp::MapLava);
        lava.value = 1;
        room.cheat(host, &lava);
        let mut seed = cheat(pb::CheatOp::MapSeed);
        seed.seed = 9;
        room.cheat(host, &seed);
        let mut predict = cheat(pb::CheatOp::RoomPredictLocal);
        predict.value = 1;
        room.cheat(host, &predict);
        let mut interpolate = cheat(pb::CheatOp::RoomInterpolateRemote);
        interpolate.value = 1;
        room.cheat(host, &interpolate);

        room.cheat(host, &cheat(pb::CheatOp::MatchRestart));

        let config = room.sim().unwrap().config();
        assert_eq!(config.rules.stain_mode, StainMode::Player);
        assert_eq!(config.rules.friendly_fire, FriendlyFire::On);
        assert!(config.rules.mines);
        assert!(!config.rules.mine_hints);
        assert!(config.rules.homebase_damage);
        assert!(config.rules.proportional_digging);
        assert_eq!(config.rules.map_family, MapFamily::Maze);
        assert_eq!(config.rules.symmetry, Symmetry::Rotational);
        assert_eq!(config.rules.complexity, 40);
        assert!(config.rules.water);
        assert!(config.rules.lava);
        assert_eq!(config.rules.seed, 9);
        assert!(config.rules.predict_local && config.rules.interpolate_remote);
    }

    #[test]
    fn a_cheat_that_changes_no_rule_keeps_the_room_setup() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        room.config.rules.seed = 5;
        room.config.rules.world_w = 800;
        let mut god = cheat(pb::CheatOp::TankSetGod);
        god.value = 1;

        room.cheat(host, &god);

        assert_eq!(room.config.rules.seed, 5);
        assert_eq!(room.config.rules.world_w, 800);
    }

    #[test]
    fn a_host_cheat_paints_terrain_and_broadcasts_the_edit() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        let (cx, cy) = room.sim().unwrap().base_centers[0];
        let (x, y) = (cx + 30, cy + 30);
        let mut paint = cheat(pb::CheatOp::MapPaintRect);
        paint.terrain = Terrain::Rock.code() as u32;
        paint.x = x;
        paint.y = y;
        paint.width = 5;
        paint.height = 5;
        let out = room.cheat(host, &paint);
        assert_eq!(room.sim().unwrap().world.get(x, y), Terrain::Rock);
        let Some(pb::server_message::Kind::MapEdit(edit)) = &out.to_all()[0].kind else {
            panic!("the paint was not broadcast as a map edit");
        };
        assert_eq!(edit.op, pb::CheatOp::MapPaintRect as i32);
        assert_eq!(edit.terrain, Terrain::Rock.code() as u32);
        assert_eq!((edit.x, edit.y, edit.width, edit.height), (x, y, 5, 5));
        assert!(
            !out.to_all()
                .iter()
                .any(|message| matches!(message.kind, Some(pb::server_message::Kind::Snapshot(_)))),
            "a terrain edit also sent a full snapshot"
        );
    }

    #[test]
    fn skipping_the_round_hold_releases_the_round_page() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.run_mut().hold_ticks = ROUND_HOLD_TICKS;

        let out = room.cheat(host, &cheat(pb::CheatOp::MatchSkipRoundHold));

        assert_eq!(room.run().hold_ticks, 0);
        assert!(out.to_all().iter().any(|message| matches!(
            &message.kind,
            Some(pb::server_message::Kind::RoundHold(hold)) if hold.ticks_left == 0
        )));
    }

    #[test]
    fn only_the_host_steps_bot_turns() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let guest = room.players()[1].id;
        let before = room.sim().unwrap().tick;
        let mut ticks = 0;

        room.step_ticks_with(guest, 10, |_| ticks += 1);
        assert_eq!(ticks, 0);
        assert_eq!(room.sim().unwrap().tick, before);

        room.step_ticks_with(host, 10, |_| ticks += 1);
        assert_eq!(ticks, 10);
        assert_eq!(room.sim().unwrap().tick, before + 10);
    }

    #[test]
    fn a_restart_cheat_starts_a_fresh_match() {
        let mut room = started_room(2);
        let host = room.players()[0].id;
        room.set_input(host, &[8]);
        for _ in 0..5 {
            room.tick();
        }
        assert!(room.run().sim.tick > 0);

        let serial = room.match_serial();
        let mut restart = cheat(pb::CheatOp::MatchRestart);
        restart.seed = 42;
        let out = room.cheat(host, &restart);

        assert_ne!(room.match_serial(), serial);
        assert_eq!(room.run().sim.tick, 0);
        assert_eq!(room.sim().unwrap().config.rules.seed, 42);
        assert!(matches!(
            out.to_all()[0].kind,
            Some(pb::server_message::Kind::Start(_))
        ));
    }

    #[test]
    fn a_render_option_cheat_reaches_every_client_without_a_snapshot() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let mut predict = cheat(pb::CheatOp::RoomPredictLocal);
        predict.value = 1;
        let out = room.cheat(host, &predict);
        assert!(room.sim().unwrap().config().rules.predict_local);
        assert!(out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Options(_)))));
        assert!(!out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Snapshot(_)))));

        let mut interp = cheat(pb::CheatOp::RoomInterpolateRemote);
        interp.value = 1;
        let out = room.cheat(host, &interp);
        assert!(room.sim().unwrap().config().rules.interpolate_remote);
        assert!(out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Options(_)))));
        assert!(!out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Snapshot(_)))));

        let guest = room
            .players()
            .iter()
            .map(|p| p.id)
            .find(|id| *id != host)
            .unwrap();
        let ignored = room.cheat(guest, &cheat(pb::CheatOp::RoomPredictLocal));
        assert!(ignored.to_all().is_empty());
        assert!(room.sim().unwrap().config().rules.predict_local);
    }
}
