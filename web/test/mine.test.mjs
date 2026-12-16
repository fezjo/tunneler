import test from 'node:test';
import assert from 'node:assert/strict';
import { mineVisible, ownPane } from '../src/mines.ts';

test('a pane of another team is not an own pane', () => {
  assert.equal(ownPane(false, 1, new Set([0])), false);
});

test('a pane of a local team or a teammate is an own pane', () => {
  assert.equal(ownPane(false, 0, new Set([0])), true);
  assert.equal(ownPane(false, 1, new Set([0, 1])), true);
});

test("a spectator's enemy pane is an own pane", () => {
  assert.equal(ownPane(true, 1, new Set()), true);
});

test('an enemy pane does not show planting through the planter pane', () => {
  assert.equal(mineVisible(true, false), false);
});

test('an own pane shows the planting', () => {
  assert.equal(mineVisible(true, true), true);
});

test('secrecy off shows planting in every pane', () => {
  assert.equal(mineVisible(false, false), true);
});
