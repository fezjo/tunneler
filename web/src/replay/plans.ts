import { BotPlanLog, type BotPlan } from '../proto/tunneler.ts';

interface Entry {
  tick: number;
  plan: BotPlan;
}

function blank(plan: BotPlan): boolean {
  return (
    plan.longRoute.length === 0 &&
    plan.shortRoute.length === 0 &&
    plan.targetX === undefined &&
    plan.points.length === 0 &&
    plan.text.length === 0
  );
}

export class PlanTrack {
  private bySlot = new Map<number, Entry[]>();

  constructor(log: BotPlanLog) {
    for (const turn of log.turns) {
      for (const plan of turn.bots) {
        const entries = this.bySlot.get(plan.slot) ?? [];
        entries.push({ tick: turn.tick, plan });
        this.bySlot.set(plan.slot, entries);
      }
    }
  }

  static decode(bytes: Uint8Array): PlanTrack {
    return new PlanTrack(BotPlanLog.decode(bytes));
  }

  at(tick: number): Map<number, BotPlan> {
    const shown = new Map<number, BotPlan>();
    for (const [slot, entries] of this.bySlot) {
      let low = 0;
      let high = entries.length;
      while (low < high) {
        const mid = (low + high) >> 1;
        if (entries[mid].tick <= tick) low = mid + 1;
        else high = mid;
      }
      const latest = entries[low - 1];
      if (latest && !blank(latest.plan)) shown.set(slot, latest.plan);
    }
    return shown;
  }
}
