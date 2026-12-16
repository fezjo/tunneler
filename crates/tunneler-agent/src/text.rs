use std::fmt::Write;

use tunneler_core::bot::{BotOverlay, BotPoint};
use tunneler_core::input::{normalize, Input, BTN_FIRE, BTN_RETIRED};
use tunneler_core::shape::Dir;
use tunneler_core::sim::Match;

use crate::view::{View, VIEW_H, VIEW_W};

pub const MAX_SAY_BYTES: usize = 512;
pub const MAX_DEBUG_ROUTE: usize = 256;
pub const MAX_DEBUG_POINTS: usize = 1024;
pub const MAX_DEBUG_TEXT: usize = 8;
pub const MAX_DEBUG_TEXT_LEN: usize = 120;
pub const MAX_WARNINGS: usize = 16;
const MAX_TERRAIN_PER_LINE: usize = 512;

pub fn dir_name(dir: Dir) -> &'static str {
    match dir {
        Dir::N => "n",
        Dir::NE => "ne",
        Dir::E => "e",
        Dir::SE => "se",
        Dir::S => "s",
        Dir::SW => "sw",
        Dir::W => "w",
        Dir::NW => "nw",
    }
}

pub fn from_buttons(buttons: u8) -> String {
    let dir = normalize(buttons).map(dir_name).unwrap_or("none");
    let fire = (buttons & BTN_FIRE != 0) as u8;
    format!("ACTION {dir} {fire}")
}

pub fn dir_parse(name: &str) -> Option<Dir> {
    Dir::ALL.into_iter().find(|&d| dir_name(d) == name)
}

pub fn init(m: &Match, max_turns: u32) -> String {
    let mut out = String::new();
    writeln!(out, "INIT 1").unwrap();
    writeln!(out, "SIZE {} {}", m.world.w, m.world.h).unwrap();
    writeln!(out, "VIEW {VIEW_W} {VIEW_H}").unwrap();
    writeln!(out, "MAX_TURNS {max_turns}").unwrap();
    writeln!(out, "BASE 0 0 0").unwrap();
    out
}

pub fn turn(view: &View) -> String {
    let mut out = String::new();
    for warning in &view.warnings {
        writeln!(out, "WARN {warning}").unwrap();
    }
    writeln!(out, "TURN {}", view.turn).unwrap();
    if view.round_first {
        writeln!(out, "ROUND {}", view.round).unwrap();
        out.push_str("WINS");
        for wins in &view.wins {
            write!(out, " {wins}").unwrap();
        }
        out.push('\n');
    }
    for message in &view.messages {
        writeln!(out, "MSG {} {}", message.from, message.text).unwrap();
    }
    out.push_str("RESPAWNS");
    for left in &view.respawns {
        write!(out, " {left}").unwrap();
    }
    out.push('\n');
    for team in &view.discovered_by {
        writeln!(out, "DISCOVERED_BY {team}").unwrap();
    }
    for base in &view.bases {
        writeln!(out, "BASE {} {} {}", base.team, base.x, base.y).unwrap();
    }
    for player in &view.players {
        writeln!(
            out,
            "PLAYER {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            player.team,
            player.number,
            player.status.code(),
            player.x,
            player.y,
            dir_name(player.dir),
            player.energy,
            player.shield,
            player.bullets_available,
            player.bullet_cooldown_turns,
            player.mine as u8,
            player.turns_till_burn_start,
            player.turns_till_burn_reset,
            player.respawn_turns,
        )
        .unwrap();
    }
    for bullet in &view.bullets {
        writeln!(
            out,
            "BULLET {} {} {} {}",
            bullet.team,
            bullet.x,
            bullet.y,
            dir_name(bullet.dir)
        )
        .unwrap();
    }
    for mine in &view.mines {
        writeln!(out, "MINE {} {} {}", mine.x, mine.y, mine.arm_turn).unwrap();
    }
    for &(x, y) in &view.mine_explodes {
        writeln!(out, "MINE_EXPLODE {x} {y}").unwrap();
    }
    for (letter, cells) in &view.terrain {
        for chunk in cells.chunks(MAX_TERRAIN_PER_LINE) {
            write!(out, "TERRAIN {letter}").unwrap();
            for (x, y) in chunk {
                write!(out, " {x}_{y}").unwrap();
            }
            out.push('\n');
        }
    }
    out
}

