//! PC-speaker sequencer: a 256-word note ring, and a frame clock that plays
//! three clustered steps per ~18.2 Hz frame, like the DOS original. See
//! `docs/dos/SOUND.md`.

use crate::rng::Pcg32;
use crate::tuning::DOS_FRAMES_PER_SECOND;

/// Slots in the note ring; the cursor wraps to a byte, so 256.
pub const RING: usize = 256;

/// Effect ids, the `select_pattern` argument.
pub const IMPACT: u8 = 0;
pub const DIG: u8 = 1;
pub const TANK: u8 = 2;
pub const DEATH: u8 = 3;
pub const FIRE: u8 = 4;
pub const BLOCKED: u8 = 5;

/// One frame: the DOS BIOS tick the sequencer runs on.
const FRAME_US: u64 = 1_000_000 / DOS_FRAMES_PER_SECOND as u64;
/// Gap between the three clustered steps of a frame.
const CLUSTER_US: u64 = 1000;

/// One item on the sequencer's output.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoundEvent {
    /// `select_pattern(id)` ran for a tank (its slot index).
    Effect { id: u8, player: u8 },
    /// One step sounded this frequency after `gap_ms`; 0 is the speaker off.
    /// A step holds until the next one, so the third step of a frame holds for
    /// almost a full frame.
    Tone { hz: u16, gap_ms: u16 },
}

#[derive(Clone)]
pub struct Song {
    ring: [u16; RING],
    cursor: u8,
    now_us: u64,
    frame_us: u64,
    last_us: u64,
    pub events: Vec<SoundEvent>,
}

impl Song {
    pub fn new() -> Self {
        Song {
            ring: [0; RING],
            cursor: 0,
            now_us: 0,
            frame_us: FRAME_US,
            last_us: 0,
            events: Vec::new(),
        }
    }

    fn put(&mut self, slot: usize, hz: u16) {
        if hz != 0 {
            self.ring[slot & 0xff] = hz;
        }
    }

    /// FUN_1000_0cc6: write an effect's frequencies ahead of the cursor. Effects
    /// 2 and 3 scatter their notes with the runtime `Random`, so they sound
    /// identical on a replay.
    pub fn effect(&mut self, id: u8, player: u8, rng: &mut Pcg32) {
        self.events.push(SoundEvent::Effect { id, player });
        // The fire/move run at the frame start; the bullets resolve one step in,
        // so their effects land one slot later (that is what makes the impact's
        // first and last notes the held ones).
        let c = self.cursor as usize + usize::from(matches!(id, IMPACT | TANK | DEATH));
        match id {
            IMPACT => {
                for i in 1..=4u16 {
                    self.put(c + 2 * i as usize, 0x32 + 0x14 * i);
                }
            }
            DIG => self.put(c + 1, 0x28),
            BLOCKED => {
                for i in 1..=3usize {
                    self.put(c + 2 * i, 0x28);
                    self.put(c + 2 * i + 1, 0x2d);
                }
            }
            FIRE => self.put(c + 1, 5000),
            TANK => {
                for _ in 0..4 {
                    let stride = rng.below(0x350) as usize;
                    let mut pos = 0x100usize;
                    for k in 1..=7u16 {
                        self.put(c + (pos >> 8), 0x28 + 0xf * k);
                        pos += stride;
                    }
                }
                self.put(c + 1, 1000);
            }
            DEATH => {
                for _ in 0..0x28 {
                    let stride = rng.below(0x400) as usize;
                    let mut pos = 0x100usize;
                    for k in 1..=0x16u16 {
                        self.put(c + (pos >> 8), (stride >> 7) as u16 * k + 0x28);
                        pos += stride;
                    }
                }
                self.put(c + 1, 1000);
            }
            _ => {}
        }
    }

    /// Advance the frame clock by `dt_us`; each frame plays three clustered
    /// steps. The clock is independent of the sim tick rate.
    pub fn tick(&mut self, dt_us: u64) {
        self.now_us += dt_us;
        while self.now_us >= self.frame_us {
            self.play_frame();
            self.frame_us += FRAME_US;
        }
    }

    /// FUN_1000_0eaa: clear the slot the cursor leaves, advance it one, and
    /// sound the slot it enters. Three of these make a frame.
    fn play_frame(&mut self) {
        for i in 0..3u64 {
            self.ring[self.cursor as usize] = 0;
            self.cursor = self.cursor.wrapping_add(1);
            let hz = self.ring[self.cursor as usize];
            let at = self.frame_us + i * CLUSTER_US;
            self.events.push(SoundEvent::Tone {
                hz,
                gap_ms: ((at - self.last_us) / 1000) as u16,
            });
            self.last_us = at;
        }
    }

    pub fn cursor(&self) -> u8 {
        self.cursor
    }

    pub fn at(&self, slot: usize) -> u16 {
        self.ring[slot & 0xff]
    }
}

impl Default for Song {
    fn default() -> Self {
        Song::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tones(song: &Song) -> Vec<u16> {
        song.events
            .iter()
            .filter_map(|e| match e {
                SoundEvent::Tone { hz, .. } => Some(*hz),
                _ => None,
            })
            .collect()
    }

    /// A frame plays three steps: two ~1 ms apart, then a ~53 ms hold.
    #[test]
    fn a_frame_plays_a_short_short_long_step() {
        let mut song = Song::new();
        song.tick(FRAME_US);
        let gaps: Vec<u16> = song
            .events
            .iter()
            .filter_map(|e| match e {
                SoundEvent::Tone { gap_ms, .. } => Some(*gap_ms),
                _ => None,
            })
            .collect();
        assert_eq!(gaps, vec![(FRAME_US / 1000) as u16, 1, 1]);
        assert_eq!(tones(&song), vec![0, 0, 0], "an empty frame is silent");
    }

    /// The fire writes `cursor+1`, the first short step, so it is a click.
    #[test]
    fn the_fire_is_a_click() {
        let mut rng = Pcg32::new(1);
        let mut song = Song::new();
        song.effect(FIRE, 0, &mut rng);
        assert_eq!(song.at(1), 5000);
        assert_eq!(song.at(2), 0, "the fire is one slot, not a held note");
    }

    #[test]
    fn the_cursor_wraps_to_a_byte() {
        let mut song = Song::new();
        for _ in 0..100 {
            song.tick(FRAME_US);
        }
        assert_eq!(song.cursor(), (100 * 3) as u8);
    }
}
