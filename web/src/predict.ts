/// Local buttons by the simulation tick they apply to.
export class InputTimeline {
  private entries: { tick: number; buttons: number[] }[] = [];

  add(tick: number, buttons: number[]): void {
    const copy = buttons.slice();
    const at = this.entries.findIndex((entry) => entry.tick >= tick);
    if (at >= 0 && this.entries[at].tick === tick) this.entries[at].buttons = copy;
    else this.entries.splice(at < 0 ? this.entries.length : at, 0, { tick, buttons: copy });
  }

  /// The buttons last stamped for `tick`, or null before the first stamp.
  at(tick: number): number[] | null {
    let found: number[] | null = null;
    for (const entry of this.entries) {
      if (entry.tick > tick) break;
      found = entry.buttons;
    }
    return found;
  }

  clear(): void {
    this.entries = [];
  }

  /// Forget entries before `tick`; the confirmed state already has them. The
  /// last entry at or before it stays as the buttons still held after it.
  trim(tick: number): void {
    let baseline = -1;
    for (let i = 0; i < this.entries.length && this.entries[i].tick <= tick; i++) {
      baseline = i;
    }
    if (baseline > 0) this.entries.splice(0, baseline);
  }
}

/// The sim to draw: the predicted copy while one is live, unless the match is
/// held on a pause or a round screen.
export function drawnGame<G>(predicted: G | null, confirmed: G, held: boolean): G {
  return held || predicted === null ? confirmed : predicted;
}
