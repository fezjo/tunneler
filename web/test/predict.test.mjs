import test from 'node:test';
import assert from 'node:assert/strict';
import { InputTimeline, drawnGame } from '../src/predict.ts';

test('a stamped input starts on its tick and holds until the next one', () => {
  const inputs = new InputTimeline();
  inputs.add(12, [8]);
  inputs.add(15, [1]);
  assert.deepEqual(inputs.at(11), null);
  assert.deepEqual(inputs.at(12), [8]);
  assert.deepEqual(inputs.at(14), [8]);
  assert.deepEqual(inputs.at(15), [1]);
});

test('trimming past a stamp keeps the held input for later ticks', () => {
  const inputs = new InputTimeline();
  inputs.add(10, [0]);
  inputs.add(12, [8]);
  inputs.trim(13);
  assert.deepEqual(inputs.at(14), [8]);
});

test('a paused match or a round screen draws the confirmed sim', () => {
  const confirmed = { tick: 10 };
  const predicted = { tick: 12 };

  assert.equal(drawnGame(predicted, confirmed, false), predicted);
  assert.equal(drawnGame(predicted, confirmed, true), confirmed);
  assert.equal(drawnGame(null, confirmed, false), confirmed);
});
