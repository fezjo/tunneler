import test from 'node:test';
import assert from 'node:assert/strict';
import { checkForUpdate, isNewer } from '../src/update.ts';

test('versions compare numerically, not as text', () => {
  assert.ok(isNewer('1.10.0', '1.9.0'));
  assert.ok(!isNewer('1.0.0', '1.0.0'));
  assert.ok(!isNewer('1.0.0', '1.0.1'));
  assert.ok(isNewer('1.0.1', '1.0'));
  assert.ok(isNewer('1.0.1', '1.0.0-rc1'));
});

test('a build without an update URL checks nothing', async () => {
  await assert.doesNotReject(checkForUpdate());
});