#[derive(Default)]
pub struct Reply {
    pub input: Input,
    pub says: Vec<Say>,
    pub overlay: BotOverlay,
    pub warnings: Vec<String>,
    /// The bot library's own `(think, decide)` times for this turn, in
    /// microseconds.
    pub timing: Option<(u32, u32)>,
    /// The seat is gone: it crashed, timed out or was dropped.
    pub gone: bool,
}

impl Reply {
    /// The tank's input byte; a gone seat also retires its tank.
    pub fn buttons(&self) -> u8 {
        self.input.buttons() | if self.gone { BTN_RETIRED } else { 0 }
    }
}

pub struct Say {
    pub target: SayTarget,
    pub text: String,
}

pub enum SayTarget {
    All,
    Player(u32),
    Invalid(String),
}

pub fn reply(block: &str) -> Reply {
    let mut reply = Reply::default();
    let mut say_bytes = 0;
    for line in block.lines() {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        match word {
            "ACTION" => parse_action(&mut reply, rest),
            "SAY" => parse_say(&mut reply, rest, &mut say_bytes),
            "DBG_PATH_LONG" => {
                let route = &mut reply.overlay.long_route;
                parse_route(route, rest, &mut reply.warnings, "DBG_PATH_LONG");
            }
            "DBG_PATH_SHORT" => {
                let route = &mut reply.overlay.short_route;
                parse_route(route, rest, &mut reply.warnings, "DBG_PATH_SHORT");
            }
            "DBG_TARGET" => {
                if let Some(values) = parse_ints(rest).filter(|values| values.len() == 2) {
                    reply.overlay.target = Some((values[0], values[1]));
                } else {
                    warn(&mut reply.warnings, "DBG_TARGET needs x y");
                }
            }
            "DBG_POINT" => parse_point(&mut reply, rest),
            "DBG_TEXT" => parse_debug_text(&mut reply, rest),
            "TIMING" => parse_timing(&mut reply, rest),
            "" => {}
            _ => warn(&mut reply.warnings, format!("unknown tag {word}")),
        }
    }
    reply
}

fn warn(warnings: &mut Vec<String>, text: impl Into<String>) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(text.into());
    }
}

fn parse_action(reply: &mut Reply, rest: &str) {
    let parts: Vec<&str> = rest.split_whitespace().collect();
    let [movement, fire] = parts.as_slice() else {
        warn(&mut reply.warnings, "ACTION needs <movement> <fire>");
        return;
    };
    let dir = match *movement {
        "none" => None,
        name => match dir_parse(name) {
            Some(dir) => Some(dir),
            None => {
                warn(
                    &mut reply.warnings,
                    format!("ACTION invalid movement {name}"),
                );
                return;
            }
        },
    };
    let fire = match *fire {
        "0" => false,
        "1" => true,
        token => {
            warn(&mut reply.warnings, format!("ACTION invalid fire {token}"));
            return;
        }
    };
    reply.input = Input { dir, fire };
}

fn parse_say(reply: &mut Reply, rest: &str, say_bytes: &mut usize) {
    let Some((target, text)) = rest.split_once(' ') else {
        warn(&mut reply.warnings, "SAY needs a target and text");
        return;
    };
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let text = text.trim();
    let target = match target {
        "all" => SayTarget::All,
        target => match target.parse() {
            Ok(number) => SayTarget::Player(number),
            Err(_) => SayTarget::Invalid(target.to_string()),
        },
    };
    if text.is_empty() {
        warn(&mut reply.warnings, "SAY empty text");
        return;
    }
    if *say_bytes + text.len() > MAX_SAY_BYTES {
        warn(&mut reply.warnings, "SAY total over 512 bytes");
        return;
    }
    *say_bytes += text.len();
    reply.says.push(Say {
        target,
        text: text.to_string(),
    });
}

fn parse_ints(rest: &str) -> Option<Vec<i32>> {
    rest.split_whitespace()
        .map(|token| token.parse().ok())
        .collect()
}

fn parse_route(route: &mut Vec<(i32, i32)>, rest: &str, warnings: &mut Vec<String>, tag: &str) {
    let Some(values) = parse_ints(rest) else {
        warn(warnings, format!("{tag} needs integer coordinates"));
        return;
    };
    if values.len() % 2 != 0 {
        warn(warnings, format!("{tag} needs x y pairs"));
        return;
    }
    for pair in values.chunks_exact(2) {
        if route.len() >= MAX_DEBUG_ROUTE {
            warn(warnings, format!("{tag} over {MAX_DEBUG_ROUTE} points"));
            return;
        }
        route.push((pair[0], pair[1]));
    }
}

