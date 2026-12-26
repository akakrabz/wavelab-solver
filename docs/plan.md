# Wavelab Solver: build plan

24 December 2026

## Summary

Build one Linux app that ships as a single AppImage: a Rust window with a command console, your own line solver and eye diagrams, and Palace inside for 3D fields. Do not write your own 3D solver. Palace is open source, very capable, and can already use cuDSS.

Start with the app shell, then lines and eye diagrams, then Palace. Each step gives you something you can use.

**Where it stands on 24 December 2026:** phase 1, the app shell, is done. Phases 2 to 6 are not started: there is no line solver, no eye diagram and no Palace in the app yet. This plan was written before phase 1 was built. Where the result differs, a line marked *Since then* says so, and [phase 1](#phase-1-done) has the list.

Small pilots shaped the plan:

- **Palace’s method saves a lot of memory.** For the same board-shaped problem, factoring everything takes 16 GB. Factoring only the coarse level, as Palace does, takes 1.4 GB.
- **Your card helps a little today and could help a lot.** On the direct solver, the RTX 3060 is 1.8 times as fast as your CPU in double precision, which is what Palace uses. In single precision it is 5.5 times as fast.
- **Monte Carlo alone cannot finish an eye diagram.** Reaching an error rate of 1e-12 would take about 13 hours per board. A statistical method took 0.35 seconds, so Monte Carlo is better used to vary the board.
- **The AppImage works for the window.** Wavelab, packed the same way, became one 5.8 MB file that starts.

Not tested yet: Palace itself, on the CPU or the GPU, and Palace inside an AppImage.

Three choices are still yours: the licence, whether lines or 3D fields come first, and whether single precision in Palace is worth a try later. They are [at the end](#decisions-for-you), below the decisions already made.

## Scope

The first target is boards, connectors and interconnect: lines, vias, buses and packages. That is where eye diagrams come from, and it is the part of HFSS a small open project can realistically match. HFSS is moving the same way on hardware: its 2026 R1 release [runs frequency sweeps on cuDSS](https://ansys.synopsys.com/products/electronics/ansys-hfss), still marked beta.

| Capability | What this project does | Phase |
| --- | --- | --- |
| Rust window, command console, one AppImage | Build | 1 |
| Cross-section solver for R, L, G, C and impedance | Build | 2 |
| Linear networks from connected blocks, Touchstone files | Build | 2 |
| Noise, jitter and eye diagrams | Build | 2 |
| 3D full-wave fields, wave ports and lumped ports | Palace | 3 |
| Adaptive mesh refinement, fast frequency sweeps | Palace | 3 |
| Board import from KiCad | Build | 4 |
| SPICE models from field results | Build | 4 |
| GPU direct solver (cuDSS) | Palace, as an add-on file | 5 |
| Co-simulation with nonlinear circuits | Build on ngspice | 6 |
| Sound around a board: microphones, cans, edges | Build, boundary elements | with 2 |
| Antennas, open boundaries, periodic cells | Palace has them; add to the window on demand | later |
| Integral-equation and ray-tracing solvers | Leave out | none |
| Thermal, multipaction, encrypted vendor parts | Leave out | none |

## The app

You download one AppImage, make it executable and start it. The Rust window, the console, Palace and the mesher are all inside, so there is nothing else to install.

![One window: blocks, plots and a console that shows everything](img/window.png)

*Sketch of the main window; names, values and messages are examples*

*Since then:* the console is not a panel in the window but a real terminal beside it, the default one of your desktop.

### Console

Every button runs a console command, and the console shows it. Anything you can click you can also type, save as a script, and run without the window.

| Command | What it does |
| --- | --- |
| `load link.toml` | Opens a project, a Touchstone file or, later, a KiCad board |
| `save` or `save new.toml` | Saves the project, the results and the log |
| `run via` and `stop` | Starts or stops a simulation |
| `set line1.length 300mm` | Changes a value, with its unit |
| `connect line1.2 via.1` | Joins two block ports |
| `plot eye` and `plot s21` | Opens a plot |
| `export s2p via` and `export spice via` | Writes a file for other tools |
| `source steps.txt` | Runs a list of commands from a file |
| `help` and `clear` | Lists the commands, empties the console |

*Since then:* `load`, `save`, `set`, `stop`, `help` and `clear` work. `run` runs a command file, for which `source` is a second name. `connect`, `plot`, `export` and running a simulation come with phases 2 to 4. [console.md](console.md) lists what works today.

The command line has history on the arrow keys and completes names with Tab. Without the window, `wavelab-solver --run steps.txt` does the same work in a terminal. A `benchmark` command, also a button, tells you whether your graphics card is worth using.

### Output and errors

- **Simulator output** appears live, line by line, marked with the program it came from.
- **Errors** say what failed, where, and what to try next. The simulator’s own message stays one click away.
- **A crash in Palace** ends that run only. The window stays open and the project is safe.
- **The full log** is saved with the project. *Since then:* `log FILE` saves it to a file of its own.

### What goes in the file

| Part | Where it ships |
| --- | --- |
| Window, console, line solver, networks, eyes | Main AppImage |
| Palace for the CPU, Gmsh | Main AppImage, each as its own program |
| Palace with CUDA and cuDSS | Separate add-on file that the app finds by itself |
| NVIDIA driver | Never included; the app uses the one on your computer |

The GPU part stays separate because most people do not need it, and because its NVIDIA libraries alone take 0.9 GB unpacked. The cuDSS licence does allow shipping its files inside an app, with conditions.

I tested the packaging with Wavelab, which uses the same Rust window toolkit. It became a single 5.8 MB AppImage that started here in a virtual display. That build needs a Linux from 2022 or later (glibc 2.35). Palace inside an AppImage is not tested yet, and it will make the file much larger.

*Since then:* the AppImage of phase 1 is 7.7 MB. It holds the window, the console and the benchmark. NVIDIA's libraries stay outside; `benchmark setup` downloads them.

## What already exists

Palace already does the hardest part, including GPU runs with cuDSS. What I did not find is one program that goes from a board or a trace to an eye diagram, with a window and a console on top. Build that and borrow the rest.

| Project | What it already does | Where it stops | Use here |
| --- | --- | --- | --- |
| [Palace](https://awslabs.github.io/palace/stable/) (Apache 2.0) | 3D finite elements, wave ports, adaptive meshing, fast sweeps, GPU support, [cuDSS as a build option](https://awslabs.github.io/palace/stable/install/) | No window; you write a settings file and start it from a terminal | The 3D engine |
| [Gmsh](https://gmsh.info/) (GPL 2 or later) | Meshing with a CAD kernel | GPL, so our own code should not link to it | Runs as a separate program inside the AppImage |
| [scikit-rf](https://scikit-rf.readthedocs.io/en/latest/api/generated/skrf.vectorFitting.VectorFitting.html) | Networks, vector fitting, passivity, SPICE export | Python, no solver of its own | Reference for the network code |
| [ngspice](https://ngspice.sourceforge.io/shared.html) (BSD) | Full SPICE, loadable as a library | No field solver | Circuit engine in phase 6 |
| [Wavelab](https://sc.vops.ch/) | Smith chart, line theory, plotting and 3D views in Rust | Closed-form models, no meshes | Window toolkit and shared RF code; since then all of it is merged into this app |

## Architecture

Every solver produces the same kind of block, so one engine can replace another without touching the rest.

![Every solver ends in the same kind of block](img/architecture.png)

*Architecture: inputs, solvers, network and results*

Three rules keep it open and portable:

- **One Rust workspace, small crates.** The solvers have no window code, so they also run from the console, from scripts and in tests.
- **Palace and Gmsh run as separate programs.** A crash or a full memory in one of them cannot take the window down with it.
- **Wavelab comes in as a git submodule.** *Since then:* dropped. Its code was copied into this repository, so no submodule is needed. The plan was: Its `rf-core` crate already has line, matching and transient code under the MIT licence. Cargo cannot fetch it directly: with Cargo 1.100, your SHA-256 repository fails with “unknown remote object format”. A submodule worked in my test, as long as the new repository uses SHA-256 too.

## Field solver

Use Palace for everything in 3D and put the work into the parts around it. Palace covers wave ports, lumped ports, metal and material loss, adaptive meshing and fast sweeps. Absorbing layers for antennas are in its development version but not in a release yet.

The app handles the steps a Palace user does by hand today:

- **Before the run:** it meshes the part with Gmsh and writes Palace’s settings file.
- **During the run:** it starts Palace, shows its output live in the console, and can stop it.
- **After the run:** it reads the S-parameters and fields back and turns them into a block.

### If you ever write your own solver

This is optional now. One lesson from the pilots is worth keeping: in single precision, plain edge elements fail when the mesh is much finer than the wavelength. Board meshes usually are. At 1 GHz the wavelength in FR-4 is about 150 mm, so a 0.1 mm element means 1,500 elements per wavelength.

The cure is a tree-cotree split: part of the unknowns become voltages at the mesh points, scaled by frequency. The table shows the relative error left after five solves, for 17,486 unknowns and a single-precision factor. Palace works in double precision, where the plain form held up much better in the same test.

| Elements per wavelength | Plain edge elements | With the split |
| --: | --: | --: |
| 10 | 5e-15 | 4e-15 |
| 100 | 2e-13 | 2e-16 |
| 1,000 | 2e-3 | 1e-16 |
| 10,000 | fails | 1e-16 |
| 1,000,000 | fails | 1e-16 |

The split added about 10 % to the factor size in this test. The pilot was a uniform box on a CPU, so a real board mesh, with elements of very different sizes, still has to be tried.

## GPU solver and what fits in memory

Palace needs far less memory than a solver that factors the whole problem. It factors only the coarsest, first-order version and then repeats cheap steps until the full answer settles.

![Factoring only the coarse level takes 1.4 GB instead of 16 GB](img/memory.png)

*Pilot: board-shaped block 8 × 8 × 1, second-order elements, nine sizes, factors only*

I counted the factor entries exactly with a small C program and checked the count against a real factorisation at three sizes. On an RTX 3060, a full single-precision factor would fill the 12 GB at about 2.0 million unknowns. With Palace’s approach the factor is no longer the limit. Its working vectors and the mesh will be, and I have not measured those.

**cuDSS is already an option in Palace.** It needs a Palace built with CUDA and cuDSS, and then one line in the settings file selects it. That build is the phase 5 add-on.

**What your card can do.** I wrote a small benchmark, `scripts/gpu-bench.sh` in the repository, and ran it on a computer with an RTX 3060 and an i7-11700K. It uses the kind of matrix Palace hands to its direct solver, here with 472,170 unknowns.

|  | Factor once | Solve once | One frequency (1 factor, 50 solves) | Against the CPU |
| --- | --: | --: | --: | --: |
| CPU, 8 cores | 2.8 s | 97 ms | 7.7 s | 1× |
| RTX 3060, double precision | 3.2 s | 21 ms | 4.3 s | 1.8× |
| RTX 3060, single precision | 0.68 s | 14 ms | 1.4 s | 5.5× |

Palace uses cuDSS in double precision, and a gaming card is slow at that. The single-precision answers reached full accuracy after five cheap repair steps in double. The 50 solves are my guess at a typical run.

Work on this has started in Palace itself. An open [draft change](https://github.com/awslabs/palace/pull/1331) from December 2026 adds a single-precision build. On an RTX 5070 Ti, its author measured whole runs 1.4 to 2 times as fast. It leaves out the sparse direct solvers, cuDSS included, and it stalls at low frequencies on fine meshes. The pilot above ran into the same problem.

The CPU solver here is our own code. At this size it is as fast as Intel’s MKL PARDISO, which also took 2.7 s to factor. At 105,510 unknowns PARDISO was about twice as fast.

cuDSS runs on NVIDIA cards only. Palace also has an AMD build, which would use its other solvers.

## Sound around a board

The app also solves sound, because bat16 is a sound problem: 16 microphones, 40 kHz, and cans that reflect. Palace solves Maxwell's equations only.

**The method is boundary elements.** The air around a board is uniform, so only the surface of the board and its parts is meshed. Two consequences matter:

- **No outer boundary to choose.** Sound leaves to infinity exactly, so there is no absorbing layer and no box around the board.
- **One factorisation for all microphones.** The matrix depends on the shape and the frequency only. By reciprocity, each microphone sends instead of hearing, and its far field is its directivity.

I compared it with volume elements for a 130 × 85 mm board with three cans at 40 kHz, where the wavelength is 8.6 mm:

| Method | Unknowns | Memory, single | Memory, double |
| --- | --: | --: | --: |
| Volume, 130 × 85 × 40 mm of air, 10 points per wavelength | 0.71 million | 4.7 GB | 9.4 GB |
| Volume, 12 points per wavelength | 1.24 million | 9.7 GB | 19.4 GB |
| Surface, 8 even elements per wavelength | 25,000 | 5.1 GB | 10.2 GB |

The volume figures count the factor's entries for a regular grid; I did not run that solver. The surface figure falls further when only the busy places are fine.

**Built in 0.0.1-alpha.** The Acoustics tab does this. Against exact answers and a separate 3-D wave simulation the far field agrees within 0.2 dB rms. On an RTX 3060 the example board with 19,897 unknowns and 16 microphones solves in 27 seconds in the app. Of these the solver itself takes about 8: 2.0 s to fill the matrix, 3.9 s to factorise, 2.5 s for the microphones (measured at 19,082 unknowns). Not built yet: a full-board Monte Carlo run, and a comparison with a measured board.

**Left out:** whole rooms. Five metres are 583 wavelengths, far too much for either method. Ray and echo models in the Ultrasound tab do that, fed by the solved patterns.

**Later:** the transducer as a circuit (a resonant R-L-C with 2.4 nF beside it) in the SPICE phase, and L and C extraction for the boost converter in the phase that imports boards.

## Line parameters

The first thing to build is a 2D solver that takes the cross-section of a trace or a bus and returns its resistance, inductance, conductance and capacitance per metre (RLGC). The matrices are small enough for a CPU, and every later part uses the result.

| Quantity | How it is computed |
| --- | --- |
| Capacitance and conductance | Electrostatic solve with a complex permittivity, one solve per conductor |
| Inductance and resistance | Magnetic solve with the current inside the copper resolved, so skin and proximity effect come out by themselves |
| Change with frequency | A causal loss model for the board material and a roughness factor for the copper |
| Bus of n lines | Full n × n matrices, so crosstalk is included from the start |

Inputs are trace width, spacing, thickness and the layer stack. The same mesh later gives the 3D solver its wave-port fields.

A line is then a block: length plus RLGC becomes an S-parameter matrix at each frequency.

## Blocks and networks

Every part of a design becomes a block with ports, and blocks join into one linear network. A block does not care where its data came from:

- a line with RLGC values from the cross-section solver
- a resistor, capacitor, inductor or package model
- a Touchstone file from a vendor or a network analyser
- a 3D field result, such as a via or a connector

The network is solved as one nodal matrix per frequency, not by multiplying cascade matrices. That allows branches, loops, coupled lines and any number of ports, and it is the same matrix form that SPICE uses.

Each block is checked on the way in: ports match, frequencies overlap, the data is passive and causal. A block that fails is flagged instead of quietly bending the result. [scikit-rf](https://scikit-rf.readthedocs.io/) is the reference to test against.

## Noise and eye diagrams

Use Monte Carlo to vary the board, and a statistical method to find the error rate. Monte Carlo over random bits is easy to write, but it cannot reach the error rates that links are specified for.

![The eye is 144 mV high at an error rate of 1 in a trillion](img/eye-opening.png)

*Pilot: eye opening at four error rates, 10 Gb/s over 0.3 m of FR-4, 6 mV noise and 1.5 ps jitter (assumed values)*

I ran both methods on the same line. They agree wherever Monte Carlo can reach:

| Error rate | Statistical eye height | Monte Carlo eye height, 10 billion bits |
| --: | --: | --: |
| 1e-3 | 228.7 mV | 229.0 mV |
| 1e-6 | 185.8 mV | 186.5 mV |
| 1e-9 | 161.8 mV | 162.5 mV (only 11 errors) |
| 1e-12 | 144.0 mV | out of reach |

The statistical eye took 0.35 seconds. The 10 billion random bits took 48 seconds on 16 threads. Reaching 1e-12 that way, with just ten errors to count, would take about 13 hours for one board.

### Where Monte Carlo pays off

Real boards vary. I drew 2,000 boards with random impedance, material, trace width, loss and pad capacitance, and computed the statistical eye for each in under 3 minutes. The median eye was 145 mV, but 1 board in 100 fell below 45 mV and one closed completely. Material loss mattered most. The spreads were my assumptions, so replace them with your board maker’s tolerances.

### What the feature includes

- **Noise sources:** receiver noise, supply noise, random and periodic jitter, and crosstalk from neighbouring bus lines.
- **Bus effects:** capacitance, inductance and resistance come from the line solver or can be typed in.
- **Bit-by-bit mode:** kept for receivers that adapt or behave non-linearly, where the [statistical method does not apply](https://www.mathworks.com/help/signal-integrity/ug/understanding-ibis-ami-simulations.html).
- **Output:** eye diagram, bathtub curve, and the share of boards that pass.

## SPICE

Use ngspice rather than write a circuit simulator. It is free to embed (BSD licence), comes as a shared library, and already knows the transistor and diode models.

The work splits into two steps:

1. **Export (phase 4).** Turn any block’s S-parameters into a small equivalent circuit by vector fitting, force it to be passive, and write it as a SPICE subcircuit. The file should load in ngspice, LTspice and Xyce.
2. **Co-simulation (phase 6).** Load ngspice inside the program, so a driver with real transistors runs against a field-solved channel in one window.

The passivity step matters most. A fitted model that creates even a little energy can make a transient run blow up, and the cause is hard to see from the waveform.

Xyce stays an external program because its GPL licence would otherwise apply to the whole build.

## Roadmap

Start with a small app that opens, loads and saves, and ship it as an AppImage from the first day. Packaging problems then show up early, while there is little to fix.

![The AppImage comes first, and every phase ships in it](img/roadmap.png)

*Roadmap: six phases, each with a test to pass before the next*

Phases 2 and 3 do not depend on each other, so you can swap them if you want 3D fields sooner. Each phase ends with a version you can use.

### Phase 1: done

*24 December 2026*

| Part | What exists now |
| --- | --- |
| Window | All six tabs of Wavelab: Smith chart, waves in media, transmission line, antennas, field in 3-D, ultrasound. New among the antennas: a J-pole with its matching section. [lab.md](lab.md) describes them |
| Console | Opens in your default terminal. Buttons and typed commands do the same. Tab completes names, `record` writes what you do to a command file. [console.md](console.md) |
| Without a window | `--run FILE` runs a command file, `send` gives a command to the open app |
| Project files | `save` and `load`: one text file with every setting of every tab. [settings.md](settings.md) lists the settings |
| Sessions | What was open before a `load`, `new`, `quit` or crash comes back with `restore` |
| Pictures | `picture` saves the open tab as a PNG, at any size |
| Computer | `usage`, `performance` and `system` |
| Benchmark | `benchmark` times the solver on processor and NVIDIA card |
| AppImage | One file of 7.7 MB, without Palace |

**How it was checked.** 799 automatic tests, and `scripts/check-numbers.py`: it compares 68,727 numbers that the tabs print with formulas written a second time, and finds none off. The J-pole was compared with NEC-2. The app also ran under i3 and Sway.

**Not done from the tests below.** The AppImage was started on small Ubuntu 22.04 and 26.04 systems, but not yet on clean Fedora and Arch installs.

**What phase 2 has to add**

- The line solver, networks and eye diagrams themselves, and with them `connect`, `plot` and `export`.
- Touchstone files: `load` opens projects only.
- A command to start a simulation. The plan called it `run via`, but `run` now runs a command file.

## Verification

A field solver that is wrong still draws a convincing picture, so each part gets a test with a known answer before it gets a user interface.

| Part | Checked against | Pass mark |
| --- | --- | --- |
| AppImage | Clean installs of Ubuntu, Fedora and an Arch-based system | Starts, loads, saves and runs a simulation |
| Console | The same steps done in the window | Same project file |
| 2D line solver | Coaxial line and centred stripline, both exact | Impedance within 0.5 % |
| Networks | scikit-rf on the same Touchstone files | Agreement to rounding |
| Eye diagram | Bit-by-bit Monte Carlo at error rates it can reach | Eye height within 2 % |
| Palace inside the app | Palace’s own examples run from a terminal | Same S-parameters |
| GPU add-on | The CPU version on the same model | S-parameters within 0.001 |
| SPICE export | The original S-parameters | Passive at every frequency, fit within 0.01 |
| Whole chain | A test board measured on a network analyser | Set once the board exists |

The pass marks are my starting values.

## Risks and open decisions

| Risk | What it would do | How the plan handles it |
| --- | --- | --- |
| Palace inside an AppImage | Its parallel launcher may expect fixed folders, but an AppImage gets a new folder at every start | Try it at the very start of phase 3, before anything depends on it |
| Meshing real boards | Thin copper on wide boards gives badly shaped elements, or no mesh at all | Start with single vias and connectors, not whole boards |
| Palace changes quickly | Its settings file can change between versions | Ship one fixed version and update on purpose |
| GPU gives little | The direct solver gains 1.8 times on an RTX 3060, and a whole Palace run may gain less | The CPU version comes first; the add-on is phase 5 |
| NVIDIA licence | cuDSS may not end up under an open-source licence | Keep it a separate file, out of the main AppImage |

The licence that comes with cuDSS 1.0 lets you ship its binary files inside an app that adds real function of its own. It forbids any use that would put cuDSS itself under an open-source licence, so keep it a separate file that is loaded at run time. Read it yourself before you publish; I am not a lawyer.

### Decided since the plan was written

| Question | Decision |
| --- | --- |
| One repository or a submodule? | One. All of Wavelab is merged in, not only `rf-core` |
| Web version? | None for this app. Wavelab's own stays in its repository |
| Where is the console? | In your default terminal, not in a panel of the window |
| Where does the benchmark run? | In a process of its own, so that a crash in a driver cannot take the window down |
| How do NVIDIA's libraries get there? | `benchmark setup` downloads them once. They are not in the AppImage |

### Decisions for you

All three are still open.

1. **Licence.** I suggest MIT, the same as Wavelab. Palace and Gmsh keep their own licences and ship beside our code.
2. **Lines or fields first?** I suggest lines and eye diagrams before Palace, because they are quicker to finish. Swap phases 2 and 3 if 3D matters more to you.
3. **Single precision in Palace?** On your card it could make the cuDSS part about three times as fast. The open draft does not cover cuDSS, so this would be a real contribution to Palace. Decide in phase 5, once the rest works.
