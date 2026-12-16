//! End-to-end test over a real WebSocket: two clients join a room, ready up,
//! and receive the same authoritative input stream.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::timeout;
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};
use tunneler_net::server::Server;
use tunneler_proto::{decode_server, encode, pb};

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

async fn start_server() -> String {
    static SERVERS: AtomicU32 = AtomicU32::new(0);
    let id = SERVERS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("tunneler-ws-{}-{id}", std::process::id()));
    start_server_at(dir).await
}

async fn start_server_at(recordings: PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = Server::new(PathBuf::from("/nonexistent"), recordings, 0, addr.ip());
    tokio::spawn(async move {
        let app = server.router();
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("127.0.0.1:{}", addr.port())
}

async fn connect_room(addr: &str, room: &str, host: bool) -> Socket {
    let host = if host { "&host=1" } else { "" };
    let (ws, _) = connect_async(format!("ws://{addr}/ws?room={room}{host}"))
        .await
        .unwrap();
    ws
}

fn client(kind: pb::client_message::Kind) -> pb::ClientMessage {
    pb::ClientMessage { kind: Some(kind) }
}

fn input(buttons: &[u32]) -> pb::ClientMessage {
    client(pb::client_message::Kind::Input(pb::Input {
        buttons: buttons.to_vec(),
        tick: 0,
    }))
}

fn configure(player: u32, teams: &[u32], colors: &[u32]) -> pb::ClientMessage {
    client(pb::client_message::Kind::Configure(pb::Configure {
        teams: teams.to_vec(),
        colors: colors.to_vec(),
        player,
    }))
}

async fn send(ws: &mut Socket, msg: pb::ClientMessage) {
    ws.send(Message::Binary(encode(&msg).into())).await.unwrap();
}

/// Reads messages until one matches `pick`, ignoring the rest.
async fn recv(
    ws: &mut Socket,
    mut pick: impl FnMut(&pb::ServerMessage) -> bool,
) -> pb::ServerMessage {
    timeout(Duration::from_secs(5), async {
        loop {
            let msg = ws.next().await.expect("socket closed").unwrap();
            let Message::Binary(bytes) = msg else {
                continue;
            };
            let decoded = decode_server(bytes.as_ref()).unwrap();
            if pick(&decoded) {
                return decoded;
            }
        }
    })
    .await
    .expect("timed out waiting for a message")
}

fn snapshot_match(s: &pb::Snapshot) -> tunneler_core::sim::Match {
    let state = if s.compressed {
        miniz_oxide::inflate::decompress_to_vec_zlib(&s.state).expect("zlib snapshot")
    } else {
        s.state.clone()
    };
    let mut client = tunneler_core::sim::Match::new(s.config.clone().unwrap().to_core().unwrap());
    tunneler_core::state::restore_state(&mut client, &state).unwrap();
    client
}

/// Everything a socket delivers within `window`, then it gives up.
async fn drain(ws: &mut Socket, window: Duration) -> Vec<pb::ServerMessage> {
    let mut out = Vec::new();
    loop {
        match timeout(window, ws.next()).await {
            Ok(Some(Ok(Message::Binary(bytes)))) => {
                out.push(decode_server(bytes.as_ref()).unwrap())
            }
            Ok(Some(Ok(_))) => {}
            Ok(Some(Err(_))) | Ok(None) | Err(_) => break,
        }
    }
    out
}

/// Connects to `room`, waits for the welcome, and hands back the socket.
async fn connected_room(addr: &str, room: &str, host: bool) -> (Socket, pb::Welcome) {
    let mut ws = connect_room(addr, room, host).await;
    let msg = recv(&mut ws, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Welcome(_)))
    })
    .await;
    let Some(pb::server_message::Kind::Welcome(welcome)) = msg.kind else {
        unreachable!()
    };
    (ws, welcome)
}

async fn host_room(addr: &str, room: &str) -> (Socket, pb::Welcome) {
    connected_room(addr, room, true).await
}

async fn join_room(addr: &str, room: &str) -> (Socket, pb::Welcome) {
    connected_room(addr, room, false).await
}

#[tokio::test]
async fn a_ping_is_echoed_on_its_socket() {
    let addr = start_server().await;
    let (mut ws, _) = host_room(&addr, "PING").await;

    send(
        &mut ws,
        client(pb::client_message::Kind::Ping(pb::Ping { at: 12.5 })),
    )
    .await;

    let msg = recv(&mut ws, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Pong(_)))
    })
    .await;
    let Some(pb::server_message::Kind::Pong(pong)) = msg.kind else {
        unreachable!()
    };
    assert_eq!(pong.at, 12.5);
}