fn parse_point(reply: &mut Reply, rest: &str) {
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() != 3 {
        warn(&mut reply.warnings, "DBG_POINT needs x y rgba");
        return;
    }
    if reply.overlay.points.len() >= MAX_DEBUG_POINTS {
        warn(
            &mut reply.warnings,
            format!("DBG_POINT over {MAX_DEBUG_POINTS} points"),
        );
        return;
    }
    if let (Ok(x), Ok(y), Some(rgba)) = (parts[0].parse(), parts[1].parse(), parse_rgba(parts[2])) {
        reply.overlay.points.push(BotPoint { x, y, rgba });
    } else {
        warn(&mut reply.warnings, "DBG_POINT invalid");
    }
}

fn parse_timing(reply: &mut Reply, rest: &str) {
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if let [think, decide] = parts.as_slice() {
        if let (Ok(think), Ok(decide)) = (think.parse(), decide.parse()) {
            reply.timing = Some((think, decide));
            return;
        }
    }
    warn(&mut reply.warnings, "TIMING needs think_us decide_us");
}

fn parse_debug_text(reply: &mut Reply, rest: &str) {
    if reply.overlay.text.len() >= MAX_DEBUG_TEXT {
        warn(
            &mut reply.warnings,
            format!("DBG_TEXT over {MAX_DEBUG_TEXT} lines"),
        );
        return;
    }
    let text: String = rest
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_DEBUG_TEXT_LEN)
        .collect();
    if text.is_empty() {
        warn(&mut reply.warnings, "DBG_TEXT empty");
    } else {
        reply.overlay.text.push(text);
    }
}

fn parse_rgba(token: &str) -> Option<u32> {
    if let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16).ok()
    } else {
        token.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tunneler_core::config::GameConfig;

    #[test]
    fn init_has_no_names_or_ticks() {
        let m = Match::new(GameConfig::faithful_original(1));
        let block = init(&m, 5000);
        assert!(block.starts_with("INIT 1\nSIZE 1024 512\nVIEW 76 71\n"));
        assert!(block.contains("MAX_TURNS 5000\nBASE 0 0 0\n"));
        assert!(!block.contains("TICK"));
        assert!(!block.contains("SELF"));
    }

    #[test]
    fn only_movement_then_fire_is_an_action() {
        for line in [
            "ACTION",
            "ACTION ne",
            "ACTION 1",
            "ACTION 1 ne",
            "ACTION ne 1 extra",
            "ACTION up 1",
            "ACTION ne 2",
        ] {
            let reply = reply(line);
            assert_eq!(reply.input, Input::default(), "{line}");
            assert_eq!(reply.warnings.len(), 1, "{line}");
        }
    }

    #[test]
    fn action_with_both_fields_is_clean() {
        let reply = reply("ACTION ne 1");
        assert_eq!(
            reply.input,
            Input {
                dir: Some(Dir::NE),
                fire: true
            }
        );
        assert!(reply.warnings.is_empty());
    }

    #[test]
    fn say_targets_and_limits_are_parsed() {
        let targeted = reply("SAY 1 hello\nSAY all all hands");
        assert_eq!(targeted.says.len(), 2);
        assert!(matches!(targeted.says[0].target, SayTarget::Player(1)));
        assert!(matches!(targeted.says[1].target, SayTarget::All));

        let long = "x".repeat(513);
        let overflow = reply(&format!("SAY 1 {long}"));
        assert!(overflow.says.is_empty());
        assert_eq!(overflow.warnings, ["SAY total over 512 bytes"]);
    }

    #[test]
    fn control_characters_in_a_say_become_spaces() {
        let reply = reply("SAY all one\ttwo\x0bthree\r");
        assert_eq!(reply.says[0].text, "one two three");
    }

    #[test]
    fn a_timing_line_is_read_and_a_bad_one_warns() {
        assert_eq!(reply("TIMING 1500 400").timing, Some((1500, 400)));
        let bad = reply("TIMING 1500");
        assert_eq!(bad.timing, None);
        assert_eq!(bad.warnings, ["TIMING needs think_us decide_us"]);
    }

    #[test]
    fn an_unknown_tag_warns() {
        let reply = reply("WAT 1");
        assert_eq!(reply.warnings, ["unknown tag WAT"]);
    }

    #[test]
    fn from_buttons_uses_action() {
        assert_eq!(from_buttons(BTN_FIRE), "ACTION none 1");
    }
}
