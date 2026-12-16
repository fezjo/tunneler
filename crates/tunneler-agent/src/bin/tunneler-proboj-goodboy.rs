use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::Once;

use tunneler_core::bot::Brain;
use tunneler_core::input::{normalize, BTN_FIRE};
use tunneler_core::map::BASE_PLACEMENT_INSET;
use tunneler_core::shape::Dir;
use tunneler_core::tuning::Tuning;
use tunneler_core::world::{Terrain, BASE_CODE};
use tunneler_goodboy::{BulletObs, GoodboyBot, MineObs, Obs, Rules, TankObs, View};

use tunneler_agent::text::MAX_DEBUG_ROUTE;

#[derive(Clone, Copy)]
struct Seen {
    x: i32,
    y: i32,
    alive: bool,
    protected_until: u32,
}

struct Adapter {
    ox: i32,
    oy: i32,
    w: i32,
    h: i32,
    tiles: Vec<u8>,
    bot: GoodboyBot,
    players: HashMap<(u8, u32), TankObs>,
    seen: HashMap<(u8, u32), Seen>,
    bases: HashMap<u8, (i32, i32)>,
    mines: Vec<MineObs>,
    turn: u32,
    round: u32,
    fallback: (i32, i32),
    rules: Rules,
    obs: Option<Obs>,
}

struct Grid<'a> {
    w: i32,
    h: i32,
    tiles: &'a [u8],
}

impl View for Grid<'_> {
    fn w(&self) -> i32 {
        self.w
    }

    fn h(&self) -> i32 {
        self.h
    }

    fn terrain(&self, x: i32, y: i32) -> Terrain {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return Terrain::Border;
        }
        let code = self.tiles[(y * self.w + x) as usize];
        match Terrain::from_code(code) {
            Some(tile) => tile,
            None => {
                static WARN: Once = Once::new();
                WARN.call_once(|| eprintln!("goodboy: unknown terrain code {code}"));
                Terrain::Border
            }
        }
    }
}

impl Adapter {
    fn new(size: (i32, i32)) -> Adapter {
        let half = |size: i32| {
            if size > 2 * BASE_PLACEMENT_INSET {
                size - 1 - BASE_PLACEMENT_INSET
            } else {
                size
            }
        };
        let half_w = half(size.0).max(1);
        let half_h = half(size.1).max(1);
        let w = 2 * half_w + 1;
        let h = 2 * half_h + 1;
        let ox = half_w;
        let oy = half_h;
        let tiles = vec![Terrain::DirtLight.code(); (w * h) as usize];
        let start = (ox, oy);
        let goal = (ox + (BASE_PLACEMENT_INSET / 2).min(half_w), oy);
        let bot = GoodboyBot::from_parts(0, w, h, tiles.clone(), start, goal);
        let mut bases = HashMap::new();
        bases.insert(0, start);
        Adapter {
            ox,
            oy,
            w,
            h,
            tiles,
            bot,
            players: HashMap::new(),
            seen: HashMap::new(),
            bases,
            mines: Vec::new(),
            turn: 0,
            round: 0,
            fallback: goal,
            rules: Rules::from_tuning(&Tuning::default()),
            obs: None,
        }
    }

    fn at(&self, x: i32, y: i32) -> (i32, i32) {
        (self.ox + x, self.oy + y)
    }

    fn parse_turn(&mut self, lines: &[String]) {
        let mut terrain = Vec::new();
        let mut bullets = Vec::new();
        let mut players = Vec::new();
        let mut bases = Vec::new();
        for line in lines {
            let mut p = line.split_whitespace();
            match p.next().unwrap_or("") {
                "TURN" => {
                    self.turn = p.next().and_then(|s| s.parse().ok()).unwrap_or(self.turn);
                }
                "ROUND" => {
                    let round = p.next().and_then(|s| s.parse().ok()).unwrap_or(self.round);
                    if round != self.round {
                        self.seen.clear();
                    }
                    self.round = round;
                }
                "PLAYER" => players.push(line.as_str()),
                "BASE" => bases.push(line.as_str()),
                "BULLET" => bullets.push(line.as_str()),
                "MINE" => self.parse_mine(line),
                "MINE_EXPLODE" => self.parse_mine_explode(line),
                "TERRAIN" => parse_terrain(line, &mut terrain),
                _ => {}
            }
        }
        for line in bases {
            self.parse_base(line);
        }
        self.players.clear();
        for line in players {
            self.parse_player(line);
        }
        self.apply_terrain(&terrain);
        self.obs = Some(self.build_obs(bullets));
        for mine in &mut self.mines {
            mine.arm = mine.arm.saturating_sub(1);
        }
    }

