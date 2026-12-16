const WINDOW_MS = 60_000;
const MAX_DELAY_MS = 8_000;

type Retry = 'never' | 'expired' | number;

export class Reconnect {
  private attempts = 0;
  private deadline = 0;
  connected = false;

  connect(): void {
    this.attempts = 0;
    this.deadline = 0;
    this.connected = true;
  }

  /// The delay before the next attempt, or why there is none.
  retry(now: number): Retry {
    if (this.deadline === 0 && !this.connected) return 'never';
    if (this.deadline === 0) this.deadline = now + WINDOW_MS;
    if (now >= this.deadline) return 'expired';
    this.connected = false;
    return Math.min(MAX_DELAY_MS, 1000 * 2 ** this.attempts++) * (0.8 + Math.random() * 0.4);
  }
}
