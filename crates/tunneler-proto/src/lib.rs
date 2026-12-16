//! Wire schema shared by the browser client, the authoritative server and
//! external agents. `pb` is generated from `proto/tunneler.proto` with `prost`.

pub mod pb {
    include!(concat!(env!("OUT_DIR"), "/tunneler.rs"));
}

include!(concat!(env!("OUT_DIR"), "/build_id.rs"));

pub use pb::*;

use prost::Message as _;
use tunneler_core::bot::BotOverlay;
use tunneler_core::config::{
    Darkness, Driver as CoreDriver, FriendlyFire, GameConfig, MapFamily, Rules, StainMode,
    Symmetry, MAX_SEED,
};

pub fn encode<M: prost::Message>(msg: &M) -> Vec<u8> {
    msg.encode_to_vec()
}

pub fn decode_client(bytes: &[u8]) -> Result<ClientMessage, prost::DecodeError> {
    ClientMessage::decode(bytes)
}

pub fn decode_server(bytes: &[u8]) -> Result<ServerMessage, prost::DecodeError> {
    ServerMessage::decode(bytes)
}

pub fn decode_cheat(bytes: &[u8]) -> Result<Cheat, prost::DecodeError> {
    Cheat::decode(bytes)
}

pub fn decode_config(bytes: &[u8]) -> Result<Config, prost::DecodeError> {
    Config::decode(bytes)
}

/// The core config encoded in a wire `Config` message.
pub fn config_from_bytes(bytes: &[u8]) -> Result<GameConfig, String> {
    decode_config(bytes).map_err(|e| e.to_string())?.to_core()
}

/// The core rules encoded in a wire `MatchRules` message.
pub fn rules_from_bytes(bytes: &[u8]) -> Result<Rules, String> {
    let rules = MatchRules::decode(bytes).map_err(|e| e.to_string())?;
    Ok(Rules::from(&rules))
}

impl From<&MatchRules> for Rules {
    fn from(w: &MatchRules) -> Self {
        Rules {
            seed: w.seed & MAX_SEED,
            world_w: w.world_w,
            world_h: w.world_h,
            map_family: MapFamily::from_code(w.map_family),
            complexity: w.complexity.min(100) as u16,
            symmetry: Symmetry::from_code(w.symmetry),
            bases_adjacent: w.bases_adjacent,
            water: w.water,
            lava: w.lava,
            rounds_to_win: w.rounds_to_win.max(1),
            respawns_per_team: w.respawns_per_team,
            friendly_fire: FriendlyFire::from_code(w.friendly_fire),
            proportional_digging: w.proportional_digging,
            homebase_damage: w.homebase_damage,
            mines: w.mines,
            mine_hints: w.mine_hints,
            mine_secrecy: w.mine_secrecy,
            darkness: Darkness::from_code(w.darkness),
            darkness_fov: w.darkness_fov,
            stain_mode: StainMode::from_code(w.stain_mode),
            predict_local: w.predict_local,
            interpolate_remote: w.interpolate_remote,
        }
    }
}

impl From<&Rules> for MatchRules {
    fn from(r: &Rules) -> Self {
        MatchRules {
            seed: r.seed,
            world_w: r.world_w,
            world_h: r.world_h,
            map_family: r.map_family.code(),
            complexity: r.complexity as u32,
            symmetry: r.symmetry.code(),
            bases_adjacent: r.bases_adjacent,
            water: r.water,
            lava: r.lava,
            rounds_to_win: r.rounds_to_win,
            respawns_per_team: r.respawns_per_team,
            friendly_fire: r.friendly_fire.code(),
            proportional_digging: r.proportional_digging,
            homebase_damage: r.homebase_damage,
            mines: r.mines,
            mine_hints: r.mine_hints,
            mine_secrecy: r.mine_secrecy,
            darkness: r.darkness.code(),
            darkness_fov: r.darkness_fov,
            stain_mode: r.stain_mode.code(),
            predict_local: r.predict_local,
            interpolate_remote: r.interpolate_remote,
        }
    }
}

impl From<CoreDriver> for Driver {
    fn from(d: CoreDriver) -> Self {
        match d {
            CoreDriver::Human => Driver::Human,
            CoreDriver::Goodboy => Driver::Goodboy,
            CoreDriver::External => Driver::External,
        }
    }
}

impl From<Driver> for CoreDriver {
    fn from(d: Driver) -> Self {
        match d {
            Driver::Human => CoreDriver::Human,
            Driver::Goodboy => CoreDriver::Goodboy,
            Driver::External => CoreDriver::External,
        }
    }
}

