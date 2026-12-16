use super::*;

/// The tanks a copied configuration seats.
pub(crate) fn imported_tanks(config: &pb::Config) -> usize {
    config
        .team_of_tank
        .len()
        .max(config.colors.len())
        .max(config.teams as usize)
}

/// Why a copied configuration cannot start a match, if it cannot.
pub fn import_error(config: &pb::Config) -> Option<&'static str> {
    let Some(rules) = &config.rules else {
        return Some("the configuration has no playable match");
    };
    if !WORLD_W.contains(&rules.world_w) || !WORLD_H.contains(&rules.world_h) {
        return Some("the configuration has an invalid map size");
    }
    let tanks = imported_tanks(config);
    if tanks < MIN_TANKS {
        return Some("the configuration has no playable match");
    }
    if tanks > MAX_TANKS {
        return Some("the configuration has too many tanks");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(tanks: u32) -> pb::Config {
        let mut config = pb::Config::from(&GameConfig::faithful_original(1));
        config.teams = tanks;
        config
    }

    #[test]
    fn a_playable_configuration_is_accepted() {
        assert_eq!(import_error(&config(4)), None);
    }

    #[test]
    fn too_few_or_too_many_tanks_are_refused() {
        assert!(import_error(&config(1)).is_some());
        assert!(import_error(&config(MAX_TANKS as u32 + 1)).is_some());
    }

    #[test]
    fn a_match_without_rules_or_with_a_tiny_map_is_refused() {
        assert!(import_error(&pb::Config::default()).is_some());
        let mut small = config(2);
        small.rules.as_mut().unwrap().world_w = 100;
        assert!(import_error(&small).is_some());
    }
}
