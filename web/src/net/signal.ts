import { signalWs, wsBaseUrl } from './server';

/// A frame from the signalling relay: presence (`id`/`peers_ids`/`peer`), or a
/// targeted handshake carrying `from`.
export interface SignalFrame {
  id?: number;
  peers_ids?: number[];
  peer?: boolean;
  from?: number;
  pid?: number;
  locals?: number;
  token?: string;
  sdp?: RTCSessionDescriptionInit;
  candidate?: RTCIceCandidateInit;
}

interface SignalHandlers {
  /// A peer is present in the room, by its signalling id.
  peer: (id: number) => void;
  /// A targeted frame from a peer.
  handshake: (from: number, frame: SignalFrame) => void;
  open?: () => void;
  error?: () => void;
  close?: () => void;
}

/// The relay's presence and targeted-frame channel for one room. A connection
/// gets an id; `send` addresses one peer, and presence names the others.
export class SignalSocket {
  selfId = 0;
  private ws: WebSocket | null = null;

  constructor(
    private room: string,
    private handlers: SignalHandlers,
    private base?: string,
  ) {}

  connect(): void {
    const ws = new WebSocket(
      `${this.base ? wsBaseUrl(this.base) : signalWs()}/signal?room=${encodeURIComponent(this.room)}`,
    );
    this.ws = ws;
    ws.onmessage = (e) => this.dispatch(e.data as string);
    ws.onopen = () => this.handlers.open?.();
    ws.onerror = () => this.handlers.error?.();
    ws.onclose = () => {
      if (this.ws === ws) this.handlers.close?.();
    };
  }

  send(to: number, payload: object): void {
    if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify({ to, ...payload }));
  }

  close(): void {
    this.ws?.close();
    this.ws = null;
  }

  private dispatch(text: string): void {
    let frame: SignalFrame;
    try {
      frame = JSON.parse(text) as SignalFrame;
    } catch {
      return;
    }
    if (frame.from !== undefined) {
      this.handlers.handshake(frame.from, frame);
      return;
    }
    if (frame.id !== undefined && frame.peers_ids) {
      this.selfId = frame.id;
    }
    for (const id of frame.peer ? [frame.id!] : (frame.peers_ids ?? [])) this.handlers.peer(id);
  }
}
