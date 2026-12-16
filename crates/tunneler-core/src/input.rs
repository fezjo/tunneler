use std::collections::VecDeque;

use crate::shape::Dir;

pub const BTN_UP: u8 = 1;
pub const BTN_DOWN: u8 = 2;
pub const BTN_LEFT: u8 = 4;
pub const BTN_RIGHT: u8 = 8;
pub const BTN_FIRE: u8 = 16;
/// The buttons a player can press.
pub const BTN_PLAYER: u8 = BTN_UP | BTN_DOWN | BTN_LEFT | BTN_RIGHT | BTN_FIRE;
/// Set by a runner on a seat that has left the match: the tank is not brought
/// back when it dies.
pub const BTN_RETIRED: u8 = 128;

/// One decision's worth of input, shared by every bot front-end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub dir: Option<Dir>,
    pub fire: bool,
}

impl Input {
    pub fn buttons(self) -> u8 {
        let dir = match self.dir {
            Some(Dir::N) => BTN_UP,
            Some(Dir::NE) => BTN_UP | BTN_RIGHT,
            Some(Dir::E) => BTN_RIGHT,
            Some(Dir::SE) => BTN_DOWN | BTN_RIGHT,
            Some(Dir::S) => BTN_DOWN,
            Some(Dir::SW) => BTN_DOWN | BTN_LEFT,
            Some(Dir::W) => BTN_LEFT,
            Some(Dir::NW) => BTN_UP | BTN_LEFT,
            None => 0,
        };
        dir | if self.fire { BTN_FIRE } else { 0 }
    }
}

/// Cancel opposing buttons into at most one direction.
pub fn normalize(buttons: u8) -> Option<Dir> {
    let mut up = buttons & BTN_UP != 0;
    let mut down = buttons & BTN_DOWN != 0;
    let mut left = buttons & BTN_LEFT != 0;
    let mut right = buttons & BTN_RIGHT != 0;
    if up && down {
        up = false;
        down = false;
    }
    if left && right {
        left = false;
        right = false;
    }
    match (up, down, left, right) {
        (true, false, false, false) => Some(Dir::N),
        (true, false, false, true) => Some(Dir::NE),
        (false, false, false, true) => Some(Dir::E),
        (false, true, false, true) => Some(Dir::SE),
        (false, true, false, false) => Some(Dir::S),
        (false, true, true, false) => Some(Dir::SW),
        (false, false, true, false) => Some(Dir::W),
        (true, false, true, false) => Some(Dir::NW),
        _ => None,
    }
}

fn held(state: Option<Dir>) -> u8 {
    Input {
        dir: state,
        fire: false,
    }
    .buttons()
}

fn between(before: u8, run: u8, after: u8) -> bool {
    run & !(before | after) == 0 && run & (before & after) == before & after
}

/// The reconstructor from `docs/input-rules.md`: a run of at most `k` ticks
/// whose buttons lie between its raw neighbours' folds forward into the
/// following run.
#[cfg(test)]
fn reconstruct(stream: &[Option<Dir>], k: usize) -> Vec<Option<Dir>> {
    let mut runs = Vec::new();
    let mut out = Vec::new();
    reconstruct_into(stream, k, &mut runs, &mut out);
    out
}

fn reconstruct_into(
    stream: &[Option<Dir>],
    k: usize,
    runs: &mut Vec<(Option<Dir>, usize)>,
    out: &mut Vec<Option<Dir>>,
) {
    runs.clear();
    for &s in stream {
        match runs.last_mut() {
            Some(last) if last.0 == s => last.1 += 1,
            _ => runs.push((s, 1)),
        }
    }

    out.clear();
    for (i, &(s, len)) in runs.iter().enumerate() {
        let folds = i > 0
            && i + 1 < runs.len()
            && len <= k
            && between(held(runs[i - 1].0), held(s), held(runs[i + 1].0));
        let shown = if folds { runs[i + 1].0 } else { s };
        out.extend(std::iter::repeat_n(shown, len));
    }
}

