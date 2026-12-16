import test from 'node:test';
import assert from 'node:assert/strict';
import {
  BTN_DOWN,
  BTN_FIRE,
  BTN_LEFT,
  BTN_RIGHT,
  BTN_UP,
  CheatOp,
  TANK_STRIDE,
  TICKS_PER_SECOND,
} from './modules.mjs';
import { walk } from './client.mjs';
import { cheat, World } from './world.mjs';

const MATCH_MS = 20_000;
const SNAPSHOT_TICK = 360;
const LINKS = [{ oneWay: 0 }, { oneWay: 40, jitter: 10 }, { oneWay: 25, jitter: 5 }];
const PREDICT = { rules: { predictLocal: true } };

async function play(options, body = (world) => world.run(MATCH_MS)) {
  const world = new World(options);
  try {
    await world.startMatch(options.match);
    await body(world);
    return { world, violations: world.finish() };
  } finally {
    world.restoreDate();
  }
}

/// Only the heal of `client` after a loss: it resynced and adopted a snapshot,
/// and nothing else broke.
function healedOnly(world, violations, client) {
  const { resyncs, adoptions, name } = world.clients[client];
  assert.ok(resyncs > 0 && adoptions.length > 0, `${name} was not healed`);
  const heal = (v) => v.split(' ')[1] === `${name}:` && (v.startsWith('I2') || v.includes('tick gap'));
  assert.deepEqual(violations.filter((v) => !heal(v)), []);
}

/// The copy was checked against the room often enough for a clean run to mean something.
function compared(world, least) {
  assert.ok(world.monitor.compared >= least, `only ${world.monitor.compared} copy states were compared with the room`);
}

/// No violation of the named invariants, or of any when none are named.
function clean(violations, ...rules) {
  const named = violations.filter((v) => rules.length === 0 || rules.includes(v.split(' ')[0]));
  assert.deepEqual(named, []);
}

for (const carrier of ['server', 'star']) {
  test(`${carrier} baseline: every client follows the room tick for tick`, async () => {
    const { violations } = await play({ seed: 1, carrier, links: LINKS, match: PREDICT });
    clean(violations);
  });
}

test('the same seed plays the same match', async () => {
  const options = { seed: 2, carrier: 'server', links: LINKS, match: PREDICT };
  const digests = [];
  for (let run = 0; run < 2; run++) {
    const { world } = await play(options);
    digests.push(world.monitor.digest.copy().digest('hex'));
  }
  assert.equal(digests[0], digests[1]);
});

test('S3 a dropped Inputs message does not split a client from the room', async () => {
  const links = [{ oneWay: 0 }, { oneWay: 30, down: { drop: 0.02 } }, { oneWay: 20 }];
  const { world, violations } = await play({ seed: 3, carrier: 'server', links, match: PREDICT });
  healedOnly(world, violations, 1);
});

test('S4 a star edge that is cut and restored catches up with the host', async () => {
  const links = [{ oneWay: 0 }, { oneWay: 30 }, { oneWay: 20 }];
  const { world, violations } = await play({ seed: 4, carrier: 'star', links, match: PREDICT }, async (world) => {
    const edge = world.clients[2].net.port.link;
    world.after(5000, () => edge.cutBoth(true));
    world.after(5400, () => edge.cutBoth(false));
    await world.run(MATCH_MS);
  });
  healedOnly(world, violations, 2);
});

test('S5 the predicted copy agrees with the room about a remote mine', async () => {
  const links = [{ oneWay: 30 }, { oneWay: 0 }];
  const match = { rules: { predictLocal: true, mines: true }, god: false };
  const { world, violations } = await play({ seed: 5, carrier: 'server', links, match }, async (world) => {
    const [local, remote] = world.clients;
    local.script = () => 0;
    remote.script = () => 0;
    const home = Array.from(local.game.tank_data()).slice(TANK_STRIDE, TANK_STRIDE + 2);
    const mine = { x: home[0] + 150, y: home[1] };
    await world.scripted(() => {
      world.host.net.send(cheat(CheatOp.MAP_CLEAR_DIRT));
      world.host.net.send(cheat(CheatOp.TANK_UNLIMITED_MINES, { slot: 1, value: 1 }));
      world.host.net.send(cheat(CheatOp.TANK_TELEPORT, { slot: 1, ...mine }));
    });
    remote.script = () => BTN_FIRE;
    await world.run(100);
    remote.script = () => 0;
    await world.run(300);
    await world.scripted(() => {
      world.host.net.send(cheat(CheatOp.TANK_TELEPORT, { slot: 1, x: home[0], y: home[1] }));
      world.host.net.send(cheat(CheatOp.TANK_TELEPORT, { slot: 0, x: mine.x - 60, y: mine.y }));
    });
    local.script = () => BTN_RIGHT;
    await world.run(6000);
  });
  compared(world, 300);
  clean(violations, 'I5');
});

