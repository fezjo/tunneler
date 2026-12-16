use std::io;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::ValueEnum;
use tunneler_core::config::GameConfig;
use tunneler_core::tuning::BOT_TURN_TICKS;
use tunneler_core::world::MAX_TEAMS;

use crate::run::Options;

/// Let the client pick each tank's colour from its team.
const AUTO_COLOR: u8 = 0xff;

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Preset {
    Default,
    Faithful,
    Proboj,
}

pub struct Setup {
    pub seed: u64,
    pub preset: Preset,
    pub rounds_to_win: u32,
    pub turns: u32,
    pub ticks: u32,
    pub timeout: Duration,
    pub homebase_damage: bool,
}

impl Default for Setup {
    fn default() -> Setup {
        Setup {
            seed: 1,
            preset: Preset::Proboj,
            rounds_to_win: 1,
            turns: 5_000,
            ticks: BOT_TURN_TICKS,
            timeout: Duration::from_millis(1000),
            homebase_damage: false,
        }
    }
}

impl Setup {
    pub fn teams(players: usize) -> Vec<u8> {
        let split = players.div_ceil(2);
        (0..players).map(|slot| (slot >= split) as u8).collect()
    }

    pub fn from_args(args: &[(String, String)]) -> io::Result<Setup> {
        let mut setup = Setup::default();
        let mut seed = None;
        for (key, value) in args {
            let bad = || io::Error::other(format!("bad value {value:?} for {key}"));
            let positive = || value.parse().ok().filter(|n: &u32| *n > 0).ok_or_else(bad);
            match key.as_str() {
                "seed" => seed = Some(value.parse().map_err(|_| bad())?),
                "preset" => {
                    setup.preset = match value.as_str() {
                        "faithful" => Preset::Faithful,
                        "proboj" => Preset::Proboj,
                        "default" => Preset::Default,
                        _ => return Err(bad()),
                    }
                }
                "rounds_to_win" => setup.rounds_to_win = positive()?,
                "turns" => setup.turns = positive()?,
                "ticks_per_turn" => setup.ticks = positive()?,
                "timeout_ms" => setup.timeout = Duration::from_millis(positive()?.into()),
                "homebase_damage" => {
                    setup.homebase_damage = match value.as_str() {
                        "1" | "true" => true,
                        "0" | "false" => false,
                        _ => return Err(bad()),
                    }
                }
                _ => eprintln!("ignoring unknown game argument {key}"),
            }
        }
        setup.seed = seed.unwrap_or_else(random_seed);
        Ok(setup)
    }

    pub fn config(&self, team_of_tank: &[u8]) -> GameConfig {
        let mut config = match self.preset {
            Preset::Faithful => GameConfig::faithful_original(self.seed),
            Preset::Default => GameConfig::default_match(self.seed),
            Preset::Proboj => GameConfig::proboj_match(self.seed),
        };
        config.rules.homebase_damage = self.homebase_damage || self.preset == Preset::Proboj;
        if self.preset == Preset::Proboj {
            let teams = team_of_tank
                .iter()
                .copied()
                .max()
                .map_or(1, |t| t as usize + 1);
            let mut sizes = vec![0u32; teams];
            for &team in team_of_tank {
                sizes[team as usize] += 1;
            }
            config.rules.respawns_per_team = 3 * sizes.into_iter().max().unwrap_or(0).max(1);
        } else {
            config.rules.rounds_to_win = self.rounds_to_win;
            config.rules.respawns_per_team = 3;
        }
        config.teams = team_of_tank
            .iter()
            .copied()
            .max()
            .map_or(1, |team| team as u32 + 1)
            .clamp(1, MAX_TEAMS as u32);
        config.team_of_tank = team_of_tank.to_vec();
        config.colors = vec![AUTO_COLOR; team_of_tank.len()];
        config
    }

