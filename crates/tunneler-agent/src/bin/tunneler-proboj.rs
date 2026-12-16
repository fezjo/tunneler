use std::io;
use std::path::PathBuf;
use std::time::Duration;

use clap::Parser;
use tunneler_agent::runner::Runner;
use tunneler_agent::spawn::Spawn;
use tunneler_agent::{play_recorded, Preset, Recorder, Setup};
use tunneler_core::sim::Match;
use tunneler_core::tuning::BOT_TURN_TICKS;

#[derive(Parser)]
#[command(
    name = "tunneler-proboj",
    version,
    about = "Tunneler Proboj game server"
)]
struct Args {
    /// Start the bots here instead of serving the Proboj runner on stdin.
    #[arg(long)]
    spawn: bool,
    /// One bot as NAME=COMMAND, in slot order (with --spawn).
    #[arg(long = "player", value_name = "NAME=COMMAND")]
    players: Vec<String>,
    /// Write the match recording to this path (with --spawn).
    #[arg(long, value_name = "PATH")]
    record: Option<PathBuf>,
    #[arg(long)]
    seed: Option<u64>,
    #[arg(long, value_enum, default_value_t = Preset::Proboj)]
    preset: Preset,
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    rounds_to_win: u32,
    #[arg(long, default_value_t = 5_000, value_parser = clap::value_parser!(u32).range(1..))]
    turns: u32,
    #[arg(long, default_value_t = BOT_TURN_TICKS, value_parser = clap::value_parser!(u32).range(1..))]
    ticks_per_turn: u32,
    #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(1..))]
    timeout_ms: u64,
    /// Enable homebase damage outside the Proboj preset.
    #[arg(long)]
    homebase_damage: bool,
}

fn main() {
    let args = Args::parse();
    if let Err(err) = run(args) {
        eprintln!("{err}");
        std::process::exit(1);
    }
}

fn run(args: Args) -> io::Result<()> {
    if args.spawn {
        spawn_mode(&args)
    } else {
        runner_mode()
    }
}

fn runner_mode() -> io::Result<()> {
    let (mut runner, setup) = Runner::start()?;
    let players = setup.players;
    if players.is_empty() {
        return Err(no_players());
    }
    let game = Setup::from_args(&setup.args)?;
    eprintln!("seed {}", game.seed);
    let teams = Setup::teams(players.len());
    let mut m = Match::new(game.config(&teams));
    let mut record = Recorder::new(&players);
    record.setup = Some(game.describe());
    let outcome = play_recorded(&mut m, &players, &game.options(), &mut runner, &mut record)?;
    runner.observer(&record.block())?;
    let scores: Vec<(String, u32)> = players.into_iter().zip(outcome.scores).collect();
    runner.scores(&scores)?;
    runner.end()
}

fn spawn_mode(args: &Args) -> io::Result<()> {
    let mut players = Vec::new();
    for text in &args.players {
        let (name, command) = text
            .split_once('=')
            .ok_or_else(|| io::Error::other(format!("expected NAME=COMMAND, got {text}")))?;
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            return Err(io::Error::other(format!(
                "player name must be one word: {name}"
            )));
        }
        players.push((name.to_string(), command.to_string()));
    }
    if players.is_empty() {
        return Err(no_players());
    }
    let setup = Setup {
        seed: args.seed.unwrap_or_else(tunneler_agent::setup::random_seed),
        preset: args.preset,
        rounds_to_win: args.rounds_to_win,
        turns: args.turns,
        ticks: args.ticks_per_turn,
        timeout: Duration::from_millis(args.timeout_ms),
        homebase_damage: args.homebase_damage,
    };
    eprintln!("seed {}", setup.seed);
    let teams = Setup::teams(players.len());
    let names: Vec<String> = players.iter().map(|(name, _)| name.clone()).collect();
    let mut m = Match::new(setup.config(&teams));
    let mut transport = Spawn::new(&players, setup.timeout)?;
    let mut record = Recorder::new(&names);
    record.setup = Some(setup.describe());
    let outcome = play_recorded(
        &mut m,
        &names,
        &setup.options(),
        &mut transport,
        &mut record,
    )?;
    if let Some(path) = &args.record {
        record.write(path)?;
    }
    for (name, points) in names.iter().zip(outcome.scores) {
        println!("{name} {points}");
    }
    Ok(())
}

fn no_players() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "no players")
}