    fn parse_base(&mut self, line: &str) {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 4 {
            return;
        }
        let team = p[1].parse().unwrap_or(0);
        let (x, y) = (p[2].parse().unwrap_or(0), p[3].parse().unwrap_or(0));
        self.bases.insert(team, self.at(x, y));
    }

    fn parse_mine(&mut self, line: &str) {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 4 {
            return;
        }
        let (x, y) = self.at(p[1].parse().unwrap_or(0), p[2].parse().unwrap_or(0));
        let arm = p[3].parse::<u32>().unwrap_or(0);
        self.mines.push(MineObs { x, y, arm });
    }

    fn parse_mine_explode(&mut self, line: &str) {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 3 {
            return;
        }
        let (x, y) = self.at(p[1].parse().unwrap_or(0), p[2].parse().unwrap_or(0));
        if let Some(i) = self.mines.iter().position(|m| (m.x, m.y) == (x, y)) {
            self.mines.remove(i);
        }
    }

    fn parse_player(&mut self, line: &str) {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 15 {
            return;
        }
        let team = p[1].parse().unwrap_or(0);
        let number = p[2].parse().unwrap_or(0);
        let alive = p[3] == "A";
        let rel = (p[4].parse().unwrap_or(0), p[5].parse().unwrap_or(0));
        let pos = self.at(rel.0, rel.1);
        let dir = dir_parse(p[6]).unwrap_or(Dir::N);
        let key = (team, number);
        let previous = self.seen.get(&key).copied();
        let requested = previous
            .filter(|s| s.alive && alive && (s.x, s.y) != pos)
            .map(|s| dir_between((s.x, s.y), pos));
        let mut protected_until = previous.map_or(0, |s| s.protected_until);
        if alive && previous.is_some_and(|s| !s.alive) {
            protected_until = self.turn + self.rules.respawn_invulnerable_turns;
        }
        self.seen.insert(
            key,
            Seen {
                x: pos.0,
                y: pos.1,
                alive,
                protected_until,
            },
        );
        let camp_turns = self
            .rules
            .homebase_grace_turns
            .saturating_sub(p[12].parse::<u32>().unwrap_or(0));
        self.players.insert(
            key,
            TankObs {
                slot: 0,
                team,
                x: pos.0,
                y: pos.1,
                dir,
                energy: p[7].parse().unwrap_or(0),
                shield: p[8].parse().unwrap_or(0),
                alive,
                requested,
                bullets_available: p[9].parse().unwrap_or(0),
                turn_grace: 0,
                protected: self.turn < protected_until,
                camp_turns,
            },
        );
    }

    fn apply_terrain(&mut self, changes: &[(i32, i32, u8)]) {
        let mut translated = Vec::new();
        for &(x, y, code) in changes {
            let (wx, wy) = self.at(x, y);
            if wx < 0 || wy < 0 || wx >= self.w || wy >= self.h {
                continue;
            }
            self.tiles[(wy * self.w + wx) as usize] = code;
            translated.push((wx, wy, code));
        }
        if !translated.is_empty() {
            self.bot.apply_terrain(&translated);
        }
    }

    fn build_obs(&mut self, bullets: Vec<&str>) -> Obs {
        let mut keys: Vec<(u8, u32)> = self.players.keys().copied().collect();
        keys.sort_unstable();
        let me = keys.iter().position(|&key| key == (0, 0)).unwrap_or(0);
        let mut tanks: Vec<TankObs> = keys.iter().map(|key| self.players[key]).collect();
        for (slot, tank) in tanks.iter_mut().enumerate() {
            tank.slot = slot;
        }
        let me_obs = tanks.get(me).copied().unwrap_or(TankObs {
            slot: 0,
            team: 0,
            x: self.ox,
            y: self.oy,
            dir: Dir::N,
            energy: 0,
            shield: 0,
            alive: false,
            requested: None,
            bullets_available: 0,
            turn_grace: 0,
            protected: false,
            camp_turns: 0,
        });
        let mut max_team = 1u8;
        for &team in self.bases.keys() {
            max_team = max_team.max(team);
        }
        for tank in &tanks {
            max_team = max_team.max(tank.team);
        }
        let mut bases = vec![self.fallback; max_team as usize + 1];
        bases[0] = (self.ox, self.oy);
        for team in 1..=max_team {
            if let Some(&base) = self.bases.get(&team) {
                bases[team as usize] = base;
            }
        }
        let mut bullet_obs = Vec::new();
        for line in bullets {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() < 5 {
                continue;
            }
            let team = p[1].parse().unwrap_or(0);
            let (x, y) = self.at(p[2].parse().unwrap_or(0), p[3].parse().unwrap_or(0));
            bullet_obs.push(BulletObs {
                x,
                y,
                dir: dir_parse(p[4]).unwrap_or(Dir::N),
                team,
            });
        }
        let mut mines = self.mines.clone();
        mines.sort_by_key(|m| (m.x, m.y));
        Obs {
            turn: self.turn,
            round: self.round,
            me: me_obs,
            tanks,
            bullets: bullet_obs,
            mines,
            bases,
            friendly_fire_passes: false,
            homebase_damage: true,
            team: 0,
            rules: self.rules,
        }
    }

