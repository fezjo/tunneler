use super::*;

pub(crate) fn config_from_options(base: &GameConfig, options: &pb::Options) -> GameConfig {
    let mut next = base.clone();
    if let Some(rules) = &options.rules {
        next.rules = Rules::from(rules);
    }
    clamp_world(&mut next);
    next
}

impl Room {
    /// The host changing the match setup. Every client sees it. While a match
    /// runs the live fields apply at once; structural fields stay as they were.
    pub fn set_options(&mut self, id: u32, options: &pb::Options) -> Outcome {
        if self.host() != Some(id) {
            return Outcome::default();
        }
        let old = self.config.rules.clone();
        let next = config_from_options(&self.config, options);
        let Some(run) = self.running.as_mut() else {
            self.config = next;
            return Outcome::broadcast_to_all(self.lobby_message());
        };
        let new = &next.rules;
        let sim_changed = old.friendly_fire != new.friendly_fire
            || old.stain_mode != new.stain_mode
            || old.mines != new.mines
            || old.homebase_damage != new.homebase_damage
            || old.proportional_digging != new.proportional_digging
            || old.rounds_to_win != new.rounds_to_win
            || old.respawns_per_team != new.respawns_per_team;
        let remapped = run.sim.apply_rules(&next.rules);
        if remapped {
            run.hold_ticks = 0;
        }
        self.config = next;
        let mut out = Outcome::broadcast_to_all(self.options_changed());
        if remapped || sim_changed {
            out.all(self.snapshot_message());
        }
        out.all(self.lobby_message());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::*;

    #[test]
    fn only_the_host_changes_the_match_options() {
        let mut room = Room::new("TEST".into(), GameConfig::faithful_original(1));
        let (a, _) = room.join(None).unwrap();
        let (b, _) = room.join(None).unwrap();

        let options = pb::Options {
            rules: Some(pb::MatchRules {
                seed: 7,
                rounds_to_win: 2,
                world_w: 1024,
                world_h: 512,
                proportional_digging: true,
                bases_adjacent: true,
                friendly_fire: FriendlyFire::On.code(),
                stain_mode: StainMode::Player.code(),
                respawns_per_team: 2,
                darkness: Darkness::Terrain.code(),
                darkness_fov: 45,
                mines: true,
                mine_hints: false,
                mine_secrecy: true,
                homebase_damage: true,
                water: true,
                lava: true,
                map_family: MapFamily::Voronoi.code(),
                complexity: 70,
                symmetry: Symmetry::Mirror.code(),
                predict_local: true,
                interpolate_remote: true,
            }),
        };
        assert!(
            room.set_options(b, &options).to_all().is_empty(),
            "a guest cannot change the options"
        );
        let out = room.set_options(a, &options);
        match &out.to_all()[0].kind {
            Some(pb::server_message::Kind::Lobby(lobby)) => {
                let seen = lobby.options.as_ref().expect("options in the lobby");
                let rules = seen.rules.as_ref().expect("rules in the options");
                assert_eq!(rules.seed, 7);
                assert_eq!(rules.friendly_fire, FriendlyFire::On.code());
                assert_eq!(rules.stain_mode, StainMode::Player.code());
                assert_eq!(rules.darkness_fov, 45);
                assert_eq!(rules.darkness, Darkness::Terrain.code());
                assert!(rules.homebase_damage);
                assert!(!rules.mine_hints);
                assert!(rules.mine_secrecy);
                assert!(rules.predict_local && rules.interpolate_remote);
            }
            other => panic!("expected a lobby message, got {other:?}"),
        }

        room.set_ready(a, true);
        assert!(
            !room.start_match(a).to_all().is_empty(),
            "the host starts before b is ready"
        );
        let config = room.sim().unwrap().config.clone();
        assert_eq!(config.rules.seed, 7);
        assert_eq!(config.rules.rounds_to_win, 2);
        assert_eq!(config.rules.friendly_fire, FriendlyFire::On);
        assert_eq!(config.rules.stain_mode, StainMode::Player);
        assert!(config.rules.proportional_digging && config.rules.bases_adjacent);
        assert_eq!(config.rules.respawns_per_team, 2);
        assert_eq!(config.rules.darkness_fov, 45);
        assert_eq!(config.rules.darkness, Darkness::Terrain);
        assert!(config.rules.mines);
        assert!(!config.rules.mine_hints);
        assert!(config.rules.water && config.rules.lava);
        assert_eq!(config.rules.map_family, MapFamily::Voronoi);
        assert_eq!(config.rules.complexity, 70);
        assert_eq!(config.rules.symmetry, Symmetry::Mirror);
        assert!(config.rules.predict_local && config.rules.interpolate_remote);
    }

    #[test]
    fn a_running_match_takes_live_options() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let mut options = room.options_message();
        let rules = options.rules.as_mut().expect("rules");
        rules.friendly_fire = FriendlyFire::On.code();
        rules.stain_mode = StainMode::Player.code();
        rules.darkness = Darkness::Terrain.code();
        rules.darkness_fov = 45;
        rules.rounds_to_win = 1;
        let out = room.set_options(host, &options);
        let sim = room.sim().unwrap();
        assert_eq!(sim.config().rules.friendly_fire, FriendlyFire::On);
        assert_eq!(sim.config().rules.stain_mode, StainMode::Player);
        assert_eq!(sim.config().rules.darkness, Darkness::Terrain);
        assert_eq!(sim.config().rules.darkness_fov, 45);
        assert_eq!(sim.config().rules.rounds_to_win, 1);
        assert!(out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Options(_)))));
        assert!(out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Snapshot(_)))));
    }

    #[test]
    fn a_render_option_change_reaches_every_client_without_a_snapshot() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let mut options = room.options_message();
        let rules = options.rules.as_mut().expect("rules");
        rules.predict_local = true;
        rules.interpolate_remote = true;
        let out = room.set_options(host, &options);
        let sim = room.sim().unwrap();
        assert!(sim.config().rules.predict_local);
        assert!(sim.config().rules.interpolate_remote);
        assert!(out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Options(_)))));
        assert!(!out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Snapshot(_)))));
    }

    #[test]
    fn a_stain_change_snapshots_the_running_match() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let mut options = room.options_message();
        options.rules.as_mut().expect("rules").stain_mode = StainMode::Single.code();
        let out = room.set_options(host, &options);
        assert_eq!(
            room.sim().unwrap().config().rules.stain_mode,
            StainMode::Single
        );
        assert!(out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Snapshot(_)))));
    }

    #[test]
    fn a_detached_host_can_still_change_the_options() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        room.set_match(host, false);
        let mut options = room.options_message();
        options.rules.as_mut().expect("rules").mines = true;
        let out = room.set_options(host, &options);
        assert!(!out.to_all().is_empty());
        let sim = room.sim().unwrap();
        assert!(sim.config.rules.mines);
    }

    #[test]
    fn a_map_option_rebuilds_the_running_map() {
        let mut room = started_room(2);
        let host = room.host().unwrap();
        let mut options = room.options_message();
        options.rules.as_mut().expect("rules").map_family = MapFamily::Voronoi.code();
        let out = room.set_options(host, &options);
        assert_eq!(
            room.sim().unwrap().config.rules.map_family,
            MapFamily::Voronoi
        );
        assert!(out
            .to_all()
            .iter()
            .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Snapshot(_)))));
    }
}
