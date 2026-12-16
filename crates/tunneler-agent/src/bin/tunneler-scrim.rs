use std::collections::HashSet;
use std::fs;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Parser;
use serde_json::json;
use tunneler_agent::entrants::{self, Kind};
use tunneler_agent::host::Said;
use tunneler_agent::seats::{Seat, Seats};
use tunneler_agent::spawn::Spawn;
use tunneler_agent::{play_recorded, Preset, Recorder, Setup, Tap};
use tunneler_core::bot::{BotOverlay, Factory};
use tunneler_core::sim::Match;
use tunneler_core::tank::{Stat, Stats};
use tunneler_core::tuning::BOT_TURN_TICKS;
use tunneler_core::world::MAX_TEAMS;

#[cfg(feature = "ai")]
const AI: Option<Factory> = Some(tunneler_goodboy::brain);
#[cfg(not(feature = "ai"))]
const AI: Option<Factory> = None;

#[derive(Parser)]
#[command(
    name = "tunneler-scrim",
    version,
    about = "Run a local series of Tunneler bot scrims"
)]
struct Args {
    /// Teams as entrant numbers or unique name prefixes, e.g. "p,b p,b".
    #[arg(long, value_name = "TEAMS")]
    setup: Option<String>,
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    matches: u32,
    #[arg(long, default_value = "proboj/bots", value_name = "DIR")]
    bots: PathBuf,
    /// Seed of the first match; the default draws a fresh random seed.
    #[arg(long)]
    seed: Option<u64>,
    #[arg(long, value_enum, default_value_t = Preset::Proboj)]
    preset: Preset,
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..))]
    rounds_to_win: u32,
    #[arg(long, default_value_t = 5_000, value_parser = clap::value_parser!(u32).range(1..))]
    turns: u32,
    #[arg(long, default_value_t = BOT_TURN_TICKS, value_parser = clap::value_parser!(u32).range(1..))]
    ticks_per_turn: u32,
    #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u64).range(1..))]
    timeout_ms: u64,
    /// Enable homebase damage outside the Proboj preset.
    #[arg(long)]
    homebase_damage: bool,
    /// Where match recordings go; created when missing.
    #[arg(long, default_value = "proboj/matches", value_name = "DIR")]
    record_dir: PathBuf,
    #[arg(long)]
    no_record: bool,
    /// Print one JSON line per match instead of the human report.
    #[arg(long)]
    json: bool,
}

struct Tank {
    name: String,
    team: u8,
    runs: Runs,
}

enum Runs {
    Command(String),
    Brain(Factory),
}

/// Records the match and times each round, from the reset that starts it to the
/// tick that awards it.
struct Session {
    record: Recorder,
    start: u64,
    round: u32,
    holding: bool,
    round_ticks: Vec<u64>,
}

impl Session {
    fn new(names: &[String]) -> Session {
        Session {
            record: Recorder::new(names),
            start: 0,
            round: 0,
            holding: false,
            round_ticks: Vec::new(),
        }
    }
}

impl Tap for Session {
    fn start(&mut self, m: &Match) {
        self.record.start(m);
        self.start = m.tick;
        self.round = m.round;
    }

    fn turn(&mut self, m: &Match, overlays: &[&BotOverlay], said: &[Said]) {
        self.record.turn(m, overlays, said);
    }

    fn tick(&mut self, m: &Match) {
        self.record.tick(m);
        if m.round != self.round {
            self.round_ticks.push(m.tick - self.start);
            self.round = m.round;
            self.holding = true;
        } else if self.holding && m.round_end == 0 {
            self.start = m.tick;
            self.holding = false;
        }
    }
}

fn main() {
    let args = Args::parse();
    if let Err(err) = run(args) {
        eprintln!("{err}");
        std::process::exit(1);
    }
}

