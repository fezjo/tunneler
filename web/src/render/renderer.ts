import { crackCellRect } from '../cracks';
import { bitmapScale, bitmapSize, DOS_H, DOS_W, FACE, layout, type Layout, OVERVIEW_H, OVERVIEW_W, PANE_GAP, replayLayout, viewPlacement, VIEW_H, VIEW_METER, VIEW_W, type Viewport } from '../layout';
import { liquidColor } from '../liquid';
import { clamp, dpr } from '../math';
import { viewCamera } from '../camera';
import { mineVisible, ownPane } from '../mines';
import { BLACK, BLUE, BULLET, PALETTE16, PANEL, MINE, MINE_PIN, RGB, ROCK_HL, TRAIL, WHITE, YELLOW } from '../palette';
import { BTN_FIRE, TERRAIN, TANK_ALIVE, TANK_DIR, TANK_ENERGY, TANK_STRIDE, TANK_TEAM, TANK_X, TANK_Y } from '../wire';
import { teamSlot } from '../tanks';
import { DIR_DX, DIR_DY, visionMask } from '../vision';
import type { TankPose } from '../interp';

const LATENCY_CELL = 2;
const BOT_TARGET_ALPHA = 0.85;
const ZOOM_OUTLINE_ALPHA = 0.3;
const TARGET_CROSS = [[0, 0], [-1, 0], [1, 0], [-2, 0], [2, 0], [0, -1], [0, 1], [0, -2], [0, 2]];

import { GameView, PANEL_X, PANEL_Y, PANEL_W, PANEL_H, BAR_X, BAR_W, BAR_H, BAR_RECESS_X, BAR_RECESS_W, BAR_RECESS_UP, BAR_RECESS_H, GLYPH_X, INPUT_STEP, INPUT_GLYPHS, INPUT_METER, INPUT_WIDTH, METERS, MINE_SIZE, GRID_STEP, GRID_DETAIL, GRID_COLOR, GRID_ALPHA, GLYPH_H, eachGlyph, textWidth, rainbowTrack, DOTS, CHECKS, VEIL_ALPHA, VEIL_PACKED, DEAD_STATIC_ALPHA, NOISE_LUT, cracksFor, pack, fillBlock, blendPacked, fillTiled, teamColors, STAIN_OFF, NO_STAIN, stainOwners, stained, terrainTable, tankColor, customTankColor, meterFraction, footprintBounds } from './art';
import { overviewImage } from './overview';
import { drawBotLabel, drawLatencyLabel, type LatencyLabel } from './labels';
import { BUBBLE_CHARS, BUBBLE_LINES, bubbleLines } from './bubble';
import type { BotPlan } from '../proto/tunneler';
import { rulesOf } from '../rules';

interface Source {
  view: GameView;
  tanks: Int32Array;
  bullets: Int32Array;
  particles: Int32Array;
  mines: Int32Array;
  pickups: Int32Array;
  staticFlags: Uint8Array;
  homebase: Uint8Array;
  rainbow: Uint8Array;
  tick: number;
  inputs: Uint8Array | null;
}

/// What the panes of one draw share.
interface Frame {
  now: number;
  layout: Layout;
  source: Source;
  confirmed: Source | null;
  worldW: number;
  worldH: number;
  local: Set<number>;
  localTeams: Set<number>;
  spectating: boolean;
  replay: boolean;
  teams: RGB[];
  stainOff: boolean;
  stainColors: RGB[];
  table: Uint32Array;
  dark: number;
  fov: number;
  mineSecrecy: boolean;
}

/// One pane's view of a draw: where its camera is and what it reads.
interface Pane {
  vp: Viewport;
  src: Source;
  camX: number;
  camY: number;
  base: number;
  remoteView: boolean;
  /// The pane's bitmap pixels per tile, its window offset, and its darkness
  /// mask.
  k: number;
  ox: number;
  oy: number;
  vis: Uint8Array | null;
}

/// Bitmap pixels per tile a pane asks for when other tanks are drawn between
/// ticks. This is also the cap the pane's own on-screen density applies.
const INTERP_DETAIL = 8;

export class Renderer {
  private frame: HTMLElement;
  /// The views' box, hidden while the map cheat covers the frame.
  private box: HTMLDivElement;
  private overview: HTMLCanvasElement;
  private overviewCtx: CanvasRenderingContext2D;
  /// The cheat's whole-world map, at the frame's device resolution.
  private overlay: HTMLCanvasElement | null = null;
  private canvases: HTMLCanvasElement[] = [];
  private ctxs: CanvasRenderingContext2D[] = [];
  private images: ImageData[] = [];
  private buffers: Uint32Array[] = [];
  /// The bitmap being drawn into, in bitmap pixels, and how many of them make
  /// one view pixel.
  private u32: Uint32Array = new Uint32Array();
  private pw = 0;
  private ph = 0;
  protected k = 1;
  /// The window's top-left inside the current bitmap.
  protected ox = 0;
  protected oy = 0;
  /// Device pixels per layout unit, as shown.
  private shown = 1;
  private terrainKey = '';
  private terrain = terrainTable([], []);
  /// The layout box, in layout units.
  private frameW = 0;
  private frameH = 0;
  /// The current layout and the inputs it was built from.
  private spec: Layout | null = null;
  private specKey = '';
  /// The frame geometry the element was last sized and snapped for.
  private placed = '';
  /// The shown scale is a whole multiple of the ratio denominator, so views
  /// draw whole device pixels per bitmap pixel.
  protected whole = false;
  private face = FACE.none;
  /// The window box the panes are laid out in, as the client measures it: a
  /// turned page hands in the transposed box, so a forced orientation lays out
  /// panes in the turned box.
  private winW = Math.round(window.innerWidth * dpr());
  private winH = Math.round(window.innerHeight * dpr());
  /// Tank indices this client drives. Null means every tank is local.
  private local: Set<number> | null = null;
  /// Player-chosen palette index per tank, in slot order. Empty uses the
  /// automatic per-team colours.
  private colors: number[] = [];
  private names: string[] = [];
  private showNames = false;
  private says = new Map<number, string>();
  private bounds: ReturnType<typeof footprintBounds>[];
  /// The low-energy noise stream; the original re-reads memory each frame.
  private noise = 0x2545f491;
  /// The current pane's visibility, one byte per window tile, or null when
  /// darkness is off. Set per viewport in `draw` so the world overlays can test
  /// it without recomputing the cone per drawn pixel.
  private vis: Uint8Array | null = null;
  private visBuffers: Uint8Array[] = [];
  private xs = new Int32Array(0);
  private ys = new Int32Array(0);
  private row = new Uint32Array(0);
  private columnsX = new Uint16Array(0);
  /// Which tanks found the hidden word, in slot order.
  private rainbow: Uint8Array = new Uint8Array();
  private revealDarkness = false;
  private tick = 0;
  private debugGrid = false;
  private botPlans: Map<number, BotPlan> | null = null;
  private replayTank: number | null = null;
  private inputOverlay = false;
  private overviewPane = false;
  private largeBotPanes = false;
  private botSlots: Set<number> | null = null;
  private zoom = 1;
  private integerScale = false;
  /// Draws tanks this client does not drive from a buffered tick.
  private remotePose: ((tank: number, now: number) => TankPose | null) | null = null;
  /// The latency labels for one draw, keyed by tank slot, or null for none.
  private latencyText: (() => Map<number, LatencyLabel> | null) | null = null;
  /// The frame has other players' tanks, so compact panes ask for sub-tile
  /// detail to draw them between ticks.
  private remoteFrames = false;

