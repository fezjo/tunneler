use std::io;

use tunneler_core::bot::BotOverlay;
use tunneler_core::sim::Match;
use tunneler_core::tank::{Stat, Stats};
use tunneler_core::tuning::SHIELD_MAX;

use crate::host::{Host, Transport};
use crate::record::Tap;
use crate::text;

/// A draw does not raise a team's wins, so a match that keeps drawing would
/// never end; this caps it at the rounds a decisive best-of would take.
fn max_rounds(rounds_to_win: u32) -> u32 {
    rounds_to_win.saturating_mul(2).saturating_sub(1).max(1)
}

pub struct Options {
    pub ticks_per_turn: u32,
    pub max_turns: u32,
    pub early_stop: bool,
    pub cap_draw: bool,
}

pub struct MatchOutcome {
    pub winner: Option<u8>,
    pub scores: Vec<u32>,
    pub stats: Vec<Stats>,
}

/// Runs the match turn by turn, sending every player its view and stepping
/// `ticks_per_turn` ticks of the simulation per turn.
pub fn play(
    m: &mut Match,
    names: &[String],
    opts: &Options,
    transport: &mut dyn Transport,
) -> io::Result<MatchOutcome> {
    play_tapped(m, names, opts, transport, &mut ())
}

/// Same as `play`, feeding the match to a recorder or another tap.
pub fn play_recorded(
    m: &mut Match,
    names: &[String],
    opts: &Options,
    transport: &mut dyn Transport,
    tap: &mut dyn Tap,
) -> io::Result<MatchOutcome> {
    play_tapped(m, names, opts, transport, tap)
}

fn play_tapped(
    m: &mut Match,
    names: &[String],
    opts: &Options,
    transport: &mut dyn Transport,
    tap: &mut dyn Tap,
) -> io::Result<MatchOutcome> {
    if names.len() != m.tanks.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "one bot per tank",
        ));
    }
    let n = names.len();
    let round_cap = max_rounds(m.config.rules.rounds_to_win);
    tap.start(m);
    let slots: Vec<usize> = (0..n).collect();
    let init = text::init(m, opts.max_turns);
    let mut host = Host::new(m, &slots, opts.ticks_per_turn, &init, transport)?;
    let mut last_damage_turn = 0;
    let mut last_shot = m.last_shot_tick;
    for turn in 1..=opts.max_turns {
        let replies = host.turn(m, transport)?;
        let overlays: Vec<&BotOverlay> = replies.iter().map(|reply| &reply.overlay).collect();
        tap.turn(m, &overlays, host.said());
        for (slot, reply) in replies.iter().enumerate() {
            m.set_input_direct(slot, reply.buttons());
        }
        for _ in 0..opts.ticks_per_turn {
            m.step();
            tap.tick(m);
        }
        if m.last_shot_tick != last_shot {
            last_shot = m.last_shot_tick;
            last_damage_turn = turn;
        }
        if m.over {
            let winner = m.winner();
            let out = outcome(m, winner);
            for slot in 0..n {
                m.set_input_direct(slot, 0);
            }
            while m.round_end > 0 {
                m.step();
                tap.tick(m);
            }
            return Ok(out);
        }
        if m.round >= round_cap {
            return Ok(outcome(m, m.winner()));
        }
        if opts.early_stop && turn >= 1500 && turn - last_damage_turn >= 1000 {
            return Ok(outcome(m, None));
        }
    }
    let winner = if opts.cap_draw { None } else { cap_winner(m) };
    Ok(outcome(m, winner))
}

fn outcome(m: &Match, winner: Option<u8>) -> MatchOutcome {
    MatchOutcome {
        winner,
        scores: score(m, winner),
        stats: m.tanks.iter().map(|tank| tank.stats).collect(),
    }
}

fn cap_winner(m: &Match) -> Option<u8> {
    let kills = |team: u8| -> u32 {
        m.tanks
            .iter()
            .filter(|tank| tank.team == team)
            .map(|tank| tank.stats[Stat::Kills])
            .sum()
    };
    let rank = |team: usize| (m.respawns_left[team], kills(team as u8));
    let best = (0..m.config.teams as usize).map(rank).max()?;
    let mut leaders = (0..m.config.teams as usize).filter(|&team| rank(team) == best);
    let first = leaders.next()?;
    leaders.next().is_none().then_some(first as u8)
}

/// Proboj points for each tank, with 60/20/20 team credit in 3v3.
pub fn score(m: &Match, winner: Option<u8>) -> Vec<u32> {
    let individual: Vec<i64> = (0..m.tanks.len())
        .map(|i| individual_score(m, i, winner))
        .collect();
    (0..m.tanks.len())
        .map(|i| {
            let team = m.tanks[i].team;
            let size = m.tanks.iter().filter(|t| t.team == team).count();
            let milli = if size == 3 {
                let others: i64 = (0..m.tanks.len())
                    .filter(|&j| j != i && m.tanks[j].team == team)
                    .map(|j| individual[j])
                    .sum();
                (6 * individual[i] + 2 * others) / 10
            } else {
                individual[i]
            };
            (milli.max(0) / 1000) as u32
        })
        .collect()
}