fn run(args: Args) -> io::Result<()> {
    let mut entrants = entrants::scan(&args.bots)?;
    entrants.extend(AI.map(entrants::goodboy));

    let human = !args.json;
    if human {
        println!("Entrants (numbers or name prefixes):");
    }
    for (i, entrant) in entrants.iter().enumerate().filter(|_| human) {
        let kind = match &entrant.kind {
            Kind::Python(path) => format!("python  {}", path.display()),
            Kind::Cpp(path) => format!("c++     {}", path.display()),
            Kind::Goodboy(_) => "rust    in-process bot, sees the whole map".to_string(),
        };
        println!("  {:>2}  {:<14} {kind}", i + 1, entrant.name);
    }

    let entrant_names: Vec<String> = entrants
        .iter()
        .map(|entrant| entrant.name.clone())
        .collect();
    let text = match &args.setup {
        Some(text) => text.clone(),
        None => {
            println!("\nTeams as entrant numbers or name prefixes, e.g. \"p,b p,b\":");
            let mut line = String::new();
            io::stdin().lock().read_line(&mut line)?;
            line
        }
    };
    let lineup = parse_teams(&text, &entrant_names)?;

    let mut used = HashSet::new();
    let mut tanks = Vec::new();
    for &(pick, team) in &lineup {
        let entrant = &entrants[pick];
        let name = unique(&entrant.name, &mut used);
        let runs = match (&entrant.kind, entrant.command()?) {
            (Kind::Goodboy(brain), _) => Runs::Brain(*brain),
            (_, Some(command)) => Runs::Command(command),
            (_, None) => return Err(io::Error::other("an entrant has no command")),
        };
        tanks.push(Tank { name, team, runs });
    }

    let mut setup = Setup {
        seed: args.seed.unwrap_or_else(tunneler_agent::setup::random_seed),
        preset: args.preset,
        rounds_to_win: args.rounds_to_win,
        turns: args.turns,
        ticks: args.ticks_per_turn,
        timeout: Duration::from_millis(args.timeout_ms),
        homebase_damage: args.homebase_damage,
    };
    let teams: Vec<u8> = tanks.iter().map(|tank| tank.team).collect();

    if human {
        println!("\n{} players, {} teams", tanks.len(), team_count(&teams));
        for (slot, tank) in tanks.iter().enumerate() {
            println!("  slot {slot}  team {}  {}", tank.team, tank.name);
        }
    }

    let base = setup.seed;
    let mut wins = vec![0u32; team_count(&teams) as usize];
    let mut totals = vec![[0u64; 3]; tanks.len()];
    for game in 0..args.matches {
        setup.seed = base.wrapping_add(game as u64);
        let names: Vec<String> = tanks.iter().map(|tank| tank.name.clone()).collect();
        let mut m = Match::new(setup.config(&teams));
        let mut transport = spawn(&m, &tanks, setup.timeout)?;
        let mut session = Session::new(&names);
        session.record.setup = Some(setup.describe());
        let played = play_recorded(
            &mut m,
            &names,
            &setup.options(),
            &mut transport,
            &mut session,
        );
        let outcome = match played {
            Ok(outcome) => outcome,
            Err(err) => {
                if args.json {
                    let error = err.to_string();
                    println!("{}", json!({"error": error, "exits": exits(&transport)}));
                }
                return Err(err);
            }
        };
        let path = args
            .record_dir
            .join(format!("match-{}-{}.tun", now().as_millis(), setup.seed));
        if !args.no_record {
            fs::create_dir_all(&args.record_dir)?;
            session.record.write(&path)?;
        }

        let winner = outcome.winner;
        let scores = outcome.scores;
        let stats = outcome.stats;
        for (i, &score) in scores.iter().enumerate() {
            totals[i][0] += u64::from(score);
            totals[i][1] += u64::from(stats[i][Stat::Kills]);
            totals[i][2] += u64::from(stats[i][Stat::Deaths]);
        }
        let points = team_points(&m, &scores);
        if let Some(team) = winner {
            wins[team as usize] += 1;
        }
        let recording = (!args.no_record).then(|| absolute(&path));
        if args.json {
            println!(
                "{}",
                json!({
                    "seed": setup.seed,
                    "winner": winner,
                    "rounds": m.round_wins,
                    "points": points,
                    "stats": stat_rows(&tanks, &scores, &stats),
                    "exits": exits(&transport),
                    "recording": recording,
                })
            );
            continue;
        }
        let result = match winner {
            Some(team) => format!("team {team} wins"),
            None => "draw".to_string(),
        };
        println!(
            "match {}/{}  seed {}  {}  round wins {}  points {}",
            game + 1,
            args.matches,
            setup.seed,
            result,
            dashes(&m.round_wins),
            dashes(&points)
        );
        let ticks: Vec<String> = session.round_ticks.iter().map(u64::to_string).collect();
        if !ticks.is_empty() {
            println!("  round ticks {}", ticks.join("-"));
        }
        print_stats(&tanks, &scores, &stats);
        if let Some(path) = recording {
            println!("  recording {}", path.display());
        }
    }
    if args.json {
        return Ok(());
    }

    println!(
        "\n{:<16} {:>4} {:>6} {:>6} {:>11} {:>10} {:>11}",
        "entrant", "team", "wins", "rate", "mean-score", "mean-kills", "mean-deaths"
    );
    let n = args.matches as f64;
    for (i, tank) in tanks.iter().enumerate() {
        let won = wins[tank.team as usize];
        let rate = won as f64 * 100.0 / n;
        println!(
            "{:<16} {:>4} {:>6} {:>5.0}% {:>11.0} {:>10.1} {:>11.1}",
            tank.name,
            tank.team,
            won,
            rate,
            totals[i][0] as f64 / n,
            totals[i][1] as f64 / n,
            totals[i][2] as f64 / n
        );
    }
    Ok(())
}