  constructor(
    frame: HTMLElement,
    private footprints: Int32Array[],
  ) {
    this.frame = frame;
    this.bounds = footprints.map(footprintBounds);
    this.box = document.createElement('div');
    this.box.className = 'panes';
    frame.appendChild(this.box);
    this.overview = document.createElement('canvas');
    this.overview.width = OVERVIEW_W;
    this.overview.height = OVERVIEW_H;
    this.overviewCtx = this.overview.getContext('2d')!;
  }

  /// Two-player face-to-face layout, or `FACE.none` for the faithful DOS one.
  setFace(face: number): void {
    this.face = face;
  }

  /// Overlay the world grid, with the tile coordinates of each line.
  setDebugGrid(on: boolean): void {
    this.debugGrid = on;
  }

  grid(): boolean {
    return this.debugGrid;
  }

  setBotPlans(plans: Map<number, BotPlan> | null): void {
    this.botPlans = plans;
  }

  /// Show the live whole-world map as an extra pane beside the players.
  setOverviewPane(on: boolean): void {
    this.overviewPane = on;
  }

  /// Show the bot tanks in large panes in Proboj mode.
  setLargeBotPanes(on: boolean): void {
    this.largeBotPanes = on;
  }

  /// The slots driven by bots, including the external contestants.
  setBotSlots(slots: Set<number> | null): void {
    this.botSlots = slots;
  }

  /// Show the world `zoom` times as wide in every player pane, so a player
  /// sees more tiles.
  setZoom(zoom: number): void {
    this.zoom = zoom;
  }

  /// Pack the panes for whole-number magnification instead of filling the
  /// window with a fractional one.
  setIntegerScale(on: boolean): void {
    this.integerScale = on;
  }

  /// The window box to lay the panes out in.
  setWindow(width: number, height: number): void {
    this.winW = width;
    this.winH = height;
  }

  /// The tanks this client drives, so an online match can show them large and
  /// the others small. Pass null for a fully local match, and an empty list for
  /// a spectator who drives none.
  setLocal(slots: number[] | null): void {
    this.local = slots === null ? null : new Set(slots);
  }

  setRevealDarkness(on: boolean): void {
    this.revealDarkness = on;
  }

  /// Draw other players' tanks between ticks, at `now` in the buffered stream.
  setRemotePose(source: ((tank: number, now: number) => TankPose | null) | null): void {
    this.remotePose = source;
  }

  /// Draw the labels `source` builds for one draw, in the panes they name.
  setLatency(source: (() => Map<number, LatencyLabel> | null) | null): void {
    this.latencyText = source;
  }

  /// Draw one replay pane following this tank, or null for normal play.
  setReplayTank(tank: number | null): void {
    this.replayTank = tank;
  }

  /// Draw each tank's held buttons under its meters, for replays.
  setInputOverlay(on: boolean): void {
    this.inputOverlay = on;
  }

  /// The chosen colour of each tank, in slot order, or an empty list for the
  /// automatic colours.
  setColors(colors: number[]): void {
    this.colors = colors;
  }

  /// The name of each tank, in slot order.
  setNames(names: string[]): void {
    this.names = names;
  }

  /// Show each tank's name above it.
  setShowNames(on: boolean): void {
    this.showNames = on;
  }

  /// The message each speaking tank shows in a bubble above it, by slot.
  setSays(says: Map<number, string> | null): void {
    this.says = says ?? new Map();
  }

  /// Device pixels per layout unit at the size the layout is shown at.
  deviceScale(): number {
    return this.shown;
  }

  /// The frame's size in CSS pixels.
  frameSize(): { w: number; h: number } {
    const scale = dpr();
    return { w: (this.frameW * this.shown) / scale, h: (this.frameH * this.shown) / scale };
  }

  /// Overlay the whole-world overview on top of the views, centred and scaled
  /// to fill the frame. Used by the in-game cheat.
  drawOverviewOverlay(game: GameView): void {
    this.box.style.display = 'none';
    this.overviewCtx.putImageData(overviewImage(game, this.colors, true), 0, 0);
    const canvas = this.overlayCanvas();
    const ratio = dpr();
    const width = Math.max(OVERVIEW_W, Math.round(this.frame.clientWidth * ratio));
    const height = Math.max(OVERVIEW_H, Math.round(this.frame.clientHeight * ratio));
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    canvas.style.display = 'block';
    const ctx = canvas.getContext('2d')!;
    const scale = Math.min(width / OVERVIEW_W, height / OVERVIEW_H);
    const w = Math.round(OVERVIEW_W * scale);
    const h = Math.round(OVERVIEW_H * scale);
    ctx.fillStyle = '#000';
    ctx.fillRect(0, 0, width, height);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(this.overview, (width - w) >> 1, (height - h) >> 1, w, h);
  }

  /// The cheat's map has its own canvas at the frame's device resolution, so it
  /// can fill the box rather than sit in one view's slot.
  private overlayCanvas(): HTMLCanvasElement {
    if (!this.overlay) {
      this.overlay = document.createElement('canvas');
      this.overlay.style.position = 'absolute';
      this.overlay.style.inset = '0';
      this.overlay.style.width = '100%';
      this.overlay.style.height = '100%';
      this.overlay.style.imageRendering = 'pixelated';
      this.overlay.style.pointerEvents = 'none';
    }
    if (this.overlay.parentElement !== this.frame) this.frame.appendChild(this.overlay);
    return this.overlay;
  }

  draw(game: GameView, now = 0, confirmed: GameView | null = null): void {
    if (this.overlay) this.overlay.style.display = 'none';
    this.box.style.display = '';
    const frame = this.beginFrame(game, now, confirmed);
    const { viewports } = frame.layout;
    const panes: (Pane | null)[] = [];
    for (let i = 0; i < viewports.length; i++) {
      const vp = viewports[i];
      if (vp.overview) {
        this.drawOverviewView(i, vp, game);
        panes.push(null);
      } else {
        panes.push(this.drawPane(i, vp, frame));
      }
    }
    this.hideViews(viewports.length);
    this.drawOverlayLabels(viewports, panes, this.latencyText?.(), frame);
  }

  private readSource(game: GameView): Source {
    return {
      view: game,
      tanks: game.tank_data(),
      bullets: game.bullet_data(),
      particles: game.particle_data(),
      mines: game.mine_data(),
      pickups: game.pickup_data(),
      staticFlags: game.static_flags(),
      homebase: game.homebase_flags(),
      rainbow: game.rainbow_flags(),
      tick: game.tick(),
      inputs: this.inputOverlay ? game.inputs() : null,
    };
  }

