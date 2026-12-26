# Sound around a board: the referee

Reference answers for `crates/sound-solver` by ways that share nothing with it. `scripts/check-acoustics.py` compares the two.

| File | What |
|---|---|
| `exact.py` | Rigid sphere (plane wave, point source on and near it, vibrating cap), round piston in an endless wall, monopoles, mirror image. Run it: each formula is checked another way. |
| `wave.c`, `wave.py` | The wave equation in time on a staggered grid, cut cells at round walls, absorbing layer, far field from a closed surface. Needs gcc with OpenMP; compiled on first use. |
| `cutout.py`, `cutout.npz` | A board of 60 × 40 mm with no, one and three cans: far field by `wave.c`. |
| `bat16.py`, `bat16-*.npz` | The whole bat16 receiver by `wave.c`, 16 runs a scene, and its false copies by plain beamforming. The places of the cans are guesses. |
| `cases.rs`, `solver.py` | The way into the solver: a job as JSON in, numbers out. Built by `cargo build -p mic-array --example acoustic-cases`. |

Needs Python 3.9, numpy, scipy; `exact.py` as a program also mpmath.

## How good the wave simulation is (40 kHz, wavelength 8.58 mm)

Rigid sphere of a can's radius with a source 1.5 mm off it, against the exact answer, worst direction within 25 dB of the maximum:

| Grid | Stairs | Cut cells | Cut cells, half time step |
|---|---|---|---|
| 0.8 mm | 2.6 dB | 0.49 dB | 0.35 dB |
| 0.4 mm | 1.2 dB | 0.18 dB | 0.08 dB |
| 0.2 mm | 0.6 dB | 0.08 dB | 0.03 dB |

So 0.5 dB takes about 0.17 mm with stairs and 0.8 mm with cut cells. The absorbing layer of 14 cells changes the far field of the
cut-out board by less than −90 dB of its maximum. `cutout.npz` is extrapolated from grids of 0.4 and 0.267 mm; the two differ by
0.05 dB rms, 0.18 dB at worst.