#[tokio::test]
async fn a_ping_is_not_broadcast_to_other_clients() {
    let addr = start_server().await;
    let (mut a, _) = host_room(&addr, "PING2").await;
    let (mut b, _) = join_room(&addr, "PING2").await;

    send(
        &mut a,
        client(pb::client_message::Kind::Ping(pb::Ping { at: 1.0 })),
    )
    .await;

    let got = drain(&mut b, Duration::from_millis(200)).await;
    assert!(!got
        .iter()
        .any(|m| matches!(&m.kind, Some(pb::server_message::Kind::Pong(_)))));
}

async fn ready(ws: &mut Socket) {
    send(
        ws,
        client(pb::client_message::Kind::Ready(pb::Ready { ready: true })),
    )
    .await;
}

async fn recv_start(ws: &mut Socket) -> pb::Start {
    let msg = recv(ws, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Start(_)))
    })
    .await;
    let Some(pb::server_message::Kind::Start(start)) = msg.kind else {
        unreachable!()
    };
    start
}

/// Readies both clients and returns the config the match starts with.
async fn start_match(a: &mut Socket, b: &mut Socket) -> pb::Config {
    ready(a).await;
    ready(b).await;
    recv_start(a).await.config.unwrap()
}

async fn recv_lobby(ws: &mut Socket, players: usize) -> pb::Lobby {
    let msg = recv(ws, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Lobby(l)) if l.players.len() == players)
    })
    .await;
    let Some(pb::server_message::Kind::Lobby(lobby)) = msg.kind else {
        unreachable!()
    };
    lobby
}

async fn recv_inputs(ws: &mut Socket, mut pick: impl FnMut(&[u32]) -> bool) -> pb::Inputs {
    let msg = recv(ws, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Inputs(i)) if pick(i.buttons.as_slice()))
    })
    .await;
    let Some(pb::server_message::Kind::Inputs(inputs)) = msg.kind else {
        unreachable!()
    };
    inputs
}

async fn http_get(addr: &str, path: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}

async fn http_post_json(addr: &str, path: &str, body: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    response
}

/// The server records every match it hosts.
#[tokio::test]
async fn a_hosted_match_is_written_to_the_recordings_directory() {
    let dir = std::env::temp_dir().join(format!("tunneler-recordings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let addr = start_server_at(dir.clone()).await;
    let (mut a, _) = host_room(&addr, "REC").await;
    let (mut b, _) = join_room(&addr, "REC").await;
    start_match(&mut a, &mut b).await;
    send(&mut a, input(&[8])).await;
    recv_inputs(&mut b, |buttons| buttons.first() == Some(&8)).await;
    send(
        &mut a,
        client(pb::client_message::Kind::StopMatch(pb::StopMatch {})),
    )
    .await;
    recv(&mut b, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::MatchStopped(_)))
    })
    .await;

    let mut text = String::new();
    for _ in 0..50 {
        let files: Vec<_> = std::fs::read_dir(&dir)
            .map(|files| files.collect())
            .unwrap_or_default();
        if let Some(file) = files.first() {
            text = std::fs::read_to_string(file.as_ref().unwrap().path()).unwrap_or_default();
        }
        if !text.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(text.starts_with("OBSERVE 1\n"), "{text}");
    assert!(text.contains("TANKS 2\n"), "{text}");
    std::fs::remove_dir_all(dir).ok();
}

/// The title screen lists open rooms over HTTP, so a player can click one
/// instead of typing its code.
#[tokio::test]
async fn open_rooms_are_listed() {
    let addr = start_server().await;
    let _a = host_room(&addr, "list").await;

    let body = http_get(&addr, "/rooms").await;
    assert!(body.contains("LIST"), "rooms list was {body:?}");
}

