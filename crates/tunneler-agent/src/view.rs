use tunneler_core::shape::{shape, Dir};
use tunneler_core::sim::Match;
use tunneler_core::tuning::{ENERGY_MAX, MAX_SHOTS, SHIELD_MAX};
use tunneler_core::world::{Terrain, BASE_CODE};

/// The world cells one player's pane shows (`web/src/layout.ts`).
pub const VIEW_W: i32 = 76;
pub const VIEW_H: i32 = 71;

const TERRAIN_LETTERS: [char; 6] = ['E', 'D', 'S', 'W', 'L', 'H'];
const UNKNOWN: u8 = u8::MAX;
const MAX_HISTORY_CELLS_PER_TURN: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    fn around(m: &Match, x: i32, y: i32) -> Rect {
        let w = VIEW_W.min(m.world.w);
        let h = VIEW_H.min(m.world.h);
        Rect {
            x: (x - w / 2).clamp(0, m.world.w - w),
            y: (y - h / 2).clamp(0, m.world.h - h),
            w,
            h,
        }
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub from: usize,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Alive,
    Respawning,
    Dead,
}

impl Status {
    pub fn code(self) -> char {
        match self {
            Status::Alive => 'A',
            Status::Respawning => 'R',
            Status::Dead => 'D',
        }
    }
}

pub struct Player {
    pub team: u8,
    pub number: u32,
    pub status: Status,
    pub x: i16,
    pub y: i16,
    pub dir: Dir,
    pub energy: i32,
    pub shield: i32,
    pub bullets_available: u32,
    pub bullet_cooldown_turns: u32,
    pub mine: bool,
    pub turns_till_burn_start: u32,
    pub turns_till_burn_reset: u32,
    pub respawn_turns: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    pub team: u8,
    pub x: i16,
    pub y: i16,
}

pub struct Bullet {
    pub team: u8,
    pub x: i16,
    pub y: i16,
    pub dir: Dir,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mine {
    pub x: i16,
    pub y: i16,
    pub arm_turn: u32,
}

pub struct View {
    pub turn: u32,
    pub round: u32,
    pub round_first: bool,
    pub wins: Vec<u32>,
    pub respawns: Vec<u32>,
    pub messages: Vec<Message>,
    pub discovered_by: Vec<u8>,
    pub bases: Vec<Base>,
    pub players: Vec<Player>,
    pub bullets: Vec<Bullet>,
    pub mines: Vec<Mine>,
    pub mine_explodes: Vec<(i16, i16)>,
    pub terrain: Vec<(char, Vec<(i16, i16)>)>,
    pub warnings: Vec<String>,
}

#[derive(Clone)]
pub struct Update {
    pub discovered_by: Vec<u8>,
    pub bases: Vec<Base>,
    pub mines: Vec<Mine>,
    pub mine_explodes: Vec<(i16, i16)>,
    pub terrain: Vec<(char, Vec<(i16, i16)>)>,
}

pub struct SeatView {
    pub slot: usize,
    pub turn: u32,
    pub round_first: bool,
    pub ticks_per_turn: u32,
    pub warnings: Vec<String>,
}

pub struct Team {
    team: u8,
    base: (i32, i32),
    known: Vec<u8>,
    linked: Vec<bool>,
    bases_known: Vec<bool>,
    notify: Vec<u8>,
    new_bases: Vec<u8>,
    seen_mines: Vec<(i32, i32)>,
    windows: Vec<Rect>,
    revealed: Vec<(i32, i32)>,
}

impl Team {
    pub fn new(m: &Match, team: u8) -> Team {
        let teams = m.config.teams as usize;
        let mut linked = vec![false; teams];
        linked[team as usize] = true;
        let mut bases_known = vec![false; teams];
        bases_known[team as usize] = true;
        Team {
            team,
            base: m.base_centers[team as usize],
            known: vec![UNKNOWN; (m.world.w * m.world.h) as usize],
            linked,
            bases_known,
            notify: Vec::new(),
            new_bases: Vec::new(),
            seen_mines: Vec::new(),
            windows: Vec::new(),
            revealed: Vec::new(),
        }
    }