  /// Everything the panes of one draw share: the layout, the sources, the
  /// colours and the rules in force. Also sizes and places the frame.
  private beginFrame(game: GameView, now: number, confirmed: GameView | null): Frame {
    const rules = rulesOf(game);
    const source = this.readSource(game);
    const total = source.tanks.length / TANK_STRIDE;
    const localSlots = new Set<number>();
    for (let i = 0; i < total; i++) {
      if (this.local === null || this.local.has(i)) localSlots.add(i);
    }
    const botMask = this.largeBotPanes ? game.bot_mask() : 0;
    const tanks: number[] = [];
    const large: boolean[] = [];
    for (let i = 0; i < total; i++) {
      const isLocal = localSlots.has(i);
      const isBot = this.largeBotPanes && (this.botSlots?.has(i) ?? (botMask & (1 << i)) !== 0);
      tanks.push(i);
      large.push(isLocal || isBot);
    }
    const localTeams = new Set<number>();
    for (const slot of localSlots) {
      localTeams.add(source.tanks[slot * TANK_STRIDE + TANK_TEAM]);
    }
    const replay = this.replayTank !== null && this.replayTank < total;
    this.remoteFrames = this.remotePose !== null && localSlots.size < total;
    const layout = this.layoutFor(replay, tanks, large, game.world_w(), game.world_h());
    this.frameW = layout.w;
    this.frameH = layout.h;
    this.shown = this.scaleOf(layout);
    this.placeFrame();
    const teams = teamColors(this.colors, source.tanks);
    const stainOff = rules.stainMode === STAIN_OFF;
    const stainColors = stainOff ? [] : stainOwners(rules.stainMode, this.colors, source.tanks, teams);
    return {
      now,
      layout,
      source,
      confirmed: confirmed === null ? null : this.readSource(confirmed),
      worldW: game.world_w(),
      worldH: game.world_h(),
      local: localSlots,
      localTeams,
      spectating: localSlots.size === 0,
      replay,
      teams,
      stainOff,
      stainColors,
      table: this.terrainTable(teams, stainColors),
      dark: replay || this.revealDarkness ? 0 : rules.darkness,
      fov: rules.darknessFov,
      mineSecrecy: rules.mineSecrecy,
    };
  }

  private terrainTable(teams: RGB[], stainColors: RGB[]): Uint32Array {
    const key = `${teams}|${stainColors}`;
    if (key !== this.terrainKey) {
      this.terrainKey = key;
      this.terrain = terrainTable(teams, stainColors);
    }
    return this.terrain;
  }

  private drawPane(index: number, vp: Viewport, f: Frame): Pane {
    const compact = f.layout.compact;
    this.beginView(index, vp, compact);
    if (!compact) this.tile(0, 0, DOS_W, DOS_H, DOTS, BLUE, BLACK);
    const pane = this.paneOf(index, vp, f);
    this.drawTerrainLayer(pane, f);
    this.drawWorld(pane, f);
    if (!f.replay) this.drawLens(pane);
    if (compact) this.drawCompactMeters(pane.src.view, pane.src.tanks, vp, pane.src.inputs);
    else this.drawDashboard(pane.src.view, pane.src.tanks, vp.tank, pane.src.inputs?.[vp.tank]);
    this.endView(index, vp);
    return pane;
  }

  /// A pane that follows a remote tank is that player's view. The pane and its
  /// own tank stay on the confirmed tile so the tank does not drift against the
  /// rounded camera; the other tanks are interpolated. The camera is always on a
  /// whole tile, anchored to the tile of the tank it follows rather than its
  /// fractional drawn pose, so that tank stays fixed on screen and the world
  /// scrolls in tile steps.
  private paneOf(index: number, vp: Viewport, f: Frame): Pane {
    const remoteView = this.remotePose !== null && !f.local.has(vp.tank);
    const src = remoteView && f.confirmed !== null ? f.confirmed : f.source;
    this.rainbow = src.rainbow;
    this.tick = src.tick;
    const focus = this.focus(vp, src.tanks);
    const camX = viewCamera(focus.x, vp.viewW, f.worldW);
    const camY = viewCamera(focus.y, vp.viewH, f.worldH);
    const base = vp.tank * TANK_STRIDE;
    this.vis =
      f.dark === 0
        ? null
        : visionMask(
            vp,
            src.tanks[base + TANK_X],
            src.tanks[base + TANK_Y],
            src.tanks[base + TANK_DIR],
            f.fov,
            camX,
            camY,
            this.visionBuffer(index, vp),
          );
    return {
      vp,
      src,
      camX,
      camY,
      base,
      remoteView,
      k: this.k,
      ox: this.ox,
      oy: this.oy,
      vis: this.vis,
    };
  }

  private visionBuffer(index: number, vp: Viewport): Uint8Array {
    const size = vp.viewW * vp.viewH;
    while (this.visBuffers.length <= index) this.visBuffers.push(new Uint8Array(0));
    if (this.visBuffers[index].length < size) this.visBuffers[index] = new Uint8Array(size);
    return this.visBuffers[index];
  }

  private drawTerrainLayer(pane: Pane, f: Frame): void {
    const { vp, src, camX, camY } = pane;
    const terrain = src.view.terrain_region(camX, camY, vp.viewW, vp.viewH);
    const stains = f.stainOff ? null : src.view.stains_region(camX, camY, vp.viewW, vp.viewH);
    this.drawTerrain(vp, terrain, stains, f.table, f.stainColors, camX, camY, f.dark);
    if (this.debugGrid) this.drawDebugGrid(vp, camX, camY);
    if (this.botPlans) this.drawBotPlans(vp, camX, camY, src.tanks);
    this.drawUnzoomedOutline(pane, f);
  }

  /// A zoomed-out pane outlines the window the unzoomed view would show.
  private drawUnzoomedOutline(pane: Pane, f: Frame): void {
    const { vp, src, camX, camY } = pane;
    const w = Math.min(VIEW_W, f.worldW);
    const h = Math.min(VIEW_H, f.worldH);
    if (w >= vp.viewW && h >= vp.viewH) return;
    const focus = this.focus(vp, src.tanks);
    const left = viewCamera(focus.x, w, f.worldW);
    const top = viewCamera(focus.y, h, f.worldH);
    const edge = (x: number, y: number): void =>
      this.plot(x, y, camX, camY, vp, WHITE, ZOOM_OUTLINE_ALPHA, true);
    for (let i = 0; i < w; i++) {
      edge(left + i, top);
      edge(left + i, top + h - 1);
    }
    for (let j = 1; j < h - 1; j++) {
      edge(left, top + j);
      edge(left + w - 1, top + j);
    }
  }

  private drawWorld(pane: Pane, f: Frame): void {
    const { vp, src, camX, camY, base } = pane;
    this.drawMarkers(src.particles, camX, camY, vp, BULLET);
    for (let t = 0; t + TANK_STRIDE <= src.tanks.length; t += TANK_STRIDE) {
      const index = t / TANK_STRIDE;
      const flag = src.homebase[index];
      const override = flag === 1 || flag === 2 ? WHITE : null;
      const pose = this.remotePoseAt(pane, index, f.local, f.now);
      this.drawTank(src.tanks, t, camX, camY, vp, t === base, override, pose);
    }
    this.drawPickups(src.pickups, camX, camY, vp);
    const team = src.tanks[base + TANK_TEAM];
    this.drawMines(
      src.mines,
      camX,
      camY,
      vp,
      team,
      ownPane(f.spectating, team, f.localTeams),
      f.mineSecrecy,
      f.teams[team] ?? WHITE,
      f.teams,
      src.view.reveal_mines(vp.tank),
    );
    this.drawBullets(src.bullets, camX, camY, vp);
    this.drawBotTargets(pane);
  }

  /// The pane of a dead tank, or of one out of energy, is covered.
  private drawLens(pane: Pane): void {
    const { vp, src, base } = pane;
    const alive = src.tanks[base + TANK_ALIVE] !== 0;
    if (!alive && src.tanks[base + TANK_ENERGY] > 0) {
      this.drawCracks(vp, DEAD_STATIC_ALPHA);
    } else if (src.staticFlags[vp.tank] || !alive) {
      this.drawStatic(vp, alive ? 1 : DEAD_STATIC_ALPHA);
    }
  }

  /// Other players' tanks move between ticks; a remote pane's own tank stays
  /// on the confirmed tile.
  private remotePoseAt(
    pane: Pane,
    slot: number,
    local: Set<number>,
    now: number,
  ): TankPose | null {
    if (this.remotePose === null) return null;
    if (pane.remoteView ? slot === pane.vp.tank : local.has(slot)) return null;
    return this.remotePose(slot, now);
  }

