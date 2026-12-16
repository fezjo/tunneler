# Sound

TUNNELER's sound is the **PC speaker**: 1-bit square waves on PIT channel 2.
There is no sample data, no AdLib/Sound Blaster and no music — every effect is a
short sequence of frequencies the game computes at runtime. This is why the
effects were extracted as audio and as the generator parameters, not as a sound
bank.

Findings come from the Ghidra decompilation of the original and a live capture;
see *Capture* below.

## Driver

Turbo Pascal 4.0's runtime provides `Sound`/`NoSound`:

- `FUN_16f4_0311(freq)` — if `freq > 18`, writes the PIT divisor
  `0x1234dd / freq` (1193181 / freq) to ports `42h`, programs `43h` and gates the
  speaker on through port `61h`. Frequencies are in Hz.
- `FUN_16f4_033e()` — clears port `61h` bits 0–1 (speaker off).

In game, `F1` turns sound on and `F2` turns it off (scan codes `3Bh`/`3Ch`,
`DAT_18d6_152b`/`152c`); it is on by default at the start of a round.

## Player

`FUN_1000_0eaa` is called three times per frame (once in the per-player block,
twice in the blit block). Each call plays one slot of a 256-word ring buffer:

1. clear `slot[counter]`,
2. `counter = (counter + 1) & 0xff`,
3. `Sound(slot[counter])` if non-zero, else `NoSound()`.

The buffer lives in the game's big stack frame; the counter is at
`buffer + 0x200` (frame offset `-0x26ad`, physical `0x1361b`) and advances one
slot per call, so it runs at ~55 steps/s. A slot that holds a frequency is a
tone for one call; a zero slot silences the speaker. Because the player is
called a few times per frame, a tone lasts a fraction of a frame.

## Effect generator

`FUN_1000_0cc6(frame, id)` writes one or more frequencies into the ring buffer at
`slot[counter + stride]`. Six effects exist:

| id | writes | frequencies (Hz) |
|----|--------|------------------|
| 0 | `slot[counter+2i]`, i=1..4 | 70, 90, 110, 130 |
| 1 | `slot[counter+1]` | 40 |
| 2 | 4 groups of 7 notes at random stride, then `slot[counter+1]` | 55, 70, 85, 100, 115, 130, 145; then 1000 |
| 3 | 40 groups of 22 notes at random stride, then `slot[counter+1]` | `Random(1024)/128 * k + 40` (40…194); then 1000 |
| 4 | `slot[counter+1]` | 5000 |
| 5 | `slot[counter+2i]`=40 and `slot[counter+2i+1]`=45, i=1..3 | 40/45 alternating |

Effects 2 and 3 use the runtime `Random` (`FUN_175a_1094`) to scatter their notes
across the buffer, which is what makes them noisy rather than tonal.

## Triggers

| id | sound | trigger |
|----|-------|---------|
| 4 | 5000 Hz ping | firing — `FUN_1000_171a` finds a free bullet slot and calls the generator |
| 0 | 70→130 Hz rise | a bullet hits terrain — `FUN_1000_1981` |
| 2 | random 55…130 Hz trill | a bullet hits the other tank and the shield survives — `FUN_1000_1981` |
| 3 | ~1.4 s chaotic 40…194 Hz sweep | a tank is destroyed (shot or out of energy) — `FUN_1000_111c` |
| 1 | 40 Hz | tank carving a pixel while digging — `FUN_1000_2d0b` |
| 5 | 40/45 Hz buzz | tank walled in by rock or a base wall — `FUN_1000_2d0b` |

The dig click sounds once per carved pixel, not once per frame: at the measured
~6 px/s dig speed that is one click every ~165 ms (three ~18.2 Hz frames), a
click train the ear hears as a rhythm. Effect 5 instead retriggers every frame
while the tank's sprite footprint holds rock or wall (`footprint_hardness > 2`),
so it is the sustained ~45 Hz buzz (the 40 Hz slots land on the short steps).

The low-energy rainbow static is visual only; it makes no sound.

## Extracted audio

The captured effects are 48 kHz, mono, 16-bit WAV files, normalised. They are not
part of this repository; they were a golden reference for A/B listening only. The
web client never loads them, it synthesises the speaker from the core's tone
stream (`crates/tunneler-core`, `sound.rs`).

| file | effect | source |
|------|--------|--------|
| `shot.wav` | 4 | live capture (see note) |
| `impact.wav` | 0 | live capture, one isolated bullet into dirt |
| `impact_multi.wav` | 0 | live capture, several impacts in a row (with the shots) |
| `impact_multi_clean.wav` | 0 | live capture, several impacts in a row, no shots |
| `hit.wav` | 2 | live capture, bullet into the other tank |
| `explosion.wav` | 3 | live capture, tank destroyed |
| `dig.wav` | 1 | live capture, plain dig into dirt |
| `blocked.wav` | 5 | live capture, blocked (rock/wall) |

Note on `shot.wav`: effect 4 is a *single* 5000 Hz slot, gated for less than one
cycle, so the original captures it as a ~0.2 ms broadband click rather than a
tone. Every file is the actual emulated speaker output. `blocked.wav` is the
sustained buzz, trimmed to a whole number of 45 Hz periods; `dig.wav` is the
effect-1 click train, six ~165 ms clicks, trimmed to whole periods so it loops
while a tank digs.

## Capture

The capture harness is not part of this repository. Without
`SDL_AUDIODRIVER=pulseaudio`, DOSBox-X's SDL audio opens no stream at all
in this session, so it is silent. Sound is therefore off by default; `launch.sh`
has the variable on a commented spawn line — uncomment it to play the game on the
default sink. `debugger.Box` passes the variable in the process environment (that
is how `game.py` captures). The PulseAudio backend honours `PULSE_SINK`, so a
capture routes the game to a private null sink:

```sh
pactl load-module module-null-sink sink_name=tunsnd
pactl set-default-sink tunsnd
parec -d tunsnd.monitor --file-format=wav --rate=48000 --channels=2 out.wav &
```

Set the default sink to `tunsnd` before booting and restore it afterwards. Boot
with the harness's `game.py` and drive it with `game.Game` — fire, refill,
teleport, and write energy 0 to force the death explosion — then slice the WAV at
the logged event times.

## A/B comparison

Listen to the running client beside the matching captured effect.
To render a scenario offline, read the core's tone stream and play it exactly as
`web/src/sound.ts` does — one square oscillator, set at each step and held until
the next. On the dev server, in the browser console:

```js
const mod = await import('/src/wasm/pkg/tunneler_wasm.js');
await mod.default();
const g = new mod.Game(1, false, false);
g.set_input(0, 16); // hold fire
const tones = [];
for (let i = 0; i < 180; i++) { g.step(); tones.push(...g.take_sounds()); }

const sr = 48000;
const ctx = new OfflineAudioContext(1, sr * 3, sr);
const osc = ctx.createOscillator(); osc.type = 'square';
const gain = ctx.createGain(); gain.gain.value = 0;
osc.connect(gain).connect(ctx.destination); osc.start();
let t = 0;
for (let i = 0; i < tones.length; i += 2) {
  t += tones[i + 1] / 1000;
  if (tones[i] > 0) osc.frequency.setValueAtTime(tones[i], t);
  gain.gain.setValueAtTime(tones[i] > 0 ? 1 : 0, t);
}
const buf = await ctx.startRendering();
```

`take_sounds()` returns `[hz, gap_ms, ...]`, one pair per sequencer step. The
`impact*.wav` files are the ones that expose the repeated-impact overlap, which a
single shot does not.
