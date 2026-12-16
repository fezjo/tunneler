//! WebRTC signalling relay. Peers in one room exchange offer, answer and ICE
//! candidates through here; the game data itself then flows peer to peer, so
//! this only carries the handshake.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::StatusCode,
    response::IntoResponse,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::{mpsc, Mutex};

use crate::room;
use crate::server::{Server, PING_EVERY};

/// A handshake frame is a few kilobytes of SDP.
const MAX_FRAME: usize = 64 << 10;
const MAX_PEERS: usize = 64;

#[derive(Default)]
pub struct Signal {
    rooms: Mutex<HashMap<String, Peers>>,
    next: AtomicU32,
}

#[derive(Default)]
struct Peers {
    senders: HashMap<u32, mpsc::UnboundedSender<String>>,
}

pub type Shared = Arc<Signal>;

impl Signal {
    pub fn new() -> Shared {
        Arc::new(Signal::default())
    }
}

#[derive(serde::Deserialize)]
pub struct Params {
    room: Option<String>,
}

pub async fn handler(
    State(server): State<Arc<Server>>,
    Query(params): Query<Params>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    let code = match params.room.as_deref().filter(|r| !r.is_empty()) {
        Some(raw) => match room::normalize_code(raw) {
            Some(code) => code,
            None => return StatusCode::BAD_REQUEST.into_response(),
        },
        None => room::random_room_code(),
    };
    ws.max_message_size(MAX_FRAME)
        .on_upgrade(move |socket| relay(server.signal.clone(), socket, code))
        .into_response()
}

/// Forward each frame to the room's other peers, never back to its sender. A
/// newcomer is told its own id and the ids already here, and the others are told
/// it arrived, so a host can open one edge per joiner and address its offers. A
/// frame goes only to the peer named by its `to` id, with the sender's id
/// attached; a frame without `to` is dropped.
async fn relay(signal: Shared, socket: WebSocket, code: String) {
    let id = signal.next.fetch_add(1, Ordering::Relaxed) + 1;
    let (tx, mut rx) = mpsc::unbounded_channel();

    let existing: Vec<u32> = {
        let mut rooms = signal.rooms.lock().await;
        let peers = rooms.entry(code.clone()).or_default();
        if peers.senders.len() >= MAX_PEERS {
            return;
        }
        let existing = peers.senders.keys().copied().collect();
        peers.senders.insert(id, tx);
        existing
    };
    let (mut sink, mut stream) = socket.split();

    let hello = json!({ "id": id, "peers_ids": existing }).to_string();
    let _ = sink.send(Message::Text(hello.into())).await;
    let arrived = json!({ "peer": true, "id": id }).to_string();
    send_to(&signal, &code, &existing, &arrived).await;

    let writer = tokio::spawn(async move {
        let mut ping =
            tokio::time::interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
        loop {
            tokio::select! {
                text = rx.recv() => {
                    let Some(text) = text else { break };
                    if sink.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                _ = ping.tick() => {
                    if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    while let Some(Ok(msg)) = stream.next().await {
        match msg {
            Message::Text(text) => route(&signal, &code, id, &text).await,
            Message::Close(_) => break,
            _ => {}
        }
    }

    writer.abort();
    let mut rooms = signal.rooms.lock().await;
    if let Some(peers) = rooms.get_mut(&code) {
        peers.senders.remove(&id);
        if peers.senders.is_empty() {
            rooms.remove(&code);
        }
    }
}

async fn route(signal: &Signal, code: &str, from: u32, text: &str) {
    let Ok(mut value) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let Some(target) = value
        .get("to")
        .and_then(Value::as_u64)
        .and_then(|to| u32::try_from(to).ok())
    else {
        return;
    };
    value["from"] = json!(from);
    let rooms = signal.rooms.lock().await;
    if let Some(tx) = rooms.get(code).and_then(|peers| peers.senders.get(&target)) {
        let _ = tx.send(value.to_string());
    }
}

async fn send_to(signal: &Signal, code: &str, targets: &[u32], text: &str) {
    let rooms = signal.rooms.lock().await;
    let Some(peers) = rooms.get(code) else {
        return;
    };
    for target in targets {
        if let Some(tx) = peers.senders.get(target) {
            let _ = tx.send(text.to_string());
        }
    }
}
