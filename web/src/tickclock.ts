export const MAX_LEAD_TICKS = 60;
const REANCHOR_SLACK_TICKS = 8;
const CORRECTION_SLACK_TICKS = 2;
const CORRECTION_SPACING_TICKS = 8;
const DRAIN_RATE = 0.75;

/// The tick the predicted copy shows: the confirmed tick plus the lead, moved
/// with real time. A copy that is behind gains a tick at a time, a copy far
/// behind restarts the clock, and a copy that is ahead runs slower until the
/// error is gone. The shown tick never goes back.
export class TickClock {
  tick = 0;
  anchored = false;
  anchors = 0;
  corrections = 0;

  private target = 0;
  private at = 0;
  private corrected = 0;

  unanchor(): void {
    this.anchored = false;
  }

  /// The tick to show at `now`, given the confirmed tick and when it arrived.
  advance(now: number, confirmed: number, arrived: number, lead: number, stepMs: number): number {
    const want = confirmed + (now - arrived) / stepMs + lead;
    if (!this.anchored || want - this.target > lead + REANCHOR_SLACK_TICKS) {
      this.target = want;
      this.corrected = want;
      this.anchored = true;
      this.anchors += 1;
    } else {
      const behind = this.target - want > CORRECTION_SLACK_TICKS;
      this.target += ((behind ? DRAIN_RATE : 1) * (now - this.at)) / stepMs;
      this.correct(want);
    }
    this.at = now;
    const ahead = Math.max(this.tick, Math.floor(this.target));
    this.tick = Math.max(confirmed, Math.min(confirmed + MAX_LEAD_TICKS, ahead));
    return this.tick;
  }

  private correct(want: number): void {
    if (want - this.target <= CORRECTION_SLACK_TICKS) return;
    if (this.target - this.corrected < CORRECTION_SPACING_TICKS) return;
    this.target += 1;
    this.corrected = this.target;
    this.corrections += 1;
  }
}
