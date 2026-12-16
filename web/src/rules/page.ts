import { loadSettings, saveSettings } from '../ui/settings';
import { renderRules } from './render';

const params = new URLSearchParams(location.search);
const settings = loadSettings();
let lang = params.get('lang') === 'sk' ? 1 : params.get('lang') === 'en' ? 0 : settings.options.rulesLang;
const proboj = params.get('proboj') === '1' || settings.options.probojUi;
const body = document.getElementById('rules-body')!;
const en = document.getElementById('rules-en')!;
const sk = document.getElementById('rules-sk')!;

function render(): void {
  renderRules(body, lang, proboj);
  en.setAttribute('aria-pressed', String(lang === 0));
  sk.setAttribute('aria-pressed', String(lang === 1));
}

for (const [button, value] of [
  [en, 0],
  [sk, 1],
] as const) {
  button.addEventListener('click', () => {
    lang = value;
    settings.options.rulesLang = value;
    saveSettings(settings);
    const url = new URL(location.href);
    url.searchParams.set('lang', value === 1 ? 'sk' : 'en');
    history.replaceState(null, '', url);
    render();
  });
}

render();