    /// The runner arguments as `key=value` words, in the names `from_args`
    /// reads. The seed is left out because the recording's config holds it.
    pub fn describe(&self) -> String {
        let preset = match self.preset {
            Preset::Default => "default",
            Preset::Faithful => "faithful",
            Preset::Proboj => "proboj",
        };
        format!(
            "preset={preset} rounds_to_win={} turns={} ticks_per_turn={} timeout_ms={} homebase_damage={}",
            self.rounds_to_win,
            self.turns,
            self.ticks,
            self.timeout.as_millis(),
            u8::from(self.homebase_damage),
        )
    }

    pub fn options(&self) -> Options {
        Options {
            ticks_per_turn: self.ticks,
            max_turns: self.turns,
            early_stop: self.preset == Preset::Proboj,
            cap_draw: self.preset == Preset::Proboj,
        }
    }
}

pub fn random_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    nanos ^ (u64::from(std::process::id()) << 32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tunneler_core::config::FriendlyFire;

    #[test]
    fn players_split_into_two_teams() {
        assert_eq!(Setup::teams(2), vec![0, 1]);
        assert_eq!(Setup::teams(3), vec![0, 0, 1]);
        assert_eq!(Setup::teams(6), vec![0, 0, 0, 1, 1, 1]);
    }

    #[test]
    fn homebase_damage_is_on_for_proboj_and_opt_in_elsewhere() {
        let args = vec![("homebase_damage".to_string(), "true".to_string())];
        let teams = [0, 1];
        assert!(
            Setup::from_args(&args)
                .unwrap()
                .config(&teams)
                .rules
                .homebase_damage
        );
        let faithful = Setup {
            preset: Preset::Faithful,
            ..Setup::default()
        };
        assert!(!faithful.config(&teams).rules.homebase_damage);
        assert!(Setup::default().config(&teams).rules.homebase_damage);
    }

    #[test]
    fn a_described_setup_reads_back_the_same() {
        let setup = Setup {
            preset: Preset::Faithful,
            rounds_to_win: 3,
            turns: 77,
            ticks: 5,
            timeout: Duration::from_millis(250),
            homebase_damage: true,
            ..Setup::default()
        };
        let args: Vec<(String, String)> = setup
            .describe()
            .split(' ')
            .map(|word| {
                let (key, value) = word.split_once('=').unwrap();
                (key.to_string(), value.to_string())
            })
            .collect();
        assert_eq!(
            Setup::from_args(&args).unwrap().describe(),
            setup.describe()
        );
    }

    #[test]
    fn a_bad_game_argument_is_an_error() {
        let arg = |key: &str, value: &str| vec![(key.to_string(), value.to_string())];
        for (key, value) in [
            ("preset", "faithfull"),
            ("rounds_to_win", "0"),
            ("seed", "abc"),
            ("turns", "-5"),
            ("ticks_per_turn", "0"),
            ("timeout_ms", "fast"),
            ("homebase_damage", "yes"),
        ] {
            assert!(Setup::from_args(&arg(key, value)).is_err(), "{key}={value}");
        }
        assert!(Setup::from_args(&arg("preset", "default")).is_ok());
        assert!(Setup::from_args(&arg("typo", "1")).is_ok());
    }

    #[test]
    fn proboj_is_one_round_at_768_with_a_respawn_per_bot() {
        let setup = Setup {
            preset: Preset::Proboj,
            ..Setup::default()
        };
        let one = setup.config(&[0, 1]);
        assert_eq!(one.rules.world_w, 768);
        assert_eq!(one.rules.world_h, 384);
        assert_eq!(one.rules.rounds_to_win, 1);
        assert_eq!(one.rules.respawns_per_team, 3);
        assert_eq!(one.rules.friendly_fire, FriendlyFire::Block);
        assert!(!one.rules.mines);
        assert!(one.rules.homebase_damage);

        let three = setup.config(&[0, 0, 0, 1, 1, 1]);
        assert_eq!(three.rules.respawns_per_team, 9);
        let m = tunneler_core::sim::Match::new(three);
        assert_eq!((m.world.w, m.world.h), (768, 384));
        assert_eq!(m.tanks.len(), 6, "the 768x384 map must place all six");
    }
}