test('S6 a client that adopts a snapshot under lag keeps the room state', async () => {
  const options = { seed: 6, carrier: 'server', links: LINKS, match: PREDICT };
  const { violations } = await play(options, async (world) => {
    await world.run(5000);
    await world.scripted(() => world.clients[2].net.resync(), [world.clients[2]]);
    await world.run(10_000);
  });
  clean(violations);
});

test('S7 a client that adopts a snapshot with stains keeps the room state', async () => {
  const links = [{ oneWay: 0 }, { oneWay: 0 }, { oneWay: 0 }];
  const match = { rules: { predictLocal: false, stainMode: 1 } };
  const { violations } = await play({ seed: 7, carrier: 'server', links, match }, async (world) => {
    await world.run(8000);
    await world.scripted(() => world.clients[2].net.resync(), [world.clients[2]]);
    await world.run(10_000);
  });
  clean(violations, 'I1');
});

test('S8 a star host that was in the background does not run ahead of real time', async () => {
  const { violations } = await play({ seed: 8, carrier: 'star', links: LINKS, match: PREDICT }, async (world) => {
    world.after(3000, () => world.carrier.setBackground(true));
    world.after(13_000, () => world.carrier.setBackground(false));
    await world.run(MATCH_MS);
  });
  clean(violations, 'I6');
});

test('S9 a periodic snapshot of the old match is not adopted after a restart', async () => {
  const options = { seed: 9, carrier: 'server', links: LINKS, deferSnapshotMs: 1500, match: PREDICT };
  const { violations } = await play(options, async (world) => {
    while (world.carrier.tick < SNAPSHOT_TICK + 1) await world.run(5);
    world.host.net.send(cheat(CheatOp.MATCH_RESTART, { seed: 0 }));
    await world.run(6000);
  });
  clean(violations, 'I1', 'I2');
});

test('S10 a player joining mid-match does not drop the others queued inputs', async () => {
  const links = [{ oneWay: 0 }, { oneWay: 30 }, { oneWay: 20 }];
  const { violations } = await play({ seed: 10, carrier: 'server', links, match: PREDICT }, async (world) => {
    world.clients[1].script = (client) => ((Math.floor(client.now() / 20) % 2) * BTN_LEFT) | BTN_RIGHT;
    await world.run(5000);
    while (world.monitor.queued(world.clients[1]) === 0) await world.run(1);
    await world.join({ oneWay: 0 });
    await world.run(5000);
  });
  clean(violations, 'I4');
});

test('S11 on a constant link the tick clock holds its anchor and never corrects', async () => {
  const links = [{ oneWay: 0 }, { oneWay: 30 }, { oneWay: 20 }];
  const { violations } = await play({ seed: 11, carrier: 'server', links, match: PREDICT }, async (world) => {
    await world.run(2000);
    const settled = world.clients.map((client) => ({ ...client.sim.clock }));
    await world.run(MATCH_MS);
    world.clients.forEach((client, i) => {
      assert.equal(client.sim.clock.anchors, settled[i].anchors, `${client.name} re-anchored`);
      assert.equal(client.sim.clock.corrections, settled[i].corrections, `${client.name} corrected`);
    });
  });
  clean(violations);
});

const ROCK = 3;
const EMPTY = 0;
const CIRCLE = [BTN_RIGHT, BTN_DOWN, BTN_LEFT, BTN_UP];
const MATRIX = [
  { oneWay: 0.5 },
  { oneWay: 5, jitter: 5 },
  { oneWay: 20, jitter: 10 },
  { oneWay: 50, jitter: 20 },
  { oneWay: 100, jitter: 50 },
  { oneWay: 150, jitter: 50 },
];

/// A match of two clients in an open field: the first drives, the other stands.
async function drive(options, body) {
  const links = [options.link, { oneWay: 0 }];
  const settings = { seed: 12, carrier: 'server', links, match: PREDICT, ...options };
  return play(settings, async (world) => {
    world.clients[0].script = options.script;
    world.clients[1].script = () => 0;
    world.host.net.send(cheat(CheatOp.MAP_CLEAR_DIRT));
    await world.run(300);
    await body(world);
  });
}

const circling = (ms) => (client) => CIRCLE[Math.floor(client.now() / ms) % CIRCLE.length];

for (const link of MATRIX) {
  test(`S12 a tank turning among walls follows the room over a ${link.oneWay} ms link`, async () => {
    const { world, violations } = await drive({ link, script: circling(700) }, (world) => world.run(10_000));
    compared(world, 300);
    clean(violations);
  });
}

