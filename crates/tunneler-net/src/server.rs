//! WebSocket front end and per-room tick loop.

use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Query, Request, State,
    },
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, oneshot, Mutex};
use tower_http::compression::CompressionLayer;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;
use tunneler_agent::external::External;
use tunneler_core::config::GameConfig;
use tunneler_core::tuning::{BOT_TURN_TICKS, TICKS_PER_SECOND};
use tunneler_proto::{decode_client, encode, pb};

use crate::contenders::{Catalog, Info};
use crate::lan;
use crate::peers;
use crate::profile::TickProfile;
use crate::recordings::MatchRecorder;
use crate::room::{
    self, deflate_snapshot, error, is_match_traffic, is_periodic_snapshot, Outcome, Phase,
    Recipients, Room, SPEED_SCALE,
};
use crate::tunnel;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// Outside bots decide once per turn, like the Proboj protocol.
const BOT_TICKS: u32 = BOT_TURN_TICKS;
/// Well above a starter bot's turn but short enough that a hung process cannot
/// stall the room for more than a few frames.
const BOT_TIMEOUT: Duration = Duration::from_millis(100);
/// Longer than the client's reconnect window, so a room survives everyone
/// dropping out briefly.
const EMPTY_ROOM_TTL: Duration = Duration::from_secs(90);
pub(crate) const PING_EVERY: Duration = Duration::from_secs(20);
/// Silence after which a player's held input is released.
const QUIET_AFTER: Duration = Duration::from_secs(3);
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Ticks between printed profiler lines.
const PROFILE_TICKS: u32 = 360;
/// About fourteen seconds of tick traffic.
const CLIENT_QUEUE: usize = 1024;

/// The largest client message; a host's restore snapshot of a big map is the
/// biggest.
const MAX_MESSAGE: usize = 8 << 20;
const MAX_ROOMS: usize = 1000;
/// Pongs jump the tick traffic, so a burst never queues more than a few.
const PONG_QUEUE: usize = 16;

type Sender = mpsc::Sender<pb::ServerMessage>;

/// One connected client: the queue its writer drains, and the signal that
/// closes its socket when the room drops it.
struct Conn {
    tx: Sender,
    kick: oneshot::Sender<()>,
}

struct RoomHandle {
    tx: mpsc::UnboundedSender<Cmd>,
    /// Connected clients in the room, for the title screen's room list.
    players: Arc<AtomicUsize>,
}

type Rooms = Arc<Mutex<HashMap<String, RoomHandle>>>;

enum Cmd {
    Join {
        token: Option<String>,
        /// Local tanks the client drives; zero joins as a spectator.
        locals: u32,
        out: Sender,
        kick: oneshot::Sender<()>,
        id_tx: oneshot::Sender<Option<u32>>,
    },
    Client {
        id: u32,
        msg: pb::ClientMessage,
    },
    Leave {
        id: u32,
        out: Sender,
    },
    Quiet {
        id: u32,
    },
    Broadcast {
        msg: pb::ServerMessage,
        match_serial: u32,
    },
}

pub struct Server {
    rooms: Rooms,
    web_dir: PathBuf,
    pub(crate) recordings: PathBuf,
    default_config: GameConfig,
    tunnel: tunnel::Shared,
    pub signal: crate::signal::Shared,
    peer_rooms: Arc<Mutex<peers::PeerRooms>>,
    lan_rooms: Arc<Mutex<lan::LanRooms>>,
    contenders: Arc<Catalog>,
    port: u16,
    lan: bool,
    /// How long a client may stay silent, pongs included, before it is dropped.
    idle: Duration,
    /// How long before a silent client's held input is released.
    quiet: Duration,
    pub(crate) public_origin: Option<String>,
}

