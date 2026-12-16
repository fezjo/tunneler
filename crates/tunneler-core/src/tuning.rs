//! Simulation constants.
//!
//! Every rate is expressed per second and converted to per tick by [`Tuning`],
//! so the sim's speeds, drains, recharges and cooldowns do not change when
//! `TICKS_PER_SECOND` does. Values measured from DOS Tunneler name the raw
//! original they reproduce (see `docs/dos/RE_FINDINGS.md`).

use crate::projectile::FIXED;

/// The simulation tick rate.
pub const TICKS_PER_SECOND: u32 = 72;
/// Ticks one bot command lasts: the Proboj turn, four sim ticks (~18 Hz).
pub const BOT_TURN_TICKS: u32 = 4;
/// The original advances its per-frame systems (fragments, the sound
/// sequencer) on the ~18 Hz BIOS tick, not the sim tick. Movement and bullets
/// are re-timed to real seconds; fragments keep their DOS subpixel units, so
/// they advance once per DOS frame.
pub const DOS_FRAMES_PER_SECOND: u32 = 18;

/// DOS energy and shield cap, `0x2c88`.
const DOS_MAX: i32 = 11_400;
/// 1 DOS unit = 10 here. 10 is the smallest scale that keeps every per-frame
/// rate whole at both 60 and 72 ticks a second, so the tick rate cannot
/// silently shift the drain.
const RES: i32 = 10;

pub const ENERGY_MAX: i32 = DOS_MAX * RES;
pub const SHIELD_MAX: i32 = DOS_MAX * RES;

/// DOS drains 2 of its 11400 energy each frame idle (36/s) and 2 more on a
/// frame that digs or moves; a shot costs 60. Idle is charged per tick, the
/// action once per dig/move event, and the shot once per produced bullet.
const ENERGY_DRAIN_IDLE_PER_SECOND: i32 = 2 * DOS_FRAMES_PER_SECOND as i32;
pub const ENERGY_DRAIN_ACTION: i32 = 2 * RES;
pub const ENERGY_DRAIN_SHOT: i32 = 60 * RES;

/// DOS recharges 80 energy and 40 shield each frame in the owner's base, and 30
/// energy and no shield in the opponent's.
const ENERGY_RECHARGE_OWN_PER_SECOND: i32 = 80 * DOS_FRAMES_PER_SECOND as i32;
const ENERGY_RECHARGE_ENEMY_PER_SECOND: i32 = 30 * DOS_FRAMES_PER_SECOND as i32;
const SHIELD_RECHARGE_PER_SECOND: i32 = 40 * DOS_FRAMES_PER_SECOND as i32;

/// DOS removes 1792 of 11400 shield per hit, so 6.36 hits empty it.
pub const SHOT_DAMAGE: i32 = 1792 * RES;

/// Homebase damage. Sitting in your own base banks time; only
/// `HOMEBASE_RESET_SECONDS` away clears the bank, so stepping out and back does
/// not dodge the penalty. Past the grace the burn drains shield to just above
/// one shot and energy to half, then holds there.
pub const HOMEBASE_GRACE_SECONDS: u32 = 15;
pub const HOMEBASE_WARN_SECONDS: u32 = 5;
pub const HOMEBASE_RESET_SECONDS: u32 = 10;
/// Blink rate of the homebase cues, in whole on-and-off cycles per second. The
/// "camp meter cleared" flash is two whole cycles.
const HOMEBASE_BLINK_HZ: u32 = 4;
pub const HOMEBASE_DRAIN_SECONDS: u32 = 8;
pub const HOMEBASE_SHIELD_FLOOR: i32 = SHOT_DAMAGE * 5 / 4;
pub const HOMEBASE_ENERGY_FLOOR: i32 = ENERGY_MAX / 2;

/// New, not DOS: standing on lava empties a full shield bar in 8/3 s.
const LAVA_DRAIN_PER_SECOND: i32 = DOS_MAX * 3 / 8;

/// Low-energy static (`FUN_1000_2d0b`): below `0xc80` DOS energy the viewport
/// flickers noise; below `0x578` the burst is both more likely and one frame
/// longer (`DC_FINDINGS.md` → Low-energy static).
pub const STATIC_ENERGY: i32 = 0xc80 * RES;
pub const STATIC_ENERGY_HEAVY: i32 = 0x578 * RES;
pub const STATIC_CHANCE: u32 = 0x19;
pub const STATIC_CHANCE_HEAVY: u32 = 0x50;
pub const STATIC_BURST: u32 = 4;
pub const STATIC_BURST_HEAVY: u32 = 5;

/// The sim's energy in the raw DOS units the static trigger draws against.
pub const fn dos_energy(energy: i32) -> i32 {
    energy / RES
}

pub const MAX_SHOTS: usize = 6;
/// `FUN_1000_171a` arms `shot_delay = 1`, so a held trigger fires one bullet
/// every second DOS frame.
const FIRE_DOS_FRAMES: u32 = 2;
/// DOS steps a bullet up to 4 px per 18 Hz frame (~72 px/s), banked in 8.8
/// fixed point. A diagonal steps both axes, so it is √2 faster.
pub const BULLET_PX_PER_DOS_FRAME: i32 = 4;
/// DOS moves ~18 px/s through a clear tunnel and while fast-digging.
pub const MOVE_PX_PER_SECOND: i32 = 18;
/// The round-end pause, 4 s.
const ROUND_END_SECONDS: u32 = 4;
/// How long a dead tank lies before its respawn delay is up, 4 s.
const RESPAWN_SECONDS: u32 = 4;
/// New, not DOS: a returning tank ignores bullet and mine damage for 2 s.
const RESPAWN_INVULNERABLE_SECONDS: u32 = 2;

