use super::*;

impl Room {
    pub(crate) fn run(&self) -> &Running {
        self.running.as_ref().expect("a match is running")
    }

    pub(crate) fn run_mut(&mut self) -> &mut Running {
        self.running.as_mut().expect("a match is running")
    }
}

pub(crate) fn started_room(n: usize) -> Room {
    let mut room = ai_room();
    for _ in 0..n {
        room.join(None).unwrap();
    }
    let ids: Vec<u32> = room.players().iter().map(|p| p.id).collect();
    for id in ids {
        room.set_ready(id, true);
    }
    assert_eq!(room.phase(), Phase::Running);
    room
}

pub(crate) fn welcome_token(out: &Outcome) -> String {
    let Some(pb::server_message::Kind::Welcome(welcome)) = &out.to_acting()[0].kind else {
        panic!("expected a welcome");
    };
    welcome.token.clone()
}

pub(crate) fn cheat(op: pb::CheatOp) -> pb::Cheat {
    pb::Cheat {
        op: op as i32,
        slot: 0,
        team: 0,
        terrain: 0,
        value: 0,
        x: 0,
        y: 0,
        end_x: 0,
        end_y: 0,
        width: 0,
        height: 0,
        seed: 0,
        state: Vec::new(),
        tick: 0,
    }
}

pub(crate) fn latency_report(ms: u32) -> pb::ClientMessage {
    pb::ClientMessage {
        kind: Some(pb::client_message::Kind::LatencyReport(pb::LatencyReport {
            ms,
            interp: 2,
            jitter: 0,
        })),
    }
}

pub(crate) fn latency_messages(out: &Outcome, id: u32) -> Vec<Vec<u32>> {
    out.to_one(id)
        .into_iter()
        .filter_map(|message| match &message.kind {
            Some(pb::server_message::Kind::Latency(latency)) => Some(latency.ms.clone()),
            _ => None,
        })
        .collect()
}

pub(crate) fn ai_room() -> Room {
    Room::new("TEST".into(), GameConfig::faithful_original(1))
        .with_ai(Some(tunneler_goodboy::brain))
}

pub(crate) fn bot_room() -> Room {
    let mut room = ai_room();
    let (host, _) = room.join(None).unwrap();
    room.set_bots(host, 1);
    room.set_ready(host, true);
    assert_eq!(room.phase(), Phase::Running);
    room
}

/// Tick through the current round's wind-down; return the hold it entered.
pub(crate) fn tick_into_hold(room: &mut Room) -> u32 {
    let end = room.sim().unwrap().tuning.round_end_ticks;
    for _ in 0..=end {
        room.tick();
        if room.run().hold_ticks > 0 {
            return room.run().hold_ticks;
        }
    }
    panic!("the round never entered its hold");
}

pub(crate) fn kill_tank(room: &mut Room, host: u32, slot: u32) {
    let mut kill = cheat(pb::CheatOp::TankKill);
    kill.slot = slot;
    room.cheat(host, &kill);
}
