import { clamp } from '../math';
import { AUTO_COLOR, paletteColors } from '../palette';
import { Driver } from '../proto/tunneler';
import type { Client } from '../client';
import { MAX_PLAYERS } from './settings';
import { defaultSetup, setFeatureValue, type MatchSetup, type SeatRow, type SetupModel, type SetupTank } from './setup';

export interface EntrantInfo {
  name: string;
  language: string;
  available: boolean;
  path?: string;
  command?: string;
  error?: string;
}

export const GOODBOY: EntrantInfo = { name: 'goodboy', language: 'rust', available: true };

/// The catalog name of a seat: the in-process bot's, or the external entry's.
export function seatSource(seat: { driver: Driver; source: string }): string {
  return seat.driver === Driver.DRIVER_GOODBOY ? GOODBOY.name : seat.source;
}

export function aiSeat(name: string): boolean {
  return name === GOODBOY.name;
}

/// The catalog names behind the room's computer seats, in slot order.
export function seatSources(seats: { driver: Driver; source: string }[]): string[] {
  return seats.map(seatSource);
}

/// A tank key is a player's `id:slot`, or `bot:index` for an AI seat.
function parseTankKey(key: string): { bot: boolean; id: number; slot: number } {
  if (key.startsWith('bot:')) return { bot: true, id: Number(key.slice(4)), slot: 0 };
  const [id, slot] = key.split(':').map(Number);
  return { bot: false, id, slot };
}

type OnlineClient = Pick<
  Client,
  'session' | 'net' | 'settings' | 'aiEnabled' | 'locals' | 'predictLocal' | 'setPlayerName'
>;

interface OnlineModelDeps {
  client: OnlineClient;
  render: () => void;
  catalog: () => EntrantInfo[];
  pendingSeats: { names: string[] | null };
  rememberSeats: (names: string[]) => void;
}

