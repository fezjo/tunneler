import { SIM } from './wire.ts';

export const MAX_NAME = SIM.maxName;

const PLAYER_NAMES = [
  'DIGGER',
  'MOLE',
  'GUNNER',
  'SAPPER',
  'BULLDOZER',
  'ROCKET',
  'TANK',
  'SHELL',
  'TRENCH',
  'BUNKER',
  'GRAVEL',
  'PEBBLE',
  'BOULDER',
  'CRATER',
  'BLAST',
  'SHOVEL',
  'PICKAXE',
  'DYNAMITE',
  'GRENADE',
  'MORTAR',
  'HOWITZER',
  'CANNON',
  'TURRET',
  'ARMOR',
  'TRACKS',
  'TREAD',
  'BARREL',
  'MUZZLE',
  'RICOCHET',
  'BULLET',
  'SHOT',
  'POWDER',
];

/// `count` distinct random names.
export function defaultNames(count: number): string[] {
  const names = [...PLAYER_NAMES];
  for (let i = names.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [names[i], names[j]] = [names[j], names[i]];
  }
  return names.slice(0, count);
}

export function cleanName(name: string, fallback: string): string {
  return name.trim().slice(0, MAX_NAME) || fallback;
}

function numberedNames(base: string, count: number, taken: string[]): string[] {
  const used = new Set(taken);
  return Array.from({ length: count }, () => {
    for (let i = 1; ; i++) {
      const name = i === 1 ? base : `${base}-${i}`;
      if (!used.has(name)) {
        used.add(name);
        return name;
      }
    }
  });
}

/// Names for AI tanks, in slot order.
export function botNames(count: number, taken: string[] = []): string[] {
  return numberedNames('GBOT', count, taken);
}

/// The slot a player token names: `1`, `p1`, a full name, or a prefix of one.
/// Returns an error message when it names no player or several.
export function playerSlot(names: string[], tanks: number, token: string): number | string {
  const key = token.trim().toLowerCase();
  const numbered = /^p?(\d+)$/.exec(key);
  if (numbered) {
    const slot = Number(numbered[1]) - 1;
    return slot >= 0 && slot < tanks ? slot : `no player ${token}`;
  }
  const exact = names.flatMap((name, slot) => (name.toLowerCase() === key ? [slot] : []));
  if (exact.length === 1) return exact[0];
  const matches = names.flatMap((name, slot) => (name.toLowerCase().startsWith(key) ? [slot] : []));
  if (matches.length === 1) return matches[0];
  if (matches.length === 0) return `no player starts with "${token}"`;
  return `"${token}" matches ${matches.map((slot) => names[slot] || `P${slot + 1}`).join(', ')}`;
}