test('S13 a client hitch before a turn does not split the copy from the room', async () => {
  const link = { oneWay: 50, jitter: 10 };
  const { violations } = await drive({ link, script: circling(700) }, async (world) => {
    for (let at = 0; at < 8000; at += 700) {
      world.after(at + 650, () => (world.clients[0].background = true));
      world.after(at + 650 + 80, () => (world.clients[0].background = false));
    }
    await world.run(9000);
  });
  clean(violations, 'I1', 'I5', "I5'", 'I7');
});

test('S14 the copy turns at once, and a late turn does not flash the old facing back', async () => {
  const link = { oneWay: 50 };
  const turnAt = 1500;
  const faces = [];
  let turnTime = 0;
  const { world, violations } = await drive(
    { link, script: (client) => (client.now() < client.turnAt ? BTN_RIGHT : BTN_DOWN) },
    async (world) => {
      const local = world.clients[0];
      local.turnAt = world.clock.now + turnAt;
      turnTime = local.turnAt;
      const sample = world.monitor.predicted.bind(world.monitor);
      world.monitor.predicted = (client) => {
        if (client === local && local.sim.copy) {
          faces.push({ now: local.now(), dir: local.sim.copy.tank_data()[2] });
        }
        sample(client);
      };
      const { up } = local.net.port.link;
      world.after(turnAt - 10, () => (up.oneWay = 250));
      world.after(turnAt + 20, () => (up.oneWay = 50));
      await world.run(turnAt + 1500);
    },
  );
  compared(world, 100);
  const before = faces.findLast((face) => face.now < turnTime).dir;
  const turned = faces.find((face) => face.now >= turnTime && face.dir !== before);
  assert.ok(turned, 'the tank never turned');
  assert.ok(turned.now - turnTime <= (6 * 1000) / TICKS_PER_SECOND, `the copy turned ${turned.now - turnTime} ms late`);
  const flashed = faces.find((face) => face.now > turned.now && face.dir === before);
  assert.equal(flashed, undefined, `the old facing came back at ${flashed?.now}`);
  clean(violations, 'I1', 'I5', "I5'", 'I7');
});

test('S15 a rock painted ahead of the tank and removed later keeps the copy on the room', async () => {
  const link = { oneWay: 50 };
  const { world, violations } = await drive({ link, script: circling(1200) }, async (world) => {
    const send = (terrain, x, y) =>
      world.host.net.send(cheat(CheatOp.MAP_PAINT_RECT, { terrain, x, y, width: 1, height: 1 }));
    let rock;
    world.after(0, () => {
      const [x, y] = world.clients[0].game.tank_data();
      rock = { x: x + 10, y };
      send(ROCK, rock.x, rock.y);
    });
    world.after(3000, () => send(EMPTY, rock.x, rock.y));
    await world.run(6000);
  });
  compared(world, 200);
  clean(violations);
});

test('S16 the copy resumes at its lead after a pause and advances every frame', async () => {
  const link = { oneWay: 50 };
  const { violations } = await drive({ link, script: circling(700) }, async (world) => {
    const local = world.clients[0];
    const frames = [];
    const sample = world.monitor.predicted.bind(world.monitor);
    world.monitor.predicted = (client) => {
      if (client === local && local.sim.copy) {
        frames.push({ tick: local.sim.copy.tick(), confirmed: local.game.tick(), lead: local.sim.leadTicks() });
      }
      sample(client);
    };
    await world.run(1000);
    world.host.net.send({ pause: { paused: true, silent: false } });
    await world.run(1500);
    world.host.net.send({ pause: { paused: false, silent: false } });
    const resumed = frames.length;
    await world.run(1000);
    const after = frames.slice(resumed).filter((frame) => frame.tick > frame.confirmed);
    assert.ok(after.length > 30, 'the copy did not run after the pause');
    for (const frame of after) {
      assert.ok(frame.tick <= frame.confirmed + frame.lead + 1, `the copy ran ${frame.tick - frame.confirmed} ahead`);
    }
    for (let i = 1; i < after.length; i++) {
      assert.ok(after[i].tick > after[i - 1].tick, `the copy stood still at tick ${after[i].tick}`);
    }
  });
  clean(violations, 'I1', 'I5', "I5'", 'I7');
});

for (const link of MATRIX) {
  test(`S17 random input over a ${link.oneWay} ms link keeps the copy on the room`, async () => {
    const { world, violations } = await drive({ link, seed: 17, script: walk }, (world) => world.run(10_000));
    compared(world, 100);
    clean(violations);
  });
}
