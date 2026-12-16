use std::io::{self, BufRead, BufReader, BufWriter, Write};

use tunneler_core::sim::Match;

use crate::host::Transport;

pub struct Setup {
    pub players: Vec<String>,
    pub args: Vec<(String, String)>,
}

pub struct Runner<R = BufReader<io::Stdin>, W = BufWriter<io::Stdout>> {
    out: W,
    input: R,
    players: Vec<String>,
}

impl Runner {
    /// Reads `CONFIG` from the runner: player names and the game arguments.
    pub fn start() -> io::Result<(Runner, Setup)> {
        let mut input = BufReader::new(io::stdin());
        if read_line(&mut input)? != "CONFIG" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected CONFIG",
            ));
        }
        let players: Vec<String> = read_line(&mut input)?
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let mut args = Vec::new();
        loop {
            let line = read_line(&mut input)?;
            if line == "." {
                break;
            }
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            args.push(match line.split_once('=') {
                Some((key, value)) => (key.trim().to_owned(), value.trim().to_owned()),
                None => (line.to_owned(), String::new()),
            });
        }
        let runner = Runner {
            out: BufWriter::new(io::stdout()),
            input,
            players: players.clone(),
        };
        Ok((runner, Setup { players, args }))
    }
}

impl<R: BufRead, W: Write> Runner<R, W> {
    pub fn observer(&mut self, block: &str) -> io::Result<()> {
        self.command("TO OBSERVER", observer_payload(block))?;
        self.response()?;
        Ok(())
    }

    pub fn scores(&mut self, scores: &[(String, u32)]) -> io::Result<()> {
        let payload: Vec<String> = scores
            .iter()
            .map(|(name, score)| format!("{name} {score}"))
            .collect();
        self.command("SCORES", &payload.join("\n"))?;
        self.response()?;
        Ok(())
    }

    pub fn end(&mut self) -> io::Result<()> {
        self.command("END", "")
    }

    fn command(&mut self, command: &str, payload: &str) -> io::Result<()> {
        writeln!(self.out, "{command}")?;
        if !payload.is_empty() {
            write!(self.out, "{payload}")?;
            if !payload.ends_with('\n') {
                writeln!(self.out)?;
            }
        }
        writeln!(self.out, ".")?;
        self.out.flush()
    }

    fn response(&mut self) -> io::Result<(String, String)> {
        let status = read_line(&mut self.input)?;
        let mut payload = Vec::new();
        loop {
            let line = read_line(&mut self.input)?;
            if line == "." {
                break;
            }
            payload.push(line);
        }
        Ok((status.trim().to_owned(), payload.join("\n")))
    }
}

impl<R: BufRead, W: Write> Transport for Runner<R, W> {
    fn send(&mut self, player: usize, block: &str) -> io::Result<bool> {
        let Some(name) = self.players.get(player) else {
            return Ok(false);
        };
        let note = block.lines().next().unwrap_or_default();
        self.command(
            &format!("TO PLAYER {name} {note}"),
            block.trim_end_matches('\n'),
        )?;
        Ok(self.response()?.0 == "OK")
    }

    fn read(&mut self, player: usize, _m: &Match) -> io::Result<Option<String>> {
        let Some(name) = self.players.get(player) else {
            return Ok(None);
        };
        self.command(&format!("READ PLAYER {name}"), "")?;
        let (status, payload) = self.response()?;
        Ok((status == "OK").then_some(payload))
    }
}

fn observer_payload(block: &str) -> &str {
    match block.trim_end().strip_suffix('.') {
        Some(block) => block.trim_end(),
        None => block,
    }
}

fn read_line(input: &mut impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    if line.ends_with('\n') {
        line.pop();
    }
    if line.ends_with('\r') {
        line.pop();
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tunneler_core::config::GameConfig;

    fn runner(replies: &str) -> Runner<Cursor<Vec<u8>>, Vec<u8>> {
        Runner {
            out: Vec::new(),
            input: Cursor::new(replies.as_bytes().to_vec()),
            players: vec!["alpha".to_string()],
        }
    }

    fn sim() -> Match {
        Match::new(GameConfig::default_match(1))
    }

    fn written(runner: Runner<Cursor<Vec<u8>>, Vec<u8>>) -> String {
        String::from_utf8(runner.out).unwrap()
    }

    #[test]
    fn a_turn_round_trip_keeps_the_block_framing() {
        let mut runner = runner("OK\n\n.\nOK\nACTION e 0\n.\n");
        assert!(runner.send(0, "TURN 1\n").unwrap());
        assert_eq!(
            runner.read(0, &sim()).unwrap().as_deref(),
            Some("ACTION e 0")
        );
        assert_eq!(
            written(runner),
            "TO PLAYER alpha TURN 1\nTURN 1\n.\nREAD PLAYER alpha\n.\n"
        );
    }

    #[test]
    fn a_player_the_runner_dropped_is_gone() {
        let mut runner = runner("ERROR\n\n.\nDIED\n\n.\n");
        assert!(!runner.send(0, "TURN 1\n").unwrap());
        assert_eq!(runner.read(0, &sim()).unwrap(), None);
    }

    #[test]
    fn the_match_end_commands_carry_their_payloads() {
        let mut runner = runner("OK\n\n.\nOK\n\n.\n");
        runner.observer("OBSERVE 1\nTANKS 1\n.\n").unwrap();
        runner.scores(&[("alpha".to_string(), 7)]).unwrap();
        runner.end().unwrap();
        assert_eq!(
            written(runner),
            "TO OBSERVER\nOBSERVE 1\nTANKS 1\n.\nSCORES\nalpha 7\n.\nEND\n.\n"
        );
    }
}
