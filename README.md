# <img src="packaging/wavelab-solver.svg" width="64" align="top" alt=""> Wavelab Solver

A Linux app that computes and draws transmission lines, waves, antennas and sound. Change a value in the window, or type
it in the console beside it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/hero-dark.png">
  <img alt="The window with the field of eight dipoles in 3-D, and the console beside it" src="docs/img/hero-light.png">
</picture>

| Tab | Shows |
|---|---|
| Smith chart | loads, lines, stubs and matching networks |
| Waves in media | plane waves in a lossy material and at a boundary: skin depth, reflection, power |
| Transmission line | standing waves, impedance along the line, steps and pulses with their echoes |
| Antennas | patterns of dipoles, arrays and a J-pole |
| Field 3-D | E and H of that antenna, near and far, its field lines, and the flow of its power |
| Ultrasound | beams, focus, echoes and images of transducer arrays, 20 kHz to 1 GHz |
| Acoustics | sound round a circuit board, and what its microphones hear |

<table>
<tr>
<td width="50%" valign="top">
<a href="examples/gallery/hertz-loops.py"><img src="docs/img/gallery/hertz-loops.gif" alt="Field lines grow out of an upright wire, close into loops and travel outward"></a><br>
How a wave breaks off a half-wave dipole: lines of E, orange up, blue down. In the app: <code>demo hertz-loops</code>
</td>
<td width="50%" valign="top">
<a href="demos/field/garden-hose.txt"><img src="docs/img/demos/field-garden-hose.png" alt="Waves from a row of dipoles; a curved yellow line follows the bright beam, a straight grey one points elsewhere"></a><br>
Sixteen dipoles swing their beam. It bends like the jet of a garden hose, for its waves need time: <code>demo garden-hose</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="examples/gallery/smith-lossy-line.txt"><img src="docs/img/gallery/smith-lossy-line.png" alt="Smith chart with a spiral from the rim toward the centre"></a><br>
A bad load, 3 + j4 Ω, seen through a 50 Ω line that loses 5.2 dB: the SWR falls from 16.8 to 1.73.
</td>
<td width="50%" valign="top">
<a href="examples/gallery/burst-echo.py"><img src="docs/img/gallery/burst-echo.gif" alt="Sound waves leave an array, hit a round rod and return; the echo is marked at 79.68 mm"></a><br>
A 40 kHz burst runs to a hard rod, bends round it and comes back. The time of the echo gives the distance.
</td>
</tr>
</table>

More pictures: [demos](docs/demos.md), [gallery](docs/gallery.md).

## Install and run

Take `Wavelab_Solver-x86_64.AppImage` from the [releases](https://github.com/akakrabz/wavelab-solver/releases), then:

```sh
chmod +x Wavelab_Solver-x86_64.AppImage
./Wavelab_Solver-x86_64.AppImage
```

Two windows open: the app, and a console. It runs on x86-64 Linux from 2018 on, without a graphics card. `--install` puts
it into your menu and opens `.wavelab` files with a double click, `--uninstall` undoes that, `--help` lists the other
options.

**Recommended:** install [kitty](https://sw.kovidgoyal.net/kitty/) as well. The console works in any terminal, but takes
kitty if it is there, and can do more in it: pictures between the lines, a message on the desktop when a long solve is
over, and a jump from one command to the next.

```sh
sudo pacman -S kitty    # Arch, CachyOS; apt install kitty on Debian and Ubuntu, dnf install kitty on Fedora
```

This is beta 0.1.0: [what it can do and where its limits are](CHANGELOG.md).

## First ten minutes

1. **Open a demo.** Click **Demos** beside the File menu and choose a picture. The console says what you see,
   why it is so, and what to try. **Next** opens the one after it, **End demos** brings back your own work.
2. **Take a lesson.** Click **Guide** beside Demos. There are 19 lessons of about five minutes. You read
   it in the console, step by step. A ring in the window marks the control that a step is about, and some steps set a goal
   that you reach by changing something there. **Show me** does it for you.
3. **Change a value.** Open the **Transmission line** tab. Set the load to R = 50 Ω and X = 0 Ω: the SWR falls from 2.618
   to 1, and the standing wave is gone. You can drag a number, or click it and type.
4. **Type a command.** Enter `set line.z0 75` in the console. The window follows, and the SWR is 1.5. It also works the
   other way: what you click appears in the console as a command.
5. **Save.** `save my-line` keeps every tab in `my-line.wavelab`, and `load my-line` opens it again.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/guide-dark.png">
  <img alt="Step 5 of a lesson: its text in the console, and beside it the map of a focused beam, with a ring round the near-field length" src="docs/img/guide-light.png">
</picture>

A lesson on arrays: the text is in the console, and the ring marks the number it speaks of.

## The console

```
help                          # lists the commands; help set explains one
demo random                   # opens a ready scene; demo end leaves it
set line.frequency 2.4GHz     # changes a setting; get lists them
report                        # prints the numbers of the open tab
picture line.png 900x600 3    # saves the open tab as a sharp picture
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/console-dark.png">
  <img alt="Four rows of the console: solve, what it works on, the line to type in, and a bar with 37 % after 35 seconds" src="docs/img/console-light.png">
</picture>

Tab completes commands, settings and file names. The last row shows what runs, for how long and how much of it is done, how
busy the computer is, and the time. What matters less leaves it first when the window gets thin, so the console can be a
strip of one or two rows beside your work. Ctrl+C stops what is running.

A file of such lines runs without a window: `wavelab-solver --run steps.txt`.

## Documents

| | |
|---|---|
| [The tabs](docs/lab.md) | what each tab shows, how it computes it, and how far to trust it |
| [Demos](docs/demos.md) | every ready scene with its picture |
| [The console](docs/console.md) | commands, units, command files, options, graphics card, recordings for [Perfetto](https://ui.perfetto.dev) |
| [Settings](docs/settings.md) | every setting with its meaning, limits and default |
| [The code](docs/code.md) | the crates, and how to add a tab, a demo or a lesson |
| [Plan](docs/plan.md) | not built yet: line parameters, eye diagrams, 3-D fields with [Palace](https://awslabs.github.io/palace/stable/) |

## Build from source

You need [Rust](https://rustup.rs) 1.95 or newer and a C compiler, which Rust uses for linking.

```sh
git clone https://github.com/akakrabz/wavelab-solver
cd wavelab-solver
cargo run --release           # the window, and the console in this terminal
scripts/appimage.sh           # makes the AppImage and a .tar.gz in build/
```

## Red Hat Enterprise Linux

The release files run on RHEL 8, 9 and 10, and on Rocky and Alma, without root. On shared machines take the plain archive,
because an AppImage often cannot mount itself there:

```sh
tar -xzf wavelab-solver-x86_64.tar.gz
wavelab-solver/wavelab-solver                 # also over FastX or ssh -X
wavelab-solver/wavelab-solver --run steps.txt # without a screen
```

To build it there, install `gcc` and take Rust from [rustup](https://rustup.rs), which needs no root: Red Hat's own
`rust-toolset` can be too old. A program built on RHEL 9 does not run on RHEL 8. `scripts/appimage.sh --glibc 2.28` makes
files for all three on any Linux.

## Licence

[University of Illinois/NCSA Open Source License](LICENSE).
