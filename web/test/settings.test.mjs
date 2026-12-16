import test from 'node:test';
import assert from 'node:assert/strict';
import { defaultSettings, loadSettings, parseSettings } from '../src/ui/settings.ts';

const defaults = defaultSettings();

test('one malformed entry does not discard the other settings', () => {
  const got = parseSettings({
    names: [null, 'ok'],
    bindings: [null, { up: 'KeyU' }],
    cheatKeys: [null, { code: 'KeyX', target: 't', value: 'v' }],
    options: { volume: 'x', worldW: null, muted: true, bogus: 1 },
  });
  assert.equal(typeof got.names[0], 'string');
  assert.equal(got.names[1], 'ok');
  assert.deepEqual(got.bindings[0], defaults.bindings[0]);
  assert.equal(got.bindings[1].up, 'KeyU');
  assert.equal(got.cheatKeys.length, 1);
  assert.equal(got.options.volume, defaults.options.volume);
  assert.equal(got.options.worldW, defaults.options.worldW);
  assert.equal(got.options.muted, true);
  assert.equal('bogus' in got.options, false);
});

test('non-array lists fall back to the defaults', () => {
  const got = parseSettings({ names: 'x', bindings: 5, cheatKeys: {}, options: 3 });
  assert.deepEqual({ ...got, names: 0 }, { ...defaults, names: 0 });
  assert.equal(got.names.length, defaults.names.length);
});

test('the old freeze-bots shortcut becomes pause once', () => {
  const store = new Map();
  globalThis.localStorage = {
    getItem: (key) => store.get(key) ?? null,
    setItem: (key, value) => store.set(key, value),
  };
  try {
    const startup = (target) =>
      store.set(
        'tunneler.settings',
        JSON.stringify({ cheatKeys: [{ code: 'KeyP', target, value: '' }] }),
      );
    startup('sim:freeze-bots');
    assert.equal(loadSettings().cheatKeys[0].target, 'match:pause');
    assert.equal(
      JSON.parse(store.get('tunneler.settings')).cheatKeys[0].target,
      'match:pause',
    );

    startup('sim:freeze-bots');
    assert.equal(loadSettings().cheatKeys[0].target, 'sim:freeze-bots');
  } finally {
    delete globalThis.localStorage;
  }
});

test('saved step shortcuts move to the step-ticks prompt', () => {
  const got = parseSettings({
    cheatKeys: [
      { code: 'KeyM', target: 'sim:step-100', value: '' },
      { code: 'Comma', target: 'sim:step-10', value: '' },
      { code: 'Period', target: 'sim:step-tick', value: '' },
    ],
  });
  assert.deepEqual(got.cheatKeys, [
    { code: 'KeyM', target: 'sim:step-ticks', value: '100' },
    { code: 'Comma', target: 'sim:step-ticks', value: '10' },
    { code: 'Period', target: 'sim:step-ticks', value: '1' },
  ]);
});

test('an old empty shortcut list gets the new defaults once', () => {
  const store = new Map();
  globalThis.localStorage = {
    getItem: (key) => store.get(key) ?? null,
    setItem: (key, value) => store.set(key, value),
  };
  try {
    store.set('tunneler.settings', JSON.stringify({ cheatKeys: [], options: {} }));
    const first = loadSettings();
    assert(first.cheatKeys.some((key) => key.code === 'KeyR'));
    assert(first.cheatKeys.some((key) => key.code === 'KeyP'));
    assert(first.cheatKeys.some((key) => key.code === 'BracketLeft'));

    first.cheatKeys = [];
    store.set('tunneler.settings', JSON.stringify(first));
    assert.deepEqual(loadSettings().cheatKeys, []);
  } finally {
    delete globalThis.localStorage;
  }
});
