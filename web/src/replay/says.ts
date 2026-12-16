import { TICKS_PER_SECOND } from '../clock.ts';
import { BotSayLog, type BotSay } from '../proto/tunneler.ts';

export const SAY_TICKS = 3 * TICKS_PER_SECOND;

export class SayTrack {
  private says: BotSay[];

  constructor(says: BotSay[]) {
    this.says = says;
  }

  static decode(bytes: Uint8Array): SayTrack {
    return new SayTrack(BotSayLog.decode(bytes).says);
  }

  /// The messages still on screen at `tick`, oldest first.
  at(tick: number): BotSay[] {
    return this.says.filter((say) => say.tick <= tick && tick < say.tick + SAY_TICKS);
  }
}