/// A browser-owned room registered on the common server shows up in the list,
/// marked as a peer room, so others can discover and join it.
#[tokio::test]
async fn a_peer_room_is_listed() {
    let addr = start_server().await;
    http_post_json(&addr, "/rooms/peer", r#"{"code":"peer1"}"#).await;

    let body = http_get(&addr, "/rooms").await;
    assert!(body.contains("PEER1"), "rooms list was {body:?}");
    assert!(
        body.contains("\"kind\":\"peer\""),
        "rooms list was {body:?}"
    );
}

/// A room name is case-insensitive: `abc` and `ABC` land in the same room and
/// both hear the server's canonical, upper-case code.
#[tokio::test]
async fn room_codes_are_case_insensitive() {
    let addr = start_server().await;
    let (mut a, welcome) = host_room(&addr, "abc").await;
    assert_eq!(welcome.room, "ABC");

    let (_b, welcome_b) = join_room(&addr, "ABC").await;
    recv_lobby(&mut a, 2).await;
    assert_eq!(
        welcome_b.room, "ABC",
        "the lower-case room joined the upper-case one"
    );
}

#[tokio::test]
async fn two_clients_play_a_synchronised_match() {
    let addr = start_server().await;
    let (mut a, welcome) = host_room(&addr, "E2E").await;
    assert_eq!(welcome.room, "E2E");
    assert!(!welcome.token.is_empty());

    let (mut b, _) = join_room(&addr, "E2E").await;
    // When B joins, A must see the room grow to two players.
    let lobby = recv_lobby(&mut a, 2).await;
    assert!(lobby.players.iter().all(|p| p.connected));

    let config = start_match(&mut a, &mut b).await;
    assert_eq!(config.teams, 2, "two connected players become two teams");

    // A drives right; the server must echo that as the input for A's slot.
    send(&mut a, input(&[8])).await;
    let inputs = recv_inputs(&mut b, |buttons| buttons.first() == Some(&8)).await;
    assert_eq!(inputs.buttons.len(), 2, "one input value per slot");
    assert_eq!(inputs.buttons[0], 8, "player A's input reached player B");
    assert!(inputs.tick >= 1, "tick numbers start at 1");
}

/// A held key must not keep driving a tank whose connection went dead: the
/// client only sends changes, so the release would never arrive.
#[tokio::test]
async fn a_silent_player_stops_driving() {
    let addr = start_server().await;
    let (mut a, _) = host_room(&addr, "QUIET").await;
    let (mut b, _) = join_room(&addr, "QUIET").await;
    recv_lobby(&mut a, 2).await;
    start_match(&mut a, &mut b).await;

    send(&mut a, input(&[8])).await;
    recv_inputs(&mut b, |buttons| buttons.first() == Some(&8)).await;
    recv_inputs(&mut b, |buttons| buttons.first() == Some(&0)).await;
}

/// A newcomer may join a running room: it gets a welcome and the live
/// snapshot, so it starts in step with everyone else.
#[tokio::test]
async fn a_newcomer_joins_a_running_match() {
    let addr = start_server().await;
    let (mut a, _) = host_room(&addr, "E2E").await;
    let (mut b, _) = join_room(&addr, "E2E").await;
    start_match(&mut a, &mut b).await;

    let mut newcomer = connect_room(&addr, "E2E", false).await;
    recv(&mut newcomer, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Welcome(_)))
    })
    .await;
    let msg = recv(&mut newcomer, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Snapshot(_)))
    })
    .await;
    let Some(pb::server_message::Kind::Snapshot(snapshot)) = msg.kind else {
        unreachable!()
    };
    assert_eq!(snapshot.config.unwrap().team_of_tank.len(), 3);
}

/// A refused join is delivered before the socket closes. A full room refuses
/// the join.
#[cfg(feature = "ai")]
#[tokio::test]
async fn a_full_room_reports_the_refusal_before_closing() {
    let addr = start_server().await;
    let (mut host, _) = host_room(&addr, "E2E").await;
    send(
        &mut host,
        client(pb::client_message::Kind::SetBots(pb::SetBots {
            bots: u32::MAX,
        })),
    )
    .await;
    recv(
        &mut host,
        |m| matches!(&m.kind, Some(pb::server_message::Kind::Lobby(l)) if !l.bots.is_empty()),
    )
    .await;

    let mut newcomer = connect_room(&addr, "E2E", false).await;
    let msg = recv(&mut newcomer, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Error(_)))
    })
    .await;
    let Some(pb::server_message::Kind::Error(error)) = msg.kind else {
        unreachable!()
    };
    assert!(!error.message.is_empty());
}

/// A room code is short and plain, so it cannot be used to fill the room list
/// or the logs.
#[tokio::test]
async fn a_malformed_room_code_is_refused() {
    let addr = start_server().await;
    let mut ws = connect_room(&addr, &"X".repeat(40), true).await;
    let msg = recv(&mut ws, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Error(_)))
    })
    .await;
    let Some(pb::server_message::Kind::Error(error)) = msg.kind else {
        unreachable!()
    };
    assert!(error.message.contains("room code"), "{:?}", error.message);
}

