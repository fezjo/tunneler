import test from 'node:test';
import assert from 'node:assert/strict';
import { RollingLatency, selectedPair } from '../src/net/rtc.ts';

const report = (reports) => new Map(reports.map((r) => [r.id, r]));
const pair = (id, extra = {}) => ({
  id,
  type: 'candidate-pair',
  state: 'succeeded',
  nominated: true,
  ...extra,
});
const transport = (id) => ({ id: 'transport', type: 'transport', selectedCandidatePairId: id });

test('the transport-selected pair wins over the first and last nominated pair', () => {
  const first = pair('first');
  const middle = pair('middle');
  const last = pair('last');
  assert.equal(selectedPair(report([first, transport('middle'), middle, last])), middle);
});

test('without a selected transport, the pair that carried bytes is used', () => {
  const idle = pair('idle');
  const used = pair('used', { bytesSent: 120, bytesReceived: 140 });
  assert.equal(selectedPair(report([idle, used])), used);
});

test('the rolling window drops samples older than a minute', () => {
  const latency = new RollingLatency(60_000);
  latency.add(10, 0);
  latency.add(20, 30_000);
  latency.add(30, 60_001);
  assert.deepEqual(latency.summary(60_001), {
    p50: 30,
    p95: 30,
    p99: 30,
    last: 30,
    age: 0,
    samples: 2,
  });
});

test('a sample exactly one window old is kept, then expires', () => {
  const latency = new RollingLatency(1_000);
  latency.add(10, 0);
  assert.deepEqual(latency.summary(1_000), {
    p50: 10,
    p95: 10,
    p99: 10,
    last: 10,
    age: 1_000,
    samples: 1,
  });
  assert.equal(latency.summary(1_001), null);
});

test('the newest sample and its age survive trimming by a later summary', () => {
  const latency = new RollingLatency(1_000);
  latency.add(10, 0);
  latency.add(20, 900);
  assert.deepEqual(latency.summary(1_500), {
    p50: 20,
    p95: 20,
    p99: 20,
    last: 20,
    age: 600,
    samples: 1,
  });
});

test('the rolling window reports p50, p95 and p99 over every sample', () => {
  const latency = new RollingLatency();
  for (let value = 1; value <= 100; value++) latency.add(value, value * 10);
  assert.deepEqual(latency.summary(1_000), {
    p50: 51,
    p95: 96,
    p99: 100,
    last: 100,
    age: 0,
    samples: 100,
  });
});
