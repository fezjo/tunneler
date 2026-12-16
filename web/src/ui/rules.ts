import { renderRules } from '../rules/render';
import { saveSettings } from './settings';
import { el } from './setup';
import type { Client } from '../client';

export class RulesScreen {
  private root = el<HTMLDivElement>('rules');
  private body = el<HTMLDivElement>('rules-body');
  private en = el<HTMLButtonElement>('rules-en');
  private sk = el<HTMLButtonElement>('rules-sk');
  private page = el<HTMLAnchorElement>('rules-page');

  constructor(private client: Client) {
    const closeButton = el<HTMLButtonElement>('rules-close');
    this.en.addEventListener('click', () => this.setLang(0));
    this.sk.addEventListener('click', () => this.setLang(1));
    closeButton.addEventListener('click', () => this.close());
  }

  get visible(): boolean {
    return !this.root.hidden;
  }

  open(): void {
    this.root.hidden = false;
    this.render();
  }

  close(): void {
    this.root.hidden = true;
  }

  refresh(): void {
    if (this.visible) this.render();
  }

  private setLang(lang: number): void {
    this.client.settings.options.rulesLang = lang;
    saveSettings(this.client.settings);
    this.render();
  }

  private render(): void {
    const lang = this.client.settings.options.rulesLang;
    const proboj = this.client.settings.options.probojUi;
    renderRules(this.body, lang, proboj);
    this.en.setAttribute('aria-pressed', String(lang === 0));
    this.sk.setAttribute('aria-pressed', String(lang === 1));
    this.page.href = `./rules.html?lang=${lang === 1 ? 'sk' : 'en'}${proboj ? '&proboj=1' : ''}`;
    this.body.scrollTop = 0;
  }
}