/// A message larger than any real one closes the connection instead of being
/// buffered.
#[tokio::test]
async fn an_oversized_message_closes_the_connection() {
    let addr = start_server().await;
    let (mut ws, _) = host_room(&addr, "BIG").await;
    let _ = ws.send(Message::Binary(vec![0; 9 << 20].into())).await;
    let closed = timeout(Duration::from_secs(5), async {
        while let Some(Ok(msg)) = ws.next().await {
            if matches!(msg, Message::Close(_)) {
                return;
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "the connection stayed open");
}

/// A join to a code nobody hosts is refused instead of silently creating a room.
#[tokio::test]
async fn joining_an_unknown_room_is_refused() {
    let addr = start_server().await;
    let mut ws = connect_room(&addr, "NOPE", false).await;
    let msg = recv(&mut ws, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Error(_)))
    })
    .await;
    let Some(pb::server_message::Kind::Error(error)) = msg.kind else {
        unreachable!()
    };
    assert!(
        error.message.contains("NOPE"),
        "error was {:?}",
        error.message
    );

    let body = http_get(&addr, "/rooms").await;
    assert!(
        !body.contains("NOPE"),
        "the refused room was created: {body:?}"
    );
}

/// Players pick their own team and colour in the lobby, and the choice reaches
/// the authoritative match config.
#[tokio::test]
async fn a_player_picks_its_team_and_colour_over_the_wire() {
    let addr = start_server().await;
    let (mut a, _) = host_room(&addr, "CFG").await;
    let (mut b, _) = join_room(&addr, "CFG").await;

    send(
        &mut a,
        client(pb::client_message::Kind::SetTeams(pb::SetTeams {
            teams: 2,
        })),
    )
    .await;
    send(&mut a, configure(0, &[0], &[1])).await;
    send(&mut b, configure(0, &[1], &[4])).await;

    let config = start_match(&mut a, &mut b).await;
    assert_eq!(config.teams, 2);
    assert_eq!(config.team_of_tank, vec![0, 1]);
    assert_eq!(config.colors, vec![1, 4]);
}

/// Every fresh room gets a seed of its own, so two rooms do not share one map.
#[tokio::test]
async fn fresh_rooms_get_distinct_seeds() {
    let addr = start_server().await;

    let (mut a, _) = host_room(&addr, "SEED1").await;
    let (mut b, _) = join_room(&addr, "SEED1").await;
    let first = start_match(&mut a, &mut b).await.rules.expect("rules").seed;

    let (mut c, _) = host_room(&addr, "SEED2").await;
    let (mut d, _) = join_room(&addr, "SEED2").await;
    let second = start_match(&mut c, &mut d).await.rules.expect("rules").seed;

    assert_ne!(first, second, "the two rooms shared a map");
}

/// A client may still set the room's next seed with `?seed=`.
#[tokio::test]
async fn a_seed_query_parameter_sets_the_room_seed() {
    let addr = start_server().await;

    let (mut a, _) = connect_async(format!("ws://{addr}/ws?room=SEEDY&seed=7&host=1"))
        .await
        .unwrap();
    recv(&mut a, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Welcome(_)))
    })
    .await;
    let (mut b, _) = join_room(&addr, "SEEDY").await;

    let config = start_match(&mut a, &mut b).await;
    assert_eq!(config.rules.expect("rules").seed, 7);
}

/// A room created by a Proboj client starts from the competition preset.
#[tokio::test]
async fn a_proboj_room_starts_from_the_proboj_preset() {
    let addr = start_server().await;

    let (mut a, _) = connect_async(format!("ws://{addr}/ws?room=PRBJ&host=1&proboj=1"))
        .await
        .unwrap();
    recv(&mut a, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Welcome(_)))
    })
    .await;
    let (mut b, _) = join_room(&addr, "PRBJ").await;

    let config = start_match(&mut a, &mut b).await;
    let rules = config.rules.expect("rules");
    assert_eq!(
        tunneler_core::config::Rules::from(&rules),
        tunneler_core::config::GameConfig::proboj_match(rules.seed).rules
    );
}