    fn reply(&mut self) -> String {
        let mut out = String::new();
        let Some(obs) = self.obs.take() else {
            return "ACTION none 0\n.\n".to_string();
        };
        let grid = Grid {
            w: self.w,
            h: self.h,
            tiles: &self.tiles,
        };
        let buttons = self.bot.turn(&grid, obs);
        let dir = normalize(buttons).map(dir_name).unwrap_or("none");
        let fire = u8::from(buttons & BTN_FIRE != 0);
        out.push_str(&format!("ACTION {dir} {fire}\n"));
        let overlay = self.bot.overlay();
        for &(x, y) in overlay.long_route.iter().take(MAX_DEBUG_ROUTE) {
            out.push_str(&format!("DBG_PATH_LONG {} {}\n", x - self.ox, y - self.oy));
        }
        for &(x, y) in overlay.short_route.iter().take(MAX_DEBUG_ROUTE) {
            out.push_str(&format!("DBG_PATH_SHORT {} {}\n", x - self.ox, y - self.oy));
        }
        if let Some((x, y)) = overlay.target {
            out.push_str(&format!("DBG_TARGET {} {}\n", x - self.ox, y - self.oy));
        }
        for line in overlay.text {
            out.push_str(&format!("DBG_TEXT {line}\n"));
        }
        out.push_str(".\n");
        out
    }
}

fn dir_between(from: (i32, i32), to: (i32, i32)) -> Dir {
    let want = ((to.0 - from.0).signum(), (to.1 - from.1).signum());
    Dir::ALL
        .iter()
        .copied()
        .find(|d| d.delta() == want)
        .unwrap_or(Dir::N)
}

fn parse_terrain(line: &str, out: &mut Vec<(i32, i32, u8)>) {
    let p: Vec<&str> = line.split_whitespace().collect();
    if p.len() < 3 {
        return;
    }
    let code = match p[1] {
        "E" => 0,
        "D" => 1,
        "S" => 3,
        "W" => 6,
        "L" => 9,
        "H" => BASE_CODE,
        _ => return,
    };
    for pair in p[2..].iter().flat_map(|s| s.split(',')) {
        let Some((x, y)) = pair.rsplit_once('_') else {
            continue;
        };
        let (Ok(x), Ok(y)) = (x.parse(), y.parse()) else {
            continue;
        };
        out.push((x, y, code));
    }
}

fn dir_name(d: Dir) -> &'static str {
    match d {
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

fn dir_parse(s: &str) -> Option<Dir> {
    Dir::ALL.into_iter().find(|&d| dir_name(d) == s)
}

fn read_block(input: &mut impl BufRead) -> io::Result<Option<Vec<String>>> {
    let mut lines = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line == "." {
            return Ok(Some(lines));
        }
        if !line.is_empty() {
            lines.push(line.to_string());
        }
    }
}

fn main() -> io::Result<()> {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let Some(init_lines) = read_block(&mut input)? else {
        return Ok(());
    };
    let mut size = (1024, 512);
    for line in &init_lines {
        let mut p = line.split_whitespace();
        if p.next() == Some("SIZE") {
            size = (
                p.next().and_then(|s| s.parse().ok()).unwrap_or(1024),
                p.next().and_then(|s| s.parse().ok()).unwrap_or(512),
            );
        }
    }
    let mut adapter = Adapter::new(size);
    let stdout = io::stdout();
    let mut out = stdout.lock();
    while let Some(lines) = read_block(&mut input)? {
        adapter.parse_turn(&lines);
        let reply = adapter.reply();
        out.write_all(reply.as_bytes())?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_explosion_on_a_stacked_cell_leaves_the_other_mine() {
        let mut adapter = Adapter::new((64, 32));
        let lines: Vec<String> = ["TURN 1", "MINE 3 3 0", "MINE 3 3 5", "MINE_EXPLODE 3 3"]
            .map(String::from)
            .into();
        adapter.parse_turn(&lines);
        assert_eq!(adapter.mines.len(), 1);
    }
}
