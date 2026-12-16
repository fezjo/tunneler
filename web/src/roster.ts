import { botNames } from './names.ts';
import { AUTO_COLOR, hueOf, paletteColors } from './palette.ts';
import { Driver, type Config } from './proto/tunneler.ts';
import type { MatchSetup } from './ui/setup.ts';

export interface LocalRoster {
  setup: MatchSetup;
  players: number;
  bots: number;
  teams: number;
  teamOf: number[];
  colorOf: (number | undefined)[];
}

export function relocateTanks(r: LocalRoster, bots: number, from: number, to: number): void {
  const kept = Math.min(from, to);
  const nextTeams = r.teamOf.slice(0, kept);
  const nextColors = r.colorOf.slice(0, kept);
  for (let i = kept; i < to; i++) {
    nextTeams.push(-1);
    nextColors.push(undefined);
  }
  for (let i = 0; i < bots; i++) {
    nextTeams.push(r.teamOf[from + i] ?? -1);
    nextColors.push(r.colorOf[from + i]);
  }
  r.teamOf = nextTeams;
  r.colorOf = nextColors;
}

export function assignTeams(r: LocalRoster, bots: number): void {
  const total = r.players + bots;
  const counts = Array<number>(r.teams).fill(0);
  const unassigned = (team: number | undefined) => team === undefined || team < 0 || team >= r.teams;
  for (let i = 0; i < total; i++) {
    if (!unassigned(r.teamOf[i])) counts[r.teamOf[i]]++;
  }
  for (let i = 0; i < total; i++) {
    if (unassigned(r.teamOf[i])) {
      const pick = counts.indexOf(Math.min(...counts));
      r.teamOf[i] = pick;
      counts[pick]++;
    }
  }
  r.teamOf.length = total;
  r.colorOf.length = total;
}

export function rosterNames(r: LocalRoster, playerNames: string[]): string[] {
  const humans = playerNames.slice(0, r.players);
  return [...humans, ...botNames(r.bots, humans)];
}

export function rosterConfig(r: LocalRoster): Config {
  const tanks = r.players + r.bots;
  const teamOf = r.teamOf.slice(0, tanks);
  return {
    rules: { ...r.setup, seed: r.setup.seed >>> 0 },
    teams: r.teams,
    teamOfTank: teamOf,
    drivers: [
      ...Array<Driver>(r.players).fill(Driver.DRIVER_HUMAN),
      ...Array<Driver>(r.bots).fill(Driver.DRIVER_GOODBOY),
    ],
    colors: paletteColors(r.colorOf, teamOf),
  };
}

export function rosterFromConfig(config: Config): LocalRoster {
  const tanks = Math.max(config.teamOfTank.length, config.colors.length, config.teams);
  const bots = config.drivers.slice(0, tanks).filter((d) => d === Driver.DRIVER_GOODBOY).length;
  const teamOf = Array.from({ length: tanks }, (_, i) => config.teamOfTank[i] ?? i);
  return {
    setup: { ...config.rules! },
    players: tanks - bots,
    bots,
    teams: Math.max(1, config.teams, ...teamOf.map((team) => team + 1)),
    teamOf,
    colorOf: Array.from({ length: tanks }, (_, i) => {
      const color = config.colors[i];
      return color === undefined || color === AUTO_COLOR ? undefined : hueOf(color);
    }),
  };
}
