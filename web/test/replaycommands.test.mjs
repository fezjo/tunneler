import test from 'node:test';
import assert from 'node:assert/strict';
import { replayCommands } from '../src/ui/replaycommands.ts';

function goto(value) {
  const seeks = [];
  const commands = replayCommands({ seekSeconds: (seconds) => seeks.push(seconds) });
  const result = commands.find((command) => command.id === 'replay:goto').prompt.submit(value);
  return { result, seeks };
}

test('go to time takes seconds or minutes and seconds', () => {
  assert.deepEqual(goto('90'), { result: true, seeks: [90] });
  assert.deepEqual(goto('1:30'), { result: true, seeks: [90] });
  assert.deepEqual(goto('0:07.5'), { result: true, seeks: [7.5] });
});

test('go to time refuses text and leaves the replay where it is', () => {
  for (const value of ['', 'soon', '1:', '-5', '1:2:3']) {
    const { result, seeks } = goto(value);
    assert.equal(typeof result, 'string', value);
    assert.deepEqual(seeks, []);
  }
});