impl Server {
    /// `bind` is the address the listener accepted, so a loopback-only server
    /// does not advertise a LAN address nobody can reach.
    pub fn new(web_dir: PathBuf, recordings: PathBuf, port: u16, bind: IpAddr) -> Arc<Self> {
        Arc::new(Server {
            rooms: Arc::new(Mutex::new(HashMap::new())),
            web_dir,
            recordings,
            default_config: GameConfig::default_match(default_seed()),
            tunnel: tunnel::Tunnel::new(),
            signal: crate::signal::Signal::new(),
            peer_rooms: Arc::new(Mutex::new(peers::PeerRooms::default())),
            lan_rooms: Arc::new(Mutex::new(lan::LanRooms::default())),
            contenders: Arc::new(Catalog::from_env()),
            port,
            lan: !bind.is_loopback(),
            idle: IDLE_TIMEOUT,
            quiet: QUIET_AFTER,
            public_origin: public_origin(),
        })
    }

    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route("/ws", get(ws_handler))
            .route("/health", get(|| async { "ok" }))
            .route("/rooms", get(list_rooms))
            .route("/entrants", get(list_entrants))
            .route("/rooms/peer", post(peer_register).delete(peer_unregister))
            .route("/lan/rooms", get(lan_list).post(lan_register))
            .route("/signal", get(crate::signal::handler))
            .route("/ice", get(ice_config))
            .route("/addresses", get(addresses))
            .route(
                "/tunnel",
                get(tunnel_get).post(tunnel_start).delete(tunnel_stop),
            )
            .layer(self.cors())
            .fallback_service(self.static_files())
            .with_state(self.clone())
    }

    /// The built client. Vite hashes everything under `assets/`, so those names
    /// never change meaning; the HTML pages keep their names and are revalidated
    /// so a rebuild takes effect.
    fn static_files(&self) -> Router {
        Router::new()
            .fallback_service(ServeDir::new(&self.web_dir))
            .layer(CompressionLayer::new())
            .layer(middleware::from_fn(cache_control))
    }

    /// Let a client hosted on another origin call this server, so the tunnel
    /// button works from a statically hosted page. `TUNNELER_PUBLIC` names that
    /// origin; unset allows any.
    fn cors(&self) -> CorsLayer {
        let cors = CorsLayer::new()
            .allow_methods([Method::GET, Method::POST, Method::DELETE])
            .allow_headers([header::CONTENT_TYPE]);
        match self
            .public_origin
            .as_deref()
            .and_then(|origin| HeaderValue::from_str(origin).ok())
        {
            Some(origin) => cors.allow_origin(origin),
            None => cors.allow_origin(Any),
        }
    }

    async fn room_sender(
        &self,
        code: Option<&str>,
        config: GameConfig,
        create: bool,
        proboj: bool,
    ) -> Option<(String, mpsc::UnboundedSender<Cmd>)> {
        let mut rooms = self.rooms.lock().await;
        let code = match code {
            Some(code) => {
                if let Some(handle) = rooms.get(code) {
                    return Some((code.to_string(), handle.tx.clone()));
                }
                if !create || rooms.len() >= MAX_ROOMS {
                    return None;
                }
                code.to_string()
            }
            None => loop {
                let code = room::random_room_code();
                if !rooms.contains_key(&code) {
                    break code;
                }
            },
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let players = Arc::new(AtomicUsize::new(0));
        rooms.insert(
            code.clone(),
            RoomHandle {
                tx: tx.clone(),
                players: players.clone(),
            },
        );
        tracing::info!(room = %code, "new room");
        let room = if proboj {
            Room::new_proboj(code.clone(), config)
        } else {
            Room::new(code.clone(), config)
        }
        .with_ai(crate::AI);
        spawn_room(
            self.rooms.clone(),
            code.clone(),
            run_room(
                rx,
                tx.clone(),
                code.clone(),
                room,
                players,
                self.contenders.clone(),
                self.recordings.clone(),
            ),
        );
        Some((code, tx))
    }
}

/// Vite hashes file names under `assets/`, so those responses may be cached
/// forever; everything else must be revalidated (`304` on an unchanged file).
async fn cache_control(request: Request, next: Next) -> Response {
    let hashed = request.uri().path().contains("/assets/");
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if hashed {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        }),
    );
    response
}

/// One open room, as the title screen's list shows it.
#[derive(serde::Serialize)]
struct RoomInfo {
    code: String,
    players: usize,
    kind: &'static str,
}

/// The open rooms a client can join, so a title screen can offer them with their
/// player counts instead of asking for a code. Sorted so the list is stable
/// between polls.
async fn list_rooms(State(server): State<Arc<Server>>) -> Json<Vec<RoomInfo>> {
    let mut infos: Vec<RoomInfo> = {
        let rooms = server.rooms.lock().await;
        rooms
            .iter()
            .map(|(code, handle)| RoomInfo {
                code: code.clone(),
                players: handle.players.load(Ordering::Relaxed),
                kind: "server",
            })
            .collect()
    };
    for code in server.peer_rooms.lock().await.live(Instant::now()) {
        infos.push(RoomInfo {
            code,
            players: 1,
            kind: "peer",
        });
    }
    infos.sort_by(|a, b| a.code.cmp(&b.code));
    Json(infos)
}

/// The bot catalog the lobby picker shows. Building a C++ entrant runs the
/// compiler, so the scan leaves the async runtime.
async fn list_entrants(State(server): State<Arc<Server>>) -> Json<Vec<Info>> {
    let catalog = server.contenders.clone();
    let list = tokio::task::spawn_blocking(move || catalog.list())
        .await
        .unwrap_or_default();
    Json(list)
}

#[derive(serde::Deserialize)]
struct PeerRegistration {
    code: String,
}

/// A browser that owns a match registers its room so others can discover it.
/// The owner refreshes within the TTL; a lapsed room drops out of the list.
async fn peer_register(
    State(server): State<Arc<Server>>,
    Json(body): Json<PeerRegistration>,
) -> StatusCode {
    let Some(code) = room::normalize_code(&body.code) else {
        return StatusCode::BAD_REQUEST;
    };
    server
        .peer_rooms
        .lock()
        .await
        .register(&code, Instant::now());
    StatusCode::NO_CONTENT
}

async fn peer_unregister(
    State(server): State<Arc<Server>>,
    Json(body): Json<PeerRegistration>,
) -> StatusCode {
    let Some(code) = room::normalize_code(&body.code) else {
        return StatusCode::BAD_REQUEST;
    };
    server.peer_rooms.lock().await.remove(&code);
    StatusCode::NO_CONTENT
}

#[derive(serde::Deserialize)]
struct LanRegistration {
    code: String,
    address: Ipv4Addr,
    port: u16,
    players: usize,
}

/// A browser that reaches a server on its own machine publishes that server's
/// rooms here, so another device behind the same public address can find them
/// and open the local page. Only a private address is accepted, so a publisher
/// cannot point the room list at the internet.
async fn lan_register(
    State(server): State<Arc<Server>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<LanRegistration>,
) -> StatusCode {
    let Some(code) = room::normalize_code(&body.code) else {
        return StatusCode::BAD_REQUEST;
    };
    if body.port == 0 || !body.address.is_private() {
        return StatusCode::BAD_REQUEST;
    }
    let Some(ip) = client_ip(peer, &headers) else {
        return StatusCode::BAD_REQUEST;
    };
    let room = lan::Room {
        code,
        base: format!("http://{}:{}", body.address, body.port),
        players: body.players,
    };
    server
        .lan_rooms
        .lock()
        .await
        .register(ip, room, Instant::now());
    StatusCode::NO_CONTENT
}

