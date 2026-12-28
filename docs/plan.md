# Plan

**Nothing on this page is built yet.** What the app does today is in [The tabs](lab.md); what this version can and cannot
do is in the [changelog](../CHANGELOG.md).

The aim is an open program that goes from a trace, a via or a board to its fields, S-parameters and eye diagram. The app
computes simple shapes with exact formulas, and the sound round a board with its own solver. Fields in 3-D are to come from
[Palace](https://awslabs.github.io/palace/stable/), an open finite-element solver, and not from one of our own.

| Phase | Adds | Done when |
|---|---|---|
| [2. Lines, networks, eyes](#2-lines-networks-and-eye-diagrams) | line parameters from a cross-section, networks of blocks, eye diagrams | it matches exact lines, scikit-rf and Monte Carlo |
| [3. Palace inside](#3-fields-in-3-d-with-palace) | meshing and 3-D runs, with their output in the console | a Palace example gives the same result as in a terminal |
| [4. Boards and SPICE](#4-boards-and-spice) | copper of a KiCad board as a 3-D model, SPICE models, L and C of a board | a solved via runs in ngspice and stays stable |
| [5. Palace on the graphics card](#5-palace-on-the-graphics-card) | a second file to download | it matches the processor and is worth the download |
| [6. Circuits and fields together](#6-circuits-and-fields-together) | ngspice inside the app | a driver with transistors runs into a solved line |

Phase 1 was the app itself. Phases 2 and 3 do not need each other, so they can change places.

![Every solver ends in the same kind of block](img/architecture.png)

Every solver ends in the same kind of block, a set of S-parameters with ports. So one engine can take the place of another.
Palace and the mesher [Gmsh](https://gmsh.info/) run as programs of their own: if one crashes or fills the memory, the
window stays open, and their licences stay apart from ours.

## 2. Lines, networks and eye diagrams

### Line parameters

A 2-D solver takes the cross-section of a trace or a bus (width, spacing, thickness, layers) and returns resistance,
inductance, conductance and capacitance per metre.

| Quantity | How |
|---|---|
| Capacitance and conductance | electrostatic, with a complex permittivity, one solve per conductor |
| Inductance and resistance | magnetic, with the current inside the copper resolved, so that skin and proximity effect come out by themselves |
| Change with frequency | a causal loss model for the board material, a roughness factor for the copper |
| Bus of n lines | full n × n matrices, so crosstalk is in from the start |

### Networks

A block is a line, a resistor, capacitor or inductor, a Touchstone file, or a 3-D result. Blocks join into one nodal matrix
per frequency, which allows branches, loops and any number of ports. Each block is checked on the way in: ports match,
frequencies overlap, the data is passive and causal. New commands join ports, plot results and start a simulation, and
`load` reads Touchstone files.

### Eye diagrams

Two methods, because neither is enough alone. A statistical method finds the error rate of one board. Monte Carlo varies the
board. A trial on 0.3 m of FR-4 at 10 Gb/s, with 6 mV noise and 1.5 ps jitter (assumed values), gave the same eye with both
as far as Monte Carlo can reach ([pilots/eye](../pilots/eye)):

| Error rate | Eye height, statistical | Eye height, 10 billion random bits |
|--:|--:|--:|
| 1e-3 | 228.7 mV | 229.0 mV |
| 1e-6 | 185.8 mV | 186.5 mV |
| 1e-9 | 161.8 mV | 162.5 mV (only 11 errors) |
| 1e-12 | 144.0 mV | out of reach |

![The eye is 144 mV high at an error rate of 1 in a trillion](img/eye-opening.png)

The statistical eye took 0.35 s, the random bits 48 s on 16 threads. Reaching 1e-12 with random bits would take about 13
hours for one board. Of 2,000 boards with random impedance, material, trace width, loss and pads, the median eye was 145 mV
high; 1 in 100 fell below 45 mV.

- Noise: receiver, supply, random and periodic jitter, crosstalk from neighbouring lines.
- Results: eye diagram, bathtub curve, share of boards that pass.
- Random bits one by one stay for receivers that adapt or are not linear, where the
  [statistical method does not apply](https://www.mathworks.com/help/signal-integrity/ug/understanding-ibis-ami-simulations.html).

## 3. Fields in 3-D with Palace

Palace has wave ports, lumped ports, losses in metal and material, adaptive meshes and fast frequency sweeps. It has no
window: you write a settings file and start it in a terminal. The app is to do these steps:

- **Before the run** it meshes the part with Gmsh and writes the settings file.
- **During the run** it shows Palace's output in the console, and can stop it.
- **After the run** it reads S-parameters and fields, and makes a block of them.

The first thing to try is Palace inside an AppImage. The first parts are single vias and connectors, not whole boards.
Antennas have to wait for absorbing layers, which Palace lists as coming.

Palace needs far less memory than a solver that factorises the whole problem: it factorises only the first-order version
and repeats cheap steps until the full answer settles. Counted for a board-shaped block, the factor falls from 16 GB to
1.4 GB ([pilots/fill-in](../pilots/fill-in)). What Palace needs beside the factor was not measured.

![Factoring only the coarse level takes 1.4 GB instead of 16 GB](img/memory.png)

## 4. Boards and SPICE

- **Boards.** The Acoustics tab reads a KiCad board already, but only its outline and its parts. Fields need the copper, the
  layers and the vias.
- **SPICE models.** Any block becomes a small equivalent circuit by vector fitting and is written as a subcircuit for ngspice,
  LTspice and Xyce. The fit is forced to be passive: a model that creates even a little energy can make a run in time
  blow up.
- **For the ultrasound boards:** a transducer as a circuit, a resonant R-L-C with a capacitor beside it, and L and C of a
  boost converter's layout.

## 5. Palace on the graphics card

Palace can use NVIDIA's sparse solver cuDSS if it is [built for it](https://awslabs.github.io/palace/stable/install/). That
build is to be a second file that the app finds by itself, because NVIDIA's libraries alone take 0.9 GB unpacked, and
because their licence must stay apart from ours.

What the direct solver alone gains was measured with `benchmark full` on an RTX 3060 and an i7-11700K, for 472,170 unknowns
([all sizes](gpu-bench-rtx3060.txt)). One frequency stands for one factorisation and 50 solves:

| | Factorise | Solve | One frequency | Against the processor |
|---|--:|--:|--:|--:|
| Processor, 8 cores | 2.8 s | 97 ms | 7.7 s | 1 × |
| Card, double precision | 3.2 s | 21 ms | 4.3 s | 1.8 × |
| Card, single precision | 0.68 s | 14 ms | 1.4 s | 5.5 × |

Palace computes in double precision, which gaming cards are slow at. A [single-precision
build](https://github.com/awslabs/palace/pull/1331) was proposed for Palace in December 2026 and closed; it left out cuDSS.

## 6. Circuits and fields together

[ngspice](https://ngspice.sourceforge.io/shared.html) runs as a library inside the app, so that a driver with real
transistors works into a channel whose fields were solved.

## How each part is to be checked

| Part | Against | Passes with |
|---|---|---|
| Line parameters | coaxial line and centred stripline, both exact | impedance within 0.5 % |
| Networks | [scikit-rf](https://scikit-rf.readthedocs.io/) on the same Touchstone files | agreement to rounding |
| Eye diagram | random bits, at error rates they can reach | eye height within 2 % |
| Palace inside the app | Palace's own examples, run in a terminal | the same S-parameters |
| Palace on the card | the processor, on the same model | S-parameters within 0.001 |
| SPICE models | the S-parameters they were made from | passive everywhere, fit within 0.01 |
| Acoustics | a real board with microphones, measured | not set yet |

## Not planned

A 3-D field solver of our own, integral equations and ray tracing for large scenes, heat, and encrypted models from vendors.
For sound, whole rooms: 5 m are 583 wavelengths at 40 kHz, too many for a solver.
