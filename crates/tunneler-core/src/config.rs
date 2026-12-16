/// Seeds are shown in the browser as JS numbers, so they stay below 2^53.
pub const MAX_SEED: u64 = (1 << 53) - 1;

macro_rules! impl_codes {
    ($t:ident: $($v:ident),+) => {
        impl $t {
            /// Unknown codes fall back to the default variant.
            pub fn from_code(code: u32) -> Self {
                $(if code == $t::$v as u32 {
                    return $t::$v;
                })+
                Self::default()
            }

            pub fn code(self) -> u32 {
                self as u32
            }
        }
    };
}

/// How the stains fragments leave are shown. `Off` (default) hides them and
/// records nothing; the other modes record the creating tank and show every
/// stain in one colour, the maker's team colour or the maker's own colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum StainMode {
    #[default]
    Off = 0,
    Single = 1,
    Team = 2,
    Player = 3,
}

impl_codes!(StainMode: Off, Single, Team, Player);

/// What a shot does when it meets a teammate.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum FriendlyFire {
    /// Shots fly over teammates.
    #[default]
    Pass = 0,
    /// Shots stop on a teammate without hurting it.
    Block = 1,
    /// Shots hurt teammates like enemies.
    On = 2,
}

impl_codes!(FriendlyFire: Pass, Block, On);

/// How much the darkness cone hides outside its field of view.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum Darkness {
    #[default]
    Off = 0,
    /// Tanks and shots are hidden; terrain stays visible.
    Players = 1,
    /// Terrain is hidden too, so the cone is all that shows.
    Terrain = 2,
}

impl_codes!(Darkness: Off, Players, Terrain);

/// A map's impassable skeleton.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum MapFamily {
    /// The original's loose rock-and-dirt blob.
    #[default]
    Classic = 0,
    /// Random rock clumps and veins over the classic dirt blob.
    Scatter = 1,
    /// Wandering fences that stop at the first wall they meet.
    Maze = 2,
    /// Nested fences from recursively splitting the map (BSP).
    Divide = 3,
    /// Fences along a spanning tree of scattered points (irregular angles).
    Voronoi = 4,
}

impl_codes!(MapFamily: Classic, Scatter, Maze, Divide, Voronoi);

/// Fairness mirror applied to the generated terrain.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u32)]
pub enum Symmetry {
    #[default]
    None = 0,
    /// Left half copied mirrored onto the right.
    Mirror = 1,
    /// Half copied rotated 180 degrees onto the other.
    Rotational = 2,
}

impl_codes!(Symmetry: None, Mirror, Rotational);

/// What steers a tank: a human input, the in-process goodboy bot, or a bot
/// process outside the room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Driver {
    #[default]
    Human,
    Goodboy,
    External,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GameConfig {
    pub teams: u32,
    /// Team of each tank in slot order. Empty means one tank per team.
    pub team_of_tank: Vec<u8>,
    /// Who drives each tank in slot order. Slots past the end are human.
    pub drivers: Vec<Driver>,
    /// Render palette index of each tank in slot order. Ignored by the sim.
    pub colors: Vec<u8>,
    pub rules: Rules,
}

