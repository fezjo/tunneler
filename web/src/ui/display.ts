import { dpr } from '../math';
import {
  ORIENT,
  ORIENTATION_NAMES,
  nextOrientation,
  shouldTurnPage,
  shownOrientation,
} from './orientation';
import { OptionsMenu } from './options';
import { optionSections } from './optionsections';
import { CheatKeysSettings } from './cheatkeys';
import { notify } from './notify';
import { arrangeScreenButtons } from './screenbuttons';
import { defaultSettings, FACE_NAMES, saveSettings } from './settings';
import { el } from './setup';
import type { Client } from '../client';

export class Display {
  readonly optionsMenu: OptionsMenu;
  private cheatKeys!: CheatKeysSettings;

  constructor(private client: Client) {
    const root = el<HTMLDivElement>('options');
    const controls = el<HTMLDivElement>('options-controls');
    this.optionsMenu = new OptionsMenu(
      root,
      controls,
      client.settings,
      optionSections(client, this, (box) => this.cheatKeys.render(box)),
      () => {
        saveSettings(client.settings);
        client.input.setBindings(client.settings.bindings);
        this.applyFace(client.settings.options.faceToFace);
      },
      (slot, name) => client.setPlayerName(slot, name),
      () => this.toggleProbojUi(),
    );
    this.cheatKeys = new CheatKeysSettings(
      client,
      (button, current, apply) => this.optionsMenu.listen(button, current, apply),
      () => this.optionsMenu.cancelListening(),
    );
    document.addEventListener('fullscreenchange', () => this.syncFullscreen());
  }

  private syncFullscreen(): void {
    if (this.client.replays.visible) return;
    this.client.settings.options.fullscreen = !!document.fullscreenElement;
    saveSettings(this.client.settings);
    this.optionsMenu.refresh();
    this.client.refreshCheats();
    this.layoutScreen();
  }

  openOptions(): void {
    this.optionsMenu.open();
  }

  closeOptions(): void {
    this.optionsMenu.close();
  }

  resetOptions(): void {
    const defaults = defaultSettings();
    this.client.settings.bindings = defaults.bindings;
    this.client.settings.cheatKeys = defaults.cheatKeys;
    this.client.settings.options = defaults.options;
    this.client.settings.names = defaults.names;
    this.client.setIntegerScale(false);
    this.client.proboj.applyDefaults();
    this.applyClientSettings();
    this.optionsMenu.open();
  }

  applyClientSettings(): void {
    const c = this.client;
    c.input.setBindings(c.settings.bindings);
    c.applyRenderOptions();
    c.setShowNames(c.settings.options.showNames);
    c.sound.setVolume(c.settings.options.volume / 100);
    c.sound.setEnabled(!c.settings.options.muted);
    if (!c.settings.options.muted) c.sound.resume();
    c.pushNames();
    this.applyFace(c.settings.options.faceToFace);
    this.client.pause.renderFace();
    saveSettings(c.settings);
    c.applyUiMode();
    void this.applyScreen(true);
  }

  private toggleProbojUi(): void {
    const on = !this.client.settings.options.probojUi;
    this.client.settings.options.probojUi = on;
    saveSettings(this.client.settings);
    this.client.proboj.applyDefaults();
    this.client.applyUiMode();
    this.optionsMenu.refresh();
    notify(on ? 'external bot tools on' : 'external bot tools off', 'neutral');
  }

  private touchFlag(): boolean | null {
    const param = this.client.params.get('touch');
    return param === null ? null : param === '1';
  }

  /// A touch screen. `touch=0|1` in the URL overrides it for tests and the
  /// layout collage.
  mobile(): boolean {
    return this.touchFlag() ?? (navigator.maxTouchPoints > 0);
  }

  /// The on-screen controls are offered on a touch screen, always, or never.
  touchEnabled(): boolean {
    const mode = this.client.settings.options.touchControls;
    return this.touchFlag() ?? (mode === 1 || (mode === 0 && this.mobile()));
  }

  /// Put the game on the whole screen, sideways when asked. The page layout is
  /// applied before the fullscreen promise so a browser that never settles it
  /// cannot leave the page in the old orientation.
  async applyScreen(fromGesture = false): Promise<void> {
    const settings = this.client.settings;
    this.layoutScreen();
    try {
      if (settings.options.fullscreen && !document.fullscreenElement) {
        await document.documentElement.requestFullscreen();
      } else if (!settings.options.fullscreen && document.fullscreenElement) {
        await document.exitFullscreen();
      }
    } catch {
      if (fromGesture && settings.options.fullscreen && !document.fullscreenElement) {
        settings.options.fullscreen = false;
        saveSettings(settings);
        this.optionsMenu.refresh();
      }
    }
    requestAnimationFrame(() => this.layoutScreen());
  }

