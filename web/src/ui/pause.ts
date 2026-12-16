import type { Client } from '../client';
import { FACE_NAMES } from './settings';
import { el } from './setup';

const QUIT_TARGET = { menu: 'MENU', local: 'LOCAL', lobby: 'LOBBY' } as const;

export class Pause {
  isOpen = false;
  private root = el<HTMLDivElement>('pause');
  private title = el<HTMLHeadingElement>('pause-title');
  private resume = el<HTMLButtonElement>('pause-resume');
  private toggle = el<HTMLButtonElement>('pause-toggle');
  private stop = el<HTMLButtonElement>('pause-stop');
  private quit = el<HTMLButtonElement>('pause-quit');
  private face = el<HTMLButtonElement>('pause-face');

  constructor(private client: Client) {
    const c = client;
    el<HTMLButtonElement>('pause-button').addEventListener('click', () => this.show());
    this.face.addEventListener('click', () => c.screen.cycleFace());
    el<HTMLButtonElement>('pause-rules').addEventListener('click', () => c.rules.open());
    el<HTMLButtonElement>('pause-options').addEventListener('click', () => c.screen.openOptions());
    el<HTMLButtonElement>('pause-cheats').addEventListener('click', () => c.openCheats());
    this.resume.addEventListener('click', () => this.hide());
    this.toggle.addEventListener('click', () => c.net?.sendPause(!c.state.onlinePaused));
    this.stop.addEventListener('click', () => c.lobby.stopMatch());
    this.quit.addEventListener('click', () => {
      if (c.session) c.lobby.leaveMatch();
      else c.leaveLocalMatch();
    });
  }

  renderButtons(): void {
    const c = this.client;
    this.title.textContent = c.session ? (c.state.onlinePaused ? 'PAUSED' : 'MENU') : 'PAUSED';
    this.resume.textContent = c.session ? 'BACK' : 'RESUME';
    this.toggle.hidden = !c.session?.isHost;
    this.toggle.textContent = c.state.onlinePaused ? 'UNPAUSE' : 'PAUSE MATCH';
    this.stop.hidden = !c.session?.isHost;
    this.quit.textContent = `QUIT TO ${QUIT_TARGET[c.matchOrigin]}`;
  }

  renderFace(): void {
    const face = this.client.settings.options.faceToFace;
    this.face.textContent = `LAYOUT: ${FACE_NAMES[face].toUpperCase()}`;
  }

  show(): void {
    const c = this.client;
    if (!c.state.running || this.isOpen) return;
    this.isOpen = true;
    this.renderButtons();
    this.renderFace();
    this.root.hidden = false;
    c.input.clear();
    if (!c.session) c.sound.stop();
  }

  hide(): void {
    this.reset();
    this.client.state.userPaused = false;
    this.client.input.clear();
  }

  reset(): void {
    this.isOpen = false;
    this.root.hidden = true;
  }
}
