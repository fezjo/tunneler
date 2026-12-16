//! LAN discovery over UDP. A server answers a fixed query with the port its
//! HTTP/WebSocket front end listens on; the client learns the server's address
//! from the reply source, so the server never has to know its own LAN IP.

use std::{io, net::Ipv4Addr, time::Duration};

use tokio::{net::UdpSocket, time::Instant};

pub const PORT: u16 = 38983;
pub const QUERY: &[u8] = b"TUNNELER?";
const PREFIX: &[u8] = b"TUNNELER ";

fn reply(http_port: u16) -> String {
    format!("TUNNELER {http_port}")
}

fn parse_reply(bytes: &[u8]) -> Option<u16> {
    let rest = bytes.strip_prefix(PREFIX)?;
    std::str::from_utf8(rest).ok()?.trim().parse().ok()
}

/// Answer discovery queries on `socket` forever.
pub async fn respond(socket: UdpSocket, http_port: u16) -> io::Result<()> {
    let answer = reply(http_port);
    let mut buf = [0u8; 64];
    loop {
        let (n, peer) = socket.recv_from(&mut buf).await?;
        if &buf[..n] == QUERY {
            socket.send_to(answer.as_bytes(), peer).await?;
        }
    }
}

/// Broadcast a query and collect `http://host:port` for every server that
/// answers within `timeout`.
pub async fn find(timeout: Duration) -> io::Result<Vec<String>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    socket.set_broadcast(true)?;
    for target in [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST] {
        socket.send_to(QUERY, (target, PORT)).await?;
    }

    let deadline = Instant::now() + timeout;
    let mut found = Vec::new();
    let mut buf = [0u8; 64];
    while let Ok(Ok((n, peer))) =
        tokio::time::timeout_at(deadline, socket.recv_from(&mut buf)).await
    {
        if let Some(port) = parse_reply(&buf[..n]) {
            let url = format!("http://{}:{}", peer.ip(), port);
            if !found.contains(&url) {
                found.push(url);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_carries_the_http_port() {
        assert_eq!(parse_reply(reply(8080).as_bytes()), Some(8080));
        assert_eq!(parse_reply(b"not a tunneler reply"), None);
    }

    #[tokio::test]
    async fn a_query_is_answered_with_the_http_port() {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = socket.local_addr().unwrap();
        tokio::spawn(respond(socket, 8123));

        let client = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        client.send_to(QUERY, addr).await.unwrap();
        let mut buf = [0u8; 64];
        let (n, _) = tokio::time::timeout(Duration::from_secs(2), client.recv_from(&mut buf))
            .await
            .expect("the server answers")
            .unwrap();
        assert_eq!(parse_reply(&buf[..n]), Some(8123));
    }
}
