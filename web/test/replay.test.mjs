import test from 'node:test';
import assert from 'node:assert/strict';
import { chooseHighlight, ReplayRecorder } from '../src/replay/replay.ts';
import { TICKS_PER_SECOND } from '../src/clock.ts';

const TICK = TICKS_PER_SECOND;
const MIN = 5 * TICK;
const MAX = 15 * TICK;

function log(kills, lastTick = 3000, keyTick = 0) {
  return {
    keyTick,
    keyState: new Uint8Array(),
    keyframes: [],
    config: new Uint8Array(),
    round: 0,
    tanks: 2,
    inputs: [],
    kills,
    lastTick,
    decided: true,
    teams: [0, 1],
    prevShots: [],
    prevTanks: new Int32Array(),
    eventCursor: 0,
    sawRoundStart: true,
    pairs: new Map(),
    shieldMax: 114000,
    energyMax: 114000,
  };
}

function kill(tick, killer, brave = 0, fightTick = tick, extra = {}) {
  return {
    tick,
    killer,
    victim: 1 - killer,
    fightTick,
    brave,
    lastAlive: false,
    lastStanding: false,
    mine: false,
    alive: true,
    shield: 100000,
    range: 20,
    ...extra,
  };
}

function labels(clip) {
  return clip.badges.map((badge) => badge.label);
}

test('no kills means no replay', () => {
  assert.equal(chooseHighlight(log([])), null);
  assert.equal(chooseHighlight(null), null);
});

test('a low-shield turnaround beats a later clean kill', () => {
  const clip = chooseHighlight(
    log([
      kill(700, 1, 0.9, 500),
      kill(1500, 0, 0),
    ]),
  );
  assert.equal(clip.focus, 1);
  assert.ok(labels(clip).includes('TURNAROUND'));
  assert.ok(clip.startTick <= 500, 'clip starts at the fight');
  assert.ok(clip.endTick >= 700, 'clip includes the kill');
  assert.ok(clip.endTick - clip.startTick >= MIN);
  assert.ok(clip.endTick - clip.startTick <= MAX);
});

test('quick kills by one tank become one streak', () => {
  const clip = chooseHighlight(
    log([kill(100, 0), kill(388, 0), kill(676, 0), kill(964, 0)]),
  );
  assert.ok(labels(clip).includes('QUAD KILL'));
  assert.ok(clip.startTick <= 100);
  assert.ok(clip.endTick >= 964);
  assert.equal(clip.endTick - clip.startTick, MAX);
});

test('a chain longer than fifteen seconds only counts kills inside the clip', () => {
  const clip = chooseHighlight(
    log([kill(100, 0), kill(350, 0), kill(600, 0), kill(850, 0), kill(1100, 0)]),
  );
  assert.ok(labels(clip).includes('QUAD KILL'));
  assert.ok(clip.startTick > 100);
  assert.ok(clip.endTick - clip.startTick <= MAX);
});

test('a gap longer than five seconds starts a new streak', () => {
  const clip = chooseHighlight(log([kill(100, 0), kill(600, 0)]));
  assert.ok(labels(clip).includes('DECISIVE SHOT'));
});

test('the window reaches back to the start of the fight', () => {
  const clip = chooseHighlight(log([kill(1000, 0, 0, 300)]));
  assert.ok(clip.startTick <= 300);
  assert.ok(clip.startTick >= 228);
  assert.ok(clip.endTick >= 1000);
});

test('a short clip is padded to five seconds', () => {
  const clip = chooseHighlight(log([kill(100, 0)], 3000));
  assert.equal(clip.endTick - clip.startTick, MIN);
});

test('the clip never starts before the keyframe', () => {
  const clip = chooseHighlight(log([kill(700, 0, 0, 600)], 3000, 500));
  assert.ok(clip.startTick >= 500);
});

test('a last-tank kill is named', () => {
  const clip = chooseHighlight(log([kill(700, 0, 0, 600, { lastStanding: true })]));
  assert.ok(labels(clip).includes('LAST TANK STANDING'));
});

