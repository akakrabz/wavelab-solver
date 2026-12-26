# Wavelab Solver 0.0.1-alpha

25 December 2026. The first version handed out. It is an alpha: the numbers below were measured, but nobody else
has used it yet.

## What is in it

- **One app, seven tabs:** Smith chart, Waves in media, Transmission line, Antennas, Field 3-D, Ultrasound and
  Acoustics. Everything from [Wavelab](https://github.com/akakrabz/wavelab) is here.
- **A console beside the window.** Every button is a command, every setting has a name, and a file of commands
  runs with or without a window. Projects save as `.wavelab` files; `restore` brings back what was open.
- **Demos:** 122 ready scenes, each with a picture, what to see and what to try.
- **One file to run:** an AppImage for x86-64 Linux. It works on tiling window managers; i3 and Sway were tried.
- **Number controls** that move in fine steps when dragged slowly and in round values when dragged fast, and that
  catch on 0 and on round values.

## New: sound round a circuit board

The Acoustics tab solves the sound round a board with cans, blocks and microphones by boundary elements.

- One solve serves all microphones. It gives what each one hears from every direction.
- The Array view shows what a row of microphones makes of one echo, and how strong the false copies are, with
  plain, calibrated and sharp (Capon) steering.
- `sweep` and `monte` change sizes step by step or at random and solve again.
- `import` reads KiCad boards (`.kicad_pcb`) and bodies as STL, OBJ, PLY or STEP. `export` writes the patterns as
  `.npz` or `.csv`.
- Pictures of the field are made in tiles that are finer where more happens.

**Checked against independent answers** (a sphere, a piston in a plate, and a separate 3-D wave simulation of a
board with cans): the far field agrees within 0.2 dB rms. The pressure on the surface itself is less exact, about
3 % at 8 triangle edges per wavelength.

**Speed** on an RTX 3060 with an i7-11700K: `solve` on the example board at 40 kHz with 16 microphones and medium
detail (19,897 unknowns) takes 27 seconds in the app. The solver's own three steps take about 8 of them; the rest
is the mesh, the patterns in every direction and the survey of echoes, on the processor. The three steps alone:

| Unknowns | Fill the matrix | Factorise | 16 microphones |
|---:|---:|---:|---:|
| 8,518 | 0.7 s | 0.8 s | 0.8 s |
| 19,082 | 2.0 s | 3.9 s | 2.5 s |

Far pairs of triangles run on the graphics card in single precision, near pairs on the processor in double
precision. Without an NVIDIA card everything runs on the processor.

## Limits you should know

- **The example board `bat16` is a stand-in.** The places and heights of its cans are guesses, so its numbers say
  nothing certain about a real board. Import your own.
- KiCad's own 3-D models of upright cans are lower than the real parts. The import ignores them and says so:
  set each can's height yourself.
- A body from a file that hangs a fraction of a millimetre over the board gives wrong sound, because the gap
  resonates. The tab warns; let such a part stand on the board.
- Air has no losses, parts are rigid, and microphones have no response of their own.
- Sweeps and Monte Carlo have run on small boards only, not yet on a full 16-microphone board.
- The graphics card path was measured on one card, an RTX 3060. A card that fails half-way falls back to the
  processor; that was tested with a stand-in for the card only.
- In the Ultrasound time view, `report` in a command file can name a different moment than the picture beside it.
- Hyprland was not tried.

## Not in this version

Line parameters from a cross-section, eye diagrams, SPICE, and 3-D electromagnetic fields with Palace. The
[plan](docs/plan.md) has them in that order. A circuit model of an ultrasonic transducer and L and C extraction
from a board come with those phases.
