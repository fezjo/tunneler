import type { Client } from './client';
import { BotDebug, type BotPlan } from './proto/tunneler';

export class BotPlans {
  enabled = false;
  private polledTick = -1;
  private shown = new Map<number, BotPlan>();
  private pending = new Map<number, BotPlan[]>();

  constructor(private c: Client) {}

  set(on: boolean): void {
    this.polledTick = -1;
    this.apply(on, [], this.c.state.game?.tick() ?? 0);
    this.poll();
  }

  /// A local match asks its own game for the plans.
  poll(): void {
    const game = this.c.state.game;
    if (!this.enabled || this.c.session || game === null) return;
    const tick = game.tick();
    if (tick === this.polledTick) return;
    this.polledTick = tick;
    const debug = BotDebug.decode(game.bot_debug());
    this.apply(debug.enabled, debug.bots, debug.tick);
  }

  clear(): void {
    this.polledTick = -1;
    this.pending.clear();
    this.show([]);
  }

  apply(enabled: boolean, bots: BotPlan[], tick: number): void {
    this.enabled = enabled;
    if (!enabled) {
      this.pending.clear();
      this.show([]);
      return;
    }
    const current = this.c.state.game?.tick() ?? 0;
    if (tick > current) {
      this.pending.set(tick, bots);
      return;
    }
    for (const at of [...this.pending.keys()]) {
      if (at <= current) this.pending.delete(at);
    }
    this.show(bots);
  }

  flush(tick: number): void {
    let bestTick = -1;
    let best: BotPlan[] | null = null;
    for (const [at, bots] of this.pending) {
      if (at <= tick && at >= bestTick) {
        bestTick = at;
        best = bots;
      }
    }
    for (const at of [...this.pending.keys()]) {
      if (at <= tick) this.pending.delete(at);
    }
    if (best !== null) this.show(best);
  }

  private show(bots: BotPlan[]): void {
    this.shown.clear();
    for (const plan of bots) this.shown.set(plan.slot, plan);
    this.c.renderer.setBotPlans(this.enabled ? this.shown : null);
  }
}