#[derive(Clone)]
pub struct Reconstructor {
    k: usize,
    raw: VecDeque<Option<Dir>>,
    runs: Vec<(Option<Dir>, usize)>,
    window: Vec<Option<Dir>>,
    out: Vec<Option<Dir>>,
}

impl Reconstructor {
    pub fn new(k: usize) -> Self {
        Reconstructor {
            k,
            raw: VecDeque::new(),
            runs: Vec::new(),
            window: Vec::new(),
            out: Vec::new(),
        }
    }

    /// The buffered normalized states; the runs/window/out scratch buffers are
    /// rebuilt on every `push`, so only `raw` is simulation state.
    pub(crate) fn raw(&self) -> &VecDeque<Option<Dir>> {
        &self.raw
    }

    pub(crate) fn set_raw(&mut self, raw: VecDeque<Option<Dir>>) {
        self.raw = raw;
    }

    /// Feed the normalized state for the current tick and read the
    /// reconstructed state `k` ticks back.
    pub fn push(&mut self, state: Option<Dir>) -> Option<Dir> {
        self.raw.push_back(state);
        if self.raw.len() > 2 * self.k + 1 {
            self.raw.pop_front();
        }
        let n = self.raw.len();
        if n <= self.k {
            return None;
        }
        let idx = n - 1 - self.k;
        let lo = idx.saturating_sub(self.k);
        self.window.clear();
        self.window.extend(self.raw.iter().skip(lo).copied());
        reconstruct_into(&self.window, self.k, &mut self.runs, &mut self.out);
        self.out[idx - lo]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_cancels_opposites() {
        assert_eq!(normalize(0), None);
        assert_eq!(normalize(BTN_RIGHT | BTN_LEFT), None);
        assert_eq!(normalize(BTN_UP | BTN_DOWN), None);
        assert_eq!(normalize(BTN_RIGHT | BTN_UP | BTN_LEFT), Some(Dir::N));
        assert_eq!(normalize(BTN_UP | BTN_RIGHT), Some(Dir::NE));
        assert_eq!(normalize(BTN_RIGHT), Some(Dir::E));
        assert_eq!(normalize(BTN_DOWN), Some(Dir::S));
        assert_eq!(normalize(BTN_DOWN | BTN_LEFT), Some(Dir::SW));
        assert_eq!(normalize(BTN_LEFT), Some(Dir::W));
        assert_eq!(normalize(BTN_UP | BTN_LEFT), Some(Dir::NW));
    }

    #[test]
    fn worked_examples() {
        let ne = Some(Dir::NE);
        let e = Some(Dir::E);
        let stop: Option<Dir> = None;

        let mut a = vec![stop; 3];
        a.extend([e; 3]);
        a.extend([ne; 4]);
        let mut want_a = vec![stop; 3];
        want_a.extend([ne; 7]);
        assert_eq!(reconstruct(&a, 3), want_a);

        let mut b = vec![ne; 5];
        b.extend([e; 2]);
        b.extend([stop; 2]);
        let mut want_b = vec![ne; 5];
        want_b.extend([stop; 4]);
        assert_eq!(reconstruct(&b, 3), want_b);

        let mut c = vec![ne; 5];
        c.extend([e; 2]);
        c.extend([ne; 3]);
        assert_eq!(reconstruct(&c, 3), c);

        let mut d = vec![ne; 5];
        d.push(e);
        d.extend([ne; 4]);
        assert_eq!(reconstruct(&d, 3), d);

        let mut f = vec![ne; 5];
        f.extend([e; 2]);
        f.extend([Some(Dir::SE); 5]);
        let mut want_f = vec![ne; 5];
        want_f.extend([Some(Dir::SE); 7]);
        assert_eq!(reconstruct(&f, 3), want_f);

        let mut g = vec![ne; 5];
        g.extend([e; 4]);
        g.extend([stop; 2]);
        assert_eq!(reconstruct(&g, 3), g);

        let mut h = vec![e; 2];
        h.extend([stop; 3]);
        assert_eq!(reconstruct(&h, 3), h);
    }

    #[test]
    fn a_tap_a_pause_and_a_new_direction_stay_as_typed() {
        let ne = Some(Dir::NE);
        let e = Some(Dir::E);
        let mut raw = vec![None; 2];
        raw.push(e);
        raw.extend([None; 3]);
        raw.extend([ne; 4]);
        assert_eq!(reconstruct(&raw, 3), raw);
    }

    #[test]
    fn a_short_run_that_presses_a_new_key_is_deliberate() {
        let ne = Some(Dir::NE);
        let e = Some(Dir::E);
        let mut raw = vec![None];
        raw.extend([ne; 2]);
        raw.extend([e; 3]);
        raw.extend([ne; 3]);
        assert_eq!(reconstruct(&raw, 3), raw);

        let n = Some(Dir::N);
        let mut jog = vec![None];
        jog.extend([e; 2]);
        jog.extend([n; 2]);
        jog.push(ne);
        assert_eq!(reconstruct(&jog, 3), jog);
    }

    #[test]
    fn skew_between_two_keys_resolves_to_the_final_state() {
        let (ur, u, ul, l) = (Some(Dir::NE), Some(Dir::N), Some(Dir::NW), Some(Dir::W));
        let mut press = vec![None];
        press.extend([u; 2]);
        press.extend([ur; 2]);
        let mut want = vec![None];
        want.extend([ur; 4]);
        assert_eq!(reconstruct(&press, 4), want);

        let mut turn = vec![ur; 2];
        turn.extend([u; 2]);
        turn.push(ul);
        turn.extend([l; 4]);
        let mut want = vec![ur; 2];
        want.extend([ul; 2]);
        want.extend([l; 5]);
        assert_eq!(reconstruct(&turn, 4), want);

        let mut release = vec![ur; 2];
        release.extend([u; 2]);
        release.extend([None; 2]);
        let mut want = vec![ur; 2];
        want.extend([None; 4]);
        assert_eq!(reconstruct(&release, 4), want);
    }

    #[test]
    fn the_streaming_reconstructor_matches_the_rule_with_k_ticks_of_lookahead() {
        let states = [None, Some(Dir::E), Some(Dir::N), Some(Dir::NE)];
        for k in 1..=3 {
            for len in 1..=8usize {
                for code in 0..4usize.pow(len as u32) {
                    let raw: Vec<_> = (0..len)
                        .map(|i| states[code / 4usize.pow(i as u32) % 4])
                        .collect();
                    let want = reconstruct(&raw, k);
                    let mut rec = Reconstructor::new(k);
                    let got: Vec<_> = raw.iter().map(|&s| rec.push(s)).collect();
                    for tick in 0..len.saturating_sub(k) {
                        assert_eq!(got[tick + k], want[tick], "k={k} raw={raw:?} tick={tick}");
                    }
                }
            }
        }
    }

    #[test]
    fn long_holds_pass_through() {
        let s = vec![Some(Dir::E); 100];
        assert_eq!(reconstruct(&s, 3), s);
    }

    #[test]
    fn reconstructor_emits_documented_sequence() {
        // Raw `- - - E E E NE NE NE NE`.
        let raw = [
            None,
            None,
            None,
            Some(Dir::E),
            Some(Dir::E),
            Some(Dir::E),
            Some(Dir::NE),
            Some(Dir::NE),
            Some(Dir::NE),
            Some(Dir::NE),
        ];
        let mut rec = Reconstructor::new(3);
        let got: Vec<Option<Dir>> = raw.iter().map(|&s| rec.push(s)).collect();
        // Warm-up covers the first K ticks; the rest lags K ticks behind.
        let want = [
            None,
            None,
            None,
            None,
            None,
            None,
            Some(Dir::NE),
            Some(Dir::NE),
            Some(Dir::NE),
            Some(Dir::NE),
        ];
        assert_eq!(got, want);
    }
}
