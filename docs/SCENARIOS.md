# Scenarios

The situations the game must support, and the checks that prove each. This is the
acceptance list, not a status report; `docs/NETWORKING.md` records what runs today
and the limits it has.

## Roles

- **public pc** — runs the server and is reachable from outside (a public address,
  or a website or tunnel that forwards to it).
- **laptop** — runs the server but has no public address.
- **phone** — runs no server; it gets the game from someone else.

Every scenario is for two or more devices, up to sixteen tanks, and any device may
drive several local tanks (splitscreen).

"Host" below means the device that runs the authoritative room and orders the
inputs. That may be a phone or a laptop, and it need not be the machine that
serves the page and lists the rooms.

## Three separate things

- **serving** — the page and the socket that carry the lobby.
- **discovery** — how a room is found: an address, a link or QR code, the local
  room list, a LAN scan, or a peer room registered on a server.
- **carrying** — the path the match's inputs take: the server or a peer star.

A scenario that says the code comes from the public pc only moves discovery
there; the match may run somewhere else.

## S1 — laptop and phone in one room

The laptop runs the server. The phone opens the laptop's address, finds the room
in the list and joins. The laptop hosts the room. Server carrier; all traffic on
the LAN.

## S2a — reverse of S1, the phone runs the room, star peer

The laptop runs the server. The phone opens the laptop's address and hosts the
room: its browser runs the authoritative room and fans the match to one WebRTC
edge per joiner. The phone registers the room on the laptop's server; the laptop
finds it in the list and joins. The laptop serves and signals only.

## S3 — reverse of S1, the phone controls the room

The laptop runs the server. The phone opens the laptop's address and becomes the
room host: it drives the lobby (teams, options, start) and can stop the match,
but the laptop's server runs the authoritative room and carries the match. The
laptop finds the room in the list and joins. Server carrier.

## S4 — tunnel

The laptop runs the server, hosts a room and opens a Cloudflare link. A phone
scans the QR code or opens the link and joins. The laptop's own client reaches
`localhost` without the tunnel. Server carrier through the tunnel.

## S5 — public pc

The server runs on the public pc. Phones open its address, join a room and play
through it. Server carrier through the public pc.

## S6a — public discovery, local play, star peer

Phones use the public pc only to list and find the room. They are on one LAN. One
phone hosts the room and fans the match to one WebRTC edge per joiner, all on the
LAN. The public pc lists and signals only.

## S7a — public discovery, peer to peer, star peer

Phones use the public pc only to list and find the room. They are not on a LAN.
One phone hosts the room and fans the match to one direct WebRTC edge per joiner. The public pc lists and signals only.

## S8a — laptop rendezvous, peer to peer, star peer

A laptop shares a Cloudflare link so the phones can find each other. One phone
hosts the room and fans the match to one WebRTC edge per joiner; no server
carries it.

## The lobby

In every scenario each player sees how the game can be run and either picks a way
or gets one chosen. The lobby shows the viable ways, marks the one in use, and
switches when the reachability rules prefer another — a LAN edge over an internet
one, a server on this device over a remote one. The host may override the choice.

## What every scenario must exercise

Run the whole list in every scenario and in every variant. A scenario's `a` and
`b` variants are separate tests with different carriers; both must pass. Do each
at least once with two devices and once with three or more:

- join, leave, rejoin; a device driving two local tanks
- the lobby: names, colours, teams, bot seats, options, ready and force-start
- a full match: inputs every tick, the periodic snapshot broadcast, the hash check
- a cheat the host applies, that every client sees
- pause and resume
- a player stepping out and rejoining from a snapshot
- the host stopping the match, everyone back in the lobby
- reconnect: the server socket drops, the signalling socket drops, and a peer
  edge drops; the room survives each
- resync: force a divergence and confirm a snapshot heals it
- discovery: the room list, a link, a QR code, and a host reload
- the connection panel: the path it shows is the path the data uses

## How a scenario passes

Two browser instances on one machine exchange host candidates, so the peer
variants run automatically there (`e2e/`). The paths that need STUN
(srflx/prflx) and real NATs still need real devices.
