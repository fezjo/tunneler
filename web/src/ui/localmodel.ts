import { clamp } from '../math';
import { COLOR_COUNT, paletteColors } from '../palette';
import { relocateTanks, rosterNames } from '../roster';
import type { Client } from '../client';
import { MAX_PLAYERS, saveSettings } from './settings';
import { copyMatchOptions, setFeatureValue, type SeatRow, type SetupModel, type SetupTank } from './setup';

type LocalClient = Pick<
  Client,
  'roster' | 'settings' | 'aiEnabled' | 'localBotCount' | 'assignLocalTeams' | 'setPlayerName'
>;

export function localSetupModel(client: LocalClient, render: () => void): SetupModel {
  const anyTank = (): boolean => true;
  const totalTanks = (): number => client.roster.players + client.localBotCount();

  const rosterChanged = (): void => {
    client.roster.teams = clamp(client.roster.teams, 2, COLOR_COUNT);
    client.assignLocalTeams();
    render();
  };

  const botRow = (): SeatRow => {
    const max = MAX_PLAYERS - client.roster.players;
    return {
      label: 'GBOT',
      detail: 'rust · in-process duellist',
      hint: 'In-process CPU tanks that fight for position and punish overextension',
      value: client.roster.bots,
      min: 0,
      max,
      set: (count) => {
        client.roster.bots = clamp(count, 0, max);
        rosterChanged();
      },
    };
  };

  return {
    tanks: (): SetupTank[] => {
      const total = totalTanks();
      const teamOf = client.roster.teamOf.slice(0, total);
      const names = rosterNames(client.roster, client.settings.names);
      const colors = paletteColors(client.roster.colorOf, teamOf);
      return Array.from({ length: total }, (_, i) => ({
        key: String(i),
        name: names[i],
        team: teamOf[i] ?? 0,
        color: colors[i],
        isYou: false,
        isHost: false,
        ready: false,
        connected: true,
        locals: 1,
        isBot: i >= client.roster.players,
        badge: i >= client.roster.players ? names[i] : undefined,
      }));
    },
    teamCount: () => client.roster.teams,
    setup: () => client.roster.setup,
    canEdit: () => true,
    available: (id) => id !== 'predictLocal' && id !== 'interpolateRemote',
    mixedLocalTeams: () => new Set(client.roster.teamOf.slice(0, client.roster.players)).size > 1,
    canEditTeamCount: () => true,
    canMove: anyTank,
    canColor: anyTank,
    canName: (tank) => !tank.isBot,
    seatRows: () => [
      {
        label: 'local human',
        detail: 'splitscreen players',
        hint: 'Players sharing this computer',
        value: client.roster.players,
        min: 0,
        max: MAX_PLAYERS - client.localBotCount(),
        set: (count) => {
          const from = client.roster.players;
          const to = clamp(count, 0, MAX_PLAYERS - client.localBotCount());
          if (to !== from) relocateTanks(client.roster, client.localBotCount(), from, to);
          client.roster.players = to;
          rosterChanged();
        },
      },
      ...(client.aiEnabled ? [botRow()] : []),
    ],
    setName: (key, name) => {
      client.setPlayerName(Number(key), name);
    },
    setTeam: (key, team) => {
      client.roster.teamOf[Number(key)] = team;
      render();
    },
    setTeamCount: (count) => {
      client.roster.teams = clamp(count, 2, COLOR_COUNT);
      client.assignLocalTeams();
      render();
    },
    randomize: () => {
      const order = Array.from({ length: totalTanks() }, (_, i) => i);
      for (let i = order.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [order[i], order[j]] = [order[j], order[i]];
      }
      const offset = Math.floor(Math.random() * client.roster.teams);
      order.forEach((tank, rank) => {
        client.roster.teamOf[tank] = (rank + offset) % client.roster.teams;
      });
      render();
    },
    setColor: (key, color) => {
      client.roster.colorOf[Number(key)] = color;
      render();
    },
    recolorTeam: (team) => {
      for (let i = 0; i < totalTanks(); i++) {
        if ((client.roster.teamOf[i] ?? 0) === team) client.roster.colorOf[i] = undefined;
      }
      render();
    },
    setOption: (id, value) => {
      setFeatureValue(client.roster.setup, id, value);
      copyMatchOptions(client.settings.options, client.roster.setup);
      saveSettings(client.settings);
      render();
    },
    setSeed: (value) => {
      client.roster.setup.seed = value >>> 0;
      render();
    },
  };
}
