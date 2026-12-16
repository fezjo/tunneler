#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Terrain {
    Empty,
    DirtLight,
    DirtDark,
    Rock,
    Border,
    /// Modern terrain, off in `faithful_original`: blocks tanks like rock, but
    /// shots fly over it, so it is cover without being a bullet shield. The
    /// three shapes differ only in how the renderer textures them.
    WaterPuddle,
    WaterLake,
    WaterRiver,
    /// Modern terrain, off in `faithful_original`: open ground that drains a
    /// tank's shield while it sits on it. Shots fly over.
    LavaPuddle,
    LavaLake,
    LavaRiver,
    BaseWall(u8),
}

/// The first base-wall code: team N's wall is `BASE_CODE + N`.
pub const BASE_CODE: u8 = 12;
const LAST_BASE_CODE: u8 = BASE_CODE + 15;
pub const MAX_TEAMS: u8 = LAST_BASE_CODE - BASE_CODE + 1;

impl Terrain {
    pub fn is_water(self) -> bool {
        matches!(
            self,
            Terrain::WaterPuddle | Terrain::WaterLake | Terrain::WaterRiver
        )
    }

    pub fn is_lava(self) -> bool {
        matches!(
            self,
            Terrain::LavaPuddle | Terrain::LavaLake | Terrain::LavaRiver
        )
    }

    pub fn is_liquid(self) -> bool {
        self.is_water() || self.is_lava()
    }

    /// Blocks a tank from standing or digging into the cell.
    pub fn is_solid(self) -> bool {
        matches!(self, Terrain::Rock | Terrain::BaseWall(_) | Terrain::Border) || self.is_water()
    }

    /// Whether a shot stops on this cell. The liquids let shots fly over.
    pub fn blocks_shots(self) -> bool {
        self != Terrain::Empty && !self.is_liquid()
    }

    pub fn is_dirt(self) -> bool {
        matches!(self, Terrain::DirtLight | Terrain::DirtDark)
    }

    pub fn from_code(code: u8) -> Option<Terrain> {
        Some(match code {
            0 => Terrain::Empty,
            1 => Terrain::DirtLight,
            2 => Terrain::DirtDark,
            3 => Terrain::Rock,
            4 => Terrain::Border,
            6 => Terrain::WaterPuddle,
            7 => Terrain::WaterLake,
            8 => Terrain::WaterRiver,
            9 => Terrain::LavaPuddle,
            10 => Terrain::LavaLake,
            11 => Terrain::LavaRiver,
            code if (BASE_CODE..=LAST_BASE_CODE).contains(&code) => {
                Terrain::BaseWall(code - BASE_CODE)
            }
            _ => return None,
        })
    }

    /// Crossing hardness (`DS:0xa3`). The tank's footprint may hold this up to
    /// 2; 1 is dirt (dig), 2 a fragment (move).
    pub fn hardness(self) -> i32 {
        match self {
            Terrain::Empty | Terrain::LavaPuddle | Terrain::LavaLake | Terrain::LavaRiver => 0,
            Terrain::DirtLight | Terrain::DirtDark => 1,
            Terrain::Rock
            | Terrain::BaseWall(_)
            | Terrain::Border
            | Terrain::WaterPuddle
            | Terrain::WaterLake
            | Terrain::WaterRiver => 3,
        }
    }

    /// Terrain code for the wire format and the renderer.
    pub fn code(self) -> u8 {
        match self {
            Terrain::Empty => 0,
            Terrain::DirtLight => 1,
            Terrain::DirtDark => 2,
            Terrain::Rock => 3,
            Terrain::Border => 4,
            Terrain::WaterPuddle => 6,
            Terrain::WaterLake => 7,
            Terrain::WaterRiver => 8,
            Terrain::LavaPuddle => 9,
            Terrain::LavaLake => 10,
            Terrain::LavaRiver => 11,
            Terrain::BaseWall(team) => BASE_CODE + team,
        }
    }
}

