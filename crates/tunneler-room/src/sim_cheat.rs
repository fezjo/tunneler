use super::*;
use tunneler_core::config::MAX_SEED;

/// Applies a cheat that only changes the simulation. Returns whether `cheat`
/// was one; room-level cheats are left to the `Room`.
pub fn apply_cheat(sim: &mut Match, cheat: &pb::Cheat) -> bool {
    let Ok(op) = pb::CheatOp::try_from(cheat.op) else {
        return false;
    };
    let slot = cheat.slot as usize;
    let team = cheat.team as usize;
    let on = cheat.value != 0;
    let code = cheat.value.max(0) as u32;
    let paint = u8::try_from(cheat.terrain)
        .ok()
        .and_then(Terrain::from_code);
    match op {
        pb::CheatOp::TankRefillAll => sim.refill(),
        pb::CheatOp::TankKill => sim.kill_slot(slot),
        pb::CheatOp::TankRefill => sim.refill_slot(slot),
        pb::CheatOp::TankSetEnergy => sim.set_energy(slot, cheat.value),
        pb::CheatOp::TankSetShield => sim.set_shield(slot, cheat.value),
        pb::CheatOp::TankSetGod => sim.set_god(slot, on),
        pb::CheatOp::TankNoClip => sim.set_no_clip(slot, NoClip::from_code(code as u8)),
        pb::CheatOp::TankUnlimitedMines => sim.set_unlimited_mines(slot, on),
        pb::CheatOp::TankRevealMines => sim.set_reveal_mines(slot, on),
        pb::CheatOp::TankSetSpeed => sim.set_speed(slot, cheat.value),
        pb::CheatOp::TankTeleport => sim.teleport(slot, cheat.x, cheat.y),
        pb::CheatOp::TeamWinMatch => sim.win_match(team),
        pb::CheatOp::TeamWinRound => sim.win_round(team),
        pb::CheatOp::MapClearDirt => sim.clear_dirt(),
        pb::CheatOp::RuleUnlimitedShots => sim.set_unlimited_shots(on),
        pb::CheatOp::MapRemap => sim.remap(on),
        pb::CheatOp::RuleProportionalDigging => sim.edit_rules(|r| r.proportional_digging = on),
        pb::CheatOp::RuleStainMode => sim.edit_rules(|r| r.stain_mode = StainMode::from_code(code)),
        pb::CheatOp::RuleDarkness => sim.edit_rules(|r| r.darkness = Darkness::from_code(code)),
        pb::CheatOp::RuleDarknessFov => sim.edit_rules(|r| r.darkness_fov = code),
        pb::CheatOp::TankHomebaseCamp => sim.set_homebase_camp(slot, on),
        pb::CheatOp::TankSetDir => {
            if let Some(dir) = Dir::from_index(code as u8) {
                sim.set_dir(slot, dir);
            }
        }
        pb::CheatOp::TankRespawn => sim.respawn_slot(slot),
        pb::CheatOp::TeamSetRespawns => sim.set_respawns(team, code),
        pb::CheatOp::TankForceShot => sim.force_shot(slot),
        pb::CheatOp::TankGiveMine => sim.give_mine(slot, on),
        pb::CheatOp::MatchNextRound => sim.next_round(),
        pb::CheatOp::MatchSkipRoundHold => sim.skip_round_hold(),
        pb::CheatOp::RuleFriendlyFire => {
            sim.edit_rules(|r| r.friendly_fire = FriendlyFire::from_code(code))
        }
        pb::CheatOp::RuleMines => sim.edit_rules(|r| r.mines = on),
        pb::CheatOp::RuleMineHints => sim.edit_rules(|r| r.mine_hints = on),
        pb::CheatOp::RuleHomebaseDamage => sim.edit_rules(|r| r.homebase_damage = on),
        pb::CheatOp::MapClearEntities => sim.clear_entities(),
        pb::CheatOp::MapExplode => sim.explode_at(cheat.x, cheat.y),
        pb::CheatOp::MapFamily => sim.edit_rules(|r| r.map_family = MapFamily::from_code(code)),
        pb::CheatOp::MapSymmetry => sim.edit_rules(|r| r.symmetry = Symmetry::from_code(code)),
        pb::CheatOp::MapComplexity => sim.edit_rules(|r| r.complexity = code.min(100) as u16),
        pb::CheatOp::MapWater => sim.edit_rules(|r| r.water = on),
        pb::CheatOp::MapLava => sim.edit_rules(|r| r.lava = on),
        pb::CheatOp::MapSeed => {
            let seed = cheat.seed & MAX_SEED;
            if seed != 0 {
                sim.edit_rules(|r| r.seed = seed);
            }
        }
        pb::CheatOp::MapClearStains => sim.clear_stains(),
        pb::CheatOp::MapPaintRect => {
            if let Some(terrain) = paint {
                sim.paint_rect(terrain, cheat.x, cheat.y, cheat.width, cheat.height);
            }
        }
        pb::CheatOp::MapPaintLine => {
            if let Some(terrain) = paint {
                sim.paint_line(
                    terrain,
                    cheat.x,
                    cheat.y,
                    cheat.end_x,
                    cheat.end_y,
                    cheat.width,
                );
            }
        }
        pb::CheatOp::MapPaintTurret => {
            if let Some(terrain) = paint {
                sim.paint_from_turret(terrain, slot, cheat.value, cheat.width);
            }
        }
        pb::CheatOp::Unspecified
        | pb::CheatOp::MatchRestart
        | pb::CheatOp::MatchImportConfig
        | pb::CheatOp::SimFreezeBots
        | pb::CheatOp::SimBotDebug
        | pb::CheatOp::SimStepTicks
        | pb::CheatOp::SimSetSpeed
        | pb::CheatOp::SimRestoreSnapshot
        | pb::CheatOp::RoomPredictLocal
        | pb::CheatOp::RoomInterpolateRemote
        | pb::CheatOp::RoomKick => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cheat(op: pb::CheatOp, value: i32) -> pb::Cheat {
        pb::Cheat {
            op: op as i32,
            value,
            ..Default::default()
        }
    }

    #[test]
    fn a_sim_cheat_applies_without_a_room_and_a_room_cheat_is_left_alone() {
        let mut sim = Match::new(GameConfig::faithful_original(1));
        assert!(apply_cheat(&mut sim, &cheat(pb::CheatOp::TankSetGod, 1)));
        assert!(sim.god(0));
        assert!(!apply_cheat(&mut sim, &cheat(pb::CheatOp::RoomKick, 0)));
    }

    #[test]
    fn a_negative_respawn_count_counts_as_none() {
        let mut sim = Match::new(GameConfig::faithful_original(1));
        assert!(apply_cheat(
            &mut sim,
            &cheat(pb::CheatOp::TeamSetRespawns, -3)
        ));
        assert_eq!(sim.respawns_left[0], 0);
    }
}
