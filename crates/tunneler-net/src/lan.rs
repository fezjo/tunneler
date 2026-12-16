//! Rooms a local server offers, published to a shared server so devices on the
//! same network can find them without a link. Entries are keyed by the public
//! network the publisher reached the shared server from, and expire unless it
//! refreshes them.

use std::{
    collections::HashMap,
    net::IpAddr,
    time::{Duration, Instant},
};

pub const TTL: Duration = Duration::from_secs(30);
const MAX_ROOMS_PER_NETWORK: usize = 16;

#[derive(Clone, serde::Serialize)]
pub struct Room {
    pub code: String,
    pub base: String,
    pub players: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Network {
    V4([u8; 4]),
    V6([u8; 8]),
}

fn network(ip: IpAddr) -> Network {
    match ip {
        IpAddr::V4(v4) => Network::V4(v4.octets()),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return Network::V4(v4.octets());
            }
            let mut prefix = [0; 8];
            prefix.copy_from_slice(&v6.octets()[..8]);
            Network::V6(prefix)
        }
    }
}

#[derive(Default)]
pub struct LanRooms {
    seen: HashMap<(Network, String), (Room, Instant)>,
}

impl LanRooms {
    fn prune(&mut self, now: Instant) {
        self.seen
            .retain(|_, (_, seen)| now.saturating_duration_since(*seen) < TTL);
    }

    pub fn register(&mut self, ip: IpAddr, room: Room, now: Instant) {
        self.prune(now);
        let network = network(ip);
        let key = (network, room.code.clone());
        let known = self.seen.contains_key(&key);
        let full = self
            .seen
            .keys()
            .filter(|(peer, _)| *peer == network)
            .count()
            >= MAX_ROOMS_PER_NETWORK;
        if !known && full {
            return;
        }
        self.seen.insert(key, (room, now));
    }

    pub fn live(&mut self, ip: IpAddr, now: Instant) -> Vec<Room> {
        self.prune(now);
        let network = network(ip);
        let mut rooms: Vec<Room> = self
            .seen
            .iter()
            .filter(|((peer, _), _)| *peer == network)
            .map(|(_, (room, _))| room.clone())
            .collect();
        rooms.sort_by(|a, b| a.code.cmp(&b.code));
        rooms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(code: &str) -> Room {
        Room {
            code: code.into(),
            base: "http://192.168.1.5:1989".into(),
            players: 1,
        }
    }

    #[test]
    fn only_the_publisher_network_sees_a_room() {
        let mut rooms = LanRooms::default();
        let t0 = Instant::now();
        rooms.register("1.1.1.1".parse().unwrap(), room("AAA"), t0);

        assert_eq!(rooms.live("1.1.1.1".parse().unwrap(), t0).len(), 1);
        assert!(rooms.live("2.2.2.2".parse().unwrap(), t0).is_empty());
    }

    #[test]
    fn ipv6_addresses_on_one_lan_share_a_room() {
        let mut rooms = LanRooms::default();
        let t0 = Instant::now();
        rooms.register("2001:db8:1:2::1".parse().unwrap(), room("AAA"), t0);

        assert_eq!(rooms.live("2001:db8:1:2::99".parse().unwrap(), t0).len(), 1);
        assert!(rooms
            .live("2001:db8:1:3::1".parse().unwrap(), t0)
            .is_empty());
    }

    #[test]
    fn mapped_ipv4_addresses_keep_their_address() {
        let mut rooms = LanRooms::default();
        let t0 = Instant::now();
        rooms.register("::ffff:1.2.3.4".parse().unwrap(), room("AAA"), t0);

        assert_eq!(rooms.live("1.2.3.4".parse().unwrap(), t0).len(), 1);
        assert!(rooms.live("::ffff:5.6.7.8".parse().unwrap(), t0).is_empty());
    }

    #[test]
    fn stale_rooms_drop_out_and_are_deduped() {
        let mut rooms = LanRooms::default();
        let t0 = Instant::now();
        let ip = "1.1.1.1".parse().unwrap();
        rooms.register(ip, room("AAA"), t0);
        rooms.register(ip, room("AAA"), t0);

        assert_eq!(rooms.live(ip, t0).len(), 1);
        assert!(rooms.live(ip, t0 + TTL).is_empty());
    }

    #[test]
    fn a_refresh_keeps_a_room_alive() {
        let mut rooms = LanRooms::default();
        let t0 = Instant::now();
        let ip = "1.1.1.1".parse().unwrap();
        rooms.register(ip, room("AAA"), t0);
        rooms.register(ip, room("AAA"), t0 + TTL - Duration::from_secs(1));

        assert_eq!(rooms.live(ip, t0 + TTL).len(), 1);
    }
}
