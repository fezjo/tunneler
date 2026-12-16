# Movement input rules

Status: **spec of record** for how raw movement input becomes the direction the
simulation acts on. Self-contained.

Implementation: `crates/tunneler-core/src/input.rs`.

## 1. The problem

Players are not machines. When they mean to hold a diagonal, they rarely press
both keys on the same tick — usually one key arrives a few ticks before the
other. The same happens on release: one key lingers for a few ticks after the
player thinks they let go. At 60 Hz a tick is ~17 ms, so a 3-tick skew is ~50 ms.

Three canonical tick sequences (here `NE` = the two keys held together, `E` = one
key alone, `-` = nothing):

| # | Raw input | What the player meant |
|---|-----------|-----------------------|
| A | `- - - E E E NE NE NE` | go NE; the `E` is the NE key arriving late |
| B | `NE NE NE E E - - -` | stop; the `E` is the NE key released late |
| C | `NE NE NE E E NE NE NE` | a deliberate ~33 ms dip to E during an NE hold |

The ruleset must erase A and B (they are noise) while *keeping* C (it is skill).
A and B are locally identical to C until what comes after the `E E` run is
known, so the ruleset needs a little lookahead. That is the whole reason for the
delay below.

## 2. Pipeline

```
raw buttons --normalize--> clean states --reconstruct (K lookahead)--> sim
```

Only the four movement buttons (`up down left right`) take part. `fire` and
`start` are unrelated and are not filtered here.

## 3. Normalize (per tick, stateless)

Cancel opposite buttons; the result is one of nine clean states: `-` (stopped)
or one of the eight directions.

| Buttons held | State |
|---|---|
| `R L` | `-` (cancel) |
| `U D` | `-` (cancel) |
| `R U L` | `U` |
| `R L U D` | `-` |
| `R U` | `NE` |
| `R` | `E` |
| none | `-` |

## 4. Reconstruct (the rule)

Split the normalized stream into **runs** of equal state. Judge every run once,
by the buttons of its two neighbouring runs in the normalized stream. Folding
one run never changes how another is judged.

Keys land a few ticks apart, so a state in the middle of a change only ever
holds buttons that the states on either side hold. A run is **between** its
neighbours when

- every button it holds is held by at least one neighbour, and
- every button both neighbours hold is held by the run.

> A run of length **≤ K** that is **between** its neighbours → transition
> noise: replace it with the state of the run that **follows** it (fold it
> forward).
>
> Any other run of length ≤ K presses or releases a key the neighbours do not
> account for → a deliberate **excursion**: keep it, however short.
>
> A run longer than **K** → always keep it.
>
> The first and the last run have only one neighbour and are always kept.

A run between two equal neighbours is never between them (it differs from both),
so a tap is always kept.

The tank consumes the reconstructed stream **K ticks behind** the raw input. A
run of at most K ticks ends, and shows its next neighbour, within K ticks, so
that is all the lookahead the rule needs (see §7).

*Why "fold forward":* attributing the noise to the state the player ends up in
is what makes presses start early (A) and releases stop early (B). Folding
backward would break both.

## 5. Worked examples (K = 3)

| Raw | Reconstructed | Why |
|---|---|---|
| `- - - E E E NE NE NE …` | `… as NE from the first key` | `E E E` is noise between `-` and `NE` → NE, backdated to the first key |
| `NE ×5, E ×2, - ×2` | `NE ×5, - ×4` | `E E` is noise between `NE` and `-` → stop, backdated to the first release |
| `NE ×5, E ×2, NE ×3` | unchanged | `E E` between equal `NE` → excursion, kept |
| `NE ×5, E, NE ×4` | unchanged | a 1-tick excursion is still signal |
| `NE ×5, E ×2, SE ×5` | `NE ×5, SE ×7` | diagonal turn; the stray `E` is folded, turn anchored to the release |
| `NE ×5, E ×4, - ×2` | unchanged | `E ×4 > K` → a real command, not noise |
| `E ×2, - ×3` | unchanged | short run between equal stops (`-`) → excursion, kept |
| `- U U NE NE` | `- NE NE NE NE` | `U` is between `-` and `NE` |
| `NE NE U U NW W W W W` (K=4) | `NE NE NW NW W W W W W` | `U` is between `NE` and `NW`; `NW` is between `U` and `W` |
| `- NE NE E E E NE NE NE` | unchanged | the leading `NE` presses `U`, which neither `-` nor `E` explains |
| `- E E U U NE` | unchanged | `E` is not between `-` and `U`; `U` is not between `E` and `NE` |
| `- - E - - - NE NE NE NE` | unchanged | a pause releases every key; it is not skew |

## 6. Properties

- **Excursions survive at any length.** K only ever bounds *transition* noise.
  Skew always appears between two *different* states and holds only their
  buttons, so it can never hide in the excursion clause.
- **Transitions are anchored to the start of the noisy window.** A press starts
  on the tick the first key landed; a stop/release stops on the tick the first
  key was released.
- **Long holds are untouched.** Anything held more than K ticks is passed
  through verbatim.
- **A tap stays a tap.** A short run between two equal states survives even if
  more input follows soon after: `- - E - - - - NE` keeps the `E`.
- **A press or release the neighbours do not explain is kept.** `UR L L UR`
  keeps the `L`.
- Deterministic and total: every input stream has exactly one reconstruction.

## 7. Latency and warm-up

The reconstructor needs K ticks of future input to classify the current tick, so
the simulation runs K ticks behind the raw input. That is the cost of the whole
scheme, and it is uniform.

A lower average latency is possible by resolving a tick as soon as its fate is
decided rather than at a fixed deadline.

During the first K ticks the reconstructor emits `-` (the warm-up); the tank
starts still, so this is not observable.

An exhaustive test in `input.rs` feeds every short input sequence through the
streaming `Reconstructor` and checks it against this rule, so K ticks of
lookahead is always sufficient.

## 8. Parameters

- `K` — the reconstruction window, in ticks. Default **4** (≈56 ms at 72 Hz,
  enough to absorb the worst skew seen so far). Raise it if playtesting shows
  longer skew; lower it if the latency bites.

K trades two things:

- **Larger K** absorbs longer press/release skew, at the cost of more input
  latency.
- **Smaller K** reacts faster but leaves more skew visible.

## 9. Known consequences

These are properties of the rule, not bugs. They are listed so they are not
mistaken for surprises.

1. **A short run is folded once, into its raw next neighbour.** A chain of two
   noisy runs leaves a short stop on the way. With K=4,
   `NE NE U U NW W W W W` gives `NE NE NW NW W W W W W`: `U U` becomes `NW NW`
   and only `NW` becomes `W`, so the tank goes diagonal for two ticks before
   turning.

2. **A change that is not skew is typed.** `- NE NE E E E NE NE NE` keeps the
   leading `NE NE`, and `- E E U U NE` keeps both `E E` and `U U`. A player who
   swaps keys, or lets go of every key between two directions
   (`- - E - - - NE`), gets exactly that.

3. **`K` counts ticks, not milliseconds.** At 72 Hz, K=4 ≈ 56 ms; K=3 ≈ 42 ms.

## 10. Non-goals

- Firing, menu and any non-movement buttons.
- Aiming/turret behaviour. This module only reconstructs the *movement*
  direction; what the tank does with it (rotate, drive, dig, turn-in-place) is a
  separate concern.