#[tokio::test]
async fn inputs_are_sequenced_identically_for_every_client() {
    let addr = start_server().await;
    let (mut a, _) = host_room(&addr, "E2E").await;
    let (mut b, _) = join_room(&addr, "E2E").await;
    start_match(&mut a, &mut b).await;
    recv_start(&mut b).await;

    let expected = Duration::from_secs(5);
    let mut ticks_a = Vec::new();
    let mut ticks_b = Vec::new();
    send(&mut a, input(&[3])).await;
    send(&mut b, input(&[4])).await;

    timeout(expected, async {
        while ticks_a.len() < 30 || ticks_b.len() < 30 {
            tokio::select! {
                msg = a.next() => if let Some(Ok(Message::Binary(bytes))) = msg {
                    if let Some(pb::server_message::Kind::Inputs(i)) = decode_server(bytes.as_ref()).unwrap().kind {
                        ticks_a.push((i.tick, i.buttons));
                    }
                },
                msg = b.next() => if let Some(Ok(Message::Binary(bytes))) = msg {
                    if let Some(pb::server_message::Kind::Inputs(i)) = decode_server(bytes.as_ref()).unwrap().kind {
                        ticks_b.push((i.tick, i.buttons));
                    }
                },
            }
        }
    })
    .await
    .expect("both clients should receive 30 ticks");

    let shared = ticks_a.len().min(ticks_b.len());
    assert!(shared > 20);
    for i in 0..shared {
        assert_eq!(ticks_a[i], ticks_b[i], "clients diverged at index {i}");
    }
}

/// A client that asked for two local tanks owns two consecutive slots; each of
/// its tanks gets its own input value in the broadcast.
#[tokio::test]
async fn a_splitscreen_host_drives_two_slots() {
    let addr = start_server().await;
    let (mut host, _) = host_room(&addr, "E2E").await;
    send(
        &mut host,
        client(pb::client_message::Kind::SetLocals(pb::SetLocals {
            locals: 2,
        })),
    )
    .await;
    recv(
        &mut host,
        |m| matches!(&m.kind, Some(pb::server_message::Kind::Lobby(l)) if l.players[0].locals == 2),
    )
    .await;

    let (mut friend, _) = join_room(&addr, "E2E").await;
    let lobby = recv_lobby(&mut host, 2).await;
    let host_player = lobby
        .players
        .iter()
        .find(|p| p.names[0] == "PLAYER 1")
        .unwrap();
    assert_eq!(host_player.locals, 2);
    assert_eq!(host_player.teams, vec![0, 1], "the host owns slots 0 and 1");
    let friend_player = lobby
        .players
        .iter()
        .find(|p| p.names[0] == "PLAYER 2")
        .unwrap();
    assert_eq!(
        friend_player.teams,
        vec![2],
        "the friend's tank is slot 2, after the host's"
    );

    start_match(&mut host, &mut friend).await;
    send(&mut friend, input(&[16])).await;
    send(&mut host, input(&[8, 4])).await;

    let inputs = recv_inputs(&mut friend, |buttons| buttons == [8, 4, 16].as_slice()).await;
    assert_eq!(inputs.buttons, vec![8, 4, 16]);
}

/// A resync snapshot must carry everything: a fresh match restored from it
/// follows the input stream and hashes like the server at the next hash tick.
#[tokio::test]
async fn a_snapshot_restores_to_the_server_state() {
    let addr = start_server().await;
    let (mut a, _) = host_room(&addr, "E2E").await;
    let (mut b, _) = join_room(&addr, "E2E").await;
    start_match(&mut a, &mut b).await;
    for _ in 0..120 {
        send(&mut a, input(&[8])).await;
    }

    send(
        &mut b,
        client(pb::client_message::Kind::Resync(pb::Resync {})),
    )
    .await;
    let snap = timeout(Duration::from_secs(5), async {
        loop {
            let Message::Binary(bytes) = b.next().await.expect("socket closed").unwrap() else {
                continue;
            };
            if let Some(pb::server_message::Kind::Snapshot(s)) =
                decode_server(bytes.as_ref()).unwrap().kind
            {
                return s;
            }
        }
    })
    .await
    .expect("a resync snapshot");

    assert!(
        snap.compressed,
        "the state compresses well below its raw size"
    );
    assert!(
        !snap.periodic,
        "a resync snapshot is not the room's timer snapshot"
    );
    let state = miniz_oxide::inflate::decompress_to_vec_zlib(&snap.state).expect("zlib snapshot");
    let mut restored = tunneler_core::sim::Match::new(snap.config.unwrap().to_core().unwrap());
    tunneler_core::state::restore_state(&mut restored, &state).unwrap();
    assert_eq!(restored.tick, snap.tick);

    let want = timeout(Duration::from_secs(30), async {
        loop {
            let Message::Binary(bytes) = b.next().await.expect("socket closed").unwrap() else {
                continue;
            };
            match decode_server(bytes.as_ref()).unwrap().kind {
                Some(pb::server_message::Kind::Inputs(i)) => {
                    if i.tick <= restored.tick {
                        continue;
                    }
                    for (slot, &button) in i.buttons.iter().enumerate() {
                        restored.set_input(slot, button as u8);
                    }
                    restored.step();
                }
                Some(pb::server_message::Kind::Hash(h)) if h.tick > snap.tick => {
                    assert_eq!(restored.tick, h.tick);
                    return h.value;
                }
                _ => {}
            }
        }
    })
    .await
    .expect("the server hashes after the snapshot tick");
    assert_eq!(restored.hash() as u32, want);
}

