# Wavelab Solver

Fields, waves, lines, antennas and sound in one Linux app: a window to look at them and a console to drive them.
Version 0.0.1-alpha. [What is in it and what is not](CHANGELOG.md).

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/hero-dark.png">
  <img alt="The window with a 3-D field, and the console beside it" src="docs/img/hero-light.png">
</picture>

| Tab | What it does |
|---|---|
| Smith chart | loads, lines, stubs and matching networks on the chart, with every reading |
| Waves in media | plane waves in lossy materials and at a boundary: skin depth, reflection, power |
| Transmission line | standing waves, impedance along the line, steps and pulses with a bounce diagram |
| Antennas | dipoles, arrays with phase and taper, a J-pole; patterns in cuts, in 3-D and as a wave |
| Field 3-D | exact near and far fields of dipoles and arrays: E, H, power flow, energy |
| Ultrasound | transducer arrays: beams, focus, grating lobes, echoes in time, simulated images |
| Acoustics | sound round a circuit board with parts and microphones, solved with boundary elements |

## What it draws

Every picture comes out of the app. Click one for the commands that made it.

<table>
<tr>
<td width="50%" valign="top">
<a href="examples/gallery/burst-echo.py"><img src="docs/img/gallery/burst-echo.gif" alt="Sound waves leave an array, hit a round rod and return; the echo is marked at 79.68 mm"></a><br>
A 40 kHz burst runs to a hard rod, bends round it and comes back. The time of the echo gives the distance.
</td>
<td width="50%" valign="top">
<a href="examples/gallery/beam-sweep.py"><img src="docs/img/gallery/beam-sweep.gif" alt="A row of eight dipoles in a box; two bright beams sweep over its walls"></a><br>
Eight half-wave dipoles: change the phase from one to the next, and the beam swings.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="examples/gallery/dipole-field.txt"><img src="docs/img/gallery/dipole-field.png" alt="Coloured lobes and arrows round a vertical wire"></a><br>
The electric field of a dipole 1.5 wavelengths long. Colour is the vertical part, arrows show the direction.
</td>
<td width="50%" valign="top">
<a href="examples/gallery/focus-256.txt"><img src="docs/img/gallery/focus-256.png" alt="A square board of coloured transducers with a bright focus above it"></a><br>
256 ultrasonic transducers focus 20 cm above the board. The pale sheets are wave crests on their way there.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="examples/gallery/antenna-steered.txt"><img src="docs/img/gallery/antenna-steered.png" alt="Wave map of eight dipoles with a beam to the upper right, and two polar plots"></a><br>
Eight dipoles, half a wavelength apart, with the beam 45° off broadside: the wave, and the pattern in two cuts.
</td>
<td width="50%" valign="top">
<a href="examples/gallery/j-pole.txt"><img src="docs/img/gallery/j-pole.png" alt="A tall J-shaped wire with voltage and current curves along it, and plots of impedance and SWR"></a><br>
A J-pole for 146 MHz: voltage and current along the wire, the tap where the coax sees 50 Ω, and the SWR around it.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="examples/gallery/smith-lossy-line.txt"><img src="docs/img/gallery/smith-lossy-line.png" alt="Smith chart with a spiral from the rim toward the centre"></a><br>
A bad load, 3 + j4 Ω, seen through a 50 Ω line that loses 5.2 dB: the SWR falls from 16.8 to 1.73.
</td>
<td width="50%" valign="top">
<a href="examples/gallery/smith-stub.txt"><img src="docs/img/gallery/smith-stub.png" alt="Smith chart on white with a red and a green arc that end in the centre"></a><br>
Matching 100 + j50 Ω to 50 Ω: along the line (red), then an open stub in parallel (green).
</td>
</tr>
</table>

More: [the demos](docs/demos.md) and [the gallery](docs/gallery.md).

## Start

