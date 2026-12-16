use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
#[cfg(unix)]
use std::sync::{Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};

use tunneler_core::sim::Match;

use crate::host::Transport;

/// Process groups of the live bots, killed when the agent is interrupted.
#[cfg(unix)]
static GROUPS: Mutex<Vec<i32>> = Mutex::new(Vec::new());

#[cfg(unix)]
fn kill_group(group: i32) {
    // SAFETY: signalling a process group this agent started.
    unsafe {
        libc::kill(-group, libc::SIGKILL);
    }
}

#[cfg(windows)]
fn kill_tree(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .status();
}

#[cfg(unix)]
fn kill_on_interrupt() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let _ = ctrlc::set_handler(|| {
            for &group in GROUPS.lock().unwrap_or_else(|err| err.into_inner()).iter() {
                kill_group(group);
            }
            std::process::exit(130);
        });
    });
}

const MAX_REPLY_BYTES: usize = 64 * 1024;

pub struct Spawn {
    children: Vec<Child>,
    turn_start: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Exit {
    Timeout,
    Input,
    Exited,
}

pub struct Child {
    name: String,
    tx: Sender<String>,
    rx: Receiver<Option<(Instant, String)>>,
    process: std::process::Child,
    dead: bool,
    exit: Option<Exit>,
    budget: Duration,
    turns: u32,
    misses: u32,
    streak: u32,
}

impl Spawn {
    /// `players`: one `(name, command)` per tank, the command run through a shell.
    /// `cap` is the base per-turn budget.
    pub fn new(players: &[(String, String)], cap: Duration) -> io::Result<Spawn> {
        #[cfg(unix)]
        kill_on_interrupt();
        let mut children = Vec::with_capacity(players.len());
        for (name, command) in players {
            match Child::new(name.clone(), command, cap) {
                Ok(child) => children.push(child),
                Err(err) => {
                    for mut child in children {
                        child.terminate();
                    }
                    return Err(err);
                }
            }
        }
        Ok(Spawn {
            children,
            turn_start: None,
        })
    }

    pub fn begin_turn(&mut self) {
        self.turn_start = Some(Instant::now());
    }

    /// Why each bot left the match, by spawn index.
    pub fn exits(&self) -> Vec<(usize, Exit)> {
        let exits = self.children.iter().enumerate();
        exits
            .filter_map(|(index, child)| child.exit.map(|exit| (index, exit)))
            .collect()
    }
}

fn too_many_misses(turn: u32, misses: u32, streak: u32) -> bool {
    turn > 50 && (streak >= 5 || misses * 10 > turn)
}

fn wait_budget(turn: u32, budget: Duration) -> Duration {
    if turn == 1 {
        budget * 10
    } else if turn <= 50 {
        budget * 4
    } else {
        budget * 2
    }
}

impl Child {
    fn new(name: String, command: &str, cap: Duration) -> io::Result<Child> {
        let mut shell = if cfg!(windows) {
            let mut shell = Command::new("cmd");
            shell.arg("/S").arg("/C");
            #[cfg(windows)]
            std::os::windows::process::CommandExt::raw_arg(&mut shell, format!("\"{command}\""));
            shell
        } else {
            let mut shell = Command::new("sh");
            shell.arg("-c").arg(command);
            shell
        };
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut shell, 0);
        let mut process = shell
            .env("TUNNELER_BOT_NAME", &name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        #[cfg(unix)]
        GROUPS.lock().unwrap().push(process.id() as i32);
        let stdin = process.stdin.take().expect("piped stdin");
        let stdout = process.stdout.take().expect("piped stdout");
        let (tx, blocks) = mpsc::channel();
        let (blocks_tx, rx) = mpsc::channel();
        thread::spawn(move || write_blocks(stdin, blocks));
        let reader = name.clone();
        thread::spawn(move || read_blocks(BufReader::new(stdout), &reader, blocks_tx));
        Ok(Child {
            name,
            tx,
            rx,
            process,
            dead: false,
            exit: None,
            budget: cap,
            turns: 0,
            misses: 0,
            streak: 0,
        })
    }

    /// Reports why the bot is gone, then kills it. A bot that stays silent
    /// would otherwise just stop playing with no clue in the output.
    fn die(&mut self, exit: Exit, reason: &str) {
        if !self.dead {
            eprintln!("bot {} {}", self.name, reason);
            self.exit = Some(exit);
        }
        self.terminate();
    }

    fn drop_stale_replies(&mut self) {
        while let Ok(reply) = self.rx.try_recv() {
            if reply.is_none() {
                self.die(Exit::Exited, "exited");
                return;
            }
        }
    }