  /// The visible area, which is what the game fits itself into. A forced
  /// orientation that differs from the screen plays a turned page: the same box
  /// with its sides swapped, so the client lays out the wanted orientation.
  visible(): { w: number; h: number } {
    return { w: window.innerWidth, h: window.innerHeight };
  }

  turned(): boolean {
    const size = this.visible();
    return shouldTurnPage(this.client.settings.options.orientation, size.w, size.h);
  }

  layoutScreen(): void {
    const size = this.visible();
    const rotate = this.turned();
    this.client.pageTurn = rotate ? 90 : 0;
    document.documentElement.classList.toggle('rotated', rotate);
    document.body.style.width = rotate ? `${size.h}px` : '';
    document.body.style.height = rotate ? `${size.w}px` : '';
    document.body.style.transform = rotate ? `translateX(${size.w}px) rotate(90deg)` : '';
    this.renderScreenButtons();
    this.resize();
    this.placeScreenButtons();
  }

  private renderScreenButtons(): void {
    const size = this.visible();
    const fullscreen = !!document.fullscreenElement;
    const mode = this.client.settings.options.orientation;
    const shown = shownOrientation(mode, size.w, size.h);
    const forced = mode !== ORIENT.auto;
    const shownName = shown === ORIENT.portrait ? 'portrait' : 'landscape';
    const label =
      mode === ORIENT.auto
        ? `Orientation: auto (${shownName})`
        : `Orientation: ${ORIENTATION_NAMES[mode]}`;
    this.client.screenFullscreen.classList.toggle('on', fullscreen);
    this.client.screenFullscreen.setAttribute('aria-pressed', String(fullscreen));
    this.client.screenOrientation.classList.toggle('on', forced);
    this.client.screenOrientation.classList.toggle('portrait', shown === ORIENT.portrait);
    this.client.screenOrientation.classList.toggle('landscape', shown === ORIENT.landscape);
    this.client.screenOrientation.setAttribute('aria-pressed', String(forced));
    this.client.screenOrientation.setAttribute('aria-label', label);
    this.client.screenOrientation.title = label;
  }

  placeScreenButtons(): void {
    const size = this.visible();
    const turned = this.turned();
    const portrait = (turned ? size.h : size.w) < (turned ? size.w : size.h);
    arrangeScreenButtons(
      this.client.screenButtons,
      this.client.touch.bounds(),
      this.client.settings.options.faceToFace,
      portrait,
    );
  }

  toggleFullscreen(): void {
    this.client.settings.options.fullscreen = !document.fullscreenElement;
    saveSettings(this.client.settings);
    void this.applyScreen(true);
  }

  cycleOrientation(): void {
    this.client.settings.options.orientation = nextOrientation(
      this.client.settings.options.orientation,
    );
    saveSettings(this.client.settings);
    void this.applyScreen(true);
  }

  resize(): void {
    const c = this.client;
    const scale = dpr();
    const size = this.visible();
    const rotate = this.turned();
    const cssW = rotate ? size.h : size.w;
    const cssH = Math.max(1, (rotate ? size.w : size.h) - c.status.offsetHeight - 8);
    c.pixelScale = c.renderer.deviceScale() / scale;
    c.renderer.setWindow(cssW * scale, cssH * scale);
    const frame = c.renderer.frameSize();
    c.touch.measure({ w: cssW, h: cssH, canvasW: frame.w, canvasH: frame.h, turn: c.pageTurn });
  }

  setSound(on: boolean): void {
    this.client.sound.setEnabled(on);
    if (on) this.client.sound.resume();
    this.client.settings.options.muted = !on;
    saveSettings(this.client.settings);
  }

  setVolume(value: number): void {
    this.client.settings.options.volume = value;
    this.client.sound.setVolume(value / 100);
  }

  private applyFace(face: number): void {
    this.client.renderer.setFace(face);
    this.client.touch.setFace(face);
    this.placeScreenButtons();
  }

  setFaceToFace(face: number): void {
    this.client.settings.options.faceToFace = face;
    saveSettings(this.client.settings);
    this.applyFace(face);
    this.client.pause.renderFace();
  }

  cycleFace(): void {
    const next = (this.client.settings.options.faceToFace + 1) % FACE_NAMES.length;
    this.setFaceToFace(next);
  }
}
