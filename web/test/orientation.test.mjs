import test from 'node:test';
import assert from 'node:assert/strict';
import {
  ORIENT,
  nextOrientation,
  shouldTurnPage,
  shownOrientation,
} from '../src/ui/orientation.ts';

test('auto follows the display shape, forced modes do not', () => {
  assert.equal(shownOrientation(ORIENT.auto, 800, 400), ORIENT.landscape);
  assert.equal(shownOrientation(ORIENT.auto, 400, 800), ORIENT.portrait);
  assert.equal(shownOrientation(ORIENT.portrait, 800, 400), ORIENT.portrait);
  assert.equal(shownOrientation(ORIENT.portrait, 400, 800), ORIENT.portrait);
  assert.equal(shownOrientation(ORIENT.landscape, 800, 400), ORIENT.landscape);
  assert.equal(shownOrientation(ORIENT.landscape, 400, 800), ORIENT.landscape);
});

test('a forced mode turns only when the display has the other shape', () => {
  assert.equal(shouldTurnPage(ORIENT.auto, 400, 800), false);
  assert.equal(shouldTurnPage(ORIENT.auto, 800, 400), false);
  assert.equal(shouldTurnPage(ORIENT.portrait, 400, 800), false);
  assert.equal(shouldTurnPage(ORIENT.portrait, 800, 400), true);
  assert.equal(shouldTurnPage(ORIENT.landscape, 400, 800), true);
  assert.equal(shouldTurnPage(ORIENT.landscape, 800, 400), false);
});

test('the orientation control wraps back to auto', () => {
  assert.equal(nextOrientation(ORIENT.landscape), ORIENT.auto);
});