  /// The tile the pane's camera centres on.
  protected focus(vp: Viewport, tanks: Int32Array): { x: number; y: number } {
    return { x: tanks[vp.tank * TANK_STRIDE + TANK_X], y: tanks[vp.tank * TANK_STRIDE + TANK_Y] };
  }

  protected scaleOf(spec: Layout): number {
    const fit = Math.min(this.winW / spec.w, this.winH / spec.h);
    const whole = spec.q * Math.floor(fit / spec.q);
    this.whole = this.integerScale && whole >= 1;
    return this.whole ? whole : fit;
  }

  /// Bitmap pixels per view pixel the view asks for beyond one per tile: the
  /// debug grid's labels need a third of a tile, and the classic screen carries
  /// its own four per DOS pixel.
  protected detail(compact: boolean): number {
    if (compact && this.remoteFrames) return Math.max(INTERP_DETAIL, this.debugGrid ? GRID_DETAIL : 0);
    return compact && this.debugGrid ? GRID_DETAIL : 1;
  }

  /// The layout, rebuild only when its inputs change. Its panes carry the gap
  /// in layout units, so a whole-number scale is chosen from the inset size.
  protected layoutFor(
    replay: boolean,
    tanks: number[],
    local: boolean[],
    worldW: number,
    worldH: number,
  ): Layout {
    const scale = Math.round(dpr() * 100);
    const key = `${replay}:${this.replayTank}:${tanks.join(',')}:${local.join('')}:${this.face}:${this.zoom}:${this.overviewPane}:${this.integerScale}:${this.inputOverlay}:${worldW}:${worldH}:${this.winW}:${this.winH}:${scale}`;
    if (key === this.specKey && this.spec) return this.spec;
    this.specKey = key;
    const meter = this.inputOverlay ? INPUT_METER : 0;
    const make = (gap: number): Layout => {
      if (replay) return replayLayout(this.replayTank!, meter, gap);
      const spec = layout(
        tanks.length,
        this.winW,
        this.winH,
        this.face,
        local,
        this.zoom,
        this.overviewPane,
        this.integerScale,
        worldW,
        worldH,
        meter,
        gap,
      );
      for (const vp of spec.viewports) {
        if (!vp.overview) vp.tank = tanks[vp.tank];
      }
      return spec;
    };
    const gapDevice = Math.round(PANE_GAP * dpr());
    let gap = 0;
    let spec = make(0);
    for (let i = 0; i < 8; i++) {
      const next = gapDevice / Math.max(1e-6, this.scaleOf(spec));
      if (next === gap) break;
      gap = next;
      spec = make(gap);
    }
    this.spec = spec;
    return spec;
  }


  /// Start drawing one view into its own canvas. The client magnifies the
  /// bitmap to its slot, so a large pane is not rounded to whole bitmap pixels.
  private beginView(index: number, vp: Viewport, compact: boolean): void {
    const detail = this.detail(compact);
    const k = bitmapScale(vp, compact, this.shown, detail);
    const [width, height] = bitmapSize(vp, compact, this.shown, detail);
    const canvas = this.viewCanvas(index);
    const ctx = this.ctxs[index];
    if (!this.images[index] || canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
      this.images[index] = ctx.createImageData(width, height);
      this.buffers[index] = new Uint32Array(this.images[index].data.buffer);
    }
    this.u32 = this.buffers[index];
    this.pw = width;
    this.ph = height;
    this.k = k;
    this.ox = vp.ox * k;
    this.oy = vp.oy * k;
    this.u32.fill(pack(BLACK));
  }

  private endView(index: number, vp: Viewport): void {
    this.ctxs[index].putImageData(this.images[index], 0, 0);
    this.place(index, vp);
  }

  /// Put view `index` in its slot, on whole device pixels. The slot is inset by
  /// the gap, which shows the frame's black between views; a single view gets it
  /// from the frame edge too. A turned view is rotated about its centre, which
  /// keeps a whole-pixel bitmap on the device grid.
  private place(index: number, vp: Viewport): void {
    const scale = dpr();
    const canvas = this.canvases[index];
    const box = viewPlacement(
      vp,
      [canvas.width, canvas.height],
      this.shown,
      this.whole,
    );
    const style = canvas.style;
    style.left = `${box.left / scale}px`;
    style.top = `${box.top / scale}px`;
    style.width = `${box.width / scale}px`;
    style.height = `${box.height / scale}px`;
    style.transform = vp.rotate ? `rotate(${vp.rotate * 90}deg)` : '';
    style.display = 'block';
  }

  /// Size the frame to the layout and sit it on whole device pixels, so a
  /// whole-number bitmap is magnified one pixel to one pixel.
  private placeFrame(): void {
    const scale = dpr();
    const rotated = document.documentElement.classList.contains('rotated');
    const key = `${this.frameW},${this.frameH},${this.shown},${scale},${this.winW},${this.winH},${rotated}`;
    if (key === this.placed) return;
    this.placed = key;
    const style = this.frame.style;
    style.width = `${(this.frameW * this.shown) / scale}px`;
    style.height = `${(this.frameH * this.shown) / scale}px`;
    style.left = '';
    style.top = '';
    if (rotated) return;
    const rect = this.frame.getBoundingClientRect();
    const dx = Math.round(rect.left * scale) / scale - rect.left;
    const dy = Math.round(rect.top * scale) / scale - rect.top;
    if (dx !== 0) style.left = `${dx}px`;
    if (dy !== 0) style.top = `${dy}px`;
  }

  private viewCanvas(index: number): HTMLCanvasElement {
    while (this.canvases.length <= index) {
      const canvas = document.createElement('canvas');
      this.box.appendChild(canvas);
      this.canvases.push(canvas);
      this.ctxs.push(canvas.getContext('2d')!);
    }
    return this.canvases[index];
  }

  private hideViews(count: number): void {
    for (let i = count; i < this.canvases.length; i++) this.canvases[i].style.display = 'none';
  }

  /// The live whole-world map, one bitmap pixel per map pixel.
  private drawOverviewView(index: number, vp: Viewport, game: GameView): void {
    this.overviewCtx.putImageData(overviewImage(game, this.colors, true), 0, 0);
    const canvas = this.viewCanvas(index);
    if (canvas.width !== OVERVIEW_W || canvas.height !== OVERVIEW_H) {
      canvas.width = OVERVIEW_W;
      canvas.height = OVERVIEW_H;
    }
    this.ctxs[index].drawImage(this.overview, 0, 0);
    this.place(index, vp);
  }

  private drawTank(
    tanks: Int32Array,
    t: number,
    camX: number,
    camY: number,
    vp: Viewport,
    own: boolean,
    override: RGB | null,
    pose: TankPose | null,
  ): void {
    if (pose === null ? tanks[t + TANK_ALIVE] === 0 : !pose.alive) return;
    const x = tanks[t + TANK_X];
    const y = tanks[t + TANK_Y];
    const team = tanks[t + TANK_TEAM];
    const index = t / TANK_STRIDE;
    const slot = teamSlot(tanks, index);
    const chosen = this.colors[index];
    const rainbow = this.rainbow[index] !== 0;
    const dir = pose?.dir ?? tanks[t + TANK_DIR];
    const fp = this.footprints[dir];
    const fx = pose === null ? 0 : pose.x - x;
    const fy = pose === null ? 0 : pose.y - y;
    for (let i = 0; i + 2 < fp.length; i += 3) {
      const kind = fp[i + 2];
      const color =
        override ??
        (rainbow && kind === 1
          ? rainbowTrack(this.tick, dir, x + fp[i], y + fp[i + 1])
          : chosen === undefined
            ? tankColor(team, slot, fp[i + 2])
            : customTankColor(chosen, fp[i + 2]));
      if (pose === null) {
        this.plotWorld(vp, x + fp[i] - camX, y + fp[i + 1] - camY, color, own);
      } else {
        this.plotWorldAt(vp, x + fp[i] - camX, y + fp[i + 1] - camY, fx, fy, color, own);
      }
    }
  }