/// A cheat from the room host must reach the authoritative match over the wire
/// and be broadcast as a snapshot every client can adopt.
#[tokio::test]
async fn a_host_cheat_updates_the_authoritative_state() {
    let addr = start_server().await;
    let (mut host, _) = host_room(&addr, "E2E").await;
    let (mut friend, _) = join_room(&addr, "E2E").await;
    start_match(&mut host, &mut friend).await;

    send(
        &mut host,
        client(pb::client_message::Kind::Cheat(pb::Cheat {
            op: pb::CheatOp::TankSetGod as i32,
            slot: 0,
            team: 0,
            terrain: 0,
            value: 1,
            x: 0,
            y: 0,
            end_x: 0,
            end_y: 0,
            width: 0,
            height: 0,
            seed: 0,
            state: Vec::new(),
            tick: 0,
        })),
    )
    .await;

    recv(&mut friend, |m| {
        let Some(pb::server_message::Kind::Snapshot(s)) = &m.kind else {
            return false;
        };
        snapshot_match(s).god(0)
    })
    .await;
}

/// A host's live option change reaches the running match: view fields in an
/// Options message, simulation fields in the snapshot's config.
#[tokio::test]
async fn a_host_changes_options_mid_match() {
    let addr = start_server().await;
    let (mut host, _) = host_room(&addr, "E2E").await;
    let (mut friend, _) = join_room(&addr, "E2E").await;
    let config = start_match(&mut host, &mut friend).await;

    let mut rules = config.rules.expect("config rules");
    rules.darkness = 2;
    rules.darkness_fov = 45;
    rules.mines = true;
    rules.mine_secrecy = true;
    let options = pb::Options { rules: Some(rules) };
    send(
        &mut host,
        client(pb::client_message::Kind::SetOptions(pb::SetOptions {
            options: Some(options),
        })),
    )
    .await;

    recv(&mut friend, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Options(o)) if o.rules.as_ref().is_some_and(|r| r.darkness == 2 && r.darkness_fov == 45 && r.mine_secrecy))
    })
    .await;
    recv(&mut friend, |m| {
        let Some(pb::server_message::Kind::Snapshot(s)) = &m.kind else {
            return false;
        };
        let config = s.config.as_ref().expect("snapshot config");
        config
            .rules
            .as_ref()
            .is_some_and(|r| r.mines && r.darkness == 2 && r.mine_secrecy)
    })
    .await;
}

/// The paint cheat's terrain code and rectangle cross the wire and survive on
/// the client's restored snapshot.
#[tokio::test]
async fn a_host_paint_cheat_reaches_every_client() {
    let addr = start_server().await;
    let (mut host, _) = host_room(&addr, "E2E").await;
    let (mut friend, _) = join_room(&addr, "E2E").await;
    start_match(&mut host, &mut friend).await;

    send(
        &mut host,
        client(pb::client_message::Kind::Cheat(pb::Cheat {
            op: pb::CheatOp::MapPaintRect as i32,
            slot: 0,
            team: 0,
            terrain: tunneler_core::world::Terrain::WaterLake.code() as u32,
            value: 0,
            x: 100,
            y: 100,
            end_x: 0,
            end_y: 0,
            width: 20,
            height: 20,
            seed: 0,
            state: Vec::new(),
            tick: 0,
        })),
    )
    .await;

    recv(&mut friend, |m| {
        let Some(pb::server_message::Kind::Snapshot(s)) = &m.kind else {
            return false;
        };
        snapshot_match(s).world.get(110, 110).is_water()
    })
    .await;
}

