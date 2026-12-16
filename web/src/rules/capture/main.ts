import { dpr } from '../../math';
import { Game, footprint, faithful_rules } from '../../wasm/pkg/tunneler_wasm.js';
import { BotDebug, Config, Driver, MatchRules } from '../../proto/tunneler';
import { DetailRenderer } from './detail';
import { glyphRows } from '../../render/art';
import { scenarios } from './scenarios';

declare global {
  interface Window {
    __rulesCapture?: {
      ready: true;
      names(): string[];
      meta(name: string): { frames: number; fps: number };
      run(name: string): Promise<string[]>;
    };
  }
}

const frame = document.getElementById('frame')!;
const footprints = Array.from({ length: 8 }, (_, dir) => footprint(dir));

function snapshot(renderer: DetailRenderer, ticksPerFrame: number, tilePx: number): string {
  const size = renderer.frameSize();
  const scale = dpr();
  const out = document.createElement('canvas');
  out.width = Math.round(size.w * scale);
  out.height = Math.round(size.h * scale);
  const ctx = out.getContext('2d')!;
  ctx.imageSmoothingEnabled = false;
  ctx.fillStyle = '#000';
  ctx.fillRect(0, 0, out.width, out.height);
  for (const canvas of Array.from(frame.querySelectorAll('canvas'))) {
    const left = Math.round((parseFloat(canvas.style.left) || 0) * scale);
    const top = Math.round((parseFloat(canvas.style.top) || 0) * scale);
    ctx.drawImage(canvas, left, top);
  }
  const speed = ticksPerFrame / 4;
  if (speed > 1) drawSpeedLabel(ctx, `${Math.round(speed)}x`, tilePx);
  return out.toDataURL('image/png');
}

function drawSpeedLabel(ctx: CanvasRenderingContext2D, text: string, inset: number): void {
  const scale = 5;
  const pad = 6;
  const width = text.length * 4 * scale;
  ctx.fillStyle = '#000';
  ctx.fillRect(inset, inset, width + pad * 2, 5 * scale + pad * 2);
  ctx.fillStyle = '#28f3f3';
  for (let i = 0; i < text.length; i++) {
    const rows =
      text[i] === 'x'
        ? ['#.#', '#.#', '.#.', '#.#', '#.#']
        : glyphRows(text[i]);
    if (!rows) continue;
    for (let r = 0; r < rows.length; r++) {
      for (let c = 0; c < rows[r].length; c++) {
        if (rows[r][c] === '#') {
          ctx.fillRect(
            inset + pad + (i * 4 + c) * scale,
            inset + pad + r * scale,
            scale,
            scale,
          );
        }
      }
    }
  }
}

async function run(name: string): Promise<string[]> {
  const scenario = scenarios[name];
  if (!scenario) throw new Error(`unknown scenario ${name}`);
  frame.replaceChildren();
  const tanks = scenario.tanks ?? 2;
  const teamOfTank =
    scenario.config?.teamOfTank ?? Array.from({ length: tanks }, (_, i) => i % 2);
  const rules = MatchRules.decode(faithful_rules(7));
  if (scenario.world) {
    rules.worldW = scenario.world.w;
    rules.worldH = scenario.world.h;
  }
  if (scenario.rules) Object.assign(rules, scenario.rules);
  const game = Game.from_config(
    Config.encode({
      rules,
      teams: scenario.config?.teams ?? 2,
      teamOfTank,
      colors: scenario.config?.colors ?? teamOfTank,
      drivers: scenario.config?.drivers ?? (scenario.ai ? [Driver.DRIVER_GOODBOY] : []),
    }).finish(),
  );
  const renderer = new DetailRenderer(frame, footprints, scenario.detail);
  scenario.setup(game);
  const start = scenario.keep ? Array.from(game.tank_data()) : null;
  const inputs = new Uint8Array(tanks);
  const frames: string[] = [];
  for (let i = 0; i < scenario.frames; i++) {
    const tick = game.tick();
    for (let tick = 0; tick < scenario.ticksPerFrame; tick++) {
      if (scenario.ai) {
        game.run_bots();
        game.step();
      } else {
        for (let slot = 0; slot < tanks; slot++) {
          inputs[slot] = scenario.inputTick?.(i, tick, slot) ?? scenario.input(i, slot);
        }
        game.step_inputs(inputs);
      }
    }
    if (scenario.ticksPerFrame > 0 && game.tick() === tick) {
      throw new Error(`${name}: the match ended at tick ${tick}`);
    }
    scenario.tick?.(game, i);
    if (scenario.showBotDebug) {
      const debug = BotDebug.decode(game.bot_debug());
      renderer.setBotPlans(new Map(debug.bots.map((plan) => [plan.slot, plan])));
    }
    renderer.draw(game);
    if (scenario.overview) renderer.drawOverviewOverlay(game);
    const image = snapshot(renderer, scenario.ticksPerFrame, scenario.detail.tilePx);
    frames.push(image);
    if (scenario.hold?.frame === i) {
      for (let n = 0; n < scenario.hold.count; n++) frames.push(image);
    }
  }
  if (start) {
    const end = Array.from(game.tank_data());
    if (start[0] !== end[0] || start[1] !== end[1] || start[2] !== end[2]) {
      throw new Error(
        `${name}: tank ended at ${end[0]},${end[1]} facing ${end[2]}, not ${start[0]},${start[1]} facing ${start[2]}`,
      );
    }
  }
  return frames;
}

window.__rulesCapture = {
  ready: true,
  names: () => Object.keys(scenarios),
  meta: (name) => {
    const scenario = scenarios[name];
    if (!scenario) throw new Error(`unknown scenario ${name}`);
    return {
      frames: scenario.frames + (scenario.hold?.count ?? 0),
      fps: scenario.fps,
    };
  },
  run,
};
