const MAX_LINES = 40;

/// A list of the match's special events: snapshots, resyncs, tick gaps, frame
/// gaps and connection changes.
export class EventLog {
  private root = document.createElement('pre');
  private lines: string[] = [];
  private readonly start = performance.now();

  constructor() {
    this.root.id = 'eventlog';
    this.root.hidden = true;
    this.root.style.cssText =
      'position:fixed;left:0;bottom:0;z-index:99999;margin:0;padding:4px 6px;' +
      'background:#000c;color:#ff0;font:11px monospace;line-height:1.2;' +
      'pointer-events:none;white-space:pre;max-height:50vh;overflow:hidden';
    document.body.append(this.root);
    try {
      new PerformanceObserver((list) => {
        for (const entry of list.getEntries()) {
          if (entry.duration > 50) this.add(`longtask ${entry.duration.toFixed(0)}ms`);
        }
      }).observe({ type: 'longtask' });
    } catch {
      // not supported
    }
  }

  get visible(): boolean {
    return !this.root.hidden;
  }

  setVisible(on: boolean): void {
    this.root.hidden = !on;
    this.render();
  }

  add(text: string): void {
    if (!this.visible) return;
    const at = ((performance.now() - this.start) / 1000).toFixed(2);
    this.lines.push(`${at}s ${text}`);
    if (this.lines.length > MAX_LINES) this.lines.splice(0, this.lines.length - MAX_LINES);
    this.render();
  }

  private render(): void {
    this.root.textContent = this.lines.join('\n');
  }
}
