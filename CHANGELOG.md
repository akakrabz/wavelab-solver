# Wavelab Solver beta 0.1.0

December 2026. The first version, for x86-64 Linux. It is a beta: the numbers below were measured, but nobody else has
used it yet.

## What is in it

- **Seven tabs:** Smith chart, Waves in media, Transmission line, Antennas, Field 3-D, Ultrasound and Acoustics. Everything
  from [Wavelab](https://github.com/akakrabz/wavelab) is here.
- **A console beside the window.** Every button is a command, every setting has a name, and a file of commands runs with or
  without a window. Projects are saved as `.wavelab` files; `restore` brings back what was open.
- **Demos and a Guide.** 124 ready scenes, each with a picture, what to see, why it is so and what to try; and 19 lessons in
  steps with goals to reach.
- **Performance.** A part of the Render window shows how long processor and graphics card take for each frame, and saves
  what every thread did as a file for [Perfetto](https://ui.perfetto.dev).
- **Two moving pictures of waves** in Field 3-D: field lines that break off a dipole and leave as loops (`demo hertz-loops`),
  and a beam that bends while it swings, because its waves need time to arrive (`demo garden-hose`).
- **Sound round a circuit board.** The Acoustics tab solves the sound round a board with cans, blocks and microphones by
  boundary elements, once for all microphones, and shows what an array of them makes of an echo and what tolerances do.
  It reads KiCad boards and bodies as STL, OBJ, PLY or STEP.
- **Two files to choose from:** an AppImage, and the same program in a plain archive. They need no root and run on systems
  from 2018 on. Tried on Rocky Linux 8.9, 9.9 and 10.3, and with the window managers i3 and Sway.

## How good the numbers are

- **Acoustics:** the far field agrees within 0.2 dB rms with exact answers for a sphere and a piston, and with a separate
  3-D wave simulation of a board with cans. The pressure on the surface itself is less exact, about 3 % at 8 triangle edges
  per wavelength.
- **Ultrasound:** near an element the field is within 1 % of the exact integral over its face, and within 3.4 % right above
  the rim of elements a few wavelengths wide.
- **Speed:** with an RTX 3060 and an i7-11700K, `solve` on the example board (40 kHz, 16 microphones, medium detail, 19,897
  unknowns) takes 27 seconds. Without an NVIDIA card everything runs on the processor.

## Limits you should know

- **The example board `bat16` is a stand-in.** The places and heights of its cans are guesses, so its numbers say nothing
  certain about a real board. Import your own.
- KiCad's own 3-D models of upright cans are lower than the real parts. The import ignores them and says so: set the height
  of each can yourself.
- A body from a file that hangs a fraction of a millimetre over the board gives wrong sound, because the gap resonates. The
  tab warns; let such a part stand on the board.
- In Acoustics, air has no losses, parts are rigid, and microphones have no response of their own.
- Sweeps and random changes have run on small boards only, not yet on a full board with 16 microphones.
- The graphics card was tried with one card, an RTX 3060. A card that fails half-way hands over to the processor; that was
  tested with a stand-in for the card only.
- The Ultrasound time view works on a grid of at most about 50 by 100 wavelengths. Larger arrays are cut off there, and the
  view says so. In a command file, `report` can name a different moment of that view than the picture beside it.
- Hyprland was not tried.

Line parameters from a cross-section, eye diagrams, SPICE and 3-D electromagnetic fields with
[Palace](https://awslabs.github.io/palace/stable/) are not in this version. They are in the
[plan](https://github.com/akakrabz/wavelab-solver/blob/HEAD/docs/plan.md).

## Check a download

With `SHA256SUMS` beside the files, and the [GitHub CLI](https://cli.github.com):

```sh
sha256sum -c --ignore-missing SHA256SUMS
gh attestation verify Wavelab_Solver-x86_64.AppImage -R akakrabz/wavelab-solver
```