/// A player dropping out of a running match to the lobby stops hearing match
/// traffic, while the other players keep playing, and rejoining gets a snapshot.
#[tokio::test]
async fn a_player_steps_out_of_the_match_and_rejoins() {
    let addr = start_server().await;
    let (mut a, _) = host_room(&addr, "E2E").await;
    let (mut b, _) = join_room(&addr, "E2E").await;
    ready(&mut a).await;
    ready(&mut b).await;
    // Each client sees [lobby, start, lobby]: its own ready echoes the lobby,
    // the last ready starts the match, and that start echoes the lobby again.
    // Take those so the next lobby a client sees is the one SetMatch produces.
    for ws in [&mut a, &mut b] {
        recv_start(ws).await;
        recv_lobby(ws, 2).await;
    }

    send(
        &mut a,
        client(pb::client_message::Kind::SetMatch(pb::SetMatch {
            in_match: false,
        })),
    )
    .await;
    recv(&mut a, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Lobby(_)))
    })
    .await;

    // A has left, so it hears no more ticks; B keeps playing.
    let quiet = drain(&mut a, Duration::from_millis(500)).await;
    assert!(
        quiet
            .iter()
            .all(|m| !matches!(&m.kind, Some(pb::server_message::Kind::Inputs(_)))),
        "a player in the lobby still heard match traffic"
    );
    recv(&mut b, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Inputs(_)))
    })
    .await;

    send(
        &mut a,
        client(pb::client_message::Kind::SetMatch(pb::SetMatch {
            in_match: true,
        })),
    )
    .await;
    recv(&mut a, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::Snapshot(_)))
    })
    .await;
}

/// The host ending a running match must reach every client, so all return to
/// the lobby and stop receiving ticks.
#[tokio::test]
async fn stopping_the_match_returns_everyone_to_the_lobby() {
    let addr = start_server().await;
    let (mut host, _) = host_room(&addr, "E2E").await;
    let (mut friend, _) = join_room(&addr, "E2E").await;
    ready(&mut host).await;
    ready(&mut friend).await;
    for ws in [&mut host, &mut friend] {
        recv_start(ws).await;
    }

    send(
        &mut host,
        client(pb::client_message::Kind::StopMatch(pb::StopMatch {})),
    )
    .await;
    recv(&mut friend, |m| {
        matches!(&m.kind, Some(pb::server_message::Kind::MatchStopped(_)))
    })
    .await;

    let quiet = drain(&mut friend, Duration::from_millis(500)).await;
    assert!(
        quiet
            .iter()
            .all(|m| !matches!(&m.kind, Some(pb::server_message::Kind::Inputs(_)))),
        "the stopped match kept ticking"
    );
}