    fn terminate(&mut self) {
        if self.dead {
            return;
        }
        self.dead = true;
        #[cfg(unix)]
        {
            let group = self.process.id() as i32;
            kill_group(group);
            GROUPS.lock().unwrap().retain(|&other| other != group);
        }
        #[cfg(windows)]
        kill_tree(self.process.id());
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn write_blocks(mut out: impl Write, blocks: Receiver<String>) {
    for block in blocks {
        let written = out
            .write_all(block.as_bytes())
            .and_then(|_| out.write_all(b"\n.\n"))
            .and_then(|_| out.flush());
        if written.is_err() {
            return;
        }
    }
}

fn read_blocks(mut input: impl BufRead, name: &str, blocks: Sender<Option<(Instant, String)>>) {
    let mut lines = Vec::new();
    let mut size = 0;
    let mut chunk = Vec::new();
    loop {
        chunk.clear();
        let limit = MAX_REPLY_BYTES as u64 + 1;
        match input.by_ref().take(limit).read_until(b'\n', &mut chunk) {
            Ok(0) | Err(_) => {
                let _ = blocks.send(None);
                return;
            }
            Ok(read) => size += read,
        }
        let line = String::from_utf8_lossy(&chunk);
        let line = line.trim_end_matches(['\r', '\n']);
        if line != "." {
            if size <= MAX_REPLY_BYTES {
                lines.push(line.to_owned());
            }
            continue;
        }
        if size > MAX_REPLY_BYTES {
            eprintln!("bot {name} reply over {MAX_REPLY_BYTES} bytes ignored");
            lines.clear();
        }
        let block = lines.join("\n");
        lines.clear();
        size = 0;
        if blocks.send(Some((Instant::now(), block))).is_err() {
            return;
        }
    }
}

impl Transport for Spawn {
    fn begin_turn(&mut self) {
        Spawn::begin_turn(self);
    }

    fn send(&mut self, player: usize, block: &str) -> io::Result<bool> {
        let Some(child) = self.children.get_mut(player) else {
            return Ok(false);
        };
        child.drop_stale_replies();
        if !child.dead
            && child
                .tx
                .send(block.trim_end_matches('\n').to_owned())
                .is_err()
        {
            child.die(Exit::Input, "closed its input");
        }
        Ok(!child.dead)
    }

    fn read(&mut self, player: usize, _m: &Match) -> io::Result<Option<String>> {
        self.read_turn(player)
    }
}

impl Spawn {
    /// One turn's reply. The hard wait is ten times the base budget on turn 1,
    /// four times on turns 2..=50, and twice after that. A late reply within
    /// the hard wait is a miss; missing the hard wait kills the process.
    pub fn read_turn(&mut self, player: usize) -> io::Result<Option<String>> {
        Ok(self.read_turn_timed(player)?.map(|(block, _)| block))
    }

    /// [`Spawn::read_turn`] with the wall time from the shared turn start to
    /// the reply, in microseconds.
    pub fn read_turn_timed(&mut self, player: usize) -> io::Result<Option<(String, u32)>> {
        let turn_start = self.turn_start.unwrap_or_else(Instant::now);
        let Some(child) = self.children.get_mut(player) else {
            return Ok(None);
        };
        if child.dead {
            return Ok(None);
        }
        child.turns += 1;
        let turn = child.turns;
        let wait = wait_budget(turn, child.budget);
        let left = (turn_start + wait).saturating_duration_since(Instant::now());
        let reply = child.rx.recv_timeout(left);
        match reply {
            Ok(Some((arrived, block))) => {
                if arrived.duration_since(turn_start) > wait {
                    child.die(
                        Exit::Timeout,
                        &format!("missed its {} ms deadline", wait.as_millis()),
                    );
                    return Ok(None);
                }
                let late = arrived.duration_since(turn_start) > child.budget;
                if late {
                    if turn > 50 {
                        child.misses += 1;
                        child.streak += 1;
                    } else {
                        child.streak = 0;
                    }
                    if too_many_misses(turn, child.misses, child.streak) {
                        child.die(Exit::Timeout, "missed too many deadlines");
                        return Ok(None);
                    }
                } else {
                    child.streak = 0;
                }
                let us = arrived
                    .saturating_duration_since(turn_start)
                    .as_micros()
                    .min(u128::from(u32::MAX)) as u32;
                Ok(Some((block, us)))
            }
            Ok(None) => {
                child.die(Exit::Exited, "exited");
                Ok(None)
            }
            Err(_) => {
                child.die(
                    Exit::Timeout,
                    &format!("missed its {} ms deadline", wait.as_millis()),
                );
                Ok(None)
            }
        }
    }
}

impl Drop for Spawn {
    fn drop(&mut self) {
        for child in &mut self.children {
            if !child.dead {
                child.terminate();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn an_extra_reply_does_not_delay_every_later_turn() {
        let script = "n=0; while IFS= read -r l; do if [ \"$l\" = . ]; then n=$((n+1)); \
            if [ $n = 1 ]; then printf 'extra\\n.\\n'; fi; printf 'turn%s\\n.\\n' $n; fi; done";
        let mut spawn = Spawn::new(
            &[("bot".to_owned(), script.to_owned())],
            Duration::from_millis(500),
        )
        .unwrap();
        let mut replies = Vec::new();
        for _ in 0..3 {
            spawn.begin_turn();
            spawn.send(0, "view").unwrap();
            replies.push(spawn.read_turn(0).unwrap().unwrap());
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(replies, ["extra", "turn2", "turn3"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_larger_timeout_lets_a_slow_first_reply_arrive() {
        let script = "sleep 1; printf 'first\\n.\\n'; while IFS= read -r l; do \
            if [ \"$l\" = . ]; then printf '.\\n'; fi; done";
        let mut spawn = Spawn::new(
            &[("bot".to_owned(), script.to_owned())],
            Duration::from_millis(1000),
        )
        .unwrap();
        spawn.begin_turn();
        spawn.send(0, "view").unwrap();
        assert_eq!(spawn.read_turn(0).unwrap(), Some("first".to_owned()));
    }

    #[cfg(unix)]
    #[test]
    fn a_bot_that_quits_is_reported_as_exited() {
        let mut spawn = Spawn::new(
            &[("bot".to_owned(), "exit 0".to_owned())],
            Duration::from_millis(500),
        )
        .unwrap();
        spawn.begin_turn();
        assert_eq!(spawn.read_turn(0).unwrap(), None);
        assert_eq!(spawn.exits(), [(0, Exit::Exited)]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn killing_a_bot_kills_what_its_shell_started() {
        use std::fs;
        use std::path::Path;

        let dir = std::env::temp_dir().join(format!("tunneler-orphan-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let pid_file = dir.join("pid");
        let command = format!("sleep 60 & echo $! > '{}'; wait", pid_file.display());
        let spawn = Spawn::new(&[("bot".to_owned(), command)], Duration::from_millis(500)).unwrap();
        let pid = loop {
            if let Some(pid) = fs::read_to_string(&pid_file)
                .ok()
                .and_then(|text| text.trim().parse::<u32>().ok())
            {
                break pid;
            }
            thread::sleep(Duration::from_millis(10));
        };
        drop(spawn);
        let gone = (0..100).any(|_| {
            thread::sleep(Duration::from_millis(20));
            !Path::new(&format!("/proc/{pid}")).exists()
        });
        fs::remove_dir_all(dir).unwrap();
        assert!(gone, "the grandchild outlived its bot");
    }

    #[test]
    fn an_oversized_reply_is_emptied_and_the_next_one_still_arrives() {
        let big = "DBG_TEXT x\n".repeat(MAX_REPLY_BYTES);
        let stream = format!("{big}.\nACTION n 0\n.\n");
        let (tx, rx) = mpsc::channel();
        read_blocks(stream.as_bytes(), "bot", tx);
        let blocks: Vec<Option<String>> = rx.iter().map(|b| b.map(|(_, text)| text)).collect();
        assert_eq!(
            blocks,
            [Some(String::new()), Some("ACTION n 0".into()), None]
        );
    }

    #[test]
    fn misses_are_ignored_in_the_first_fifty_turns() {
        assert!(!too_many_misses(50, 50, 50));
    }

    #[test]
    fn the_first_turn_gets_ten_times_the_hard_wait() {
        let budget = Duration::from_millis(100);
        assert_eq!(wait_budget(1, budget), Duration::from_millis(1000));
        assert_eq!(wait_budget(2, budget), Duration::from_millis(400));
        assert_eq!(wait_budget(50, budget), Duration::from_millis(400));
        assert_eq!(wait_budget(51, budget), Duration::from_millis(200));
    }

    #[test]
    fn five_in_a_row_or_over_ten_percent_kills() {
        assert!(!too_many_misses(100, 4, 4));
        assert!(too_many_misses(100, 5, 5));
        assert!(!too_many_misses(100, 10, 1));
        assert!(too_many_misses(101, 11, 1));
    }
}
