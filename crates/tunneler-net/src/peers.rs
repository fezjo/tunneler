//! Peer rooms advertised on a common server. A browser that owns the match
//! registers its room here so others can find it; entries expire unless the
//! owner keeps refreshing them.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

pub const TTL: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct PeerRooms {
    seen: HashMap<String, Instant>,
}

impl PeerRooms {
    pub fn register(&mut self, code: &str, now: Instant) {
        self.seen.insert(code.to_string(), now);
    }

    pub fn remove(&mut self, code: &str) {
        self.seen.remove(code);
    }

    /// Live codes, sorted, dropping entries not refreshed within `TTL`.
    pub fn live(&mut self, now: Instant) -> Vec<String> {
        self.seen
            .retain(|_, seen| now.saturating_duration_since(*seen) < TTL);
        let mut codes: Vec<String> = self.seen.keys().cloned().collect();
        codes.sort();
        codes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_rooms_drop_out_and_are_deduped() {
        let mut rooms = PeerRooms::default();
        let t0 = Instant::now();
        rooms.register("AAA", t0);
        rooms.register("BBB", t0);
        rooms.register("AAA", t0);

        assert_eq!(rooms.live(t0), vec!["AAA".to_string(), "BBB".to_string()]);
        assert_eq!(rooms.live(t0 + TTL - Duration::from_secs(1)).len(), 2);
        assert!(rooms.live(t0 + TTL).is_empty());
    }

    #[test]
    fn refreshing_keeps_a_room_alive() {
        let mut rooms = PeerRooms::default();
        let t0 = Instant::now();
        rooms.register("AAA", t0);
        rooms.register("AAA", t0 + TTL - Duration::from_secs(1));
        assert_eq!(rooms.live(t0 + TTL).len(), 1);
    }
}