/// Only the relay says who a frame is from: a peer cannot pass off its frame
/// as the host's, and a frame with no target goes nowhere.
#[tokio::test]
async fn the_relay_stamps_the_sender_and_drops_untargeted_frames() {
    let addr = start_server().await;
    let (mut a, hello_a) = signal_join(&addr, "stamp").await;
    let (mut b, hello_b) = signal_join(&addr, "stamp").await;
    quiet(&mut a).await;
    quiet(&mut b).await;

    a.send(Message::text(r#"{"sdp":"untargeted"}"#))
        .await
        .unwrap();
    a.send(Message::text(format!(
        r#"{{"to":{},"from":4242,"sdp":"forged"}}"#,
        signal_id(&hello_b)
    )))
    .await
    .unwrap();

    let value = next_field(&mut b, "sdp").await;
    assert_eq!(value["sdp"], "forged");
    assert_eq!(value["from"].as_u64().unwrap() as u32, signal_id(&hello_a));
    let more = timeout(Duration::from_millis(200), b.next()).await;
    assert!(more.is_err(), "the untargeted frame was relayed");
}

/// Reads and drops the relay's presence frames until the socket goes quiet.
async fn quiet(ws: &mut Socket) {
    while let Ok(Some(Ok(Message::Text(_)))) = timeout(Duration::from_millis(300), ws.next()).await
    {
    }
}

/// Connects to the signalling relay and returns the socket with the hello it is
/// sent on arrival (its own id and the ids already in the room).
async fn signal_join(addr: &str, room: &str) -> (Socket, serde_json::Value) {
    let (mut ws, _) = connect_async(format!("ws://{addr}/signal?room={room}"))
        .await
        .unwrap();
    let hello = timeout(Duration::from_secs(5), ws.next())
        .await
        .expect("a hello")
        .unwrap()
        .unwrap();
    let Message::Text(text) = hello else {
        panic!("expected the hello, got {hello:?}")
    };
    (ws, serde_json::from_str(&text).unwrap())
}

fn peer_ids(hello: &serde_json::Value) -> Vec<u32> {
    hello["peers_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_u64().unwrap() as u32)
        .collect()
}

fn signal_id(hello: &serde_json::Value) -> u32 {
    hello["id"].as_u64().unwrap() as u32
}

/// A newcomer is told the ids already in the room, so the host among them knows
/// which peers to open an edge to.
#[tokio::test]
async fn a_newcomer_learns_the_ids_already_in_the_room() {
    let addr = start_server().await;
    let (_a, hello_a) = signal_join(&addr, "ids").await;
    let (_b, hello_b) = signal_join(&addr, "ids").await;
    let (_c, hello_c) = signal_join(&addr, "ids").await;
    assert_ne!(signal_id(&hello_a), 0, "the web client reads id 0 as no id");

    assert!(peer_ids(&hello_a).is_empty());
    assert_eq!(peer_ids(&hello_b), vec![signal_id(&hello_a)]);
    let mut seen = peer_ids(&hello_c);
    seen.sort();
    let mut want = vec![signal_id(&hello_a), signal_id(&hello_b)];
    want.sort();
    assert_eq!(seen, want);
}

/// Reads text frames until one carries `field`, skipping the relay's presence
/// notices.
async fn next_field(ws: &mut Socket, field: &str) -> serde_json::Value {
    timeout(Duration::from_secs(5), async {
        loop {
            let msg = ws.next().await.expect("socket closed").unwrap();
            let Message::Text(text) = msg else { continue };
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            if value.get(field).is_some() {
                return value;
            }
        }
    })
    .await
    .expect("a frame with the field")
}

/// A `to`-addressed frame reaches only its target and carries the sender's id,
/// so N peers can hold distinct handshakes at once.
#[tokio::test]
async fn a_targeted_signal_frame_reaches_only_its_target() {
    let addr = start_server().await;
    let (mut a, hello_a) = signal_join(&addr, "many").await;
    let (mut b, hello_b) = signal_join(&addr, "many").await;
    let (mut c, _) = signal_join(&addr, "many").await;
    quiet(&mut a).await;

    a.send(Message::text(format!(
        r#"{{"to":{},"sdp":"offer"}}"#,
        signal_id(&hello_b)
    )))
    .await
    .unwrap();

    let value = next_field(&mut b, "sdp").await;
    assert_eq!(value["sdp"], "offer");
    assert_eq!(value["from"].as_u64().unwrap() as u32, signal_id(&hello_a));

    let leaked = timeout(Duration::from_millis(200), c.next()).await;
    assert!(leaked.is_err(), "a third peer received a targeted frame");
    let echo = timeout(Duration::from_millis(200), a.next()).await;
    assert!(echo.is_err(), "the sender saw its own targeted frame");
}

/// A second tab joining with the same token takes the seat, and the first one
/// is told it was replaced so it does not reconnect and take the seat back.
#[tokio::test]
async fn a_displaced_socket_is_told_it_was_replaced() {
    let addr = start_server().await;
    let (mut first, welcome) = host_room(&addr, "TWIN").await;
    let (second, _) = connect_async(format!("ws://{addr}/ws?room=TWIN&token={}", welcome.token))
        .await
        .unwrap();
    let _second = second;

    let told = drain(&mut first, Duration::from_secs(1)).await;
    assert!(
        told.iter()
            .any(|msg| matches!(msg.kind, Some(pb::server_message::Kind::Kicked(_)))),
        "the displaced socket was not told"
    );
}

/// A kicked player's socket is closed, not left watching the room.
#[tokio::test]
async fn a_kicked_socket_is_closed() {
    let addr = start_server().await;
    let (mut host, _) = host_room(&addr, "KICK").await;
    let (mut guest, welcome) = join_room(&addr, "KICK").await;
    start_match(&mut host, &mut guest).await;

    send(
        &mut host,
        client(pb::client_message::Kind::Cheat(pb::Cheat {
            op: pb::CheatOp::RoomKick as i32,
            slot: welcome.id,
            ..Default::default()
        })),
    )
    .await;
    let closed = timeout(Duration::from_secs(5), async {
        let mut kicked = false;
        loop {
            match guest.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return kicked,
                Some(Ok(Message::Binary(bytes))) => {
                    let msg = decode_server(bytes.as_ref()).unwrap();
                    kicked |= matches!(msg.kind, Some(pb::server_message::Kind::Kicked(_)));
                }
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert_eq!(
        closed,
        Ok(true),
        "the kicked socket stayed open or was not told"
    );
}