async fn lan_list(
    State(server): State<Arc<Server>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Json<Vec<lan::Room>> {
    let Some(ip) = client_ip(peer, &headers) else {
        return Json(Vec::new());
    };
    Json(server.lan_rooms.lock().await.live(ip, Instant::now()))
}

const FORWARDING_HEADERS: [&str; 4] = [
    "x-forwarded-for",
    "forwarded",
    "x-real-ip",
    "cf-connecting-ip",
];

/// Whether the request comes from a process on this machine rather than through
/// a reverse proxy or tunnel that merely connects from it.
pub(crate) fn is_local(peer: SocketAddr, headers: &HeaderMap) -> bool {
    peer.ip().to_canonical().is_loopback()
        && !FORWARDING_HEADERS
            .iter()
            .any(|name| headers.contains_key(*name))
}

/// The address a client reaches this server from. A reverse proxy in front of a
/// loopback server names it as the last `X-Forwarded-For` hop; without one, a
/// loopback request has no usable public address.
fn client_ip(peer: SocketAddr, headers: &HeaderMap) -> Option<IpAddr> {
    let ip = peer.ip().to_canonical();
    if !ip.is_loopback() {
        return Some(ip);
    }
    headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .rfind(|value| !value.is_empty())?
        .parse()
        .ok()
}

/// The LAN address a player on the same network opens to reach this server, so
/// a host can show it as a QR code. Empty when the server listens on loopback
/// only.
async fn addresses(State(server): State<Arc<Server>>) -> Json<Addresses> {
    Json(Addresses {
        port: server.port,
        addresses: if server.lan {
            local_addresses()
        } else {
            Vec::new()
        },
    })
}

#[derive(serde::Serialize)]
struct Addresses {
    port: u16,
    addresses: Vec<String>,
}

/// The machine's LAN address, learned from the route to the outside; no packet
/// is sent.
fn local_addresses() -> Vec<String> {
    let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    if socket.connect("8.8.8.8:80").is_err() {
        return Vec::new();
    }
    match socket.local_addr() {
        Ok(addr) if !addr.ip().is_loopback() => vec![addr.ip().to_string()],
        _ => Vec::new(),
    }
}

/// The STUN server a peer connection should use: a public one by default,
/// `TUNNELER_STUN` overrides it, and an empty value disables discovery.
async fn ice_config() -> Json<IceConfig> {
    let stun =
        std::env::var("TUNNELER_STUN").unwrap_or_else(|_| "stun:stun.cloudflare.com:3478".into());
    let ice_servers = if stun.is_empty() {
        Vec::new()
    } else {
        vec![IceServer { urls: stun }]
    };
    Json(IceConfig { ice_servers })
}

#[derive(serde::Serialize)]
struct IceConfig {
    #[serde(rename = "iceServers")]
    ice_servers: Vec<IceServer>,
}

#[derive(serde::Serialize)]
struct IceServer {
    urls: String,
}

#[derive(serde::Serialize)]
struct TunnelInfo {
    url: Option<String>,
}

/// The public tunnel this server has open, if any. Every client asks, so a
/// joiner's QR page shows the link the host created. A tunnel still opening
/// reports none rather than making the asker wait.
async fn tunnel_get(State(server): State<Arc<Server>>) -> Json<TunnelInfo> {
    let url = server
        .tunnel
        .try_lock()
        .ok()
        .and_then(|mut tunnel| tunnel.url());
    Json(TunnelInfo { url })
}

/// Open the public tunnel that exposes this server to players elsewhere. Only
/// the machine running the server may ask, so a remote player cannot expose it.
async fn tunnel_start(
    State(server): State<Arc<Server>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Result<Json<TunnelInfo>, (StatusCode, String)> {
    if !is_local(peer, &headers) {
        return Err((StatusCode::FORBIDDEN, "the tunnel is local only".into()));
    }
    let url = server
        .tunnel
        .lock()
        .await
        .start(server.port)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    Ok(Json(TunnelInfo { url: Some(url) }))
}

async fn tunnel_stop(
    State(server): State<Arc<Server>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> StatusCode {
    if !is_local(peer, &headers) {
        return StatusCode::FORBIDDEN;
    }
    server.tunnel.lock().await.stop().await;
    StatusCode::NO_CONTENT
}

#[derive(serde::Deserialize)]
struct Params {
    room: Option<String>,
    token: Option<String>,
    seed: Option<u64>,
    /// `1` when the client wants to host: only then may a missing room be
    /// created. A join to a missing room is refused.
    host: Option<u8>,
    /// Local tanks the client drives; zero joins as a spectator.
    locals: Option<u32>,
    /// `1` when a created room starts from the Proboj preset.
    proboj: Option<u8>,
}

async fn ws_handler(
    State(server): State<Arc<Server>>,
    Query(params): Query<Params>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    ws.max_message_size(MAX_MESSAGE)
        .on_upgrade(move |socket| handle_socket(server, socket, params))
}

async fn handle_socket(server: Arc<Server>, socket: WebSocket, params: Params) {
    let create = params.host == Some(1);
    let requested = match params.room.as_deref().filter(|room| !room.is_empty()) {
        Some(raw) => match room::normalize_code(raw) {
            Some(code) => Some(code),
            None => {
                reject(socket, "bad room code".into()).await;
                return;
            }
        },
        None => None,
    };
    if requested.is_none() && !create {
        reject(socket, "enter a room code".into()).await;
        return;
    }
    let seed = params
        .seed
        .map_or_else(default_seed, |seed| seed & tunneler_core::config::MAX_SEED);
    let config = if params.proboj == Some(1) {
        GameConfig::proboj_match(seed)
    } else {
        let mut config = server.default_config.clone();
        config.rules.seed = seed;
        config
    };

    let Some((_, cmd)) = server
        .room_sender(
            requested.as_deref(),
            config,
            create,
            params.proboj == Some(1),
        )
        .await
    else {
        reject(socket, format!("no room {}", requested.unwrap_or_default())).await;
        return;
    };
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::channel(CLIENT_QUEUE);
    let (pong_tx, mut pong_rx) = mpsc::channel(PONG_QUEUE);
    let (kick_tx, mut kick_rx) = oneshot::channel();
    let (id_tx, id_rx) = oneshot::channel();
    let writer = tokio::spawn(async move {
        let mut ping =
            tokio::time::interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
        loop {
            tokio::select! {
                biased;
                msg = pong_rx.recv() => {
                    let Some(msg) = msg else { break };
                    if sink
                        .send(Message::Binary(encode(&msg).into()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                msg = rx.recv() => {
                    let Some(msg) = msg else { break };
                    if sink
                        .send(Message::Binary(encode(&msg).into()))
                        .await
                        .is_err()
                    {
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
    let _ = cmd.send(Cmd::Join {
        token: params.token,
        locals: params.locals.unwrap_or(1),
        out: tx.clone(),
        kick: kick_tx,
        id_tx,
    });
    match id_rx.await {
        Ok(Some(id)) => {
            read_client(
                &mut stream,
                &mut kick_rx,
                &pong_tx,
                &cmd,
                id,
                server.quiet,
                server.idle,
            )
            .await;
            let _ = cmd.send(Cmd::Leave { id, out: tx });
        }
        Ok(None) => drop(tx),
        Err(_) => {
            let _ = tx.try_send(error("the room just closed; try again"));
            drop(tx);
        }
    }
    let _ = writer.await;
}

/// Forward a client's messages to its room until it closes or the room drops it.
async fn read_client(
    stream: &mut futures_util::stream::SplitStream<WebSocket>,
    kick: &mut oneshot::Receiver<()>,
    pong: &Sender,
    cmd: &mpsc::UnboundedSender<Cmd>,
    id: u32,
    quiet: Duration,
    idle: Duration,
) {
    let mut released = false;
    loop {
        let wait = if released {
            idle.saturating_sub(quiet)
        } else {
            quiet
        };
        let msg = tokio::select! {
            biased;
            _ = &mut *kick => return,
            msg = tokio::time::timeout(wait, stream.next()) => msg,
        };
        let msg = match msg {
            Ok(Some(Ok(msg))) => msg,
            Err(_) if !released => {
                released = true;
                let _ = cmd.send(Cmd::Quiet { id });
                continue;
            }
            _ => return,
        };
        released = false;
        let bytes = match msg {
            Message::Binary(b) => b,
            Message::Close(_) => return,
            _ => continue,
        };
        let Ok(client) = decode_client(&bytes) else {
            continue;
        };
        if let Some(pb::client_message::Kind::Ping(ping)) = &client.kind {
            let _ = pong.try_send(pb::ServerMessage {
                kind: Some(pb::server_message::Kind::Pong(pb::Pong { at: ping.at })),
            });
            continue;
        }
        let _ = cmd.send(Cmd::Client { id, msg: client });
    }
}

fn spawn_room(
    rooms: Rooms,
    code: String,
    room: impl std::future::Future<Output = ()> + Send + 'static,
) {
    let task = tokio::spawn(room);
    tokio::spawn(async move {
        let _ = task.await;
        rooms.lock().await.remove(&code);
    });
}

async fn run_room(
    mut rx: mpsc::UnboundedReceiver<Cmd>,
    cmd: mpsc::UnboundedSender<Cmd>,
    code: String,
    mut room: Room,
    players: Arc<AtomicUsize>,
    contenders: Arc<Catalog>,
    recordings: PathBuf,
) {
    let mut recorder = MatchRecorder::new(recordings, code.clone());
    let mut profile = std::env::var("TUNNELER_PROFILE")
        .ok()
        .filter(|value| value != "0")
        .map(|_| TickProfile::default());
    let mut profile_ticks = 0;
    let mut last_gap = Instant::now();
    let mut conns: HashMap<u32, Conn> = HashMap::new();
    let mut external: Option<Outside> = None;
    let mut commands: HashMap<String, String> = HashMap::new();
    let mut ticker = tokio::time::interval(TICK);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut speed_acc = 0;
    let mut sweep = tokio::time::interval(Duration::from_secs(1));
    let mut empty_since: Option<Instant> = None;

    loop {
        tokio::select! {
            Some(received) = rx.recv() => {
                match received {
                    Cmd::Join { token, locals, out, kick, id_tx } => match room.join_as(token.as_deref(), locals) {
                        Ok((id, outcome)) => {
                            if let Some(displaced) = conns.insert(id, Conn { tx: out, kick }) {
                                let _ = displaced.tx.try_send(room::kicked());
                            }
                            players.store(conns.len(), Ordering::Relaxed);
                            empty_since = None;
                            tracing::info!(room = %code, id, seats = room.players().len(), "join");
                            let _ = id_tx.send(Some(id));
                            sync_external(&mut room, &commands, &mut external);
                            dispatch(&mut conns, &mut room, &players, &cmd, id, outcome);
                        }
                        Err(message) => {
                            let _ = out.try_send(error(message));
                            let _ = id_tx.send(None);
                        }
                    },
                    Cmd::Client { id, msg } => {
                        let serial = room.match_serial();
                        let outcome = match &msg.kind {
                            Some(pb::client_message::Kind::SetEntrants(entrants)) => blocking(|| {
                                select_entrants(&mut room, id, &entrants.names, &contenders, &mut commands)
                            }),
                            Some(pb::client_message::Kind::Cheat(cheat))
                                if cheat.op == pb::CheatOp::SimStepTicks as i32 =>
                            {
                                blocking(|| step_ticks_with_bots(&mut room, &mut external, id, cheat))
                            }
                            _ => room.handle(id, &msg),
                        };
                        if room.match_serial() != serial {
                            external = None;
                            blocking(|| refresh_external_commands(&room, &contenders, &mut commands));
                        }
                        sync_external(&mut room, &commands, &mut external);
                        recorder.observe(&room, &outcome);
                        dispatch(&mut conns, &mut room, &players, &cmd, id, outcome);
                    }
                    Cmd::Leave { id, out } => {
                        if conns.get(&id).is_some_and(|conn| conn.tx.same_channel(&out)) {
                            conns.remove(&id);
                            players.store(conns.len(), Ordering::Relaxed);
                            let outcome = room.leave(id);
                            tracing::info!(room = %code, id, "leave");
                            dispatch(&mut conns, &mut room, &players, &cmd, id, outcome);
                        }
                    }
                    Cmd::Quiet { id } => room.stop_tanks(id),
                    Cmd::Broadcast { msg, match_serial } => {
                        if match_serial == room.match_serial() {
                            deliver(&mut conns, &mut room, &players, None, 0, Outcome(vec![(Recipients::All, msg)]));
                        }
                    }
                }
            }
            _ = ticker.tick() => {
                let work_at = Instant::now();
                let advancing = room.is_advancing();
                if advancing {
                    if let Some(profile) = profile.as_mut() {
                        profile.gap.add(last_gap);
                    }
                    last_gap = Instant::now();
                }
                sync_external(&mut room, &commands, &mut external);
                speed_acc += room.speed();
                while speed_acc >= SPEED_SCALE {
                    speed_acc -= SPEED_SCALE;
                    if room.external_turn_due(BOT_TICKS) {
                        if let Some(bots) = external.as_mut().and_then(|outside| outside.bots.as_mut()) {
                            run_external_turn(&mut room, bots);
                        }
                    }
                    let tick_at = Instant::now();
                    let outcome = room.tick();
                    let tick_time = tick_at.elapsed();
                    sync_external(&mut room, &commands, &mut external);
                    recorder.observe(&room, &outcome);
                    let broadcast_at = Instant::now();
                    dispatch(&mut conns, &mut room, &players, &cmd, 0, outcome);
                    if let Some(profile) = profile.as_mut().filter(|_| advancing) {
                        profile.tick.add_duration(tick_time);
                        profile.broadcast.add(broadcast_at);
                        profile_ticks += 1;
                    }
                }
                if let Some(profile) = profile.as_mut().filter(|_| advancing) {
                    profile.work.add(work_at);
                    if profile_ticks >= PROFILE_TICKS {
                        profile_ticks = 0;
                        print_profile(profile, &room, &code);
                    }
                }
            }
            _ = sweep.tick() => {
                if room.is_empty() {
                    let since = *empty_since.get_or_insert_with(Instant::now);
                    if since.elapsed() > EMPTY_ROOM_TTL {
                        break;
                    }
                } else {
                    empty_since = None;
                }
            }
        }
    }

    if let Some(profile) = profile.as_mut() {
        print_profile(profile, &room, &code);
    }
    tracing::info!(room = %code, "room closed");
}

fn print_profile(profile: &mut TickProfile, room: &Room, code: &str) {
    let tick = room.sim().map_or(0, |sim| sim.tick);
    for line in profile.report(tick).iter().flat_map(|lines| lines.lines()) {
        eprintln!("profile room={code} {line}");
    }
}

fn blocking<T>(f: impl FnOnce() -> T) -> T {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(f)
        }
        _ => f(),
    }
}

/// Build the computer seats from the catalog. Only the server resolves names to
/// commands; the client cannot ask for a command of its own.
fn select_entrants(
    room: &mut Room,
    id: u32,
    names: &[String],
    catalog: &Catalog,
    commands: &mut HashMap<String, String>,
) -> Outcome {
    if room.host() != Some(id) || room.phase() != Phase::Lobby {
        return Outcome::default();
    }
    let mut goodboy = 0;
    let mut external = Vec::new();
    commands.clear();
    for name in names {
        if name == "goodboy" {
            goodboy += 1;
        } else if let Some(command) = catalog.command_for(name) {
            external.push(name.clone());
            commands.insert(name.clone(), command);
        }
    }
    room.set_seats(id, goodboy, &external)
}

fn refresh_external_commands(
    room: &Room,
    catalog: &Catalog,
    commands: &mut HashMap<String, String>,
) {
    let old = std::mem::take(commands);
    for source in room.external_sources() {
        if let Some(command) = catalog.command_for(&source) {
            commands.insert(source.clone(), command);
        } else if let Some(command) = old.get(&source) {
            commands.insert(source, command.clone());
        }
    }
}

/// The outside bots of one match. `bots` is `None` when starting them failed,
/// so the room does not retry every tick.
struct Outside {
    serial: u32,
    bots: Option<External>,
}

fn sync_external(
    room: &mut Room,
    commands: &HashMap<String, String>,
    external: &mut Option<Outside>,
) {
    if room.phase() != Phase::Running {
        *external = None;
        return;
    }
    let seats = room.external_seats();
    if let Some(outside) = external
        .as_mut()
        .filter(|outside| outside.serial == room.match_serial())
    {
        if let Some(bots) = outside.bots.as_mut() {
            let slots: Vec<usize> = seats.iter().map(|(slot, ..)| *slot).collect();
            bots.set_slots(&slots);
        }
        return;
    }
    *external = None;
    let Some(sim) = room.sim() else {
        return;
    };
    let launch: Option<Vec<(usize, String, String)>> = seats
        .iter()
        .map(|(slot, name, source)| Some((*slot, name.clone(), commands.get(source)?.clone())))
        .collect();
    let Some(launch) = launch.filter(|launch| !launch.is_empty()) else {
        return;
    };
    let bots = blocking(|| External::new(sim, &launch, BOT_TICKS, BOT_TIMEOUT))
        .inspect_err(|err| tracing::warn!("outside bots: {err}"))
        .ok();
    *external = Some(Outside {
        serial: room.match_serial(),
        bots,
    });
}

/// The host stepping a paused match, with one outside-bot turn every few ticks.
fn step_ticks_with_bots(
    room: &mut Room,
    external: &mut Option<Outside>,
    id: u32,
    cheat: &pb::Cheat,
) -> Outcome {
    room.step_ticks_with(id, cheat.value, |room| {
        if room.external_step_due(BOT_TICKS) {
            if let Some(bots) = external.as_mut().and_then(|outside| outside.bots.as_mut()) {
                run_external_turn(room, bots);
            }
        }
    })
}

/// One turn for every outside seat, then their buttons lead the next ticks.
fn run_external_turn(room: &mut Room, bots: &mut External) {
    let Some(sim) = room.sim() else {
        return;
    };
    let turn = match blocking(|| bots.turn(sim)) {
        Ok(turn) => turn,
        Err(err) => {
            tracing::warn!("outside bots: {err}");
            return;
        }
    };
    for (index, (_, buttons)) in turn.inputs.into_iter().enumerate() {
        room.set_external_input(index, buttons);
    }
    for (index, (_, overlay)) in turn.overlays.into_iter().enumerate() {
        room.set_external_overlay(index, overlay);
    }
}

/// Route what the room produced. A player who has stepped out of the match gets
/// no match traffic until it rejoins. A client whose queue is full is
/// disconnected rather than left to lag: dropping its input stream would desync
/// it, while a reconnect resyncs from a snapshot. Each disconnect queues what the
/// room says about the leaving player. Snapshots are deflated here: the timer
/// snapshot off the room task, the rest inline to keep their order.
fn dispatch(
    conns: &mut HashMap<u32, Conn>,
    room: &mut Room,
    players: &AtomicUsize,
    cmd: &mpsc::UnboundedSender<Cmd>,
    acting: u32,
    outcome: Outcome,
) {
    deliver(conns, room, players, Some(cmd), acting, outcome);
}

fn deliver(
    conns: &mut HashMap<u32, Conn>,
    room: &mut Room,
    players: &AtomicUsize,
    defer: Option<&mpsc::UnboundedSender<Cmd>>,
    acting: u32,
    outcome: Outcome,
) {
    let mut queue = VecDeque::from(outcome.0);
    while let Some((to, msg)) = queue.pop_front() {
        let msg = match defer {
            Some(cmd) if is_periodic_snapshot(&msg) => {
                let cmd = cmd.clone();
                let match_serial = room.match_serial();
                drop(tokio::task::spawn_blocking(move || {
                    let _ = cmd.send(Cmd::Broadcast {
                        msg: deflate_snapshot(msg, 1),
                        match_serial,
                    });
                }));
                continue;
            }
            _ => deflate_snapshot(msg, 6),
        };
        let mut stale = Vec::new();
        match to {
            Recipients::All => {
                let match_traffic = is_match_traffic(&msg);
                for (id, conn) in conns.iter() {
                    if !(match_traffic && room.is_detached(*id))
                        && conn.tx.try_send(msg.clone()).is_err()
                    {
                        stale.push(*id);
                    }
                }
            }
            Recipients::Acting | Recipients::One(_) => {
                let id = match to {
                    Recipients::One(id) => id,
                    _ => acting,
                };
                let kicked = matches!(msg.kind, Some(pb::server_message::Kind::Kicked(_)));
                if let Some(conn) = conns.get(&id) {
                    if conn.tx.try_send(msg).is_err() {
                        stale.push(id);
                    } else if kicked {
                        conns.remove(&id);
                        players.store(conns.len(), Ordering::Relaxed);
                    }
                }
            }
        }
        for id in stale {
            if let Some(conn) = conns.remove(&id) {
                let _ = conn.kick.send(());
                players.store(conns.len(), Ordering::Relaxed);
                tracing::warn!(id, "client queue failed; disconnecting");
                queue.extend(room.leave(id).0);
            }
        }
    }
}

/// Send the reason the room cannot be entered, then let the socket close.
async fn reject(mut socket: WebSocket, message: String) {
    let msg = error(message);
    let _ = socket.send(Message::Binary(encode(&msg).into())).await;
}

/// Seeds are handed to the browser as JS numbers, so they must stay within
/// 2^53 (and the client's seed field is 32-bit anyway).
fn default_seed() -> u64 {
    room::now_nanos() & 0xffff_ffff
}

fn public_origin() -> Option<String> {
    std::env::var("TUNNELER_PUBLIC")
        .ok()
        .filter(|origin| !origin.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restarted_match_gets_fresh_outside_bots() {
        let mut room = Room::new("TEST".into(), GameConfig::default_match(1));
        let (host, _) = room.join_as(None, 1).unwrap();
        room.join_as(None, 1).unwrap();
        room.set_seats(host, 0, &["cat".to_string()]);
        let commands = HashMap::from([("cat".to_string(), "cat".to_string())]);
        let mut external = None;
        room.start_match(host);
        sync_external(&mut room, &commands, &mut external);
        let first = external.as_ref().map(|outside| outside.serial);
        assert_eq!(first, Some(room.match_serial()));

        let restart = pb::Cheat {
            op: pb::CheatOp::MatchRestart as i32,
            ..Default::default()
        };
        room.handle(
            host,
            &pb::ClientMessage {
                kind: Some(pb::client_message::Kind::Cheat(restart)),
            },
        );
        sync_external(&mut room, &commands, &mut external);
        assert_eq!(
            external.as_ref().map(|outside| outside.serial),
            Some(room.match_serial()),
            "the old match's bots kept running"
        );
    }

    #[test]
    fn a_match_start_refreshes_the_outside_commands() {
        let dir = std::env::temp_dir().join(format!(
            "tunneler-contenders-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("bot.py"), "").unwrap();
        let catalog = Catalog::at(dir.clone());
        let mut room = Room::new("TEST".into(), GameConfig::default_match(1));
        let (host, _) = room.join_as(None, 1).unwrap();
        room.set_seats(host, 0, &["bot".to_string()]);
        let mut commands = HashMap::from([("bot".to_string(), "old".to_string())]);

        refresh_external_commands(&room, &catalog, &mut commands);
        assert!(commands["bot"].contains("bot.py"));

        std::fs::remove_file(dir.join("bot.py")).unwrap();
        commands.insert("bot".to_string(), "kept".to_string());
        refresh_external_commands(&room, &catalog, &mut commands);
        assert_eq!(commands["bot"], "kept");

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_kick_moves_the_outside_seat_to_its_new_tank() {
        let mut room = Room::new("TEST".into(), GameConfig::default_match(1));
        let (host, _) = room.join_as(None, 1).unwrap();
        let (guest, _) = room.join_as(None, 1).unwrap();
        room.set_seats(host, 0, &["cat".to_string()]);
        let commands = HashMap::from([("cat".to_string(), "cat".to_string())]);
        let mut external = None;
        room.start_match(host);
        sync_external(&mut room, &commands, &mut external);

        let kick = pb::Cheat {
            op: pb::CheatOp::RoomKick as i32,
            slot: guest,
            ..Default::default()
        };
        room.handle(
            host,
            &pb::ClientMessage {
                kind: Some(pb::client_message::Kind::Cheat(kick)),
            },
        );
        sync_external(&mut room, &commands, &mut external);
        let bots = external.as_mut().and_then(|outside| outside.bots.as_mut());
        run_external_turn(&mut room, bots.expect("the outside bots survive a kick"));
    }

    #[tokio::test]
    async fn joining_a_room_that_just_closed_says_so() {
        let server = Server::new(
            PathBuf::from("/nonexistent"),
            PathBuf::from("/nonexistent"),
            0,
            "127.0.0.1".parse().unwrap(),
        );
        let (tx, rx) = mpsc::unbounded_channel();
        drop(rx);
        let players = Arc::new(AtomicUsize::new(0));
        server
            .rooms
            .lock()
            .await
            .insert("GONE".into(), RoomHandle { tx, players });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = server.router();
        tokio::spawn(async move {
            let app = app.into_make_service_with_connect_info::<SocketAddr>();
            axum::serve(listener, app).await.unwrap();
        });

        let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}/ws?room=GONE"))
            .await
            .unwrap();
        let first = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("no reply")
            .expect("closed silently")
            .unwrap();
        let tokio_tungstenite::tungstenite::Message::Binary(bytes) = first else {
            panic!("expected a binary message");
        };
        let msg = tunneler_proto::decode_server(&bytes).unwrap();
        assert!(matches!(msg.kind, Some(pb::server_message::Kind::Error(_))));
    }

    #[tokio::test]
    async fn a_silent_client_is_dropped_from_the_room() {
        let mut server = Server::new(
            PathBuf::from("/nonexistent"),
            PathBuf::from("/nonexistent"),
            0,
            "127.0.0.1".parse().unwrap(),
        );
        let tuned = Arc::get_mut(&mut server).unwrap();
        tuned.quiet = Duration::from_millis(100);
        tuned.idle = Duration::from_secs(1);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = server.router();
        tokio::spawn(async move {
            let app = app.into_make_service_with_connect_info::<SocketAddr>();
            axum::serve(listener, app).await.unwrap();
        });
        let (_silent, _) =
            tokio_tungstenite::connect_async(format!("ws://{addr}/ws?room=IDLE&host=1"))
                .await
                .unwrap();
        let players = || async {
            let rooms = server.rooms.lock().await;
            rooms["IDLE"].players.load(Ordering::Relaxed)
        };
        let wait_for = |count| async move {
            tokio::time::timeout(Duration::from_secs(10), async {
                while players().await != count {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
        };
        wait_for(1).await.expect("the client never got a seat");
        wait_for(0)
            .await
            .expect("the silent client still holds a seat");
    }

    #[test]
    fn a_proxied_request_is_not_local() {
        let loopback: SocketAddr = "127.0.0.1:3000".parse().unwrap();
        let mapped: SocketAddr = "[::ffff:127.0.0.1]:3000".parse().unwrap();
        let mut headers = HeaderMap::new();
        assert!(is_local(loopback, &headers));
        assert!(is_local(mapped, &headers));
        headers.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.9"));
        assert!(!is_local(loopback, &headers));
        assert!(!is_local(
            "192.168.1.9:3000".parse().unwrap(),
            &HeaderMap::new()
        ));
    }

    #[tokio::test]
    async fn a_room_that_panics_is_unlisted() {
        let rooms: Rooms = Arc::new(Mutex::new(HashMap::new()));
        let (tx, _rx) = mpsc::unbounded_channel();
        let handle = RoomHandle {
            tx,
            players: Arc::new(AtomicUsize::new(0)),
        };
        rooms.lock().await.insert("DEAD".into(), handle);
        spawn_room(rooms.clone(), "DEAD".into(), async { panic!("boom") });
        for _ in 0..50 {
            if rooms.lock().await.is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the dead room is still listed");
    }

    fn msg(kind: pb::server_message::Kind) -> pb::ServerMessage {
        pb::ServerMessage { kind: Some(kind) }
    }

    /// A proxy appends the address it saw, so only the last entry is trusted.
    #[test]
    fn a_forwarded_address_is_the_last_hop() {
        let peer: SocketAddr = "127.0.0.1:3000".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.9, 198.51.100.7"),
        );
        assert_eq!(
            client_ip(peer, &headers),
            Some("198.51.100.7".parse().unwrap())
        );
    }

    #[test]
    fn forwarded_header_lines_use_the_last_address() {
        let peer: SocketAddr = "127.0.0.1:3000".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.append("x-forwarded-for", HeaderValue::from_static("203.0.113.9"));
        headers.append("x-forwarded-for", HeaderValue::from_static("198.51.100.7"));
        assert_eq!(
            client_ip(peer, &headers),
            Some("198.51.100.7".parse().unwrap())
        );
    }

    /// Otherwise every client of a loopback proxy shares one bucket.
    #[test]
    fn a_loopback_peer_without_a_forwarded_address_has_none() {
        let peer: SocketAddr = "127.0.0.1:3000".parse().unwrap();
        assert_eq!(client_ip(peer, &HeaderMap::new()), None);
    }

    /// A dual-stack listener reports the proxy as `::ffff:127.0.0.1`, which is
    /// not loopback until it is canonicalized.
    #[test]
    fn a_mapped_loopback_peer_still_uses_the_forwarded_address() {
        let peer: SocketAddr = "[::ffff:127.0.0.1]:3000".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("198.51.100.7"));
        assert_eq!(
            client_ip(peer, &headers),
            Some("198.51.100.7".parse().unwrap())
        );
    }

    /// A client that stops draining its queue is disconnected, not left to lag
    /// behind the match and not allowed to grow memory without bound.
    #[tokio::test]
    async fn a_full_client_queue_drops_that_client() {
        let mut room = Room::new("FULL".into(), GameConfig::faithful_original(1));
        let (slow, _) = room.join_as(None, 1).unwrap();
        let (fast, _) = room.join_as(None, 1).unwrap();
        let mut conns = HashMap::new();
        let (slow_tx, mut slow_rx) = mpsc::channel(1);
        let (slow_kick, mut kicked) = oneshot::channel();
        conns.insert(
            slow,
            Conn {
                tx: slow_tx.clone(),
                kick: slow_kick,
            },
        );
        let (fast_tx, mut fast_rx) = mpsc::channel(4);
        let (fast_kick, _) = oneshot::channel();
        conns.insert(
            fast,
            Conn {
                tx: fast_tx,
                kick: fast_kick,
            },
        );
        slow_tx
            .try_send(msg(pb::server_message::Kind::Lobby(pb::Lobby::default())))
            .unwrap();
        let players = AtomicUsize::new(conns.len());

        let (cmd, _) = mpsc::unbounded_channel();
        let lobby = msg(pb::server_message::Kind::Lobby(pb::Lobby::default()));

        dispatch(
            &mut conns,
            &mut room,
            &players,
            &cmd,
            0,
            Outcome(vec![(Recipients::All, lobby)]),
        );

        assert!(!conns.contains_key(&slow));
        assert!(conns.contains_key(&fast));
        assert_eq!(players.load(Ordering::Relaxed), 1);
        assert!(
            kicked.try_recv().is_ok(),
            "the dropped client is not kicked"
        );
        assert!(
            fast_rx.try_recv().is_ok(),
            "the healthy client missed a message"
        );
        assert!(
            room.players().iter().any(|p| p.id == slow && !p.connected),
            "the dropped player kept its seat"
        );
        assert!(slow_rx.try_recv().is_ok(), "the queued message was lost");
    }
}