Double-click `Wavelab_Solver-x86_64.AppImage`. Two windows open: the app, and a console in your default terminal.
If the file does not start, make it executable first (`chmod +x`); started in a terminal, it says what else is missing.
`./Wavelab_Solver-x86_64.AppImage --install` puts the app into your menu and makes a double click open `.wavelab` files;
`--uninstall` undoes that.

From a checkout, with [Rust](https://rustup.rs) 1.88 or newer:

```sh
cargo run --release            # window, and the console right here in this terminal
scripts/appimage.sh            # makes build/Wavelab_Solver-x86_64.AppImage
```

`wavelab-solver --help` lists the options. `--no-console` opens the window alone.

## First steps

Click **Demos** beside the File menu: 122 ready scenes with a picture each, what to see in them, and what to try.
Then type in the console. Buttons in the window run the same commands, and the console shows them. Tab completes
commands, tabs, settings and file names.

```
help                           # lists the commands
demo random                    # a ready scene; demo end brings back your own work
tab line                       # shows the Transmission line tab
set z0 75                      # every setting has a name; get lists them
set line.frequency 2.4GHz      # units with a prefix are fine
report                         # the numbers of the readout panel
save my-line                   # my-line.wavelab holds every tab
picture line.png 900x600 3     # a sharp PNG of the open tab
record steps.txt               # writes down what you do, to run it again
```

Numbers are dragged: slowly for fine steps, fast for round values. They catch on 0 and on round values; Shift
switches that off. A click lets you type.

Ctrl+C stops what is running. What was open before a `load`, `new`, `quit` or a crash comes back with `restore`.
Without a window, for scripts: `wavelab-solver --run steps.txt`.

## Sound round a board

The Acoustics tab takes a board with cans, blocks and microphones, or a KiCad board file, and solves the sound round
it once for all microphones. Then it shows what each microphone hears from every direction, what an array of them
shows for an echo, and what tolerances do.

```
tab acoustics
import board.kicad_pcb         # or build the scene: part add can c1 12mm -8mm
solve
export patterns.npz            # one complex number per frequency, microphone and direction
monte 200 c1.x=0.5mm c1.y=0.5mm
```

<a href="demos/acoustics/can-shadow.txt"><img src="docs/img/demos/acoustics-can-shadow.png" alt="A can on a small board beside a microphone, the surface coloured by sound level, with a dark shadow behind the can"></a>

A can beside a microphone throws a shadow. Checked against exact answers and a separate 3-D wave simulation, the
far field agrees within 0.2 dB rms. On an RTX 3060 with an i7-11700K, the example board with 16 microphones at 40 kHz
(19,897 unknowns) solves in 27 seconds. The example board `bat16` is a stand-in: the places of its cans are guesses.

## Graphics card

The app runs without one. With an NVIDIA card and driver 580 or newer, `benchmark setup` downloads NVIDIA's solver
libraries once (620 MB, into `~/.cache/wavelab-solver`, no CUDA toolkit, no root). The Acoustics solve then uses the
card where that is faster, and `benchmark` times the sparse solver that the planned 3-D field solver needs.
[Results on an RTX 3060](docs/gpu-bench-rtx3060.txt).

## Guides

| | |
|---|---|
| [The tabs](docs/lab.md) | what each tab shows and computes |
| [Demos](docs/demos.md) | every ready scene with its picture |
| [The console](docs/console.md) | all commands, units, command files |
| [Settings](docs/settings.md) | every setting with its meaning, limits and default |
| [Plan](docs/plan.md) | what comes next: line parameters, eye diagrams, 3-D fields with Palace |

## Code

One Cargo workspace. `crates/app` is the program; each tab has its own crate; `rf-core`, `sonic-core`, `parts`,
`sound-solver` and `mic-array` hold the mathematics without a window; `lab-ui` holds the shared plots and controls.
`cargo test --workspace` needs no display, card or terminal. `scripts/check-numbers.py` and
`scripts/check-acoustics.py` compare the app with independent calculations.

Licence: [MIT](LICENSE). NVIDIA's own licence covers the libraries that `benchmark setup` downloads; they are not
part of this repository.
