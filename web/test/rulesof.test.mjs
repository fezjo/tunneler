import test from 'node:test';
import assert from 'node:assert/strict';
import { Config, MatchRules } from '../src/proto/tunneler.ts';
import { rulesOf } from '../src/rules.ts';

const base = Config.decode(new Uint8Array());
const withMines = (mines) =>
  Config.encode({ ...base, rules: { ...MatchRules.decode(new Uint8Array()), mines } }).finish();

test('rulesOf follows the config after it changes', () => {
  let config = withMines(false);
  const game = { config_bytes: () => config };
  assert.equal(rulesOf(game).mines, false);
  config = withMines(true);
  assert.equal(rulesOf(game).mines, true);
});