impl Config {
    pub fn to_core(&self) -> Result<GameConfig, String> {
        let rules = self
            .rules
            .as_ref()
            .ok_or_else(|| "Config has no rules".to_string())?;
        Ok(GameConfig {
            teams: self.teams,
            team_of_tank: self.team_of_tank.iter().map(|&t| t as u8).collect(),
            drivers: self
                .drivers
                .iter()
                .map(|&d| Driver::try_from(d).map_or(CoreDriver::Human, CoreDriver::from))
                .collect(),
            colors: self.colors.iter().map(|&c| c as u8).collect(),
            rules: Rules::from(rules),
        })
    }
}

impl BotPlan {
    /// The overlay as map cells, shifted from the bot's base-relative frame by
    /// `base`.
    pub fn from_overlay(slot: usize, overlay: &BotOverlay, base: (i32, i32)) -> BotPlan {
        let (bx, by) = base;
        let shifted = |route: &[(i32, i32)]| -> Vec<i32> {
            route
                .iter()
                .flat_map(|&(x, y)| [x.saturating_add(bx), y.saturating_add(by)])
                .collect()
        };
        BotPlan {
            slot: slot as u32,
            long_route: shifted(&overlay.long_route),
            short_route: shifted(&overlay.short_route),
            target_x: overlay.target.map(|(x, _)| x.saturating_add(bx)),
            target_y: overlay.target.map(|(_, y)| y.saturating_add(by)),
            points: overlay
                .points
                .iter()
                .map(|p| BotPoint {
                    x: p.x.saturating_add(bx),
                    y: p.y.saturating_add(by),
                    rgba: p.rgba,
                })
                .collect(),
            text: overlay.text.clone(),
        }
    }
}

impl From<&GameConfig> for Config {
    fn from(c: &GameConfig) -> Self {
        Config {
            rules: Some(MatchRules::from(&c.rules)),
            teams: c.teams,
            team_of_tank: c.team_of_tank.iter().map(|&t| t as u32).collect(),
            colors: c.colors.iter().map(|&c| c as u32).collect(),
            drivers: c.drivers.iter().map(|&d| Driver::from(d) as i32).collect(),
        }
    }
}

impl From<&GameConfig> for Options {
    fn from(c: &GameConfig) -> Self {
        Options {
            rules: Some(MatchRules::from(&c.rules)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_through_the_wire() {
        let mut core = GameConfig::faithful_original(7);
        core.drivers = vec![CoreDriver::Human, CoreDriver::External, CoreDriver::Goodboy];
        core.team_of_tank = vec![0, 1, 1];
        core.colors = vec![3, 4, 5];
        core.rules.friendly_fire = FriendlyFire::On;
        core.rules.respawns_per_team = 2;
        core.rules.darkness = Darkness::Terrain;
        core.rules.darkness_fov = 45;
        core.rules.homebase_damage = true;
        core.rules.mine_secrecy = true;
        core.rules.predict_local = true;
        core.rules.interpolate_remote = true;
        let bytes = encode(&Config::from(&core));
        assert_eq!(config_from_bytes(&bytes).unwrap(), core);
    }

    #[test]
    fn an_unknown_driver_reads_as_human_in_its_own_slot() {
        let mut config = Config::from(&GameConfig::faithful_original(7));
        config.drivers = vec![99, Driver::Goodboy as i32];
        assert_eq!(
            config.to_core().unwrap().drivers,
            vec![CoreDriver::Human, CoreDriver::Goodboy]
        );
    }

    #[test]
    fn a_seed_beyond_2_pow_53_is_masked_on_arrival() {
        let rules = MatchRules {
            seed: u64::MAX,
            ..Default::default()
        };
        assert_eq!(Rules::from(&rules).seed, MAX_SEED);
    }

    #[test]
    fn config_without_rules_is_rejected() {
        let config = Config::default();
        assert!(config.to_core().is_err());
        assert!(config_from_bytes(&encode(&config)).is_err());
    }

    #[test]
    fn client_message_decodes() {
        let msg = ClientMessage {
            kind: Some(client_message::Kind::Input(Input {
                buttons: vec![5, 0],
                tick: 0,
            })),
        };
        let decoded = decode_client(&encode(&msg)).unwrap();
        match decoded.kind {
            Some(client_message::Kind::Input(i)) => assert_eq!(i.buttons, vec![5, 0]),
            other => panic!("wrong kind: {other:?}"),
        }
    }
}
