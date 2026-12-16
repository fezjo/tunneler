import type { Config } from './proto/tunneler';

/// The fields that require a fresh client game. Rule and view options arrive
/// through a Snapshot's config and are applied in place.
export function configKey(config: Config): string {
  const rules = config.rules;
  return [
    rules?.seed,
    rules?.worldW,
    rules?.worldH,
    config.teams,
    config.teamOfTank.length,
    rules?.basesAdjacent,
    rules?.water,
    rules?.lava,
    rules?.mapFamily,
    rules?.complexity,
    rules?.symmetry,
  ].join(',');
}
