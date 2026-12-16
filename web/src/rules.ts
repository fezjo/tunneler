import { Config, MatchRules } from './proto/tunneler.ts';
import type { Game } from './wasm/pkg/tunneler_wasm.js';

interface RulesSource {
  config_bytes(): Uint8Array;
}

let last: { bytes: Uint8Array; rules: MatchRules } | null = null;

export function rulesOf(game: RulesSource): MatchRules {
  const bytes = game.config_bytes();
  if (last === null || !sameBytes(last.bytes, bytes)) {
    last = { bytes, rules: Config.decode(bytes).rules! };
  }
  return last.rules;
}

function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((x, i) => x === b[i]);
}

export function editRules(game: Game, patch: Partial<MatchRules>): void {
  game.apply_options(MatchRules.encode({ ...rulesOf(game), ...patch }).finish());
}
