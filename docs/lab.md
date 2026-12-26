# The tabs

What each tab of Wavelab Solver shows and computes, for someone who knows the course but not the app. How to start is in
the [README](../README.md), how to type commands in [console.md](console.md), and every setting in
[settings.md](settings.md).

| Tab | Name in the console | Question it answers |
|---|---|---|
| [Smith chart](#smith-chart) | `smith` | What does this load look like along a line, and how do I match it? |
| [Waves in media](#waves-in-media) | `media` | How fast does a wave travel in this material, and how soon is it gone? |
| [Transmission line](#transmission-line) | `line` | What are voltage and current along the line, now and after a step? |
| [Antennas](#antennas) | `antenna` | Where does a dipole or an array send its power? |
| [Field 3-D](#field-3-d) | `field` | What does the field of that antenna look like in space? |
| [Ultrasound](#ultrasound) | `ultrasound` | What beam does a board of small speakers make, and what does it hear? |
| [Acoustics](#acoustics) | `acoustics` | What do the board and its parts do to what the microphones hear? |

**Demos**, beside the File menu, opens ready scenes with a few words on what to see and what to try; [demos.md](demos.md)
shows them all. Every tab has an Examples button; `examples` in the console lists the same. The left panel sets the values, the right
one shows the results, and `report` prints them. A line at the bottom explains the example.

## Smith chart

| Tool (key) | Does |
|---|---|
| Pointer (1) | select and drag points, drag the background to move the chart, double-click to add a point |
| Add point (2) | click to add a point |
| Compass (3) | click or drag: circle of constant \|Γ\| with its SWR |
| Move on line (4) | drag a point round its SWR circle; clockwise is toward the generator |
| Ruler (5) | drag between two places: the angle between them as a length of line |

Scroll or pinch to zoom; the grid gets finer. Drag with the right button to move the chart in any tool. Esc clears a
construction, Del removes the chosen point.

- **Readout** of the chosen point: Γ, z, Z, y, Y, SWR, return loss, mismatch loss, reflected power, and the distances to
  the voltage maximum and minimum. On the chart it gets its SWR circle and a line to the scales on the rim.
- **Loads and places**: a point given in ohms or mS is a load. It keeps its impedance when Z0 changes, so it moves on
  the chart. A point that was clicked, dragged or given as z, y or Γ keeps its place.
- **Calculators**, drawn on the chart: move a point by a length, match with one stub (parallel or in series, shorted or
  open, both solutions), match with a quarter-wave section.

## Waves in media

A plane wave in one material, or at right angles onto the boundary of two. The curves come from the exact γ = √(jωμ(σ +
jωε)) and η = √(jωμ/(σ + jωε)), not from the low-loss or good-conductor formulas.

- **One medium**: E and \|η\|·H against z, moving; the envelope e^(−αz); marks for the skin depth δ and the wavelength
  λ; and the same medium without loss, dashed. A second plot shows amplitude and average power. The box "Lossless (σ =
  0)" switches the loss off and remembers it.
- **Pulse**: a short burst made of many plane waves, each with its own γ and η. It shrinks, and in a conductor spreads.
- **Two media**: the standing wave in front of the boundary, the wave behind it, Γ, τ, SWR and the power that crosses.
  Waves at an angle to the boundary are not in the app yet.
- **3-D**: E points up, H toward you, power along +z.
- **Readout**: σ/ωε and what it means, α, β, λ, phase and group velocity, δ, loss per wavelength, η, how far H lags E.
  Where a shortcut formula applies, its result stands beside the exact one with the error.
- **Examples**: free space, dielectrics, moist soil, seawater, copper, pulses, air onto glass, seawater and copper.

## Transmission line

Generator, line and load, drawn as a circuit above the plots. Click or drag on a plot to move the probe.

- **Sinusoidal**: V and I along the line, moving, with their standing-wave envelopes, the places of V max and V min, and
  R and X seen toward the load. The forward and the reflected wave can be shown apart. The line may have loss. Readout:
  Γ, SWR, return and mismatch loss, Z in, V and I at both ends, power into the line, in the load and available, and V,
  I, Z and Γ at the probe. "Show on Smith chart" sends the load and the probe there; with loss the way between them is a
  spiral.
- **Transient**: a step or a pulse into a line without loss, with resistors at both ends. V and I along the line, a
  bounce diagram with the size of each wave, and V and I against time at the generator, the load and the probe. Drag the
  diagram to move through time.
- **Examples**: matched, mismatched, short, open, quarter-wave section, line with loss; a step into a mismatch, a
  matched source with an open end, a pulse on a short, slow charging, ringing.

## Antennas

The pattern far away of one element, or of a row of equal ones: element pattern × array factor, AF = Σ aₙ e^(jnψ) with ψ
= kd·cos γ + α.

- **Elements**, along z: isotropic source, Hertzian dipole (sin θ), and thin dipoles of 0.05 to 3 λ with F(θ) =
  [cos(kL/2·cos θ) − cos(kL/2)] / sin θ. The [J-pole](#the-j-pole) has the pattern of the half-wave dipole.
- **Array**: 1 to 32 elements, 0.05 to 2 λ apart, side by side along x or end to end along z, with equal or binomial
  amplitudes. Set the phase step α, or the beam angle γ₀, which sets α = −kd·cos γ₀. A new distance keeps α, so the beam
  moves; set γ₀ again.
- **Cuts**: polar plots through z (elevation) and at θ = 90° (azimuth), in field, power or dB. Main beam, half-power
  points and nulls are marked. Drag on a cut to move its cursor.
- **Array factor against ψ**: the shaded part, α ± kd, is what the array sends into space. A second full-height lobe in
  it is a grating lobe and drawn in orange.
- **3-D**: distance from the middle and colour are the strength in that direction. Drag to turn it.
- **Wave**: the waves of all elements added up in a plane, moving. It is a simple model, one spherical wave per element,
  and not the true field close to the antenna. For that, see [Field 3-D](#field-3-d).
- **Readout**: directivity D, effective area λ²D/4π, main beam, half-power beam width, first side lobe, nulls, kd, α, a
  warning about grating lobes, and for a single dipole the radiation resistance.

What it leaves out: the elements do not influence each other, nothing is lost, and the current on a dipole is assumed to
be a sine. So gain equals directivity.

### The J-pole

A half-wave wire fed at its end. The end has a high impedance, some kilo-ohm, because the current is nearly zero there. A
section of two wires a quarter wave long, shorted at the bottom, brings it down: at the short V = 0, at the open top the
end of the wire, and the feeder taps the section a little above the short, where the resistance is 50 Ω. It is the
shorted stub of the transmission line, bent out of the antenna's own wire.

- **Match**, the view of this element: the J to scale, with the voltage and the current along it for 1 W, and the
  direction of the current in each wire. V is highest at both ends of the radiator, I in its middle and in the short. At
  the tap the current jumps by what the feeder brings. Drag the tap, there or in the plot of R and X against its height.
  Below that, the SWR around the tab's frequency, with the band where it is under 2.
- **Tap for a match** sets the tap and the length of the section for SWR 1. A section of exactly λ/4 leaves some
  reactance, SWR 1.8 for the 2 m example, so the match is a little off λ/4. "Tap only" leaves the section as it is, and
  "Resonant radiator" makes the end impedance a pure resistance.
- **Show on Smith chart** sends the end impedance as the load on the section's own Z, moved down to the tap. The point
  reached has the conductance of the feeder; the shorted piece below takes the rest away, as a stub does.
- **Lengths** are parts of λ, the wires have their thickness in metres. So a new frequency gives a similar antenna, not
  the same one.

How good the numbers are. The section is an exact line without loss: Zs = (η₀/π)·acosh(s/D) times the velocity factor,
with half of the bar at the bottom as part of the line, as V is zero in the middle of the bar. The end impedance is an
approximation. The wire counts as an open line that loses what it radiates, Z = Za·coth(R/Za + jβl), near Za²/R at
resonance, with R = 73 Ω. For Za a single wire has 60·(ln(2l/a) − 1), and twice that would be right if the section's two
wires had opposite voltages. The app takes the middle, 90·(ln(2l/a) − 1): in 21 J-poles calculated with NEC-2 the factor
was 82 to 96. So the end resistance is good to about 20 %. Four J-poles tuned for 146 MHz, against NEC-2:

| Wires, spacing | Section, app and NEC-2 | Tap, app and NEC-2 | SWR under 2, app and NEC-2 |
|---|---|---|---|
| 2 mm, 20 mm | 52.9 cm, 51.5 cm | 3.9 cm, 3.2 cm | 4.7 MHz, 4.5 MHz |
| 9.5 mm, 30.5 mm | 51.6 cm, 49.7 cm | 3.9 cm, 3.7 cm | 5.6 MHz, 5.5 MHz |
| 12.7 mm, 40 mm | 51.5 cm, 49.4 cm | 3.9 cm, 4.1 cm | 6.1 MHz, 6.0 MHz |
| 15.9 mm, 45 mm | 51.3 cm, 49.1 cm | 3.9 cm, 4.4 cm | 6.4 MHz, 6.5 MHz |

[A J-pole of the second size by L. B. Cebik](https://antenna2.github.io/cebik/content/vhf/jp1.html) has a section of
49.5 cm, a tap at 3.6 cm and a long wire of 1.47 m; the app says 1.49 m. So an antenna cut to the app's lengths is a
little long: trim it, and move the tap for the lowest SWR.

What it leaves out: the field of the section, whose two currents are opposite and close together, and the current that
runs down the outside of the coax. A real J-pole wants a choke in the feeder just below the tap.

## Field 3-D

The antenna of the Antennas tab in a box a few wavelengths wide, with its field everywhere in the box, moving.

- **Link**: the tab follows element, array and frequency of the Antennas tab. Switch the link off to set them here.
- **Antenna**: its place in the box and its turn. Dipoles point along its own axis z′. The app first turns it about z′
  (roll), then tilts z′ toward +x, then turns it about z (azimuth).
- **Field**: the exact E and H of the assumed current, near and far. As in the Antennas tab, the elements do not
  influence each other, and nothing in the box reflects. Isotropic elements have only a scalar wave. A J-pole has the
  field of its half-wave wire; the section is drawn, but its own field is left out.
- **Layers**, any mix:

| Layer | Shows |
|---|---|
| Field slice | one component, \|E\|, mean power or energy density on a plane |
| Vector glyphs | arrows of E and ηH, the ellipse the tip of E draws, or arrows of mean power |
| Power flow | dots that move at c along the lines of mean power; more dots where more power goes |
| Wavefront shells | crests that move out; the pattern painted on a sphere or on the walls |
| Probe | \|E\|, \|E\|/\|H\|, the phase between them and the polarisation at one point, and how they change with distance |

  The probe stays in the box: put outside, it is held at the wall, and the readout says so.
- **View**: drag to turn, right-drag or Shift-drag to move, scroll or pinch to zoom, double-click to reset.
- **Readout**: D, λ, size of the box in metres, where the reactive near field ends, max(λ/2π, 0.62√(D³/λ)), and where
  the far field starts, 2D²/λ. In both formulas D is the size of the antenna.

## Ultrasound

Boards of ultrasonic transducers that send, steer and focus sound by the phase of each element, and images made from the
echoes. The start is a board of 8 × 8 parts for 40 kHz, 10 mm apart, in air. It goes up to probes of some MHz in water,
tissue or metal. Four views show one set-up:

- **Beam**: pressure from the side and in the target plane, the pattern with its grating lobes, the level along the
  beam, and the board with the phase of every element. Drag a map to aim, click an element to switch it off. "Copy drive
  table" copies phase and delay of every element as CSV. Readout: level, gain, width and depth of the focus, and the worst
  lobe in any direction, with the plane it lies in; the pattern shows the x–z plane alone. For a target the search stops
  λ/2 above the board, where the model of an element ends.
- **3-D**: the board, three slices, surfaces 3, 6 and 12 dB below the peak, the path of the scan.
- **Time domain**: a burst runs through a 2-D space with obstacles that you pick or paint, and an echo comes back.
- **Imaging**: an image of small reflectors built up line by line, with noise. Five methods, their resolution and image
  rate.

What you can set, besides frequency and voltage:

- **Array**: line, grid, hexagon or spiral; number, distance and size of the elements. The readout says at which
  steering angle a grating lobe appears.
- **Drive**: flat, steer, focus, twin trap, vortex, bottle, two foci; exact or stepped phases. **Scan**: sector, circle,
  raster.

How far to trust it: sound is treated as linear. Near 150 dB SPL and above, real levels in air are lower. Metals carry
longitudinal waves only. Imaging counts single echoes only. The time domain is 2-D, so elements act as long strips and
pressure falls as 1/√r: use it for timing and shape, not for levels.

Examples 19 to 22 are bat16, a row of 16 microphones for 40 kHz, 4.29 mm = λ/2 apart, used backwards as a sender: the
steered beam; every second element, which are λ apart and so give a second full beam at −30°; one element with two 25 mm
rods in the time domain; and an image of the rods from 16 echoes of one shot.

## Acoustics

A circuit board with parts and microphones, and the sound round it. Every surface is rigid, the air has no end, and one
solve serves all microphones. The method is boundary elements: only the surface is cut into triangles.

**How to use it.** Place the parts, press Solve, look at the four views. A line above Solve says beforehand how many
unknowns, how much memory and how much time it will take. When something changes afterwards, the results are marked as
old and nothing shows them as current, until you solve again or take the change back.

- **Scene**: the board in 3-D. Drag a part or a microphone to move it; its place in mm stands beside it. Drag beside the
  parts to turn the view. After a solve the surface and a slice through the air show the sound of the chosen microphone,
  or of all of them steered to one direction, as level in dB or as the wave itself. 0 dB is the level that 99 % of the
  surface stays below. "Triangle mesh" shows what was solved.
- **Pattern**: how loud the chosen microphone hears each direction, as a balloon or as a map, two cuts, and level and
  phase of all microphones along their line. 0 dB is a microphone in open air. On an endless plate it would be +6 dB
  everywhere in front: the grey line.
- **Array**: one echo, and what the array shows when it looks round. False copies are peaks that are not the echo; the
  lower plot goes through all echoes from ±50° along the line. *Typical* is the median of the strongest copy, *worst* the
  loudest of all. Drag in the upper plot to move the echo. "All echoes" chooses where they come from: *from in front*,
  tilted up to 30° either way, or *along the board*, tilted 75° to 90° over the edge beside the microphones. Parts behind
  the microphones do far more harm to echoes along the board.

| Way | Steered with | Shows |
|---|---|---|
| plain | the places of the microphones | delay and sum; knows nothing of the board |
| calibrated | the solved patterns | delay and sum after a matrix that undoes what the board does |
| sharp | the solved patterns | Capon's method: narrow peaks, needs a good calibration |
| nothing around | the places | the same microphones in open air: the array's own side lobes |

- **Study**: *sweep* goes step by step through one or two sizes, *random* changes many sizes at once and asks what
  tolerances do. Each run solves the board again, so begin with a coarse mesh and few runs.

Why a microphone "sends": sound goes the same way back. A small sender at the microphone, solved once, tells what the
microphone would hear from every direction.

**Parts** have names, and their sizes are settings: `set acoustics.c1.x 12mm`, `get acoustics.c1`. The commands:

```
part add can c4 12mm -8mm        # also block, microphone; `part` alone lists all
part copy c1
part remove c2
import board.kicad_pcb           # takes the place of the board on show; the notes say what was guessed
import board.kicad_pcb whole     # the board as KiCad 9 or later draws it, as one body
import case.stl                  # adds a body, in millimetres
solve                            # Ctrl+C or `stop` ends it
export patterns.npz              # one complex number per frequency, microphone and direction; also .csv
sweep c1.x ±3mm 7                # or: sweep c1.x -33mm -27mm 7
monte 200 c1.x=0.5mm c1.y=0.5mm  # standard deviations
export runs.csv study            # every run of the last sweep or monte
```

**After an import** a window lists what was found, guessed and left out. Read it: the heights of cans matter most, and
KiCad's own models of them are too low. Measure yours and type `set acoustics.c1.height 20mm`. A body from a file hangs
0.1 mm over the board. If it is wider than 3 mm, the air below it resonates and the sound is wrong by up to 11 dB; the
tab warns. Use a block or a can in its place, or import the board as a whole.

**How fine.** *Coarse*, *medium* and *fine* allow triangle edges of 1/4, 1/6 and 1/8 of a wavelength; *limit* takes
as many unknowns as you allow. Memory grows as the square of the number of unknowns, time as its cube. The far
field settles sooner than the pressure on the surface. Compare two levels of detail before you trust a tenth of a dB.

How far to trust it: no losses in the air, rigid parts, and thin gaps without the friction that damps them. The
microphones are small pistons without a response of their own. **In the examples bat16 and bat16 without cans the places
and heights of the cans are guesses** until the board file is here: their numbers are no measurement of the real board.

Results are not kept in the project file. `picture` shows them as long as they are current.

## Number notation

"Settings" in the top bar, or `notation NAME` in the console, sets how all readouts write numbers:

| Name | 0.0447 | 6.08e−4 | 2.09 µm |
|---|---|---|---|
| `automatic` | 0.0447 | 6.08e−4 | 2.090 µm |
| `decimal` | 0.0447 | 0.000608 | 2.090 µm |
| `exponential` | 4.47e−2 | 6.08e−4 | 2.090e−6 m |
| `scientific` | 4.47×10⁻² | 6.08×10⁻⁴ | 2.090×10⁻⁶ m |
| `engineering` | 44.7×10⁻³ | 608×10⁻⁶ | 2.090 µm |

In `automatic` and `decimal`, values that pass through zero (Γ, z, y, voltages) keep their width: a small one shows as
`0.0000`. The other three show its digits. Angles, dB, percentages, axes and input boxes do not change.

## Render looks

"Render" in the top bar sets background, light and surfaces for all tabs. In the console they are the settings of
`look`; project files keep them. `set look.style paper` picks one of these:

| Look | |
|---|---|
| `default` | colours of the window, light beside the viewer |
| `paper` | white page, soft light, thin ink: for documents |
| `studio` | grey background, light from one side, glossy |
| `golden` | sun 14° up: long shadows, red light |
| `noon` | sun 78° up: hard, short shadows |
| `blueprint` | white ink on blue, rings a wavelength apart |
| `phosphor` | like an old oscilloscope: green against amber |
| `xray` | only edges, everything see-through |

The light comes from beside the viewer, or from a sun that stays in place: drag it on the small map of the sky, where
the middle is overhead and the rim the horizon. A fixed sun casts shadows, and with haze a low one turns red.

## Command line

These options open the window on a tab, an example and a view. In the console, `tab`, `example` and `set` do the same.

```sh
wavelab-solver --tab smith --preset 3             # a Smith chart example, counted from 0
wavelab-solver --tab trans --preset 6 --time 2.5  # held at t = 2.5
wavelab-solver --tab ant --preset 11 --view wave   # steered array, wave map
wavelab-solver --tab field --preset 3 --view top  # its field in 3-D, from above
wavelab-solver --tab ultra --preset 18 --view 3-d --look golden --sun -150,14   # low warm sun
```

| Option | Does |
|---|---|
| `--demo NAME` | open a [demo](demos.md) |
| `--tab NAME` | open this tab: its name in the console, or the first letters of its title |
| `--preset N` | load an example of that tab, counted from 0; `example` in the console counts from 1 |
| `--time T` | hold the animations at this time |
| `--view NAME` | `3d` (waves), `parts` (line), `cuts`, `3d`, `wave`, `match` (antennas), `front`, `top`, `side`, `iso` (field), `beam`, `3-d`, `time`, `imag` (ultrasound), `scene`, `pattern`, `array`, `study` (acoustics) |
| `--cam YAW,PITCH` | camera in degrees (field, ultrasound 3-D) |
| `--layers LIST` | field: any of `slice,glyph,flow,shell,probe` |
| `--steer DEG` | ultrasound: beam angle in the x–z plane |
| `--set KEY=VALUE` | ultrasound: see [below](#named-values-of-the-ultrasound-views) |
| `--tool NAME` | Smith chart: tool, such as `compass` |
| `--theme dark\|light` | colours of the window |
| `--notation NAME` | see [Number notation](#number-notation); three letters will do |
| `--look NAME` | see [Render looks](#render-looks) |
| `--bg`, `--sun AZ,EL`, `--ambient 0–1` | change the look: background `white`, `theme`, `102030` or `102030,ffffff`; place of the sun; light from everywhere |
| `--bare on` | only the central view |

`--preset`, `--view` and `--set` act only on the tab that `--tab` names.

### Pictures

`picture` in the console saves the open tab. On the command line, `--shot FILE.png` saves a picture, prints the readout
and ends. Neither needs a window, a screen or a graphics card.

```sh
wavelab-solver --tab ultra --preset 18 --view 3-d --look paper --bare on \
        --size 420x320 --scale 6 --shot beam.png
```

`--size WxH` is in points; text is 10 to 13 points high. `--scale N` is pixels per point: text, lines and field maps are
computed at that resolution, not enlarged. `--time T` picks the instant, 0 if left out. `--font FILE.ttf` sets another
font.

### Named values of the ultrasound views

These short names work with `--set` only. In the console the same settings have the names in
[settings.md](settings.md#ultrasound-ultrasound). Switches take `on` or `off`.

| View | Keys |
|---|---|
| Beam | `pane=map\|plane\|array\|pattern\|along`, `show=wave\|db\|spl`, `range`, `contrast`, `reach` (mm), `full` (Pa at full colour), `bar=rel`, `rays`, `near`, `outline` |
| 3-D | `slices=xz+yz+xy`, `show=wave\|db`, `range`, `opacity`, `levels=3+6+12` (any dB), `surface`, `phase`, `fronts`, `path`, `board`, `frame`, `aim`, `keys`, `bar=rel`, `zoom` |
| Time domain | `at` (µs after the shot), `show=wave\|trail\|peak\|db`, `pane=map`, `obstacle`, `gain`, `cycles`, `hold`, `board`, `grid=fast\|normal\|fine` |
| Imaging | `method=sector\|planes\|total\|one\|slice`, `scene`, `map=heat\|grey`, `range`, `reach` (mm), `angle`, `cycles`, `band`, `snr`, `truth`, `ghosts`, `pane=map` |

## Conventions

- Γ = (Z − Z0)/(Z + Z0) is the voltage reflection coefficient. A step of d toward the generator multiplies Γ by
  e^(−j4πd/λ), clockwise on the chart. With loss it is e^(−2γd), γ = α + jβ (`smith.construction.loss_db`, one way).
- Phasors use e^(+jωt), so a wave along +z is e^(−γz). Amplitudes are peak values: power is ½·Re(V·I*).
- H is drawn as \|η\|·H, on the scale of E. It lags E by the angle of η.
- The line has the generator on the left. Sinusoidal plots measure d back from the load. Transient plots measure z from
  the generator and time in one-way delays T.
- Animations are slow motion: time is in periods or in T, not in seconds.
- Antennas: θ is measured from z and φ from x; dipoles lie along z. γ is the angle from the line of the array, so cos γ
  = cos θ for an array along z, and sin θ·cos φ for one along x. Element n has phase nα and sits at (n − (N−1)/2)·d. The
  beam points where ψ = 0.
- Patterns are relative to their largest value on the whole sphere; D = 4π·U_max/∮U dΩ. Radiation resistance comes from
  P = ½\|I\|²R, with I the largest current on the dipole or the current at the feed, I·sin(kL/2).

## The code

| Crate | Holds |
|---|---|
| `crates/rf-core` | math only, no GUI: Γ ↔ z ↔ y, SWR, line rotation, stub and λ/4 matching (`reflection`, `line`, `matching`); plane waves, boundaries, pulses (`planewave`); generator–line–load steady state (`circuit`); bounce diagrams (`transient`); element patterns, linear arrays, directivity, cuts (`antenna`); the match of the J-pole (`jpole`). |
| `crates/lab-ui` | shared pieces: painter-based `Plot` and `Polar`, number formatting with SI prefixes and a choice of notation, `settings` (one list per tool that names, writes and checks what `get`, `set` and project files see), colour `Palette` with level and diverging maps, `render` (style, looks, sun, settings panel), pausable animation `Clock`, small widgets, `scene3d` (orbit `Camera`, depth-sorted `Scene` of triangles, lines, points, labels and textured quads; box, grid, rod, sphere, arrow, colour bar, gizmo, light, planar shadow). |
| `crates/smith-chart` | the Smith chart widget (`smith_chart::show`), its state and panels. |
| `crates/wave-sim` | Waves in media: `MediaState`, `view::show`, `panels`, `presets`. |
| `crates/tline-viz` | Transmission line: `LineState`, `steady`, `transient`, `schematic`, `panels`, `presets`. |
| `crates/antenna-sim` | Antennas: `AntennaState`, `view::show` (layout), `cuts`, `factor`, `solid`, `field`, `jpole` (the match view), `sketch`, `panels`, `presets`. |
| `crates/field3d` | Field 3-D: `FieldState`, `model` (`Pose`, `FieldSource` trait), `source` (exact fields), `layers` (one file per layer), `view`, `panels`, `presets`. |
| `crates/sonic-core` | acoustics, no GUI: `medium`, `array`, `law` (drive phases), `field` (piston sum, cached propagator), `metrics`, `trap` (radiation force), `scan`, `echo` (imaging), `fdtd` (2-D solver). |
| `crates/ultrasound` | Ultrasound: `Setup` shared by the `views` (`beam`, `space`, `pulse`, `image`), `panels`, `presets`. |
| `crates/parts` | boards, cans, blocks and bodies with named sizes, the mesher that turns them into one closed surface, `import` (KiCad, STEP, STL). |
| `crates/sound-solver` | sound round rigid bodies: boundary elements, one factorisation for many sources, on the processor or an NVIDIA card. |
| `crates/mic-array` | what each microphone hears from everywhere (`Patterns`), beams and false copies (`Beam`), sweeps and random changes (`Plan`), .npz and .csv. |
| `crates/acoustics` | Acoustics: `Lab` holds the tab: `Setup` (what a person sets), `work` (solving on threads), one file per view, `stage` (board, parts and slice in the right order), `panels`, `presets`. |
| `crates/app` | the app: one tab per `Module`; `SmithModule`, `MediaModule`, `LineModule`, `AntennaModule`, `FieldModule`, `UltrasoundModule`, `AcousticsModule`; `TabFrame` draws the bars and side panels they share; `bench.rs` times every scene without a window; `shot` and `raster` draw pictures on the CPU. |

To add a tab:

1. Write a crate with its own state and a `ui` function.
2. Implement `Module` for a small wrapper in `crates/app/src`. `TabFrame` gives it the tool bar, status lines and side
   panels.
3. Add it to `modules` in `app.rs`.
4. List its settings once in a `settings.rs`, as the other crates do. Then `get`, `set` and project files know them.
5. Run `scripts/settings-doc.py` to renew [settings.md](settings.md).

To add a demo:

1. Write `demos/TAB/NAME.txt`: `# Title`, `# See: …`, `# Try: …` on the first three lines, then the commands, `new` first.
   A command in backticks after `Try:` can be clicked in the app. `NAME` must differ from all others.
2. `scripts/demos.sh NAME` makes its picture; `# Picture: 1200x900 light 2` in the file sets pixels, theme and zoom.
3. `scripts/demos-doc.py` renews [demos.md](demos.md). `crates/app/build.rs` puts the file and a small copy of the picture
   into the program.
4. `cargo test -p wavelab-solver -- demos --include-ignored` runs all of them.

Tabs talk through `module::Request`. The first tab whose `accept` returns true takes a request and is shown; "Show on
Smith chart" works this way. `AntennaConfig`, which the Antennas tab sends at the start and on every change, goes to all
tabs and does not switch. `ShowTab` switches tabs.

### How the Smith chart is drawn

The chart is drawn anew from `SmithState` in every frame, and `grid::build` makes the grid for the present zoom. A line
is drawn only where its neighbours are at least 26 pixels away, by |dΓ/dz| = 2 / ((1+r)² + x²). So the grid gets finer
with zoom, nothing has to be kept up to date, and only arcs inside the view cost time.

### Checking the numbers

`scripts/check-numbers.py` runs a built `wavelab-solver` with hundreds of settings and compares what `report` prints with
formulas worked out independently (needs numpy and scipy; `--quick` takes under half a minute, exit code 1 means a
mismatch). It covers all six tabs: Γ, SWR and matching networks, waves and boundaries, lines in steady state and
transient, patterns and directivity, exact near fields, sound speed, absorption, beams, grating lobes and imaging figures.

What may come next is in the [plan](plan.md).