#[derive(Clone)]
pub struct World {
    pub w: i32,
    pub h: i32,
    tiles: Vec<Terrain>,
    /// `tiles`' wire codes, kept for the per-second state hash. Built after map
    /// generation and updated by `set`.
    codes: Vec<u8>,
    /// The empty cells, as the little-endian bitmap the state codec writes.
    empty: Vec<u8>,
    /// Fragment stains, one creating tank slot per cell (`u8::MAX` = none).
    /// Kept apart from the tiles so a stain can tint whatever terrain lies under
    /// it, and so the view options only change how it is shown.
    stains: Vec<u8>,
    stained: usize,
    /// Tank slot that first cleared each cell's terrain (`u8::MAX` = none), so
    /// a bot can tell whose digging it is looking at.
    dug: Vec<u8>,
    /// Cells changed since the pristine map, so a restore can reset them
    /// without copying the whole world.
    changed: Vec<u32>,
    changed_bits: Vec<u8>,
    /// Cells changed since the owner last drained this log, with duplicates.
    recent: Vec<u32>,
    track_recent: bool,
    tile_hash: u64,
    dug_hash: u64,
    pub(crate) layout_id: u64,
    /// How many cells hold lava, so a classic map can skip the per-tank lava
    /// scan.
    lava: usize,
}