function fakeGame(pending = false) {
  return {
    tickValue: 0,
    endValue: 0,
    round: 0,
    over: 0,
    pending,
    roundKills: 0,
    events: [],
    tanks: [100, 100, 2, 0, 1, 1000, 1000, 200, 100, 6, 1, 1, 1000, 1000],
    tick() {
      return this.tickValue;
    },
    round_end() {
      return this.endValue;
    },
    match_state() {
      return [this.round, this.over];
    },
    inputs() {
      return [this.tickValue & 255, (this.tickValue >> 8) & 255];
    },
    stats() {
      return new Array(40).fill(0);
    },
    tank_data() {
      return Int32Array.from(this.tanks);
    },
    kill_events() {
      return this.events;
    },
    save_state() {
      return new Uint8Array([this.tickValue]);
    },
    config_bytes() {
      return new Uint8Array();
    },
    bot_mask() {
      return 0;
    },
    shield_max() {
      return 114000;
    },
    energy_max() {
      return 114000;
    },
    respawn_pending() {
      return this.pending;
    },
    kills_this_round() {
      return this.roundKills;
    },
  };
}

test('a snapshot during the wind-down does not poison the next round', () => {
  const game = fakeGame();
  const rec = new ReplayRecorder();
  rec.reset(game);

  game.tickValue = 10;
  game.tanks[11] = 0;
  game.endValue = 5;
  game.events.push(10, 0, 1, 0);
  rec.observe(game);

  game.round = 1;
  game.endValue = 5;
  rec.reset(game);
  rec.observe(game);

  game.endValue = 0;
  game.tickValue = 20;
  game.events = [];
  game.tanks[11] = 1;
  rec.observe(game);

  game.tickValue = 30;
  game.tanks[11] = 0;
  game.endValue = 5;
  game.events.push(30, 0, 1, 0);
  rec.observe(game);

  assert.ok(labels(rec.best()).includes('LAST TANK STANDING'));
});

test('the round page shows the round that just ended, not the previous one', () => {
  const game = fakeGame();
  const rec = new ReplayRecorder();
  rec.reset(game);

  game.tickValue = 10;
  game.tanks[11] = 0;
  game.endValue = 5;
  game.events.push(10, 0, 1, 0);
  rec.observe(game);

  game.round = 1;
  game.endValue = 0;
  game.tickValue = 20;
  game.events = [];
  game.tanks[4] = 1;
  game.tanks[11] = 1;
  rec.observe(game);

  game.tickValue = 30;
  game.tanks[4] = 0;
  game.endValue = 5;
  game.events.push(30, 1, 0, 0);
  rec.observe(game);

  assert.equal(rec.best()?.focus, 1);
});

test('a resync mid-round keeps the round kills before it', () => {
  const game = fakeGame();
  const rec = new ReplayRecorder();
  rec.reset(game);

  game.tickValue = 40;
  game.tanks[11] = 0;
  game.events.push(10, 0, 1, 0, 20, 0, 1, 0);
  rec.observe(game);
  rec.jump(game);

  game.tickValue = 50;
  game.events.push(30, 0, 1, 0);
  rec.observe(game);

  assert.deepEqual(
    rec.current.kills.map((k) => [k.tick, k.killer, k.victim]),
    [
      [10, 0, 1],
      [20, 0, 1],
      [30, 0, 1],
    ],
  );
});

test('a routine snapshot does not turn a streak into a single kill', () => {
  const game = fakeGame();
  const rec = new ReplayRecorder();
  rec.reset(game);

  for (const tick of [100, 200]) {
    game.tickValue = tick;
    game.events.push(tick, 0, 1, 0);
    rec.observe(game);
  }

  game.tickValue = 250;
  rec.jump(game);

  game.tickValue = 300;
  game.events.push(300, 0, 1, 0);
  rec.observe(game);

  game.tickValue = 400;
  game.endValue = 5;
  rec.observe(game);

  const clip = rec.best();
  assert.ok(labels(clip).includes('TRIPLE KILL'));
  assert.equal(clip.resyncs.length, 1);
  assert.equal(clip.resyncs[0].tick, 250);
});