  protected fill(x0: number, y0: number, x1: number, y1: number, v: number, alpha = 1): void {
    fillBlock(this.u32, this.pw, this.ph, x0, y0, x1, y1, v, alpha);
  }

  private fillTile(cx: number, cy: number, v: number, alpha = 1): void {
    const k = this.k;
    this.fill(
      this.ox + cx * k,
      this.oy + cy * k,
      this.ox + (cx + 1) * k,
      this.oy + (cy + 1) * k,
      v,
      alpha,
    );
  }

  /// One pane's terrain. A pane at one pixel per tile stamps a block per tile;
  /// a zoomed-out one samples the tile under each bitmap pixel.
  private drawTerrain(
    vp: Viewport,
    terrain: Uint8Array,
    stains: Uint8Array | null,
    table: Uint32Array,
    stainColors: RGB[],
    camX: number,
    camY: number,
    dark: number,
  ): void {
    const columns = stainColors.length + 1;
    const vis = this.vis;
    const veilOnly = dark === 2;
    const shade = (lx: number, ly: number): number => {
      const i = ly * vp.viewW + lx;
      const code = terrain[i];
      const stain = stains === null ? NO_STAIN : stains[i];
      const liquid = liquidColor(code, camX + lx, camY + ly);
      let tinted =
        liquid === null
          ? table[code * columns + (stain === NO_STAIN ? stainColors.length : stain)]
          : pack(stained(liquid, stain, stainColors));
      if (vis !== null && vis[i] === 0) {
        const v = VEIL_PACKED[((camY + ly) & 3) * 4 + ((camX + lx) & 3)];
        tinted = veilOnly ? v : blendPacked(tinted, v, VEIL_ALPHA);
      }
      return tinted;
    };
    if (this.k === 1 && stains === null && stainColors.length === 0 && vis === null) {
      const u32 = this.u32;
      const pw = this.pw;
      const viewW = vp.viewW;
      let i = 0;
      for (let ly = 0; ly < vp.viewH; ly++) {
        let out = (this.oy + ly) * pw + this.ox;
        for (let lx = 0; lx < viewW; lx++, i++, out++) {
          const code = terrain[i];
          u32[out] =
            code >= TERRAIN.waterPuddle && code <= TERRAIN.lavaRiver
              ? pack(liquidColor(code, camX + lx, camY + ly)!)
              : table[code];
        }
      }
      return;
    }
    if (this.k === 1) {
      const u32 = this.u32;
      const pw = this.pw;
      const viewW = vp.viewW;
      for (let ly = 0; ly < vp.viewH; ly++) {
        let out = (this.oy + ly) * pw + this.ox;
        for (let lx = 0; lx < viewW; lx++, out++) u32[out] = shade(lx, ly);
      }
      return;
    }
    if (this.k < 1) {
      const step = this.k;
      const height = Math.min(this.ph, Math.round(vp.viewH * step));
      if (this.columnsX.length < this.pw) this.columnsX = new Uint16Array(this.pw);
      const columnsX = this.columnsX;
      for (let x = 0; x < this.pw; x++) {
        columnsX[x] = Math.min(vp.viewW - 1, Math.floor((x + 0.5) / step));
      }
      for (let y = 0; y < height; y++) {
        const ly = Math.min(vp.viewH - 1, Math.floor((y + 0.5) / step));
        const row = y * this.pw;
        let last = -1;
        let color = 0;
        for (let x = 0; x < this.pw; x++) {
          const lx = columnsX[x];
          if (lx !== last) {
            last = lx;
            color = shade(lx, ly);
          }
          this.u32[row + x] = color;
        }
      }
      return;
    }
    if (this.xs.length < vp.viewW + 1) this.xs = new Int32Array(vp.viewW + 1);
    if (this.ys.length < vp.viewH + 1) this.ys = new Int32Array(vp.viewH + 1);
    const xs = this.xs;
    const ys = this.ys;
    for (let lx = 0; lx <= vp.viewW; lx++) {
      xs[lx] = clamp(Math.round(this.ox + lx * this.k), 0, this.pw);
    }
    for (let ly = 0; ly <= vp.viewH; ly++) {
      ys[ly] = clamp(Math.round(this.oy + ly * this.k), 0, this.ph);
    }
    const left = xs[0];
    const width = xs[vp.viewW] - left;
    if (this.row.length !== width) this.row = new Uint32Array(width);
    const row = this.row;
    const black = pack(BLACK);
    for (let ly = 0; ly < vp.viewH; ly++) {
      const y0 = ys[ly];
      const y1 = ys[ly + 1];
      if (y0 === y1) continue;
      row.fill(black);
      for (let lx = 0; lx < vp.viewW; lx++) {
        const x0 = xs[lx] - left;
        const x1 = xs[lx + 1] - left;
        if (x0 !== x1) row.fill(shade(lx, ly), x0, x1);
      }
      for (let y = y0; y < y1; y++) this.u32.set(row, y * this.pw + left);
    }
  }

  /// Plot one world tile clipped to the window, magnified into the pane. A tile
  /// outside the darkness cone is skipped unless `alwaysVisible` (a pane's own
  /// tank, which is drawn whole).
  private plotWorld(
    vp: Viewport,
    cx: number,
    cy: number,
    color: RGB,
    alwaysVisible = false,
    alpha = 1,
  ): void {
    if (cx < 0 || cx >= vp.viewW || cy < 0 || cy >= vp.viewH) return;
    if (!alwaysVisible && this.vis !== null && this.vis[cx + cy * vp.viewW] === 0) return;
    this.fillTile(cx, cy, pack(color), alpha);
  }

  /// A world tile shifted by a fraction of a tile, so a buffered tank moves
  /// between ticks; its footprint stays whole because every block rounds with
  /// the same offset.
  private plotWorldAt(
    vp: Viewport,
    cx: number,
    cy: number,
    fx: number,
    fy: number,
    color: RGB,
    alwaysVisible: boolean,
  ): void {
    const px = Math.round(cx + fx);
    const py = Math.round(cy + fy);
    if (px < 0 || px >= vp.viewW || py < 0 || py >= vp.viewH) return;
    if (!alwaysVisible && this.vis !== null && this.vis[px + py * vp.viewW] === 0) return;
    const k = this.k;
    this.fill(
      this.ox + Math.round((cx + fx) * k),
      this.oy + Math.round((cy + fy) * k),
      this.ox + Math.round((cx + fx + 1) * k),
      this.oy + Math.round((cy + fy + 1) * k),
      pack(color),
    );
  }

  private plot(
    x: number,
    y: number,
    camX: number,
    camY: number,
    vp: Viewport,
    color: RGB,
    alpha = 1,
    alwaysVisible = false,
  ): void {
    this.plotWorld(vp, x - camX, y - camY, color, alwaysVisible, alpha);
  }

  private botColor(tanks: Int32Array, slot: number): RGB | null {
    if (slot * TANK_STRIDE + TANK_TEAM >= tanks.length) return null;
    const chosen = this.colors[slot];
    return chosen === undefined
      ? tankColor(tanks[slot * TANK_STRIDE + TANK_TEAM], teamSlot(tanks, slot), 0)
      : customTankColor(chosen, 0);
  }

