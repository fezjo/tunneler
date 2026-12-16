const MAX_GAIN = 0.2;

export class Soundboard {
  private ctx = new AudioContext();
  private osc = this.ctx.createOscillator();
  private gate = this.ctx.createGain();
  private mute = this.ctx.createGain();
  private nextTime = 0;
  private on = true;
  private volume = 1;

  constructor() {
    this.osc.type = 'square';
    this.gate.gain.value = 0;
    this.mute.gain.value = MAX_GAIN;
    this.osc.connect(this.gate).connect(this.mute).connect(this.ctx.destination);
    this.osc.start();
  }

  resume(): void {
    void this.ctx.resume();
  }

  enabled(): boolean {
    return this.on;
  }

  setEnabled(on: boolean): void {
    this.on = on;
    this.applyVolume();
  }

  setVolume(volume: number): void {
    this.volume = Math.max(0, Math.min(1, volume));
    this.applyVolume();
  }

  private applyVolume(): void {
    const now = this.ctx.currentTime;
    this.mute.gain.cancelScheduledValues(now);
    this.mute.gain.setValueAtTime(this.on ? this.volume * MAX_GAIN : 0, now);
  }

  /**
   * `[hz, gap_ms, ...]` per step: the speaker is set at each step and holds
   * until the next, so the third step of a frame holds for a full frame.
   */
  push(tones: Uint16Array): void {
    const now = this.ctx.currentTime;
    if (this.nextTime > now + 0.5) {
      this.silenceGate(now);
      this.nextTime = now;
    }
    let t = Math.max(now, this.nextTime);
    for (let i = 0; i + 1 < tones.length; i += 2) {
      const hz = tones[i];
      t += tones[i + 1] / 1000;
      this.gate.gain.cancelScheduledValues(t);
      if (hz > 0) {
        this.osc.frequency.setValueAtTime(hz, t);
        this.gate.gain.setValueAtTime(1, t);
      } else {
        this.gate.gain.setValueAtTime(0, t);
      }
    }
    this.nextTime = t;
  }

  stop(): void {
    const now = this.ctx.currentTime;
    this.silenceGate(now);
    this.nextTime = 0;
  }

  private silenceGate(now: number): void {
    this.gate.gain.cancelScheduledValues(now);
    this.gate.gain.setValueAtTime(0, now);
  }
}
