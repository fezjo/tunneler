import type { Client } from './client';
import { LatencyBoard } from './latency';
import { RoomMove } from './net/move';
import type { LobbyState, NetEvents, Transport } from './net/net';
import { Reconnect } from './reconnect';

export class OnlineSession {
  net: Transport | null = null;
  netEvents: NetEvents | null = null;
  peerRoom = false;
  currentRoom = '';
  lobbyState: LobbyState | null = null;
  detached = false;
  namesSent = false;
  serverAI = true;
  readonly reconnect = new Reconnect();
  readonly move = new RoomMove(this);
  readonly latency = new LatencyBoard(this);

  constructor(
    readonly client: Client,
    public isHost: boolean,
  ) {}

  close(): void {
    this.move.close();
    this.net?.close();
    this.net = null;
  }
}
