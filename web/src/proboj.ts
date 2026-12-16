import type { Client } from './client';
import { cheatMessage } from './ui/cheats';
import { saveSettings } from './ui/settings';
import { CheatOp } from './proto/tunneler';

export class Proboj {
  constructor(private c: Client) {}

  applyDefaults(): void {
    const c = this.c;
    const options = c.settings.options;
    const on = options.probojUi;
    c.showTick = on && options.probojShowTicks;
    c.overviewPane = on && options.probojMapPane;
    c.renderer.setOverviewPane(c.overviewPane);
    c.renderer.setLargeBotPanes(on);
    c.setZoomedOut(on && options.probojZoomOut);
    const botPlans = on && options.probojBotPlans;
    c.botPlans.set(botPlans);
    this.shareBotPlans(botPlans);
  }

  setBotPlans(on: boolean): void {
    this.c.settings.options.probojBotPlans = on;
    saveSettings(this.c.settings);
    this.c.botPlans.set(on);
    this.shareBotPlans(on);
  }

  setShowTicks(on: boolean): void {
    this.c.settings.options.probojShowTicks = on;
    saveSettings(this.c.settings);
    this.c.showTick = on;
  }

  setMapPane(on: boolean): void {
    this.c.settings.options.probojMapPane = on;
    saveSettings(this.c.settings);
    this.c.overviewPane = on;
    this.c.renderer.setOverviewPane(on);
  }

  setZoomOut(on: boolean): void {
    this.c.settings.options.probojZoomOut = on;
    saveSettings(this.c.settings);
    this.c.setZoomedOut(on);
  }

  private shareBotPlans(on: boolean): void {
    if (this.c.session?.isHost) {
      this.c.net?.sendCheat(cheatMessage(CheatOp.SIM_BOT_DEBUG, { value: +on }));
    }
  }
}