fn cell_hash(i: usize, value: u8) -> u64 {
    let mut h = (i as u64)
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add((value as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9));
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

impl World {
    pub fn new(w: i32, h: i32, fill: Terrain) -> Self {
        let n = (w * h) as usize;
        let mut empty = vec![0u8; n.div_ceil(8)];
        if fill == Terrain::Empty {
            for i in 0..n {
                empty[i / 8] |= 1 << (i % 8);
            }
        }
        World {
            w,
            h,
            tiles: vec![fill; n],
            codes: Vec::new(),
            empty,
            stains: vec![u8::MAX; n],
            stained: 0,
            dug: vec![u8::MAX; n],
            changed: Vec::new(),
            changed_bits: vec![0u8; n.div_ceil(8)],
            recent: Vec::new(),
            track_recent: false,
            tile_hash: 0,
            dug_hash: 0,
            layout_id: 0,
            lava: if fill.is_lava() { n } else { 0 },
        }
    }

    pub(crate) fn in_bounds(&self, x: i32, y: i32) -> bool {
        (x as u32) < self.w as u32 && (y as u32) < self.h as u32
    }

    pub(crate) fn cell_index(&self, x: i32, y: i32) -> Option<usize> {
        self.in_bounds(x, y).then(|| (y * self.w + x) as usize)
    }

    pub fn get(&self, x: i32, y: i32) -> Terrain {
        self.cell_index(x, y)
            .map_or(Terrain::Border, |i| self.tiles[i])
    }

    pub fn set(&mut self, x: i32, y: i32, t: Terrain) {
        if let Some(i) = self.cell_index(x, y) {
            self.set_index(i, t);
        }
    }

    pub(crate) fn set_index(&mut self, i: usize, t: Terrain) {
        let old = self.tiles[i];
        if old == t {
            return;
        }
        // Keep `has_lava` honest; it lets classic maps skip the lava scan.
        if self.lava != 0 || t.is_lava() {
            self.lava = self.lava + t.is_lava() as usize - old.is_lava() as usize;
        }
        self.tiles[i] = t;
        if !self.codes.is_empty() {
            self.codes[i] = t.code();
            self.tile_hash ^= cell_hash(i, old.code()) ^ cell_hash(i, t.code());
        }
        let bit = 1 << (i % 8);
        match (old, t) {
            (Terrain::Empty, _) => self.empty[i / 8] &= !bit,
            (_, Terrain::Empty) => self.empty[i / 8] |= bit,
            _ => {}
        }
        self.mark_changed(i);
    }

    pub fn rebuild_codes(&mut self) {
        self.codes = self.tiles.iter().map(|t| t.code()).collect();
        self.tile_hash = 0;
        for (i, &code) in self.codes.iter().enumerate() {
            self.tile_hash ^= cell_hash(i, code);
        }
        self.dug_hash = 0;
        for (i, &owner) in self.dug.iter().enumerate().filter(|(_, o)| **o != u8::MAX) {
            self.dug_hash ^= cell_hash(i, owner);
        }
    }

    pub fn codes(&self) -> Option<&[u8]> {
        (!self.codes.is_empty()).then_some(self.codes.as_slice())
    }

    pub fn has_lava(&self) -> bool {
        self.lava > 0
    }

    /// Creating tank slot of the stain at a cell, or `u8::MAX` when unstained.
    pub fn stain(&self, x: i32, y: i32) -> u8 {
        self.cell_index(x, y).map_or(u8::MAX, |i| self.stains[i])
    }

    /// Record `owner` (a tank slot) at a cell.
    pub fn set_stain(&mut self, x: i32, y: i32, owner: u8) {
        if let Some(i) = self.cell_index(x, y) {
            self.set_stain_index(i, owner);
        }
    }

    pub(crate) fn set_stain_index(&mut self, i: usize, owner: u8) {
        let old = self.stains[i];
        if old == owner {
            return;
        }
        if old != u8::MAX {
            self.stained -= 1;
        }
        if owner != u8::MAX {
            self.stained += 1;
        }
        self.stains[i] = owner;
        self.mark_changed(i);
    }

    /// Slot of the tank that first cleared the cell's terrain.
    pub fn dug(&self, x: i32, y: i32) -> u8 {
        self.cell_index(x, y).map_or(u8::MAX, |i| self.dug[i])
    }

    pub fn set_dug(&mut self, x: i32, y: i32, owner: u8) {
        if owner == u8::MAX {
            return;
        }
        if let Some(i) = self.cell_index(x, y) {
            if self.dug[i] == u8::MAX {
                self.set_dug_index(i, owner);
            }
        }
    }

    pub(crate) fn set_dug_index(&mut self, i: usize, owner: u8) {
        let old = self.dug[i];
        if old == owner {
            return;
        }
        if old != u8::MAX {
            self.dug_hash ^= cell_hash(i, old);
        }
        if owner != u8::MAX {
            self.dug_hash ^= cell_hash(i, owner);
        }
        self.dug[i] = owner;
        self.mark_changed(i);
    }

    fn mark_changed(&mut self, i: usize) {
        if self.track_recent {
            self.recent.push(i as u32);
        }
        let bit = 1 << (i % 8);
        if self.changed_bits[i / 8] & bit == 0 {
            self.changed_bits[i / 8] |= bit;
            self.changed.push(i as u32);
        }
    }

    /// Record every changed cell for a predicted copy's delta sync. Enabling
    /// starts a fresh log.
    pub(crate) fn set_tracking(&mut self, on: bool) {
        self.track_recent = on;
        self.recent.clear();
    }

    /// Apply the cells `other` changed since the last sync, keeping this
    /// world's own predicted edits.
    pub(crate) fn apply_cells_from(&mut self, other: &mut World) {
        let tracking = self.track_recent;
        self.track_recent = false;
        let theirs = std::mem::take(&mut other.recent);
        for &cell in &theirs {
            self.copy_cell_from(other, cell as usize);
        }
        other.recent = theirs;
        other.recent.clear();
        self.track_recent = tracking;
    }

    /// Reset to `other`'s truth: undo this world's own predicted edits, then
    /// apply `other`'s changes. Both change logs are emptied.
    pub(crate) fn rebase_cells_from(&mut self, other: &mut World) {
        let tracking = self.track_recent;
        self.track_recent = false;
        let mine = std::mem::take(&mut self.recent);
        for &cell in &mine {
            self.copy_cell_from(other, cell as usize);
        }
        self.recent = mine;
        self.recent.clear();
        self.apply_cells_from(other);
        self.track_recent = tracking;
    }

    fn copy_cell_from(&mut self, other: &World, i: usize) {
        if self.tiles[i] != other.tiles[i] {
            self.set_index(i, other.tiles[i]);
        }
        if self.stains[i] != other.stains[i] {
            self.set_stain_index(i, other.stains[i]);
        }
        if self.dug[i] != other.dug[i] {
            self.set_dug_index(i, other.dug[i]);
        }
    }

    /// Forget the change log, so the current world is the new pristine map.
    pub(crate) fn mark_baseline(&mut self) {
        self.changed.clear();
        self.changed_bits.fill(0);
        self.recent.clear();
    }

    /// Reset the cells changed since the pristine map by reading `base`.
    pub(crate) fn reset_from_base(&mut self, base: &World) {
        debug_assert_eq!((self.w, self.h), (base.w, base.h));
        debug_assert_eq!(self.layout_id, base.layout_id);
        let changed = std::mem::take(&mut self.changed);
        if base.codes.is_empty() {
            self.codes.clear();
        }
        for &raw in &changed {
            let i = raw as usize;
            self.set_index(i, base.tiles[i]);
            self.set_stain_index(i, base.stains[i]);
            self.set_dug_index(i, base.dug[i]);
        }
        self.changed_bits.fill(0);
        self.changed = changed;
        self.changed.clear();
        self.recent.clear();
        self.tile_hash = base.tile_hash;
        self.dug_hash = base.dug_hash;
    }

    pub(crate) fn tile_hash(&self) -> u64 {
        self.tile_hash
    }

    pub(crate) fn dug_hash(&self) -> u64 {
        self.dug_hash
    }

    fn shift_slots(&mut self, slot: u8, insert: bool) {
        let shift = |owner: u8| {
            if owner == u8::MAX {
                owner
            } else if insert {
                owner + (owner >= slot) as u8
            } else if owner == slot {
                u8::MAX
            } else {
                owner - (owner > slot) as u8
            }
        };
        for i in 0..self.stains.len() {
            self.set_stain_index(i, shift(self.stains[i]));
            self.set_dug_index(i, shift(self.dug[i]));
        }
    }

    pub fn insert_stain_slot(&mut self, slot: u8) {
        self.shift_slots(slot, true);
    }

    pub fn remove_stain_slot(&mut self, slot: u8) {
        self.shift_slots(slot, false);
    }

    pub fn tiles(&self) -> &[Terrain] {
        &self.tiles
    }

    pub fn changed_len(&self) -> usize {
        self.changed.len()
    }

    pub(crate) fn changed_cells(&self) -> &[u32] {
        &self.changed
    }

    pub(crate) fn dug_at(&self, i: usize) -> u8 {
        self.dug[i]
    }

    pub(crate) fn empty_bits(&self) -> &[u8] {
        &self.empty
    }

    pub fn stains(&self) -> &[u8] {
        &self.stains
    }

    pub(crate) fn stained(&self) -> usize {
        self.stained
    }

    pub fn clear_stains(&mut self) {
        for i in 0..self.stains.len() {
            self.set_stain_index(i, u8::MAX);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_terrains() -> Vec<Terrain> {
        let mut terrains = vec![
            Terrain::Empty,
            Terrain::DirtLight,
            Terrain::DirtDark,
            Terrain::Rock,
            Terrain::Border,
            Terrain::WaterPuddle,
            Terrain::WaterLake,
            Terrain::WaterRiver,
            Terrain::LavaPuddle,
            Terrain::LavaLake,
            Terrain::LavaRiver,
        ];
        terrains.extend((0..16).map(Terrain::BaseWall));
        terrains
    }

    #[test]
    fn terrain_codes_round_trip_and_stay_distinct() {
        let mut codes = Vec::new();
        for terrain in all_terrains() {
            let code = terrain.code();
            assert_eq!(Terrain::from_code(code), Some(terrain));
            assert!(!codes.contains(&code), "{terrain:?} shares code {code}");
            codes.push(code);
        }
    }

    #[test]
    fn solid_terrain_is_exactly_hardness_three() {
        for terrain in all_terrains() {
            assert_eq!(
                terrain.is_solid(),
                terrain.hardness() >= 3,
                "{terrain:?}: spot_blocked relies on this"
            );
        }
    }

    #[test]
    fn only_dirt_has_crossing_hardness_one() {
        for terrain in all_terrains() {
            assert_eq!(
                terrain.hardness() == 1,
                terrain.is_dirt(),
                "{terrain:?}: the footprint derives dirt from hardness"
            );
        }
    }

    #[test]
    fn incremental_hashes_match_a_rebuild() {
        let mut world = World::new(8, 8, Terrain::DirtLight);
        world.rebuild_codes();
        world.set(1, 1, Terrain::Rock);
        world.set(2, 2, Terrain::WaterLake);
        world.set(3, 3, Terrain::Empty);
        world.set(3, 3, Terrain::LavaPuddle);
        world.set_dug(1, 1, 0);
        world.set_dug(2, 2, 1);
        let dug_before = world.dug_hash();
        world.set_dug(4, 4, u8::MAX);
        assert_eq!(world.dug_hash(), dug_before);
        world.set_stain(2, 2, 3);
        world.insert_stain_slot(0);
        world.remove_stain_slot(2);

        let tile = world.tile_hash();
        let dug = world.dug_hash();
        world.rebuild_codes();
        assert_eq!(world.tile_hash(), tile);
        assert_eq!(world.dug_hash(), dug);
    }

    #[test]
    fn the_lava_count_follows_set() {
        let mut world = World::new(4, 4, Terrain::LavaLake);
        assert!(world.has_lava());
        let mut empty = World::new(4, 4, Terrain::Empty);
        assert!(!empty.has_lava());
        empty.set(1, 1, Terrain::LavaPuddle);
        empty.set(2, 2, Terrain::LavaRiver);
        assert!(empty.has_lava());
        empty.set(1, 1, Terrain::Empty);
        assert!(empty.has_lava());
        empty.set(2, 2, Terrain::Empty);
        assert!(!empty.has_lava());
        world.set(1, 1, Terrain::Empty);
        assert!(world.has_lava());
    }
}