export function onlineSetupModel({
  client,
  render,
  catalog,
  pendingSeats,
  rememberSeats,
}: OnlineModelDeps): SetupModel {
  const lobbyState = () => client.session?.lobbyState;
  const isHost = (): boolean => client.session?.isHost ?? false;
  const peerRoom = (): boolean => client.session?.peerRoom ?? false;
  const serverAI = (): boolean => client.session?.serverAI ?? true;
  const detached = (): boolean => client.session?.detached ?? false;

  const canTouchTank = (tank: SetupTank): boolean => (tank.isBot ? isHost() : tank.isYou || isHost());

  const editTank = (key: string, patch: { team?: number; color?: number }): void => {
    const { bot, id, slot } = parseTankKey(key);
    if (bot) {
      const seat = lobbyState()?.bots[id];
      if (seat) client.net?.configureBot(id, patch.team ?? seat.team, patch.color ?? seat.color);
      return;
    }
    const player = lobbyState()?.players.find((p) => p.id === id);
    if (!player) return;
    const teams = player.teams.slice();
    const colors = player.colors.slice();
    if (patch.team !== undefined) teams[slot] = patch.team;
    if (patch.color !== undefined) colors[slot] = patch.color;
    client.net?.setConfigure(teams, colors, id);
  };

  const setOptions = (options: MatchSetup): void => {
    const state = lobbyState();
    if (!state) return;
    state.options = options;
    render();
    client.net?.setOptions(options);
  };

  const humanRow = (humans: number, seatCount: number, mine: number): SeatRow => {
    const max = Math.max(0, MAX_PLAYERS - (humans - mine) - seatCount);
    return {
      label: 'local human',
      detail: 'tanks this client drives',
      hint: 'Tanks this client drives; the other players own their own rows',
      value: mine,
      min: 0,
      max,
      set: (count) => {
        const next = clamp(count, 0, max);
        const names = client.settings.names;
        const me = lobbyState()?.players.find((p) => p.id === client.net?.you);
        const was = me?.locals ?? 0;
        if (me) {
          for (let k = was; k < next; k++) me.names[k] = names[k];
          me.names.length = next;
          me.teams.length = next;
          me.colors.length = next;
          me.locals = next;
        }
        client.locals = next;
        render();
        client.net?.setLocals(next);
        for (let k = was; k < next; k++) client.net?.setName(names[k], k);
      },
    };
  };

  const entrantRow = (entrant: EntrantInfo, seats: string[], humans: number): SeatRow => {
    const value = seats.filter((name) => name === entrant.name).length;
    const others = seats.length - value;
    // A detached host can only resize the running match's in-process bots.
    const canResize = !detached() || aiSeat(entrant.name);
    const editable = isHost() && entrant.available && canResize;
    const max = Math.max(0, MAX_PLAYERS - humans - others);
    const file = entrant.path?.split('/').pop();
    return {
      label: entrant.name === 'goodboy' ? 'GBOT' : entrant.name,
      detail: entrant.available
        ? `${entrant.language} · ${file ?? 'in-process'}`
        : `${entrant.language} · unavailable`,
      hint: [
        `${entrant.name} · ${entrant.language}`,
        entrant.path
          ? `source: ${entrant.path}`
          : peerRoom()
            ? 'in-process bot; a browser-hosted room cannot spawn processes'
            : 'in-process bot; sees the whole map',
        entrant.command ? `run: ${entrant.command}` : '',
        entrant.error ? `error: ${entrant.error}` : '',
      ]
        .filter(Boolean)
        .join('\n'),
      value,
      min: editable ? 0 : value,
      max: editable ? max : value,
      set: (count) => {
        if (!editable) return;
        const next = clamp(count, 0, max);
        if (detached()) {
          client.net?.setBots(next);
          return;
        }
        const names = [...seats];
        for (let i = value; i < next; i++) names.push(entrant.name);
        for (let i = next; i < value; i++) names.splice(names.lastIndexOf(entrant.name), 1);
        pendingSeats.names = names;
        rememberSeats(names);
        render();
        client.net?.setEntrants(names);
      },
    };
  };

  const availableEntrants = (): EntrantInfo[] => {
    if (peerRoom()) {
      if (!client.aiEnabled) return [];
      return [GOODBOY];
    }
    if (catalog().length > 0) return catalog().filter((entry) => serverAI() || !aiSeat(entry.name));
    return serverAI() ? [GOODBOY] : [];
  };

  return {
    tanks: (): SetupTank[] => {
      const out: SetupTank[] = [];
      const state = lobbyState();
      if (!state) return out;
      const connected = state.players.filter((p) => p.connected);
      const teams = [
        ...connected.flatMap((p) => Array.from({ length: p.locals }, (_, k) => p.teams[k] ?? 0)),
        ...state.bots.map((b) => b.team),
      ];
      const hues = [
        ...connected.flatMap((p) => Array.from({ length: p.locals }, (_, k) => p.colors[k])),
        ...state.bots.map((b) => b.color),
      ];
      const colors = paletteColors(hues, teams);
      let tank = 0;
      for (const p of connected) {
        for (let k = 0; k < p.locals; k++) {
          out.push({
            key: `${p.id}:${k}`,
            name: p.names[k] ?? '',
            team: p.teams[k] ?? 0,
            color: colors[tank++],
            isYou: p.id === client.net?.you,
            isHost: p.id === state.host,
            ready: p.ready,
            connected: p.connected,
            locals: p.locals,
            isBot: false,
          });
        }
      }
      state.bots.forEach((seat, n) => {
        out.push({
          key: `bot:${n}`,
          name: seat.name,
          team: seat.team,
          color: colors[tank++],
          isYou: false,
          isHost: false,
          ready: true,
          connected: true,
          locals: 1,
          isBot: true,
          badge: seat.name,
        });
      });
      return out;
    },
    teamCount: () => lobbyState()?.teams ?? 2,
    setup: () => lobbyState()?.options ?? defaultSetup(),
    canEdit: isHost,
    available: (id) => (id === 'interpolateRemote' ? !client.predictLocal() : true),
    mixedLocalTeams: () =>
      (lobbyState()?.players ?? []).some(
        (p) =>
          p.connected && new Set(Array.from({ length: p.locals }, (_, k) => p.teams[k] ?? 0)).size > 1,
      ),
    canEditTeamCount: () => isHost() && !detached(),
    canMove: canTouchTank,
    canColor: canTouchTank,
    canName: (tank) => !tank.isBot && (tank.isYou || isHost()),
    setColor: (key, color) => editTank(key, { color }),
    recolorTeam: (team) => {
      const state = lobbyState();
      if (!state || !isHost()) return;
      for (const p of state.players) {
        if (!p.connected) continue;
        const colors = p.colors.slice();
        let touched = false;
        for (let k = 0; k < p.locals; k++) {
          if ((p.teams[k] ?? -1) === team) {
            colors[k] = AUTO_COLOR;
            touched = true;
          }
        }
        if (touched) client.net?.setConfigure(p.teams, colors, p.id);
      }
      state.bots.forEach((seat, index) => {
        if (seat.team === team) client.net?.configureBot(index, team, AUTO_COLOR);
      });
    },
    setName: (key, name) => {
      const { id, slot } = parseTankKey(key);
      if (id === client.net?.you) client.setPlayerName(slot, name);
      else client.net?.setName(name, slot, id);
    },
    seatRows: () => {
      const state = lobbyState();
      if (!state) return [];
      const connected = state.players.filter((p) => p.connected);
      const humans = connected.reduce((n, p) => n + p.locals, 0);
      const seats = pendingSeats.names ?? seatSources(state.bots);
      const mine = connected.find((p) => p.id === client.net?.you)?.locals ?? 0;
      const rows: SeatRow[] = detached() ? [] : [humanRow(humans, seats.length, mine)];
      for (const entrant of availableEntrants()) rows.push(entrantRow(entrant, seats, humans));
      return rows;
    },
    setTeam: (key, team) => editTank(key, { team }),
    setTeamCount: (count) => {
      const state = lobbyState();
      if (state) {
        state.teams = count;
        render();
      }
      client.net?.setTeamCount(count);
    },
    randomize: () => client.net?.randomizeTeams(),
    makeHost: (tank) => client.net?.setHost(parseTankKey(tank.key).id),
    setOption: (id, value) => {
      const state = lobbyState();
      if (!state) return;
      const options = { ...state.options };
      setFeatureValue(options, id, value);
      setOptions(options);
    },
    setSeed: (value) => {
      const state = lobbyState();
      if (state) setOptions({ ...state.options, seed: value >>> 0 });
    },
  };
}