  /// The bot's route and debug points as translucent dots in its own tank
  /// colour, in its own pane only. The long route is faint and the exact window
  /// the bot follows is brighter.
  private drawBotPlans(
    vp: Viewport,
    camX: number,
    camY: number,
    tanks: Int32Array,
  ): void {
    const plan = this.botPlans?.get(vp.tank);
    const color = plan && this.botColor(tanks, plan.slot);
    if (!plan || !color) return;
    const window = plan.shortRoute.length > 1;
    for (let i = 0; i + 1 < plan.longRoute.length; i += 2) {
      this.plot(plan.longRoute[i], plan.longRoute[i + 1], camX, camY, vp, color, window ? 0.2 : 0.45);
    }
    for (let i = 0; i + 1 < plan.shortRoute.length; i += 2) {
      this.plot(plan.shortRoute[i], plan.shortRoute[i + 1], camX, camY, vp, color, 0.65);
    }
    for (const point of plan.points) {
      const rgba = point.rgba;
      const pointColor: RGB = [rgba >>> 24, (rgba >>> 16) & 255, (rgba >>> 8) & 255];
      this.plot(point.x, point.y, camX, camY, vp, pointColor, (rgba & 255) / 255);
    }
  }

  /// A small cross on each bot's goal in its tank colour, over the tanks and in
  /// every pane, so a bot's target is seen on or near the tank it hunts.
  private drawBotTargets(pane: Pane): void {
    const { vp, src, camX, camY } = pane;
    for (const plan of this.botPlans?.values() ?? []) {
      const color = this.botColor(src.tanks, plan.slot);
      if (color === null || plan.targetX === undefined || plan.targetY === undefined) continue;
      for (const [dx, dy] of TARGET_CROSS) {
        this.plot(plan.targetX + dx, plan.targetY + dy, camX, camY, vp, color, BOT_TARGET_ALPHA, true);
      }
    }
  }

  private pixel(x: number, y: number, v: number): void {
    const px = Math.round(x);
    const py = Math.round(y);
    if (px < 0 || py < 0 || px >= this.pw || py >= this.ph) return;
    this.u32[py * this.pw + px] = v;
  }

  /// A grid over the world window every `GRID_STEP` tiles, labelled with the
  /// tile coordinates of its lines along the pane's top and left edges.
  private drawDebugGrid(vp: Viewport, camX: number, camY: number): void {
    const startX = (GRID_STEP - (camX % GRID_STEP)) % GRID_STEP;
    const startY = (GRID_STEP - (camY % GRID_STEP)) % GRID_STEP;
    for (let ly = startY; ly < vp.viewH; ly += GRID_STEP) {
      for (let lx = 0; lx < vp.viewW; lx++) this.plotWorld(vp, lx, ly, GRID_COLOR, true, GRID_ALPHA);
    }
    for (let lx = startX; lx < vp.viewW; lx += GRID_STEP) {
      for (let ly = 0; ly < vp.viewH; ly++) this.plotWorld(vp, lx, ly, GRID_COLOR, true, GRID_ALPHA);
    }
    const spacing = GRID_STEP * this.k;
    for (let lx = startX; lx < vp.viewW; lx += GRID_STEP) {
      const wx = camX + lx;
      if (spacing < String(wx).length * 4 && (wx / GRID_STEP) % 2 !== 0) continue;
      this.drawNumber(wx, this.ox + lx * this.k + 1, this.oy + 1);
    }
    for (let ly = startY; ly < vp.viewH; ly += GRID_STEP) {
      const y = ly * this.k + 1;
      if (y < 6) continue;
      this.drawNumber(camY + ly, this.ox + 1, this.oy + y);
    }
  }

  /// A decimal value in the 3x5 font, one bitmap pixel per font cell, its
  /// top-left at `(cx, cy)` in bitmap pixels.
  private drawNumber(value: number, cx: number, cy: number): void {
    const text = String(value);
    if (cx + textWidth(text) > this.pw) return;
    if (cy + GLYPH_H > this.ph) return;
    eachGlyph(text, 1, (x, y) => this.pixel(cx + x, cy + y, pack(GRID_COLOR)));
  }

  /// Grid-font latency labels, bot plans and tank names on one overlay, cleared
  /// once per frame. All sit in their pane and turn with it.
  private drawOverlayLabels(
    viewports: Viewport[],
    panes: (Pane | null)[],
    labels: Map<number, LatencyLabel> | null | undefined,
    frame: Frame,
  ): void {
    const plans = this.botPlans;
    const tanks = frame.source.tanks;
    const hasLabels = labels !== null && labels !== undefined && labels.size > 0;
    const hasPlans = plans !== null && plans.size > 0;
    const hasTankLabels = (this.showNames || this.says.size > 0) && tanks.length > 0;
    if (!hasLabels && !hasPlans && !hasTankLabels) return;
    const canvas = this.overlayCanvas();
    const scale = dpr();
    const width = Math.round(this.frameW * this.shown);
    const height = Math.round(this.frameH * this.shown);
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    canvas.style.display = 'block';
    const ctx = canvas.getContext('2d')!;
    ctx.clearRect(0, 0, width, height);
    const cell = Math.max(1, Math.round(LATENCY_CELL * scale));
    const pad = cell * 2;
    for (let i = 0; i < viewports.length; i++) {
      const vp = viewports[i];
      const view = this.canvases[i];
      if (vp.overview || !view) continue;
      const pane = panes[i];
      const label = labels?.get(vp.tank);
      const plan = plans?.get(vp.tank);
      if (!label && !plan && (!hasTankLabels || !pane)) continue;
      const box = viewPlacement(vp, [view.width, view.height], this.shown, this.whole);
      ctx.save();
      if (vp.rotate) {
        const cx = box.left + box.width / 2;
        const cy = box.top + box.height / 2;
        ctx.translate(cx, cy);
        ctx.rotate((vp.rotate * Math.PI) / 2);
        ctx.translate(-cx, -cy);
      }
      if (label) drawLatencyLabel(ctx, label, box, cell, pad);
      const color = plan && this.botColor(tanks, plan.slot);
      if (plan && color) drawBotLabel(ctx, plan, box, color, scale);
      if (pane && hasTankLabels) {
        this.drawTankLabels(ctx, vp, pane, box, [view.width, view.height], cell, frame);
      }
      ctx.restore();
    }
  }