    fn refresh_windows(&mut self, m: &Match) {
        self.windows.clear();
        for tank in &m.tanks {
            if tank.alive && self.linked[tank.team as usize] {
                self.windows.push(Rect::around(m, tank.x, tank.y));
            }
        }
    }

    fn delta(&mut self, m: &Match) -> Vec<(char, Vec<(i16, i16)>)> {
        let mut out: Vec<Vec<(i16, i16)>> = vec![Vec::new(); TERRAIN_LETTERS.len()];
        let windows = self.windows.clone();
        let take = self.revealed.len().min(MAX_HISTORY_CELLS_PER_TURN);
        for (x, y) in self.revealed.drain(..take) {
            let cell = (y * m.world.w + x) as usize;
            let code = if windows.iter().any(|r| r.contains(x, y)) {
                m.world.get(x, y).code()
            } else {
                self.known[cell]
            };
            self.known[cell] = code;
            if let Some(index) = terrain_index(code) {
                out[index].push((x as i16 - self.base.0 as i16, y as i16 - self.base.1 as i16));
            }
        }
        for r in &self.windows {
            for y in r.y..r.y + r.h {
                for x in r.x..r.x + r.w {
                    let code = m.world.get(x, y).code();
                    let cell = (y * m.world.w + x) as usize;
                    if self.known[cell] != code {
                        self.known[cell] = code;
                        if let Some(index) = terrain_index(code) {
                            out[index].push((
                                x as i16 - self.base.0 as i16,
                                y as i16 - self.base.1 as i16,
                            ));
                        }
                    }
                }
            }
        }
        TERRAIN_LETTERS
            .into_iter()
            .zip(out)
            .filter(|(_, cells)| !cells.is_empty())
            .collect()
    }
}

fn terrain_index(code: u8) -> Option<usize> {
    match code {
        0 => Some(0),
        1 | 2 => Some(1),
        3 => Some(2),
        6..=8 => Some(3),
        9..=11 => Some(4),
        code if code >= BASE_CODE => Some(5),
        _ => None,
    }
}

fn sprite_in_windows(tank: &tunneler_core::tank::Tank, windows: &[Rect]) -> bool {
    shape(tank.dir)
        .pixels
        .iter()
        .any(|&(px, py, _)| windows.iter().any(|r| r.contains(tank.x + px, tank.y + py)))
}

pub fn discover(m: &Match, teams: &mut [Team], viewer: usize) {
    let viewer_team = teams[viewer].team;
    let mut pending_known = Vec::new();
    loop {
        teams[viewer].refresh_windows(m);
        let windows = teams[viewer].windows.clone();
        let linked = teams[viewer].linked.clone();
        let mut new = Vec::new();
        for tank in &m.tanks {
            if tank.alive
                && tank.team != viewer_team
                && !linked[tank.team as usize]
                && sprite_in_windows(tank, &windows)
            {
                new.push(tank.team);
            }
        }
        for r in &windows {
            for y in r.y..r.y + r.h {
                for x in r.x..r.x + r.w {
                    if let Terrain::BaseWall(owner) = m.world.get(x, y) {
                        if owner != viewer_team && !linked[owner as usize] {
                            new.push(owner);
                        }
                    }
                    let dug = m.world.dug(x, y);
                    if let Some(tank) = m.tanks.get(dug as usize) {
                        if tank.team != viewer_team && !linked[tank.team as usize] {
                            new.push(tank.team);
                        }
                    }
                }
            }
        }
        new.sort_unstable();
        new.dedup();
        if new.is_empty() {
            break;
        }
        for other in new {
            if teams[viewer].linked[other as usize] {
                continue;
            }
            teams[viewer].linked[other as usize] = true;
            if !teams[viewer].bases_known[other as usize] {
                teams[viewer].bases_known[other as usize] = true;
                teams[viewer].new_bases.push(other);
            }
            if !teams[other as usize].notify.contains(&viewer_team) {
                teams[other as usize].notify.push(viewer_team);
            }
            let other_linked = teams[other as usize].linked.clone();
            let other_bases = teams[other as usize].bases_known.clone();
            pending_known.push(teams[other as usize].known.clone());
            for t in 0..teams.len() {
                if t == viewer_team as usize {
                    continue;
                }
                if other_linked[t] && !teams[viewer].linked[t] {
                    teams[viewer].linked[t] = true;
                    if other_bases[t] && !teams[viewer].bases_known[t] {
                        teams[viewer].bases_known[t] = true;
                        teams[viewer].new_bases.push(t as u8);
                    }
                    if !teams[t].notify.contains(&viewer_team) {
                        teams[t].notify.push(viewer_team);
                    }
                }
            }
        }
    }
    teams[viewer].refresh_windows(m);
    let windows = teams[viewer].windows.clone();
    for map in pending_known {
        for (cell, &code) in map.iter().enumerate() {
            if code == UNKNOWN || teams[viewer].known[cell] != UNKNOWN {
                continue;
            }
            let x = cell as i32 % m.world.w;
            let y = cell as i32 / m.world.w;
            if windows.iter().any(|r| r.contains(x, y)) {
                continue;
            }
            teams[viewer].known[cell] = code;
            teams[viewer].revealed.push((x, y));
        }
    }
}

fn ceil_turns(ticks: u32, ticks_per_turn: u32) -> u32 {
    ticks.div_ceil(ticks_per_turn.max(1))
}

fn scale(value: i32, max: i32) -> i32 {
    (value.clamp(0, max) as i64 * 1000 / max as i64) as i32
}

fn team_number(actual: u8, viewer_team: u8, teams: usize) -> u8 {
    if actual == viewer_team {
        return 0;
    }
    let mut number = 1;
    for team in 0..teams {
        if team == viewer_team as usize {
            continue;
        }
        if team == actual as usize {
            return number;
        }
        number += 1;
    }
    number
}

pub fn player_slot(m: &Match, viewer_slot: usize, number: u32) -> Option<usize> {
    (0..m.tanks.len()).find(|&slot| {
        m.tanks[slot].team == m.tanks[viewer_slot].team
            && player_number(m, viewer_slot, slot) == number
    })
}

fn player_number(m: &Match, viewer_slot: usize, slot: usize) -> u32 {
    let viewer_team = m.tanks[viewer_slot].team;
    if m.tanks[slot].team == viewer_team {
        if slot == viewer_slot {
            return 0;
        }
        let mut number = 1;
        for i in 0..m.tanks.len() {
            if i != viewer_slot && m.tanks[i].team == viewer_team {
                if i == slot {
                    break;
                }
                number += 1;
            }
        }
        number
    } else {
        let team = m.tanks[slot].team;
        let mut number = 0;
        for i in 0..m.tanks.len() {
            if m.tanks[i].team == team {
                if i == slot {
                    break;
                }
                number += 1;
            }
        }
        number
    }
}

fn player(m: &Match, viewer_slot: usize, slot: usize, ticks_per_turn: u32) -> Player {
    let tank = &m.tanks[slot];
    let status = if tank.alive {
        Status::Alive
    } else if tank.respawn_timer > 0 {
        Status::Respawning
    } else {
        Status::Dead
    };
    let bullets = m
        .bullets
        .iter()
        .filter(|bullet| bullet.owner == slot)
        .count();
    let (burn_start, burn_reset) = if m.config.rules.homebase_damage && !tank.god {
        let start = if tank.camp >= m.tuning.homebase_grace_ticks {
            0
        } else {
            ceil_turns(m.tuning.homebase_grace_ticks - tank.camp, ticks_per_turn)
        };
        let reset = if tank.camp == 0 || tank.away == 0 {
            0
        } else {
            ceil_turns(
                m.tuning.homebase_reset_ticks.saturating_sub(tank.away),
                ticks_per_turn,
            )
        };
        (start, reset)
    } else {
        (1000, 0)
    };
    Player {
        team: team_number(
            tank.team,
            m.tanks[viewer_slot].team,
            m.config.teams as usize,
        ),
        number: player_number(m, viewer_slot, slot),
        status,
        x: (tank.x - m.base_centers[m.tanks[viewer_slot].team as usize].0) as i16,
        y: (tank.y - m.base_centers[m.tanks[viewer_slot].team as usize].1) as i16,
        dir: tank.dir,
        energy: scale(tank.energy, ENERGY_MAX),
        shield: scale(tank.shield, SHIELD_MAX),
        bullets_available: MAX_SHOTS.saturating_sub(bullets) as u32,
        bullet_cooldown_turns: ceil_turns(tank.fire_cooldown, ticks_per_turn),
        mine: tank.has_mine,
        turns_till_burn_start: burn_start,
        turns_till_burn_reset: burn_reset,
        respawn_turns: if tank.alive {
            0
        } else {
            ceil_turns(tank.respawn_timer, ticks_per_turn)
        },
    }
}

pub fn update(m: &Match, team: &mut Team, ticks_per_turn: u32) -> Update {
    let viewer_team = team.team;
    let teams_len = m.config.teams as usize;
    let base = team.base;

    let mut offenders = std::mem::take(&mut team.notify);
    offenders.sort_unstable();
    offenders.dedup();
    let discovered_by = offenders
        .into_iter()
        .map(|other| team_number(other, viewer_team, teams_len))
        .collect();

    let mut bases: Vec<Base> = std::mem::take(&mut team.new_bases)
        .into_iter()
        .map(|other| {
            let (x, y) = m.base_centers[other as usize];
            Base {
                team: team_number(other, viewer_team, teams_len),
                x: (x - base.0) as i16,
                y: (y - base.1) as i16,
            }
        })
        .collect();
    bases.sort_by_key(|b| b.team);

    let mut mines = Vec::new();
    let mut gone = team.seen_mines.clone();
    for mine in &m.mines {
        let cell = (mine.x, mine.y);
        if let Some(i) = gone.iter().position(|&seen| seen == cell) {
            gone.swap_remove(i);
        } else if team.windows.iter().any(|r| r.contains(mine.x, mine.y)) {
            team.seen_mines.push(cell);
            mines.push(Mine {
                x: (mine.x - base.0) as i16,
                y: (mine.y - base.1) as i16,
                arm_turn: ceil_turns(mine.arm, ticks_per_turn),
            });
        }
    }
    let mut mine_explodes = Vec::new();
    for cell in gone {
        let i = team.seen_mines.iter().position(|&seen| seen == cell);
        team.seen_mines.swap_remove(i.unwrap());
        if team.windows.iter().any(|r| r.contains(cell.0, cell.1)) {
            mine_explodes.push(((cell.0 - base.0) as i16, (cell.1 - base.1) as i16));
        }
    }
    mine_explodes.sort_unstable();

    Update {
        discovered_by,
        bases,
        mines,
        mine_explodes,
        terrain: team.delta(m),
    }
}

pub fn observe(
    m: &Match,
    knowledge: &Team,
    update: &Update,
    inbox: &mut Vec<Message>,
    seat: SeatView,
) -> View {
    let SeatView {
        slot,
        turn,
        round_first,
        ticks_per_turn,
        warnings,
    } = seat;
    let viewer_team = knowledge.team;
    let base = knowledge.base;
    let teams_len = m.config.teams as usize;

    let mut players: Vec<Player> = (0..m.tanks.len())
        .filter(|&i| knowledge.linked[m.tanks[i].team as usize])
        .map(|i| player(m, slot, i, ticks_per_turn))
        .collect();
    players.sort_by_key(|p| (p.team, p.number));

    let bullets = m
        .bullets
        .iter()
        .filter(|bullet| {
            knowledge
                .windows
                .iter()
                .any(|r| r.contains(bullet.x, bullet.y))
        })
        .map(|bullet| Bullet {
            team: team_number(m.tanks[bullet.owner].team, viewer_team, teams_len),
            x: (bullet.x - base.0) as i16,
            y: (bullet.y - base.1) as i16,
            dir: bullet.dir,
        })
        .collect();

    let mut order = vec![viewer_team as usize];
    order.extend((0..teams_len).filter(|&t| t != viewer_team as usize));
    let wins = order.iter().map(|&t| m.round_wins[t]).collect();
    let respawns = order.iter().map(|&t| m.respawns_left[t]).collect();

    let messages = std::mem::take(inbox)
        .into_iter()
        .map(|message| Message {
            from: player_number(m, slot, message.from) as usize,
            text: message.text,
        })
        .collect();

    View {
        turn,
        round: m.round,
        round_first,
        wins,
        respawns,
        messages,
        discovered_by: update.discovered_by.clone(),
        bases: update.bases.clone(),
        players,
        bullets,
        mines: update.mines.clone(),
        mine_explodes: update.mine_explodes.clone(),
        terrain: update.terrain.clone(),
        warnings,
    }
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

    fn teams(m: &Match) -> Vec<Team> {
        (0..m.config.teams)
            .map(|team| Team::new(m, team as u8))
            .collect()
    }

    fn turn_view(m: &Match, all: &mut [Team], slot: usize, turn: u32, first: bool) -> View {
        for team in 0..all.len() {
            discover(m, all, team);
        }
        let updates: Vec<Update> = all.iter_mut().map(|team| update(m, team, 4)).collect();
        let team = m.tanks[slot].team as usize;
        let mut inbox = Vec::new();
        observe(
            m,
            &all[team],
            &updates[team],
            &mut inbox,
            SeatView {
                slot,
                turn,
                round_first: first,
                ticks_per_turn: 4,
                warnings: Vec::new(),
            },
        )
    }

    #[test]
    fn a_pane_is_the_human_window_around_the_tank() {
        let mut m = match_with(2, vec![0, 1]);
        m.teleport(0, 512, 256);
        let mut all = teams(&m);
        let view = turn_view(&m, &mut all, 0, 1, true);
        assert_eq!(
            Rect::around(&m, m.tanks[0].x, m.tanks[0].y),
            all[0].windows[0]
        );
        assert_eq!(view.players[0].number, 0);
    }

    #[test]
    fn a_partially_visible_enemy_discovers_its_team() {
        let mut m = match_with(2, vec![0, 1]);
        m.teleport(0, 512, 256);
        let pane = Rect::around(&m, 512, 256);
        m.teleport(1, pane.x + pane.w + 2, 256);
        let mut all = teams(&m);
        let view = turn_view(&m, &mut all, 0, 1, true);
        assert!(all[0].linked[1]);
        assert_eq!(view.bases.len(), 1);
        assert_eq!(view.bases[0].team, 1);
    }

    #[test]
    fn an_undiscovered_team_has_no_player_lines() {
        let mut m = match_with(2, vec![0, 1]);
        m.teleport(0, 100, 100);
        m.teleport(1, 500, 300);
        let mut all = teams(&m);
        let view = turn_view(&m, &mut all, 0, 1, true);
        assert!(view.players.iter().all(|p| p.team == 0));
    }

    #[test]
    fn a_discovered_team_keeps_sending_players_out_of_pane() {
        let mut m = match_with(2, vec![0, 1]);
        m.teleport(0, 512, 256);
        m.teleport(1, 520, 256);
        let mut all = teams(&m);
        let _ = turn_view(&m, &mut all, 0, 1, true);
        m.teleport(1, 1000, 1000);
        let view = turn_view(&m, &mut all, 0, 2, false);
        let enemy = view.players.iter().find(|p| p.team == 1).unwrap();
        assert_eq!(enemy.number, 0);
        assert_eq!(
            (enemy.x, enemy.y),
            (
                (1000 - m.base_centers[0].0) as i16,
                (1000 - m.base_centers[0].1) as i16
            )
        );
    }

    #[test]
    fn discovery_sends_a_base_and_a_discovered_by() {
        let mut m = match_with(2, vec![0, 1]);
        m.teleport(0, 512, 256);
        m.teleport(1, 520, 256);
        let mut all = teams(&m);
        for team in 0..all.len() {
            discover(&m, &mut all, team);
        }
        let first = update(&m, &mut all[0], 4);
        let second = update(&m, &mut all[1], 4);
        assert_eq!(first.bases.len(), 1);
        assert_eq!(first.bases[0].team, 1);
        assert_eq!(second.discovered_by, vec![1]);
    }

    #[test]
    fn a_mine_that_disappears_explodes() {
        let mut m = match_with(2, vec![0, 1]);
        let (x, y) = (m.tanks[0].x + 2, m.tanks[0].y + 2);
        m.mines.push(tunneler_core::mine::Mine {
            x,
            y,
            owner: 0,
            owner_slot: 0,
            arm: 100,
        });
        let mut all = teams(&m);
        all[0].refresh_windows(&m);
        let first = update(&m, &mut all[0], 4);
        assert_eq!(first.mines.len(), 1);
        m.mines.clear();
        let second = update(&m, &mut all[0], 4);
        assert_eq!(
            second.mine_explodes,
            vec![(
                (x - m.base_centers[0].0) as i16,
                (y - m.base_centers[0].1) as i16
            )]
        );
    }

    fn plant(m: &mut Match, x: i32, y: i32) {
        m.mines.push(tunneler_core::mine::Mine {
            x,
            y,
            owner: 0,
            owner_slot: 0,
            arm: 100,
        });
    }

    #[test]
    fn mines_stacked_on_one_cell_are_each_reported() {
        let mut m = match_with(2, vec![0, 1]);
        let (x, y) = (m.tanks[0].x + 2, m.tanks[0].y + 2);
        plant(&mut m, x, y);
        plant(&mut m, x, y);
        let mut all = teams(&m);
        all[0].refresh_windows(&m);
        assert_eq!(update(&m, &mut all[0], 4).mines.len(), 2);
        assert!(update(&m, &mut all[0], 4).mines.is_empty());
        m.mines.pop();
        assert_eq!(update(&m, &mut all[0], 4).mine_explodes.len(), 1);
        m.mines.clear();
        assert_eq!(update(&m, &mut all[0], 4).mine_explodes.len(), 1);
    }

    #[test]
    fn a_mine_exploding_outside_every_window_is_not_reported() {
        let mut m = match_with(2, vec![0, 1]);
        m.teleport(0, 512, 256);
        m.teleport(1, 100, 100);
        plant(&mut m, 514, 258);
        let mut all = teams(&m);
        all[0].refresh_windows(&m);
        assert_eq!(update(&m, &mut all[0], 4).mines.len(), 1);
        m.teleport(0, 900, 600);
        m.mines.clear();
        all[0].refresh_windows(&m);
        assert!(update(&m, &mut all[0], 4).mine_explodes.is_empty());
    }

    #[test]
    fn a_mine_exploding_in_a_discovered_teams_window_is_reported() {
        let mut m = match_with(2, vec![0, 1]);
        m.teleport(0, 900, 600);
        m.teleport(1, 512, 256);
        plant(&mut m, 514, 258);
        let mut all = teams(&m);
        all[0].linked[1] = true;
        all[0].refresh_windows(&m);
        assert_eq!(update(&m, &mut all[0], 4).mines.len(), 1);
        m.mines.clear();
        all[0].refresh_windows(&m);
        assert_eq!(update(&m, &mut all[0], 4).mine_explodes.len(), 1);
    }

    #[test]
    fn historical_terrain_is_transferred_once() {
        let mut m = match_with(2, vec![0, 1]);
        m.teleport(0, 512, 256);
        m.teleport(1, 520, 256);
        let mut all = teams(&m);
        let (far_x, far_y) = (700, 300);
        let cell = (far_y * m.world.w + far_x) as usize;
        all[1].known[cell] = 1;
        for team in 0..all.len() {
            discover(&m, &mut all, team);
        }
        let first = update(&m, &mut all[0], 4);
        let expected = (
            (far_x - m.base_centers[0].0) as i16,
            (far_y - m.base_centers[0].1) as i16,
        );
        assert!(
            first
                .terrain
                .iter()
                .any(|(letter, cells)| *letter == 'D' && cells.contains(&expected)),
            "{:?}",
            first.terrain
        );
        let second = update(&m, &mut all[0], 5);
        assert!(second.terrain.is_empty(), "history is once");
    }

    #[test]
    fn transitive_discovery_reaches_the_third_team() {
        let mut m = match_with(3, vec![0, 1, 2]);
        m.teleport(0, 512, 256);
        m.teleport(1, 520, 256);
        m.teleport(2, 800, 300);
        let mut all = teams(&m);
        all[1].linked[2] = true;
        all[1].bases_known[2] = true;
        for team in 0..all.len() {
            discover(&m, &mut all, team);
        }
        let first = update(&m, &mut all[0], 4);
        let third = update(&m, &mut all[2], 4);
        assert!(first.bases.iter().any(|b| b.team == 2), "{:?}", first.bases);
        assert_eq!(third.discovered_by, vec![1]);
    }

    #[test]
    fn disabled_homebase_damage_reports_a_far_burn_start() {
        let mut m = match_with(2, vec![0, 1]);
        m.config.rules.homebase_damage = false;
        m.teleport(0, 512, 256);
        let mut all = teams(&m);
        let view = turn_view(&m, &mut all, 0, 1, true);
        let me = view
            .players
            .iter()
            .find(|p| p.team == 0 && p.number == 0)
            .expect("own player");

        assert_eq!(me.turns_till_burn_start, 1000);
    }

    #[test]
    fn every_teammate_gets_the_same_team_update() {
        let mut m = match_with(2, vec![0, 0, 1]);
        m.teleport(0, 512, 256);
        m.teleport(1, 540, 280);
        m.teleport(2, 520, 256);
        let mut all = teams(&m);
        for team in 0..all.len() {
            discover(&m, &mut all, team);
        }
        let updates: Vec<Update> = all.iter_mut().map(|team| update(&m, team, 4)).collect();
        let mut inbox = Vec::new();
        let first = observe(
            &m,
            &all[0],
            &updates[0],
            &mut inbox,
            SeatView {
                slot: 0,
                turn: 1,
                round_first: true,
                ticks_per_turn: 4,
                warnings: Vec::new(),
            },
        );
        let second = observe(
            &m,
            &all[0],
            &updates[0],
            &mut inbox,
            SeatView {
                slot: 1,
                turn: 1,
                round_first: true,
                ticks_per_turn: 4,
                warnings: Vec::new(),
            },
        );
        assert_eq!(first.terrain, second.terrain);
        assert_eq!(first.bases, second.bases);
    }

    #[test]
    fn a_queued_historical_cell_uses_current_terrain_once() {
        let mut m = match_with(2, vec![0, 1]);
        m.teleport(0, 512, 256);
        let mut all = teams(&m);
        all[0].windows.push(Rect::around(&m, 512, 256));
        let (x, y) = (512, 256);
        let cell = (y * m.world.w + x) as usize;
        all[0].known[cell] = 1;
        all[0].revealed.push((x, y));
        m.world.set(x, y, Terrain::Empty);
        let update = update(&m, &mut all[0], 4);
        let expected = (
            (x - m.base_centers[0].0) as i16,
            (y - m.base_centers[0].1) as i16,
        );
        let mut seen = 0;
        let mut kinds = Vec::new();
        for (letter, cells) in &update.terrain {
            for &cell in cells {
                if cell == expected {
                    seen += 1;
                    kinds.push(*letter);
                }
            }
        }
        assert_eq!(seen, 1);
        assert_eq!(kinds, vec!['E']);
    }

    #[test]
    fn historical_terrain_is_capped_per_turn() {
        let m = match_with(2, vec![0, 1]);
        let mut all = teams(&m);
        for i in 0..MAX_HISTORY_CELLS_PER_TURN + 50 {
            let (x, y) = (i % m.world.w as usize, i / m.world.w as usize);
            all[0].known[y * m.world.w as usize + x] = 1;
            all[0].revealed.push((x as i32, y as i32));
        }
        let first = update(&m, &mut all[0], 4);
        let first_cells: usize = first.terrain.iter().map(|(_, cells)| cells.len()).sum();
        assert_eq!(first_cells, MAX_HISTORY_CELLS_PER_TURN);
        let second = update(&m, &mut all[0], 5);
        let second_cells: usize = second.terrain.iter().map(|(_, cells)| cells.len()).sum();
        assert_eq!(second_cells, 50);
    }

    #[test]
    fn the_first_clearer_is_remembered() {
        let mut m = match_with(2, vec![0, 1]);
        m.world.set_dug(10, 10, 1);
        m.world.set_dug(10, 10, 0);
        assert_eq!(m.world.dug(10, 10), 1);
    }
}