fn individual_score(m: &Match, i: usize, winner: Option<u8>) -> i64 {
    let tank = &m.tanks[i];
    let mut score = match winner {
        Some(team) if team == tank.team => 500_000,
        None => 250_000,
        _ => 0,
    };
    score += tank.stats[Stat::Kills] as i64 * 100_000;
    score += tank.stats[Stat::Assists] as i64 * 50_000;
    score -= tank.stats[Stat::Deaths] as i64 * 100_000;
    let damage: i64 = (0..m.tanks.len())
        .map(|v| m.damage_score(i, v) as i64)
        .sum();
    score += damage * 50_000 / SHIELD_MAX as i64;
    if tank.visited_enemy_base {
        score += if m.tanks.iter().filter(|t| t.team == tank.team).count() == 1 {
            150_000
        } else {
            300_000
        };
    }
    score += tank.stats[Stat::Tunnel] as i64 * 25;
    if winner == Some(tank.team) && tank.stats[Stat::Deaths] == 0 {
        score += 100_000;
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;
    use tunneler_core::config::GameConfig;

    fn match_with(teams: u32, team_of_tank: Vec<u8>) -> Match {
        let mut config = GameConfig::faithful_original(1);
        config.teams = teams;
        config.team_of_tank = team_of_tank;
        Match::new(config)
    }

    #[test]
    fn a_full_bar_of_damage_is_fifty_points() {
        let mut m = match_with(2, vec![0, 1]);
        m.round_wins = vec![0, 1];
        m.damage_credit[1] = SHIELD_MAX as u32;
        assert_eq!(score(&m, Some(1))[0], 50);
    }

    #[test]
    fn a_base_visit_scores_its_bonus_once() {
        let mut m = match_with(2, vec![0, 1]);
        m.round_wins = vec![0, 1];
        m.tanks[0].visited_enemy_base = true;
        assert_eq!(score(&m, Some(1))[0], 150);
        assert_eq!(score(&m, Some(1))[0], 150);
    }

    #[test]
    fn a_normal_three_player_win_scores_a_thousand() {
        let mut m = match_with(2, vec![0, 0, 0, 1, 1, 1]);
        m.round_wins = vec![1, 0];
        for i in 0..3 {
            m.tanks[i].stats[Stat::Kills] = 3;
            m.tanks[i].stats[Stat::Assists] = 2;
            m.tanks[i].stats[Stat::Deaths] = 2;
            m.tanks[i].stats[Stat::Tunnel] = 6000;
            for v in 3..6 {
                m.damage_credit[i * 6 + v] = SHIELD_MAX as u32;
            }
        }
        assert_eq!(score(&m, Some(0)), vec![1000, 1000, 1000, 0, 0, 0]);
    }

    #[test]
    fn a_teammates_score_contributes_a_fifth() {
        let mut m = match_with(2, vec![0, 0, 0, 1]);
        m.round_wins = vec![0, 1];
        m.tanks[0].stats[Stat::Kills] = 1;
        m.tanks[3].stats[Stat::Deaths] = 1;
        assert_eq!(score(&m, Some(1)), vec![60, 20, 20, 400]);
    }

    struct Idle;

    impl Transport for Idle {
        fn send(&mut self, _: usize, _: &str) -> io::Result<bool> {
            Ok(true)
        }
        fn read(&mut self, _: usize, _: &Match) -> io::Result<Option<String>> {
            Ok(Some(String::new()))
        }
    }

    #[test]
    fn a_quiet_match_stops_after_1500_turns() {
        let mut m = match_with(2, vec![0, 1]);
        let names = vec!["a".to_string(), "b".to_string()];
        let opts = Options {
            ticks_per_turn: 4,
            max_turns: 2000,
            early_stop: true,
            cap_draw: false,
        };
        assert_eq!(play(&mut m, &names, &opts, &mut Idle).unwrap().winner, None);
        assert_eq!(m.tick, 1500 * 4);
    }

    #[test]
    fn the_cap_prefers_respawns_then_kills() {
        let mut m = match_with(2, vec![0, 1]);
        m.respawns_left = vec![2, 1];
        assert_eq!(cap_winner(&m), Some(0));
        m.respawns_left = vec![1, 1];
        m.tanks[1].stats[Stat::Kills] = 1;
        assert_eq!(cap_winner(&m), Some(1));
        m.tanks[0].stats[Stat::Kills] = 1;
        assert_eq!(cap_winner(&m), None);
    }

    #[test]
    fn a_proboj_cap_is_a_draw() {
        let mut m = match_with(2, vec![0, 1]);
        m.respawns_left = vec![2, 1];
        let names = vec!["a".to_string(), "b".to_string()];
        let opts = Options {
            ticks_per_turn: 4,
            max_turns: 1,
            early_stop: false,
            cap_draw: true,
        };
        assert_eq!(play(&mut m, &names, &opts, &mut Idle).unwrap().winner, None);
    }
}