/// Terrain impact (`FUN_1000_1981`): 7 fragments for 3 iterations.
pub const IMPACT_FRAGMENTS: usize = 7;
pub const IMPACT_LIFE: i32 = 3;
/// Non-fatal tank hit: 20 fragments for 7 iterations.
pub const TANK_FRAGMENTS: usize = 20;
pub const TANK_LIFE: i32 = 7;

/// Death (`FUN_1000_111c`): four bursts of 40 fragments, one life each.
pub const DEATH_FRAGMENTS: usize = 40;
pub const DEATH_LIVES: [i32; 4] = [24, 20, 16, 12];

/// A mine blast is the death explosion at half the size: the same four bursts
/// over half the lifetimes, so the puff reaches half as far.
pub const MINE_FRAGMENTS: usize = DEATH_FRAGMENTS;
pub const MINE_LIVES: [i32; 4] = [
    DEATH_LIVES[0] / 2,
    DEATH_LIVES[1] / 2,
    DEATH_LIVES[2] / 2,
    DEATH_LIVES[3] / 2,
];

/// Maximum movement steps a dig attempt costs; a clear step costs one. Clearing
/// a pixel also needs the following move, so it costs three steps against one,
/// matching the measured 6 px/s digging versus 18 px/s free. With
/// `proportional_digging` the cost is interpolated down toward a clear step by
/// how much dirt the attempt actually erases.
pub const MOVE_DIG_STEPS: i32 = 2;

/// Every per-tick value the sim derives from a tick rate. `Tuning::at` gives
/// the same per-second speeds and drains at any rate.
#[derive(Clone, Copy)]
pub struct Tuning {
    pub ticks_per_second: u32,
    pub dos_frames_per_second: u32,
    pub move_step: i32,
    pub bullet_step: i32,
    pub fire_cooldown_ticks: u32,
    pub energy_drain_idle: i32,
    pub energy_recharge_own: i32,
    pub energy_recharge_enemy: i32,
    pub shield_recharge: i32,
    pub lava_drain: i32,
    pub round_end_ticks: u32,
    pub respawn_ticks: u32,
    pub respawn_invulnerable_ticks: u32,
    pub homebase_grace_ticks: u32,
    pub homebase_warn_ticks: u32,
    pub homebase_reset_ticks: u32,
    pub homebase_blink_ticks: u32,
    pub homebase_cleared_ticks: u32,
    pub homebase_shield_burn: i32,
    pub homebase_energy_burn: i32,
}

/// A DOS per-second rate scaled to one sim tick.
const fn per_tick(dos_per_second: i32, ticks_per_second: u32) -> i32 {
    dos_per_second * RES / ticks_per_second as i32
}

/// A px/s speed in 8.8 fixed point, rounded to one tick.
const fn fixed_per_tick(px_per_second: i32, ticks_per_second: u32) -> i32 {
    (px_per_second * FIXED + ticks_per_second as i32 / 2) / ticks_per_second as i32
}

const fn ceil_div(a: i32, b: i32) -> i32 {
    (a + b - 1) / b
}

impl Tuning {
    pub const fn at(ticks_per_second: u32) -> Self {
        let dos = DOS_FRAMES_PER_SECOND;
        Tuning {
            ticks_per_second,
            dos_frames_per_second: dos,
            move_step: fixed_per_tick(MOVE_PX_PER_SECOND, ticks_per_second),
            bullet_step: fixed_per_tick(BULLET_PX_PER_DOS_FRAME * dos as i32, ticks_per_second),
            fire_cooldown_ticks: FIRE_DOS_FRAMES * ticks_per_second / dos,
            energy_drain_idle: per_tick(ENERGY_DRAIN_IDLE_PER_SECOND, ticks_per_second),
            energy_recharge_own: per_tick(ENERGY_RECHARGE_OWN_PER_SECOND, ticks_per_second),
            energy_recharge_enemy: per_tick(ENERGY_RECHARGE_ENEMY_PER_SECOND, ticks_per_second),
            shield_recharge: per_tick(SHIELD_RECHARGE_PER_SECOND, ticks_per_second),
            lava_drain: per_tick(LAVA_DRAIN_PER_SECOND, ticks_per_second),
            round_end_ticks: ROUND_END_SECONDS * ticks_per_second,
            respawn_ticks: RESPAWN_SECONDS * ticks_per_second,
            respawn_invulnerable_ticks: RESPAWN_INVULNERABLE_SECONDS * ticks_per_second,
            homebase_grace_ticks: HOMEBASE_GRACE_SECONDS * ticks_per_second,
            homebase_warn_ticks: HOMEBASE_WARN_SECONDS * ticks_per_second,
            homebase_reset_ticks: HOMEBASE_RESET_SECONDS * ticks_per_second,
            homebase_blink_ticks: ticks_per_second / (2 * HOMEBASE_BLINK_HZ),
            homebase_cleared_ticks: (ticks_per_second / HOMEBASE_BLINK_HZ) * 2,
            homebase_shield_burn: ceil_div(
                SHIELD_MAX - HOMEBASE_SHIELD_FLOOR,
                (HOMEBASE_DRAIN_SECONDS * ticks_per_second) as i32,
            ),
            homebase_energy_burn: ceil_div(
                ENERGY_MAX - HOMEBASE_ENERGY_FLOOR,
                (HOMEBASE_DRAIN_SECONDS * ticks_per_second) as i32,
            ),
        }
    }
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning::at(TICKS_PER_SECOND)
    }
}
