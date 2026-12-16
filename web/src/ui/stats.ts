import { colorHex, playerHex } from '../palette';
import { cumulative, sumTeam } from './roundtable';
import { matchState, TANK_STRIDE, TANK_TEAM } from '../wire';
import { teamSlot } from '../tanks';
import type { Game } from '../wasm/pkg/tunneler_wasm.js';
import { rulesOf } from '../rules';

/// A tank's status colour: its chosen palette hue, or the caller's fallback for
/// a tank that kept its automatic team colour.
function chosenHex(colors: number[], p: number, fallback: () => string): string {
  const chosen = colors[p];
  return chosen === undefined ? fallback() : colorHex(chosen);
}

export function statsLine(game: Game, label: string, names: string[], colors: number[]): string {
  const state = matchState(game);
  const stats = game.stats();
  const tanks = game.tank_data();
  const tankHex = (p: number): string =>
    chosenHex(colors, p, () => playerHex(tanks[p * TANK_STRIDE + TANK_TEAM], teamSlot(tanks, p)));
  const teamHex = (team: number): string => {
    for (let p = 0; p * TANK_STRIDE < tanks.length; p++) {
      if (tanks[p * TANK_STRIDE + TANK_TEAM] === team) return tankHex(p);
    }
    return playerHex(team, 0);
  };

  const parts: string[] = [];
  if (label) parts.push(escapeHtml(label));
  parts.push(`round ${state.round + 1}`);
  const wins = state.wins.map((w, team) => `<span style="color:${teamHex(team)}">${w}</span>`);
  parts.push(`wins ${wins.join('-')}`);
  if (rulesOf(game).respawnsPerTeam > 0) {
    const left = Array.from(game.respawns_left());
    const shown = left.map((r, team) => `<span style="color:${teamHex(team)}">${r}</span>`);
    parts.push(`respawns ${shown.join('-')}`);
  }
  for (let p = 0; p < tanks.length / TANK_STRIDE; p++) {
    const line = cumulative(stats, p, 0);
    const name = escapeHtml((names[p] || `P${p + 1}`).slice(0, 3));
    const entry = names[p] ? `P${p + 1} ${name}` : name;
    parts.push(`<span style="color:${tankHex(p)}">${entry} ${line.kills}k ${line.assists}a ${line.deaths}d</span>`);
  }
  if (state.over) parts.push('match over');
  return parts.join(' | ');
}

export function overScreen(
  game: Game,
  names: string[],
  colors: number[],
): { title: string; stats: string } {
  const wins = matchState(game).wins;
  const rules = rulesOf(game);
  const winner = wins.findIndex((w) => w >= rules.roundsToWin);
  const stats = Array.from(game.stats());
  const tanks = game.tank_data();
  const teamSlots = new Map<number, number[]>();
  for (let i = 0; i < tanks.length / TANK_STRIDE; i++) {
    const team = tanks[i * TANK_STRIDE + TANK_TEAM];
    const list = teamSlots.get(team);
    if (list) list.push(i);
    else teamSlots.set(team, [i]);
  }
  const members = (team: number): number[] => teamSlots.get(team) ?? [];
  const label = (team: number): string => {
    const names_ = members(team).map((i) => names[i]).filter(Boolean);
    return names_.length > 0 ? names_.join(' & ') : `TEAM ${team + 1}`;
  };
  const title = (team: number): string =>
    members(team).length > 1 ? `TEAM ${team + 1} WINS` : `${label(team)} WINS`;
  const rows = wins.map((w, team) => {
    const total = sumTeam(members(team).map((i) => cumulative(stats, i, w)));
    const first = members(team)[0];
    const color =
      first === undefined
        ? playerHex(team, 0)
        : chosenHex(colors, first, () => playerHex(team, 0));
    const parts = [`wins ${w}`, `kills ${total.kills}`, `assists ${total.assists}`, `deaths ${total.deaths}`];
    if (rules.mines) {
      parts.push(`mine hits ${total.mineHits}`, `mine triggers ${total.mineTriggers}`, `mines ${total.mines}`);
    }
    parts.push(`hits ${total.hits}`, `shots ${total.shots}`, `tunnel ${total.tunnel}`, `moved ${total.moved}`);
    return `<p><b style="color:${color}">${escapeHtml(label(team))}</b> &nbsp; ${parts.join(' &middot; ')}</p>`;
  });
  return {
    title: winner >= 0 ? title(winner) : 'MATCH OVER',
    stats: rows.join(''),
  };
}

function escapeHtml(s: string): string {
  return s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!);
}