  /// Each visible tank's name and speech bubble above it, in its own colour.
  /// They move with the tank's interpolated pose and stay out of a pane that
  /// cannot see it.
  private drawTankLabels(
    ctx: CanvasRenderingContext2D,
    vp: Viewport,
    pane: Pane,
    box: { left: number; top: number; width: number; height: number },
    bitmap: [number, number],
    cell: number,
    frame: Frame,
  ): void {
    const sx = box.width / bitmap[0];
    const sy = box.height / bitmap[1];
    const pad = Math.max(1, Math.round(cell / 2));
    ctx.save();
    ctx.beginPath();
    ctx.rect(box.left, box.top, box.width, box.height);
    ctx.clip();
    for (let t = 0; t + TANK_STRIDE <= pane.src.tanks.length; t += TANK_STRIDE) {
      const slot = t / TANK_STRIDE;
      const name = this.showNames ? this.names[slot]?.trim().toUpperCase() : '';
      const said = this.says.get(slot);
      if (!name && !said) continue;
      const pose = this.remotePoseAt(pane, slot, frame.local, frame.now);
      const alive = pose === null ? pane.src.tanks[t + TANK_ALIVE] !== 0 : pose.alive;
      if (!alive) continue;
      const lx = (pose?.x ?? pane.src.tanks[t + TANK_X]) - pane.camX;
      const ly = (pose?.y ?? pane.src.tanks[t + TANK_Y]) - pane.camY;
      const vx = Math.round(lx);
      const vy = Math.round(ly);
      if (vx < 0 || vx >= vp.viewW || vy < 0 || vy >= vp.viewH) continue;
      if (slot !== vp.tank && pane.vis !== null && pane.vis[vx + vy * vp.viewW] === 0) continue;
      const dir = pose?.dir ?? pane.src.tanks[t + TANK_DIR];
      const bounds = this.bounds[dir];
      const centerX = Math.round(box.left + (pane.ox + (lx + 0.5) * pane.k) * sx);
      const tankTop = Math.round(box.top + (pane.oy + (ly + bounds.minY) * pane.k) * sy);
      const flag = pane.src.homebase[slot];
      const color =
        flag === 1 || flag === 2 ? WHITE : (this.botColor(pane.src.tanks, slot) ?? WHITE);
      let bubbleTip = tankTop - pad;
      const width = textWidth(name ?? '') * cell;
      const height = GLYPH_H * cell;
      if (name && width + 2 * pad <= box.width && height + 2 * pad <= box.height) {
        const left = centerX - Math.round(width / 2);
        const above = tankTop - height - pad;
        const below = Math.round(box.top + (pane.oy + (ly + bounds.maxY + 1) * pane.k) * sy + pad);
        const top = above >= box.top ? above : below;
        if (top === above) bubbleTip = top - 2 * pad;
        ctx.fillStyle = 'rgba(0,0,0,0.75)';
        ctx.fillRect(left - pad, top - pad, width + 2 * pad, height + 2 * pad);
        ctx.fillStyle = `rgb(${color[0]},${color[1]},${color[2]})`;
        eachGlyph(name, cell, (gx, gy, gw, gh) => ctx.fillRect(left + gx, top + gy, gw, gh));
      }
      if (said) this.drawBubble(ctx, said, centerX, bubbleTip, box, cell, pad, color);
    }
    ctx.restore();
  }

  /// A speech bubble whose tail tip is at (`centerX`, `tip`), edged in `color`.
  private drawBubble(
    ctx: CanvasRenderingContext2D,
    text: string,
    centerX: number,
    tip: number,
    box: { left: number; top: number; width: number; height: number },
    cell: number,
    pad: number,
    color: RGB,
  ): void {
    const lines = bubbleLines(text, BUBBLE_CHARS, BUBBLE_LINES);
    if (lines.length === 0) return;
    const width = Math.max(...lines.map(textWidth)) * cell;
    const height = (lines.length * (GLYPH_H + 1) - 1) * cell;
    if (width + 4 * pad > box.width) return;
    const left = Math.round(
      Math.min(Math.max(centerX - width / 2, box.left + 2 * pad), box.left + box.width - width - 2 * pad),
    );
    const top = Math.max(box.top + 2 * pad, tip - 4 * pad - height);
    const rgb = `rgb(${color[0]},${color[1]},${color[2]})`;
    ctx.fillStyle = rgb;
    ctx.fillRect(left - 2 * pad, top - 2 * pad, width + 4 * pad, height + 4 * pad);
    ctx.beginPath();
    ctx.moveTo(centerX - 2 * pad, top + height + 2 * pad);
    ctx.lineTo(centerX + 2 * pad, top + height + 2 * pad);
    ctx.lineTo(centerX, top + height + 4 * pad);
    ctx.fill();
    ctx.fillStyle = 'rgb(255,255,255)';
    ctx.fillRect(left - pad, top - pad, width + 2 * pad, height + 2 * pad);
    ctx.fillStyle = 'rgb(0,0,0)';
    lines.forEach((line, row) =>
      eachGlyph(line, cell, (gx, gy, gw, gh) =>
        ctx.fillRect(left + gx, top + row * (GLYPH_H + 1) * cell + gy, gw, gh),
      ),
    );
  }

  private drawMarkers(points: Int32Array, camX: number, camY: number, vp: Viewport, color: RGB): void {
    for (let i = 0; i + 1 < points.length; i += 2) {
      this.plot(points[i], points[i + 1], camX, camY, vp, color);
    }
  }

  /// Two integers per loose mine: x, y. It is drawn at full size in the base
  /// corner, visible to everyone until someone takes it.
  private drawPickups(points: Int32Array, camX: number, camY: number, vp: Viewport): void {
    for (let i = 0; i + 1 < points.length; i += 2) {
      this.drawMine(points[i], points[i + 1], MINE_SIZE, camX, camY, vp);
    }
  }

  /// Five integers per planted mine: x, y, sprite size, owner team, blink. A
  /// burying mine is drawn in own panes, or in every pane when secrecy is off.
  /// An armed mine blinks in own panes for the pane's own team.
  private drawMines(
    points: Int32Array,
    camX: number,
    camY: number,
    vp: Viewport,
    team: number,
    own: boolean,
    secrecy: boolean,
    blinkColor: RGB,
    teams: RGB[],
    reveal: boolean,
  ): void {
    for (let i = 0; i + 4 < points.length; i += 5) {
      const size = points[i + 2];
      if (reveal) {
        const owner = teams[points[i + 3]] ?? WHITE;
        this.drawMine(
          points[i],
          points[i + 1],
          size > 0 ? size : MINE_SIZE,
          camX,
          camY,
          vp,
          owner,
          owner,
          true,
        );
      } else if (size > 0) {
        if (mineVisible(secrecy, own)) {
          this.drawMine(points[i], points[i + 1], size, camX, camY, vp);
        }
      } else if (own && points[i + 3] === team && points[i + 4] !== 0) {
        this.drawMineBlink(points[i], points[i + 1], camX, camY, vp, blinkColor);
      }
    }
  }

  /// The ping an armed mine gives its team: a tiny cross in the team colour,
  /// distinct from the mine sprite.
  private drawMineBlink(
    cx: number,
    cy: number,
    camX: number,
    camY: number,
    vp: Viewport,
    color: RGB,
  ): void {
    this.plot(cx, cy, camX, camY, vp, color);
    this.plot(cx - 1, cy, camX, camY, vp, color);
    this.plot(cx + 1, cy, camX, camY, vp, color);
    this.plot(cx, cy - 1, camX, camY, vp, color);
    this.plot(cx, cy + 1, camX, camY, vp, color);
  }

  /// A mine: a rounded body with a darker centre plate, shrinking to a single
  /// pixel as it buries.
  private drawMine(
    cx: number,
    cy: number,
    size: number,
    camX: number,
    camY: number,
    vp: Viewport,
    body = MINE,
    pin = MINE_PIN,
    alwaysVisible = false,
  ): void {
    const half = Math.floor(size / 2);
    for (let dy = 0; dy < size; dy++) {
      for (let dx = 0; dx < size; dx++) {
        const corner = size >= 3 && (dx === 0 || dx === size - 1) && (dy === 0 || dy === size - 1);
        if (corner) continue;
        const centre = size % 2 === 1 && size >= 3 && dx === half && dy === half;
        this.plot(
          cx - half + dx,
          cy - half + dy,
          camX,
          camY,
          vp,
          centre ? pin : body,
          1,
          alwaysVisible,
        );
      }
    }
  }

  /// Three integers per bullet: x, y, facing. The pixel behind the bullet is
  /// its trail, in the darker red (`docs/dos/DC_FINDINGS.md`).
  private drawBullets(points: Int32Array, camX: number, camY: number, vp: Viewport): void {
    for (let i = 0; i + 2 < points.length; i += 3) {
      const x = points[i];
      const y = points[i + 1];
      const dir = points[i + 2];
      this.plot(x, y, camX, camY, vp, BULLET);
      this.plot(x - DIR_DX[dir], y - DIR_DY[dir], camX, camY, vp, TRAIL);
    }
  }