/// The match rules a running match takes whole, except the world size.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    pub seed: u64,
    pub world_w: i32,
    pub world_h: i32,
    /// Which impassable skeleton the map generator builds.
    pub map_family: MapFamily,
    /// Obstacle density, 0..=100.
    pub complexity: u16,
    /// Fairness mirror applied to the terrain.
    pub symmetry: Symmetry,
    /// Test aid: place the bases side by side in the middle instead of at
    /// opposite ends of the map.
    pub bases_adjacent: bool,
    /// Modern terrain: scatter water pools that block tanks but not shots.
    pub water: bool,
    /// Modern terrain: scatter lava patches that drain a tank's shield on
    /// contact, while shots fly over them.
    pub lava: bool,

    pub rounds_to_win: u32,
    /// Respawns shared by a whole team within a round. A dead tank returns at
    /// its base after `Tuning::respawn_ticks` while its team still has one left;
    /// 0 is the faithful no-respawn game.
    pub respawns_per_team: u32,
    /// What a shot does when it meets a teammate.
    pub friendly_fire: FriendlyFire,
    pub proportional_digging: bool,
    /// Modern feature: camping in your own base past `Tuning::homebase_grace_ticks`
    /// drains shield and energy.
    pub homebase_damage: bool,
    /// Loose mines spawn in the base corners to be picked up and planted; while
    /// a tank carries one it cannot shoot.
    pub mines: bool,
    /// Armed mines ping their team every few seconds.
    pub mine_hints: bool,
    /// Draw a burying mine only in panes of the teams this client drives.
    pub mine_secrecy: bool,

    /// Modern feature: a tank sees only the cone it faces, as `Darkness`
    /// configures.
    pub darkness: Darkness,
    /// The darkness cone's full width, in degrees.
    pub darkness_fov: u32,
    /// Whether fragments leave a mark on the map, and whose colour it takes.
    pub stain_mode: StainMode,

    /// Draw this client's own tanks without waiting for the server's tick.
    pub predict_local: bool,
    /// Draw other players' tanks between ticks in online matches.
    pub interpolate_remote: bool,
}

impl Rules {
    pub fn map_differs(&self, other: &Rules) -> bool {
        self.seed != other.seed
            || self.world_w != other.world_w
            || self.world_h != other.world_h
            || self.map_family != other.map_family
            || self.complexity != other.complexity
            || self.symmetry != other.symmetry
            || self.bases_adjacent != other.bases_adjacent
            || self.water != other.water
            || self.lava != other.lava
    }
}

impl GameConfig {
    pub fn driver(&self, slot: usize) -> Driver {
        self.drivers.get(slot).copied().unwrap_or_default()
    }

    /// Bit per slot that takes direct input: in-process bots and outside seats.
    pub fn bot_mask(&self) -> u32 {
        (0..self.drivers.len())
            .filter(|&slot| self.driver(slot) != Driver::Human)
            .fold(0, |mask, slot| mask | 1 << slot)
    }

    /// The lobby's starting rules, shared by server and peer-hosted rooms.
    pub fn default_match(seed: u64) -> Self {
        let original = GameConfig::faithful_original(seed);
        GameConfig {
            rules: Rules {
                map_family: MapFamily::Scatter,
                complexity: 25,
                respawns_per_team: 2,
                friendly_fire: FriendlyFire::Block,
                mine_secrecy: true,
                darkness_fov: 150,
                ..original.rules
            },
            ..original
        }
    }

    /// The Proboj competition preset.
    pub fn proboj_match(seed: u64) -> Self {
        let mut config = GameConfig::default_match(seed);
        config.rules.world_w = 768;
        config.rules.world_h = 384;
        config.rules.friendly_fire = FriendlyFire::Block;
        config.rules.mines = false;
        config.rules.homebase_damage = true;
        config.rules.rounds_to_win = 1;
        config.rules.respawns_per_team = 3;
        config
    }

    pub fn faithful_original(seed: u64) -> Self {
        GameConfig {
            teams: 2,
            team_of_tank: Vec::new(),
            drivers: Vec::new(),
            colors: Vec::new(),
            rules: Rules {
                seed,
                world_w: 1024,
                world_h: 512,
                map_family: MapFamily::Classic,
                complexity: 0,
                symmetry: Symmetry::None,
                bases_adjacent: false,
                water: false,
                lava: false,

                rounds_to_win: 3,
                respawns_per_team: 0,
                friendly_fire: FriendlyFire::Pass,
                proportional_digging: false,
                homebase_damage: false,
                mines: false,
                mine_hints: true,
                mine_secrecy: false,

                darkness: Darkness::Off,
                darkness_fov: 90,
                stain_mode: StainMode::Off,

                predict_local: true,
                interpolate_remote: true,
            },
        }
    }
}