fn team_count(teams: &[u8]) -> u32 {
    teams
        .iter()
        .copied()
        .max()
        .map_or(0, |team| team as u32 + 1)
}

fn parse_teams(text: &str, names: &[String]) -> io::Result<Vec<(usize, u8)>> {
    let mut lineup = Vec::new();
    let mut team = 0usize;
    for group in text.split_whitespace() {
        if team >= MAX_TEAMS as usize {
            return Err(io::Error::other(format!("at most {MAX_TEAMS} teams")));
        }
        for word in group.split(',') {
            let word = word.trim();
            if word.is_empty() {
                return Err(io::Error::other("empty entrant"));
            }
            lineup.push((resolve(word, names)?, team as u8));
        }
        team += 1;
    }
    if team < 2 {
        return Err(io::Error::other("give at least two teams"));
    }
    Ok(lineup)
}

fn resolve(word: &str, names: &[String]) -> io::Result<usize> {
    if let Ok(number) = word.parse::<usize>() {
        if (1..=names.len()).contains(&number) {
            return Ok(number - 1);
        }
    }
    let exact: Vec<usize> = names
        .iter()
        .enumerate()
        .filter(|(_, name)| name.eq_ignore_ascii_case(word))
        .map(|(index, _)| index)
        .collect();
    if let [index] = exact.as_slice() {
        return Ok(*index);
    }
    let prefix = word.to_ascii_lowercase();
    let matches: Vec<usize> = names
        .iter()
        .enumerate()
        .filter(|(_, name)| name.to_ascii_lowercase().starts_with(&prefix))
        .map(|(index, _)| index)
        .collect();
    match matches.as_slice() {
        [index] => Ok(*index),
        [] => Err(io::Error::other(format!("no entrant matches {word:?}"))),
        _ => Err(io::Error::other(format!(
            "{word:?} is ambiguous: {}",
            matches
                .iter()
                .map(|&index| names[index].as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

fn unique(name: &str, used: &mut HashSet<String>) -> String {
    if used.insert(name.to_string()) {
        return name.to_string();
    }
    for i in 2.. {
        let candidate = format!("{name}-{i}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!()
}

fn now() -> Duration {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
}

fn absolute(path: &Path) -> PathBuf {
    entrants::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn spawn(m: &Match, tanks: &[Tank], timeout: Duration) -> io::Result<Seats> {
    let mut players = Vec::new();
    let mut seats = Vec::new();
    for (slot, tank) in tanks.iter().enumerate() {
        match &tank.runs {
            Runs::Brain(brain) => seats.push(Seat::Brain(brain(slot, m))),
            Runs::Command(command) => {
                players.push((tank.name.clone(), command.clone()));
                seats.push(Seat::Remote(players.len() - 1));
            }
        }
    }
    Ok(Seats::new(Spawn::new(&players, timeout)?, seats))
}

fn exits(transport: &Seats) -> Vec<serde_json::Value> {
    let exits = transport.exits();
    let named = |(slot, exit)| json!({"slot": slot, "kind": exit});
    exits.into_iter().map(named).collect()
}

fn stat_rows(tanks: &[Tank], scores: &[u32], stats: &[Stats]) -> Vec<serde_json::Value> {
    let rows = tanks.iter().zip(scores).zip(stats);
    let row = |((tank, &score), s): ((&Tank, &u32), &Stats)| {
        json!({
            "team": tank.team,
            "score": score,
            "kills": s[Stat::Kills],
            "assists": s[Stat::Assists],
            "deaths": s[Stat::Deaths],
            "shots": s[Stat::ShotsFired],
            "hits": s[Stat::ShotsHit],
            "dug": s[Stat::Tunnel],
            "travelled": s[Stat::Distance],
            "mines": s[Stat::MinesPlanted],
            "mine_hits": s[Stat::MineHits],
            "mine_triggers": s[Stat::MineTriggers],
        })
    };
    rows.map(row).collect()
}

fn print_stats(tanks: &[Tank], scores: &[u32], stats: &[Stats]) {
    println!(
        "  {:<16} {:>4} {:>6} {:>6} {:>7} {:>6} {:>6} {:>5} {:>5} {:>9} {:>6} {:>6} {:>6}",
        "bot",
        "team",
        "score",
        "kills",
        "assists",
        "deaths",
        "shots",
        "hits",
        "dug",
        "travelled",
        "mines",
        "mhits",
        "mtrig"
    );
    for (i, tank) in tanks.iter().enumerate() {
        let s = stats[i];
        println!(
            "  {:<16} {:>4} {:>6} {:>6} {:>7} {:>6} {:>6} {:>5} {:>5} {:>9} {:>6} {:>6} {:>6}",
            tank.name,
            tank.team,
            scores[i],
            s[Stat::Kills],
            s[Stat::Assists],
            s[Stat::Deaths],
            s[Stat::ShotsFired],
            s[Stat::ShotsHit],
            s[Stat::Tunnel],
            s[Stat::Distance],
            s[Stat::MinesPlanted],
            s[Stat::MineHits],
            s[Stat::MineTriggers]
        );
    }
}

fn team_points(m: &Match, scores: &[u32]) -> Vec<u32> {
    let mut points = vec![0; m.config.teams as usize];
    for (slot, &score) in scores.iter().enumerate() {
        points[m.tanks[slot].team as usize] += score;
    }
    points
}

fn dashes(values: &[u32]) -> String {
    values
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teams_are_groups_of_entrant_numbers() {
        let names: Vec<String> = ["a", "b", "c"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        let lineup = parse_teams("1,1,2 2,2,3 1,2,3", &names).unwrap();
        assert_eq!(lineup.len(), 9);
        let teams: Vec<u8> = lineup.iter().map(|(_, team)| *team).collect();
        assert_eq!(teams, [0, 0, 0, 1, 1, 1, 2, 2, 2]);
        let picks: Vec<usize> = lineup.iter().map(|(pick, _)| *pick).collect();
        assert_eq!(picks, [0, 0, 1, 1, 1, 2, 0, 1, 2]);
    }

    #[test]
    fn a_team_group_must_hold_known_entrants() {
        let names: Vec<String> = ["a", "b", "c"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        assert!(parse_teams("1 2", &names[..2]).is_ok());
        assert!(parse_teams("1", &names).is_err());
        assert!(parse_teams("0,1 2", &names).is_err());
        assert!(parse_teams("1,4 2", &names).is_err());
        assert!(parse_teams("1,,2 3", &names).is_err());
    }

    #[test]
    fn name_prefixes_pick_entrants() {
        let names: Vec<String> = ["pynimal", "bishop", "hunter"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        assert_eq!(
            parse_teams("p,b h", &names).unwrap(),
            vec![(0, 0), (1, 0), (2, 1)]
        );
        assert_eq!(
            parse_teams("pyn bis", &names).unwrap(),
            vec![(0, 0), (1, 1)]
        );
    }

    #[test]
    fn an_ambiguous_prefix_is_rejected() {
        let names: Vec<String> = ["comet1", "comet2"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        let error = parse_teams("com x", &names).unwrap_err();
        assert!(error.to_string().contains("ambiguous"));
    }

    #[test]
    fn an_exact_name_wins_over_a_longer_prefix() {
        let names: Vec<String> = ["p", "pynimal"]
            .iter()
            .map(|name| name.to_string())
            .collect();
        assert_eq!(parse_teams("p p", &names).unwrap(), vec![(0, 0), (0, 1)]);
    }

    #[test]
    fn the_team_with_more_rounds_wins() {
        let mut m = Match::new(tunneler_core::config::GameConfig::faithful_original(3));
        m.round_wins = vec![2, 0];
        assert_eq!(m.winner(), Some(0));
        m.round_wins = vec![0, 2];
        assert_eq!(m.winner(), Some(1));
    }

    #[test]
    fn equal_rounds_are_a_draw() {
        let mut m = Match::new(tunneler_core::config::GameConfig::faithful_original(3));
        m.round_wins = vec![1, 1];
        assert_eq!(m.winner(), None);
    }

    #[test]
    fn round_ticks_stop_at_the_award_and_resume_after_the_hold() {
        let mut m = Match::new(tunneler_core::config::GameConfig::faithful_original(3));
        m.config.rules.rounds_to_win = 2;
        let names = vec!["a".to_string(), "b".to_string()];
        let mut session = Session::new(&names);
        session.start(&m);
        m.tanks[1].alive = false;
        for _ in 0..10_000 {
            m.step();
            session.tick(&m);
            if m.round_wins[0] == 2 {
                break;
            }
            if m.round == 1 && m.round_end == 0 {
                m.tanks[1].alive = false;
            }
        }
        assert_eq!(session.round_ticks, vec![1, 1]);
    }

    #[test]
    fn duplicate_names_get_suffixes() {
        let mut used = HashSet::new();
        assert_eq!(unique("bot", &mut used), "bot");
        assert_eq!(unique("bot", &mut used), "bot-2");
        assert_eq!(unique("bot", &mut used), "bot-3");
    }
}