  /// Fill a pane's world with low-energy noise (`FUN_1000_0404`). The original
  /// blits raw machine-memory bytes; here the PRNG supplies bytes drawn from the
  /// same nibble distribution, in the game palette. `alpha` below 1 blends it
  /// over the world, which is what a dead player's pane uses.
  private drawStatic(vp: Viewport, alpha: number): void {
    let s = this.noise;
    if (this.k < 1) {
      const height = Math.min(this.ph, Math.round(vp.viewH * this.k));
      for (let y = 0; y < height; y++) {
        const row = y * this.pw;
        for (let x = 0; x < this.pw; x++) {
          s = (Math.imul(s, 1664525) + 1013904223) | 0;
          const v = pack(PALETTE16[NOISE_LUT[(s >>> 16) & 0xff]]);
          this.u32[row + x] = alpha >= 1 ? v : blendPacked(this.u32[row + x], v, alpha);
        }
      }
      this.noise = s;
      return;
    }
    for (let cy = 0; cy < vp.viewH; cy++) {
      for (let cx = 0; cx < vp.viewW; cx++) {
        s = (Math.imul(s, 1664525) + 1013904223) | 0;
        const color = pack(PALETTE16[NOISE_LUT[(s >>> 16) & 0xff]]);
        this.fillTile(cx, cy, color, alpha);
      }
    }
    this.noise = s;
  }

  /// A lens cracked by the blast that killed this tank. Normal panes use the
  /// original 76x71 viewport grid, keyed by the tank's slot.
  protected drawCracks(vp: Viewport, alpha: number): void {
    for (const [x, y, tone] of cracksFor(vp.tank)) {
      const [x0, y0, x1, y1] = crackCellRect(x, y, vp.viewW, vp.viewH, this.k);
      const color = tone % 3 === 0 ? TRAIL : BULLET;
      this.fill(this.ox + x0, this.oy + y0, this.ox + x1, this.oy + y1, pack(color), alpha);
    }
  }

  private rect(lx: number, ly: number, lw: number, lh: number, c: RGB): void {
    const k = this.k;
    this.fill(lx * k, ly * k, (lx + lw) * k, (ly + lh) * k, pack(c));
  }

  private tile(lx: number, ly: number, lw: number, lh: number, mask: boolean[][], fg: RGB, bg: RGB): void {
    fillTiled(this.u32, this.pw, this.k, lx, ly, lw, lh, mask, pack(fg), pack(bg));
  }

  /// One E and S bar per viewport, in the meter strip of each pane.
  protected drawCompactMeters(
    game: GameView,
    tanks: Int32Array,
    vp: Viewport,
    inputs: Uint8Array | null,
  ): void {
    const k = this.k;
    const energyMax = game.energy_max();
    const shieldMax = game.shield_max();
    const span = vp.viewW - 4;
    for (let m = 0; m < METERS.length; m++) {
      const filled = Math.round(span * clamp(meterFraction(tanks, vp.tank * TANK_STRIDE, m, energyMax, shieldMax), 0, 1));
      const top = this.oy + (vp.viewH + 1 + m * 3) * k;
      this.fill(
        this.ox + 2 * k,
        top,
        this.ox + (2 + filled) * k,
        top + 2 * k,
        pack(METERS[m].color),
      );
    }
    const buttons = inputs?.[vp.tank];
    if (buttons !== undefined) this.drawCompactInputs(vp, buttons);
  }

  private drawCompactInputs(vp: Viewport, buttons: number): void {
    const k = this.k;
    const x0 = Math.round((vp.viewW - INPUT_WIDTH) / 2);
    const y0 = vp.viewH + VIEW_METER;
    for (let i = 0; i < INPUT_GLYPHS.length; i++) {
      const glyph = INPUT_GLYPHS[i];
      const color = this.inputColor(glyph.bit, buttons, PANEL);
      for (let r = 0; r < glyph.rows.length; r++) {
        for (let c = 0; c < glyph.rows[r].length; c++) {
          if (glyph.rows[r][c] === '#') {
            this.pixel(
              this.ox + (x0 + i * INPUT_STEP + c) * k,
              this.oy + (y0 + r) * k,
              pack(color),
            );
          }
        }
      }
    }
  }

  protected inputColor(bit: number, buttons: number, off: RGB): RGB {
    if ((buttons & bit) === 0) return off;
    return bit === BTN_FIRE ? BULLET : YELLOW;
  }

  /// The classic DOS panel in one pane: its recessed box, dithered border, E and
  /// S bars and glyphs, all one bitmap pixel per DOS pixel.
  private drawDashboard(game: GameView, tanks: Int32Array, tank: number, buttons?: number): void {
    const energyMax = game.energy_max();
    const shieldMax = game.shield_max();
    const px = PANEL_X;
    this.rect(px, PANEL_Y, PANEL_W, PANEL_H, PANEL);
    this.tile(px, PANEL_Y, PANEL_W, 1, DOTS, ROCK_HL, PANEL);
    this.tile(px, PANEL_Y + 1, 2, PANEL_H - 2, DOTS, ROCK_HL, PANEL);
    this.tile(px + PANEL_W - 2, PANEL_Y + 1, 2, PANEL_H - 2, CHECKS, BLACK, PANEL);
    this.tile(px, PANEL_Y + PANEL_H - 1, PANEL_W, 1, CHECKS, BLACK, PANEL);

    const base = tank * TANK_STRIDE;
    for (let m = 0; m < METERS.length; m++) {
      const fraction = clamp(meterFraction(tanks, base, m, energyMax, shieldMax), 0, 1);
      const { y, color, glyph } = METERS[m];
      const top = PANEL_Y + y;
      const rx = px + BAR_RECESS_X;
      const ry = top - BAR_RECESS_UP;
      this.tile(rx, ry, BAR_RECESS_W, 1, DOTS, ROCK_HL, PANEL);
      this.tile(rx, ry + 1, 2, BAR_RECESS_H - 2, DOTS, ROCK_HL, PANEL);
      this.tile(rx + BAR_RECESS_W - 2, ry + 1, 2, BAR_RECESS_H - 2, CHECKS, BLACK, PANEL);
      this.tile(rx, ry + BAR_RECESS_H - 1, BAR_RECESS_W, 1, CHECKS, BLACK, PANEL);

      this.rect(px + BAR_X, top, BAR_W, BAR_H, BLACK);
      this.rect(px + BAR_X, top, Math.round(BAR_W * fraction), BAR_H, color);
      this.drawGlyph(px + GLYPH_X, top, glyph, color);
    }
    if (buttons !== undefined) {
      this.rect(0, PANEL_Y + PANEL_H, DOS_W, INPUT_METER, BLACK);
      let x = px + Math.round((PANEL_W - INPUT_WIDTH) / 2);
      for (const glyph of INPUT_GLYPHS) {
        this.drawGlyph(x, PANEL_Y + PANEL_H, glyph.rows, this.inputColor(glyph.bit, buttons, PANEL));
        x += INPUT_STEP;
      }
    }
  }

  private drawGlyph(lx: number, ly: number, rows: string[], color: RGB): void {
    const v = pack(color);
    const k = this.k;
    for (let r = 0; r < rows.length; r++) {
      for (let c = 0; c < rows[r].length; c++) {
        if (rows[r][c] === '#') this.fill((lx + c) * k, (ly + r) * k, (lx + c + 1) * k, (ly + r + 1) * k, v);
      }
    }
  }
}
