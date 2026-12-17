import type { OnlineSession } from './onlinesession';
import { INTERP_DELAY_TICKS } from './interp';
import { shape, shapeEpoch } from './net/shape';
import type { LatencyLabel } from './render';
import { SIM } from './wire.ts';

const LATENCY_UNKNOWN = SIM.latencyUnknown;
const PONG_STALE_MS = 2000;

export class LatencyBoard {
  /// Every player's reported game latency, indexed by tank slot.
  latencies: number[] = [];
  latenciesInterp: number[] = [];
  latenciesJitter: number[] = [];
  latenciesLag: number[] = [];
  private latencyReported = 0;
  private shapeEpochSeen = shapeEpoch();

  constructor(private s: OnlineSession) {}

  reset(): void {
    this.latencies = [];
    this.latenciesInterp = [];
    this.latenciesJitter = [];
    this.latenciesLag = [];
    this.latencyReported = 0;
  }

  /// The global slots each player drives, in the room's slot order.
  playerSlots(): { id: number; slots: number[] }[] {
    const state = this.s.lobbyState;
    if (!state) return [];
    let slot = 0;
    return state.players.map((player) => {
      const slots = Array.from({ length: player.locals }, (_, k) => slot + k);
      slot += player.locals;
      return { id: player.id, slots };
    });
  }

  /// The latency label for every pane this room can measure.
  latencyLabels(): Map<number, LatencyLabel> | null {
    const { client, isHost, peerRoom } = this.s;
    if (!client.state.showLatency || !client.state.running || !isHost) return null;
    return peerRoom ? this.peerLabels() : this.reportedLabels();
  }

  /// Drop measurements taken under the previous net conditions.
  syncLatencyEpoch(): void {
    const epoch = shapeEpoch();
    if (epoch === this.shapeEpochSeen) return;
    this.shapeEpochSeen = epoch;
    this.s.net?.resetLatency();
  }

  /// The server's by-slot array, which only a server room's host draws.
  private reportedLabels(): Map<number, LatencyLabel> | null {
    if (this.latencies.length === 0) return null;
    const { net, client } = this.s;
    const own = net?.you ?? 0;
    const rtt = net?.gameLatency() ?? null;
    const localMs =
      rtt !== null && rtt.age !== null && rtt.age <= PONG_STALE_MS ? rtt.p50 : null;
    const localJitter =
      rtt?.p50 != null && rtt.p95 != null ? Math.max(0, Math.round(rtt.p95 - rtt.p50)) : 0;
    const localInterp = client.match.remoteInterp() ? INTERP_DELAY_TICKS : 0;
    const labels = new Map<number, LatencyLabel>();
    for (const player of this.playerSlots()) {
      const local = player.id === own;
      for (const slot of player.slots) {
        const ms = local ? localMs : this.latencies[slot];
        const lost = ms === undefined || ms === null || ms === LATENCY_UNKNOWN;
        const jitter = local ? localJitter : (this.latenciesJitter[slot] ?? 0);
        const interp = local ? localInterp : (this.latenciesInterp[slot] ?? 0);
        const lag = this.latenciesLag[slot] ?? 0;
        labels.set(slot, {
          text: lost ? `P${slot + 1} NO RESPONSE` : `P${slot + 1} ${Math.round(ms)}MS`,
          detail: lost ? undefined : `J${Math.round(jitter)} I${interp} L${lag}`,
          lost,
        });
      }
    }
    return labels.size > 0 ? labels : null;
  }

  /// Per-peer edge latency, for a star-peer host.
  private peerLabels(): Map<number, LatencyLabel> | null {
    const net = this.s.net;
    if (net === null) return null;
    const own = net.you;
    const measured = net.peerLatency();
    const labels = new Map<number, LatencyLabel>();
    for (const player of this.playerSlots()) {
      const local = player.id === own;
      const ms = local ? 0 : measured.get(player.id);
      if (ms === undefined) continue;
      for (const slot of player.slots) {
        labels.set(slot, {
          text: ms === null ? `P${slot + 1} NO RESPONSE` : `P${slot + 1} ${Math.round(ms)}MS`,
          lost: ms === null,
        });
      }
    }
    return labels.size > 0 ? labels : null;
  }

  /// Tell an ordering room this client's game-path latency, about once a
  /// second. A server room measures pongs; a peer joiner measures its edge.
  reportLatency(now: number): void {
    const { net, client } = this.s;
    if (!client.state.running) return;
    if (now - this.latencyReported < 1000) return;
    this.latencyReported = now;
    const rtt = net?.gameLatency() ?? null;
    const measured = net?.predictionRtt() ?? null;
    const shaped = shape.enabled ? shape.latency + shape.jitter + shape.spike : 0;
    const path =
      measured === null
        ? null
        : measured + (net?.shapedRtt === false ? shaped : 0);
    const fresh = rtt !== null && rtt.age !== null && rtt.age <= PONG_STALE_MS;
    const ms = rtt === null ? path : fresh ? rtt.p50 : null;
    const jitter =
      fresh && rtt.p50 != null && rtt.p95 != null
        ? Math.max(0, Math.round(rtt.p95 - rtt.p50))
        : 0;
    net?.reportLatency(
      ms == null ? LATENCY_UNKNOWN : Math.round(ms),
      client.match.remoteInterp() ? INTERP_DELAY_TICKS : 0,
      jitter,
    );
  }
}