test('a snapshot gap stays indexed by tick', () => {
  const game = fakeGame();
  const rec = new ReplayRecorder();
  rec.reset(game);

  for (let tick = 1; tick <= 260; tick++) {
    game.tickValue = tick;
    if (tick === 100 || tick === 200) game.events.push(tick, 0, 1, 0);
    rec.observe(game);
  }

  game.tickValue = 265;
  rec.jump(game);

  for (let tick = 266; tick <= 400; tick++) {
    game.tickValue = tick;
    if (tick === 300) game.events.push(tick, 0, 1, 0);
    if (tick === 400) game.endValue = 5;
    rec.observe(game);
  }

  const clip = rec.best();
  assert.ok(labels(clip).includes('TRIPLE KILL'));
  assert.equal(clip.keyframeTick, 0);
  assert.deepEqual(
    clip.resyncs.map((key) => key.tick),
    [265],
  );
  assert.equal(clip.inputs.length, 400 * 2);
  for (let tick = 1; tick <= 400; tick++) {
    const want = tick > 260 && tick < 266 ? 0 : tick & 255;
    const at = (tick - clip.keyframeTick - 1) * 2;
    assert.equal(clip.inputs[at], want, `tick ${tick}`);
  }
});

test('a wind-down snapshot stays indexed by tick', () => {
  const game = fakeGame();
  const rec = new ReplayRecorder();
  rec.reset(game);

  for (let tick = 1; tick <= 100; tick++) {
    game.tickValue = tick;
    if (tick === 100) game.events.push(tick, 0, 1, 0);
    rec.observe(game);
  }

  game.endValue = 5;
  game.tickValue = 110;
  rec.jump(game);

  assert.equal(rec.current.lastTick, 110);
  assert.equal(rec.current.inputs.length, 110 * 2);
});

test('a clip starts from the keyframe before it', () => {
  const game = fakeGame();
  const rec = new ReplayRecorder();
  rec.reset(game);

  for (let tick = 1; tick <= 1300; tick++) {
    game.tickValue = tick;
    if (tick === 1000 || tick === 1100 || tick === 1200) game.events.push(tick, 0, 1, 0);
    rec.observe(game);
  }

  const clip = rec.best();
  assert.ok(labels(clip).includes('TRIPLE KILL'));
  assert.equal(clip.keyframeTick, 720);
  assert.equal(clip.inputs.length, (1300 - 720) * 2);
  assert.equal(clip.inputs[(721 - clip.keyframeTick - 1) * 2], 721 & 255);
});

test('a kill with respawns left is not last tank standing', () => {
  const game = fakeGame();
  const rec = new ReplayRecorder();
  rec.reset(game);

  game.tickValue = 40;
  game.tanks[11] = 0;
  game.events.push(40, 0, 1, 0);
  rec.observe(game);

  assert.ok(labels(rec.best()).includes('DECISIVE SHOT'));
  assert.ok(labels(rec.best()).includes('FIRST BLOOD'));
  assert.ok(!labels(rec.best()).includes('LAST TANK STANDING'));
});

test('each round reaches the history exactly once', () => {
  const game = fakeGame();
  const rec = new ReplayRecorder();
  const seen = [];
  rec.onRound = (log) => seen.push(log);
  rec.reset(game);

  game.tickValue = 10;
  game.tanks[11] = 0;
  game.endValue = 5;
  rec.observe(game);

  game.round = 1;
  game.endValue = 0;
  game.tickValue = 20;
  game.tanks[11] = 1;
  rec.observe(game);
  rec.flush();
  rec.flush();

  assert.deepEqual(
    seen.map((log) => log.round),
    [0, 1],
  );
});

test('a mine kill replays the blast, not the planter', () => {
  const clip = chooseHighlight(log([kill(700, 0, 0, 600, { mine: true })]));
  assert.equal(clip.focus, 1);
  assert.ok(labels(clip).includes('MINE KILL'));
});

test('a kill at low shield is marked', () => {
  const clip = chooseHighlight(log([kill(700, 0, 0, 600, { shield: 1000 })]));
  assert.ok(labels(clip).includes('LOW HEALTH'));
});

