import { Latency, newConnection, sampleConnection, watchConnection, type ConnectionInfo } from './rtc';
import { shapeDown, shapeUp } from './shape';
import type { SignalFrame } from './signal';

interface PeerLinkOptions {
  /// The data channel's label: 'game' for the peer carrier.
  label: string;
  /// Whether this link offers (creates the channel) or answers (awaits one).
  offerer: boolean;
  /// The fields every offer and answer this link sends carries, beyond the SDP.
  extra: () => SignalFrame;
  /// Send one signalling frame to this link's far end.
  signal: (link: PeerLink, frame: SignalFrame) => void;
  /// The channel opened; the carrier seats, routes or restarts from here.
  open: (link: PeerLink) => void;
  /// Data arrived on the channel.
  message: (link: PeerLink, data: any) => void;
  /// The connection failed or its channel closed.
  dropped: (link: PeerLink) => void;
}

/**
 * One WebRTC edge: a peer connection, a single named data channel, the
 * offer/answer/candidate handshake and the round-trip sampling. A carrier
 * supplies where signalling goes, what its frames carry, and what an open
 * channel or a drop means for its routing and last-writer rules.
 */
export class PeerLink {
  readonly pc: RTCPeerConnection;
  channel: RTCDataChannel | null = null;
  conn: ConnectionInfo | null = null;
  latency = new Latency();
  private pending: RTCIceCandidateInit[] = [];
  private lastOffer = '';
  private answer: RTCSessionDescriptionInit | null = null;
  private chain: Promise<void> = Promise.resolve();

  constructor(
    readonly id: number,
    ice: RTCIceServer[],
    private opts: PeerLinkOptions,
  ) {
    this.pc = newConnection(ice);
    watchConnection(
      this.pc,
      (candidate) => opts.signal(this, { candidate }),
      () => opts.dropped(this),
    );
    if (opts.offerer) this.attach(this.pc.createDataChannel(opts.label));
    else this.pc.ondatachannel = (e) => this.attach(e.channel);
  }

  private attach(channel: RTCDataChannel): void {
    const previous = this.channel;
    if (previous && previous !== channel) {
      previous.onmessage = null;
      previous.onopen = null;
      previous.onclose = null;
    }
    channel.binaryType = 'arraybuffer';
    channel.onmessage = (e) => {
      const data = e.data;
      shapeDown(size(data), () => {
        if (this.channel === channel) this.opts.message(this, data);
      });
    };
    channel.onopen = () => {
      if (this.channel === channel) this.opts.open(this);
    };
    channel.onclose = () => {
      if (this.channel === channel) this.opts.dropped(this);
    };
    this.channel = channel;
  }

  async offer(): Promise<void> {
    await this.pc.setLocalDescription(await this.pc.createOffer());
    this.send({ sdp: this.pc.localDescription?.toJSON() });
  }

  handshake(frame: SignalFrame): Promise<void> {
    this.chain = this.chain.then(() => this.apply(frame)).catch((err) => console.error(err));
    return this.chain;
  }

  private async apply(frame: SignalFrame): Promise<void> {
    if (frame.sdp?.type === 'offer') {
      if (frame.sdp.sdp === this.lastOffer) {
        if (this.answer) this.send({ sdp: this.answer });
        return;
      }
      this.lastOffer = frame.sdp.sdp ?? '';
      if (this.pc.signalingState !== 'stable') {
        await this.pc.setLocalDescription({ type: 'rollback' }).catch(() => {});
      }
      await this.pc.setRemoteDescription(frame.sdp);
      await this.pc.setLocalDescription(await this.pc.createAnswer());
      this.answer = this.pc.localDescription?.toJSON() ?? null;
      this.send({ sdp: this.answer ?? undefined });
      await this.flushCandidates();
    } else if (frame.sdp?.type === 'answer') {
      if (this.pc.signalingState !== 'have-local-offer') return;
      await this.pc.setRemoteDescription(frame.sdp);
      await this.flushCandidates();
    } else if (frame.candidate) {
      if (!this.pc.remoteDescription) this.pending.push(frame.candidate);
      else await this.pc.addIceCandidate(frame.candidate).catch(() => {});
    }
  }

  private async flushCandidates(): Promise<void> {
    for (const candidate of this.pending.splice(0)) {
      await this.pc.addIceCandidate(candidate).catch(() => {});
    }
  }

  async sample(): Promise<void> {
    this.conn = await sampleConnection(this.pc, this.latency);
  }

  close(): void {
    this.pc.onicecandidate = null;
    this.pc.onconnectionstatechange = null;
    this.pc.ondatachannel = null;
    this.pending.length = 0;
    this.answer = null;
    this.chain = Promise.resolve();
    if (this.channel) {
      this.channel.onmessage = null;
      this.channel.onopen = null;
      this.channel.onclose = null;
      this.channel = null;
    }
    this.pc.close();
  }

  private send(payload: SignalFrame): void {
    this.opts.signal(this, { ...this.opts.extra(), ...payload });
  }
}

export function sendShaped(
  channel: RTCDataChannel | null,
  data: string | Uint8Array<ArrayBuffer>,
): boolean {
  if (channel?.readyState !== 'open') return false;
  try {
    return shapeUp(size(data), () => {
      if (channel.readyState === 'open') sendChannel(channel, data);
    });
  } catch {
    return false;
  }
}

function size(data: string | ArrayBuffer | ArrayBufferView): number {
  return typeof data === 'string' ? data.length : data.byteLength;
}

function sendChannel(channel: RTCDataChannel, data: string | Uint8Array<ArrayBuffer>): void {
  // `send` is overloaded, so the union needs narrowing.
  if (typeof data === 'string') {
    channel.send(data);
  } else {
    channel.send(data);
  }
}
