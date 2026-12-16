import type { Client } from './client';

function isInteractive(): boolean {
  return isTextField() || document.activeElement instanceof HTMLButtonElement;
}

function isTextField(): boolean {
  const el = document.activeElement;
  return (
    el instanceof HTMLInputElement ||
    el instanceof HTMLSelectElement ||
    el instanceof HTMLTextAreaElement
  );
}

export function installKeys(c: Client): void {
  window.addEventListener('keydown', (e) => onKeyDown(c, e));
  window.addEventListener('keydown', (e) => onCheatKey(c, e), true);
}

function onCheatKey(c: Client, e: KeyboardEvent): void {
  if (!c.settings.options.probojUi) return;
  if (
    (!c.state.running && !c.replays.visible) ||
    c.palette.isOpen ||
    c.screen.optionsMenu.isOpen ||
    c.rules.visible
  ) {
    return;
  }
  if (c.session?.detached || isTextField()) return;
  const tankKey = c.settings.bindings
    .slice(0, c.locals)
    .some((binding) => Object.values(binding).includes(e.code));
  if (tankKey) return;
  const binding = c.settings.cheatKeys.find(
    (candidate) => candidate.code === e.code && candidate.target !== '',
  );
  if (!binding) return;
  const heldModifier = e.ctrlKey || e.metaKey || e.altKey;
  if (heldModifier && !/^(Control|Alt|Meta)/.test(e.code)) return;
  if (e.repeat) {
    e.preventDefault();
    e.stopPropagation();
    return;
  }
  if (!c.palette.runBound(binding.target, binding.value.trim())) return;
  e.preventDefault();
  e.stopPropagation();
}

function onKeyDown(c: Client, e: KeyboardEvent): void {
  if (c.replays.visible) {
    if (e.code === 'Backquote') {
      e.preventDefault();
      c.palette.toggle();
    } else if (e.code === 'Escape') {
      e.preventDefault();
      c.replays.close();
    }
    return;
  }
  if (c.rules.visible) {
    if (e.code === 'Escape') {
      e.preventDefault();
      c.rules.close();
    }
    return;
  }
  if (e.code === 'Backquote') {
    if (!c.state.running || c.pause.isOpen) return;
    e.preventDefault();
    c.palette.toggle();
    return;
  }
  if (c.palette.isOpen) return;
  if (c.screen.optionsMenu.isOpen) return;
  if (c.session?.detached) return;
  if (e.code === 'Escape') {
    if (c.pause.isOpen) c.pause.hide();
    else if (c.state.running) c.pause.show();
    else if (!c.menu.hidden) return;
    else c.showMenu();
    return;
  }
  if (e.code !== 'Enter' && e.code !== 'Space') return;
  if (isInteractive()) return;
  if (!c.state.running && !c.menu.hidden) {
    e.preventDefault();
    c.match.startClassic();
  } else if (!c.over.hidden) {
    e.preventDefault();
    c.match.showFinalStats();
  } else if (c.match.finalStats && c.roundScreen.visible) {
    e.preventDefault();
    c.match.dismissFinalStats();
  }
}