test('a dead killer is not low health', () => {
  const clip = chooseHighlight(
    log([kill(700, 0, 0, 600, { alive: false, shield: 1000 })]),
  );
  assert.ok(!labels(clip).includes('LOW HEALTH'));
});

test('a mine kill is not low health', () => {
  const clip = chooseHighlight(log([kill(700, 0, 0, 600, { mine: true, shield: 1000 })]));
  assert.ok(!labels(clip).includes('LOW HEALTH'));
});

test('a close shot is a point blank', () => {
  const clip = chooseHighlight(log([kill(700, 0, 0, 600, { range: 5 })]));
  assert.ok(labels(clip).includes('POINT BLANK'));
});

test('a distant shot is a long shot', () => {
  const clip = chooseHighlight(log([kill(700, 0, 0, 600, { range: 100 })]));
  assert.ok(labels(clip).includes('LONG SHOT'));
});

test('a single mine kill does not beat a double', () => {
  const clip = chooseHighlight(
    log([
      kill(100, 0),
      kill(200, 0),
      kill(3000, 1, 0, 3000, { mine: true, shield: 1000 }),
    ]),
  );
  assert.equal(clip.focus, 0);
  assert.ok(labels(clip).includes('DOUBLE KILL'));
});

test('a posthumous mine kill is not low health', () => {
  const game = fakeGame();
  game.tanks[4] = 0;
  game.tanks[6] = -50;
  game.tanks[11] = 0;
  const rec = new ReplayRecorder();
  rec.reset(game);

  game.tickValue = 40;
  game.events.push(40, 0, 1, 1);
  rec.observe(game);

  assert.ok(labels(rec.best()).includes('MINE KILL'));
  assert.ok(!labels(rec.best()).includes('LOW HEALTH'));
});

test('a free-for-all kill is not a clutch', () => {
  const game = fakeGame();
  game.tanks = [
    100, 100, 2, 0, 1, 1000, 1000,
    200, 100, 2, 1, 0, 1000, 1000,
    300, 100, 2, 2, 1, 1000, 1000,
    400, 100, 2, 3, 1, 1000, 1000,
  ];
  const rec = new ReplayRecorder();
  rec.reset(game);

  game.tickValue = 40;
  game.events.push(40, 0, 1, 0);
  rec.observe(game);

  assert.ok(!labels(rec.best()).includes('CLUTCH'));
});

test('a kill of an earlier killer is revenge', () => {
  const clip = chooseHighlight(log([kill(100, 1), kill(700, 0)]));
  assert.equal(clip.focus, 0);
  assert.ok(labels(clip).includes('REVENGE'));
});

test('a last tank against living foes is a clutch', () => {
  const clip = chooseHighlight(log([kill(700, 0, 0, 600, { lastAlive: true })]));
  assert.ok(labels(clip).includes('CLUTCH'));
  assert.ok(!labels(clip).includes('LAST TANK STANDING'));
});

function clutchGame(pending) {
  const game = fakeGame(pending);
  game.tanks = [
    100, 100, 2, 0, 1, 1000, 1000,
    200, 100, 2, 0, 0, 1000, 1000,
    300, 100, 2, 1, 0, 1000, 1000,
    400, 100, 2, 1, 1, 1000, 1000,
  ];
  return game;
}

test('a respawning teammate keeps the killer from being a clutch', () => {
  const game = clutchGame(true);
  const rec = new ReplayRecorder();
  rec.reset(game);

  game.tickValue = 40;
  game.events.push(40, 0, 2, 0);
  rec.observe(game);

  assert.ok(!labels(rec.best()).includes('CLUTCH'));
});

test('a last tank after the respawn pool is spent is a clutch', () => {
  const game = clutchGame(false);
  const rec = new ReplayRecorder();
  rec.reset(game);

  game.tickValue = 40;
  game.events.push(40, 0, 2, 0);
  rec.observe(game);

  assert.ok(labels(rec.best()).includes('CLUTCH'));
});
