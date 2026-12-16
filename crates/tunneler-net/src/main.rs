use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::Duration,
};

use axum::serve::{Listener, ListenerExt};
use tokio::net::UdpSocket;
use tunneler_net::{discovery, server::Server};

const HELP: &str = "tunneler-net: game server, web client host and LAN discovery

usage: tunneler-net [--help | --version | discover]

  discover   list servers answering on the LAN, then exit

environment:
  TUNNELER_ADDR        listen address (0.0.0.0:1989)
  TUNNELER_WEB         built web client directory (web/dist)
  TUNNELER_RECORDINGS  recordings directory (recordings)
  TUNNELER_CONTENDERS  bot catalog directory (proboj/bots)
  TUNNELER_PUBLIC      page origin allowed to call this server
  TUNNELER_STUN        STUN server (public default, empty disables)";

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();
    let mut args = std::env::args();
    args.next();
    match args.next().as_deref() {
        Some("--version" | "-V") => {
            println!("tunneler-net {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return;
        }
        Some("discover") => return discover().await,
        _ => {}
    }

    let addr = std::env::var("TUNNELER_ADDR").unwrap_or_else(|_| "0.0.0.0:1989".into());
    let web = std::env::var("TUNNELER_WEB").unwrap_or_else(|_| "web/dist".into());
    let recordings = std::env::var("TUNNELER_RECORDINGS").unwrap_or_else(|_| "recordings".into());
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| panic!("bind {addr}: {e}"));
    let listener = listener.tap_io(|stream| {
        if let Err(e) = stream.set_nodelay(true) {
            tracing::warn!("TCP_NODELAY: {e}");
        }
    });
    let http_port = listener.local_addr().unwrap().port();
    let bind_ip = listener.local_addr().unwrap().ip();
    let server = Server::new(
        PathBuf::from(web),
        PathBuf::from(recordings),
        http_port,
        bind_ip,
    );
    let app = server.router();
    tracing::info!("tunneler server on {addr}");
    tokio::spawn(announce(http_port));
    let serve = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    );
    tokio::select! {
        served = serve => served.unwrap(),
        () = stop_signal() => tracing::info!("stopping"),
    }
}

/// SIGTERM or Ctrl-C. Returning from `main` drops every task and the server
/// with them, so the tunnel's cloudflared is killed rather than orphaned.
#[cfg(unix)]
async fn stop_signal() {
    use tokio::signal::unix::{signal, SignalKind};
    let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
    tokio::select! {
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

#[cfg(not(unix))]
async fn stop_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

/// Answer LAN discovery queries so players can find this server without typing
/// its address. A busy port only disables discovery, not the game.
async fn announce(http_port: u16) {
    let addr = (Ipv4Addr::UNSPECIFIED, discovery::PORT);
    match UdpSocket::bind(addr).await {
        Ok(socket) => {
            tracing::info!("discovery on udp {}", discovery::PORT);
            if let Err(e) = discovery::respond(socket, http_port).await {
                tracing::warn!("discovery stopped: {e}");
            }
        }
        Err(e) => tracing::warn!("discovery unavailable: {e}"),
    }
}

async fn discover() {
    match discovery::find(Duration::from_secs(2)).await {
        Ok(found) if found.is_empty() => println!("no tunneler servers found"),
        Ok(found) => {
            for url in found {
                println!("{url}");
            }
        }
        Err(e) => eprintln!("discovery failed: {e}"),
    }
}
