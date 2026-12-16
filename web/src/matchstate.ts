import type { Game } from './wasm/pkg/tunneler_wasm.js';

export class MatchState {
  game: Game | null = null;
  gameConfig = '';
  running = false;
  userPaused = false;
  onlinePaused = false;
  botsFrozen = false;
  showLatency = false;
  acc = 0;
  snapshots = new Map<number, { tick: number; state: Uint8Array }>();

  /// Drop the running match but keep the pause, freeze and snapshot state.
  reset(): void {
    this.game = null;
    this.gameConfig = '';
    this.running = false;
    this.showLatency = false;
    this.acc = 0;
  }

  newMatch(): void {
    this.botsFrozen = false;
    this.snapshots.clear();
  }

  clear(): void {
    this.reset();
    this.newMatch();
    this.userPaused = false;
    this.onlinePaused = false;
  }
}
