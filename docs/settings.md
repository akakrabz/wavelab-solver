# Settings

<!-- Written by scripts/settings-doc.py. Change that, not this file. -->

Every setting of Wavelab Solver 0.1.0-beta: what `get` prints and `set` changes. How to type them:
[console.md](console.md#settings).

- The name of the open tab may be left out: `set z0 75` on the Transmission line tab is `set line.z0 75`.
- *Default* is the value in a new project, rounded to four digits; `get` prints all of them.
- `set` accepts the unit of the setting with a prefix, such as `2.4GHz` or `0.075k`. dB, degrees and wavelengths
  take no prefix.
- Limits in degrees are rounded to 0.1. *follows the wavelength*: the error message tells the present limits.
- Names ending in `_wl` are in wavelengths, `_deg` in degrees, `_db` in dB, `_c` in °C.
- *Only with kind = move* means that the setting exists only while `kind` in the same group is `move`.
  At other times `get` leaves it out and `set` refuses it.
- A list that holds text needs single quotes round the whole list: `'[[0, 0.05, 0.01, "rigid"]]'`.
- `controls_panel`, `readout_panel` and `started_from` are kept by the window. You rarely set them.

## Smith chart: `smith`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `smith.compass_circles` | Circles of constant \|Γ\|, each given by its \|Γ\| | a list of at most 100, each 1e-6 to 1 | none |
| `smith.controls_panel` | Left panel open | `auto` or on, off | `auto` |
| `smith.frequency` | Turns wavelengths into metres | 1 kHz to 1 THz | 300 MHz |
| `smith.lengths_in_metres` | Show lengths in metres beside wavelengths | on, off | off |
| `smith.readout_panel` | Readout panel open | `auto` or on, off | `auto` |
| `smith.selected` | Chosen point, by its number `N` in `smith.points.N` | `none` or whole number, 0 to the number of points less one | 0 |
| `smith.tool` | What the mouse does | `pointer`, `add-point`, `compass`, `move-on-line`, `ruler` | `pointer` |
| `smith.velocity_factor` | Wave speed on the line / speed of light | 0.01 to 1 | 1 |
| `smith.z0` | Reference impedance of the chart | 0.1 to 10000 ohm | 50 ohm |
| `smith.points` | All points at once, see below | a list of at most 1000 | — |

### `smith.construction`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `smith.construction.kind` | Construction drawn on the chart | `none`, `move`, `ruler`, `single-stub`, `quarter-wave` | `none` |
| `smith.construction.distance_wl` | Length moved, positive toward the generator. Only with kind = move | -5 to 5 wavelengths | 0.125 wavelengths |
| `smith.construction.from` | Start, as Γ. Only with kind = move or ruler | [real, imaginary] part of Γ, with \|Γ\| at most 1 | [0.4, 0.2] |
| `smith.construction.load` | Load to match, as Γ. Only with kind = single-stub or quarter-wave | [real, imaginary] part of Γ, with \|Γ\| at most 1 | [0.4, 0.2] |
| `smith.construction.loss_db` | Loss of the line over that length, one way. Only with kind = move and distance_wl above 0 | 0 to 100 dB | 0 dB |
| `smith.construction.solution` | Which of the two solutions. Only with kind = single-stub or quarter-wave | `first`, `second` | `first` |
| `smith.construction.stub` | Stub in parallel or in series. Only with kind = single-stub | `shunt`, `series` | `shunt` |
| `smith.construction.to` | Other end of the ruler, as Γ. Only with kind = ruler | [real, imaginary] part of Γ, with \|Γ\| at most 1 | [0, 0] |

### `smith.input`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `smith.input.move_toward` | Direction in the move calculator | `generator`, `load` | `generator` |
| `smith.input.move_wl` | Length in the move calculator | 0 to 5 wavelengths | 0.125 wavelengths |
| `smith.input.point` | The two numbers in the input boxes | a list of 2, each -1e12 to 1e12 | [100, 50] |
| `smith.input.point_as` | How the two numbers in the input boxes are meant | `impedance-ohm`, `impedance`, `gamma`, `admittance-ms`, `admittance` | `impedance-ohm` |
| `smith.input.stub` | Kind of stub in the matching calculator | `shunt`, `series` | `shunt` |

### `smith.points.N`

`N` counts from 0. A command can replace the whole list, which also makes points:

```
set smith.points '[{ name = "A", gamma = [0.2, 0.1] }, { name = "B", gamma = [0.5, -0.1] }]'
```

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `smith.points.N.colour` | Colour | a colour such as `#0072b2` | `#e69f00` |
| `smith.points.N.gamma` | Place, as [real, imaginary] part of Γ | [real, imaginary] part of Γ, with \|Γ\| at most 1 | [0.4, 0.2] |
| `smith.points.N.impedance` | Load in ohm, [R, X]. It keeps its ohms when `smith.z0` changes; `none` keeps the place | `none` or [R, X] in ohm, with R at least 0 | [100, 50] |
| `smith.points.N.name` | Name on the chart | any text | `L` |
| `smith.points.N.note` | How the point was made | any text | `entered` |
| `smith.points.N.visible` | Drawn or hidden | on, off | on |

### `smith.show`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `smith.show.admittance_grid` | Circles of constant g and b | on, off | off |
| `smith.show.admittance_twin` | The point's admittance, opposite on the SWR circle | on, off | off |
| `smith.show.cursor_readout` | Values under the mouse | on, off | on |
| `smith.show.extrema` | Voltage maximum and minimum | on, off | on |
| `smith.show.grid_labels` | Numbers on the grid | on, off | on |
| `smith.show.impedance_grid` | Circles of constant r and x | on, off | on |
| `smith.show.radial` | Line from the centre through the chosen point to the rim | on, off | on |
| `smith.show.rim` | Angle and wavelength scales round the edge | on, off | on |
| `smith.show.rx_curves` | Constant r and x through the chosen point | on, off | off |
| `smith.show.snap` | Mouse snaps to points | on, off | on |
| `smith.show.swr_circle` | SWR circle of the chosen point | on, off | on |

### `smith.view`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `smith.view.center` | Γ at the middle of the view, [real, imaginary] | a list of 2, each -10 to 10 | [0, 0] |
| `smith.view.zoom` | Enlargement, 1 fits the chart | 0.4 to 400 | 1 |

## Waves in media: `media`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `media.controls_panel` | Left panel open | `auto` or on, off | `auto` |
| `media.fit_window` | Fit the z axis to the wave; `window_wl` has no effect meanwhile | on, off | off |
| `media.frequency` | Frequency | 10 Hz to 100 GHz | 1 GHz |
| `media.pulse_cycles` | Length of the burst | 1 to 10 periods | 3 periods |
| `media.readout_panel` | Readout panel open | `auto` or on, off | `auto` |
| `media.scene` | One medium, or a boundary between two | `one-medium`, `two-media` | `one-medium` |
| `media.signal` | Continuous wave or a short burst | `sine`, `pulse` | `sine` |
| `media.started_from` | Example whose text the panel shows; loads nothing | `none` or a title that `examples media` lists | `Imperfect dielectric, σ/ωε = 0.05` |
| `media.view` | Graph, or E and H drawn in 3-D (one medium only) | `graph`, `3-d` | `graph` |
| `media.window_wl` | Length of the z axis | 0.25 to 100 wavelengths | 12 wavelengths |

### `media.clock`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `media.clock.playing` | Animation runs | on, off | on |
| `media.clock.speed` | Periods per second on the screen | 0.02 to 3 | 0.35 |
| `media.clock.t` | Time, in periods | 0 to 1e9 | 0 |

### `media.medium`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `media.medium.conductivity` | Conductivity σ of the medium; at a boundary, of the second one | 0 or 1e-12 to 1e9 S/m | 0.01113 S/m |
| `media.medium.eps_r` | Relative permittivity of the medium; at a boundary, of the second one | 1 to 100 | 4 |
| `media.medium.last_conductivity` | σ that comes back when the Lossless box is cleared | 0 or 1e-12 to 1e9 S/m | 0.05 S/m |
| `media.medium.mu_r` | Relative permeability of the medium; at a boundary, of the second one | 1 to 100 | 1 |

### `media.medium_1`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `media.medium_1.conductivity` | Conductivity σ of the first medium | 0 or 1e-12 to 1e9 S/m | 0 S/m |
| `media.medium_1.eps_r` | Relative permittivity of the first medium, where the wave comes from | 1 to 100 | 1 |
| `media.medium_1.last_conductivity` | σ that comes back when the Lossless box is cleared | 0 or 1e-12 to 1e9 S/m | 0.01 S/m |
| `media.medium_1.mu_r` | Relative permeability of the first medium | 1 to 100 | 1 |

### `media.show`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `media.show.e` | Electric field | on, off | on |
| `media.show.envelope` | Envelope of the wave, e^(−αz) | on, off | on |
| `media.show.h` | Magnetic field, times \|η\| | on, off | on |
| `media.show.markers` | Skin depth and wavelength | on, off | on |
| `media.show.parts` | Incident and reflected wave apart, at a boundary | on, off | off |
| `media.show.power` | Power plot | on, off | on |
| `media.show.reference` | The same wave with σ = 0, dashed | on, off | on |

## Transmission line: `line`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `line.controls_panel` | Left panel open | `auto` or on, off | `auto` |
| `line.frequency` | Frequency, sinusoidal | 1 kHz to 100 GHz | 100 MHz |
| `line.generator_r` | Generator resistance, sinusoidal | 0 to 10000 ohm | 50 ohm |
| `line.generator_voltage` | Open-circuit voltage of the generator, peak value | 0.01 to 1000 V peak | 1 V peak |
| `line.generator_x` | Generator reactance, sinusoidal | -10000 to 10000 ohm | 0 ohm |
| `line.length_wl` | Length of the line, sinusoidal | 0.05 to 3 wavelengths | 1.25 wavelengths |
| `line.load` | Kind of load, sinusoidal | `matched`, `short`, `open`, `custom` | `custom` |
| `line.load_r` | Resistance of a `custom` load | 0 to 10000 ohm | 100 ohm |
| `line.load_x` | Reactance of a `custom` load | -10000 to 10000 ohm | 50 ohm |
| `line.loss_db` | One-way loss of the whole line, sinusoidal | 0 to 12 dB | 0 dB |
| `line.mode` | Standing waves, or a step or pulse | `sinusoidal`, `transient` | `sinusoidal` |
| `line.probe` | Place of the probe along the line; 0 is the generator | 0 to 1 (1 is the load) | 0.6 |
| `line.pulse` | Pulse instead of a step, transient | on, off | off |
| `line.pulse_width_delays` | Pulse width in one-way delays | 0.05 to 3 delays | 0.4 delays |
| `line.readout_panel` | Readout panel open | `auto` or on, off | `auto` |
| `line.shown_delays` | Time axis of the transient plots, in one-way delays | 3 to 24 delays | 8 delays |
| `line.started_from` | Example whose text the panel shows; loads nothing | `none` or a title that `examples line` lists | `100 + j50 Ω on a 50 Ω line` |
| `line.transient_generator_r` | Generator resistance, transient | 0 to 1000 ohm | 25 ohm |
| `line.transient_length` | Length of the line, transient | 1 mm to 100 km | 3 m |
| `line.transient_load_open` | Open end instead of the load resistance | on, off | off |
| `line.transient_load_r` | Load resistance, transient | 0 to 1000 ohm | 100 ohm |
| `line.velocity_factor` | Wave speed on the line / speed of light | 0.2 to 1 | 0.66 |
| `line.z0` | Characteristic impedance | 1 to 1000 ohm | 50 ohm |

### `line.clock`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `line.clock.playing` | Animation runs | on, off | on |
| `line.clock.speed` | Periods per second on the screen | 0.02 to 3 | 0.35 |
| `line.clock.t` | Time, in periods | 0 to 1e9 | 0 |

### `line.show`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `line.show.current` | Current | on, off | on |
| `line.show.envelope` | Standing-wave envelope | on, off | on |
| `line.show.impedance` | R and X seen toward the load | on, off | on |
| `line.show.parts` | Forward and reflected wave apart | on, off | off |

### `line.transient_clock`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `line.transient_clock.playing` | Animation runs | on, off | on |
| `line.transient_clock.speed` | One-way delays per second on the screen | 0.02 to 3 | 0.6 |
| `line.transient_clock.t` | Time, in one-way delays | 0 to 1e9 | 0 |

## Antennas: `antenna`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `antenna.active_cursor` | Cursor that the readout follows | `elevation`, `azimuth` | `elevation` |
| `antenna.axis` | Array along x, or end to end along z | `side-by-side`, `collinear` | `side-by-side` |
| `antenna.azimuth_cursor_deg` | Cursor on the azimuth cut | 0 to 360 degrees | 30 degrees |
| `antenna.controls_panel` | Left panel open | `auto` or on, off | `auto` |
| `antenna.cut_phi_deg` | Plane of the elevation cut, φ | 0 to 180 degrees | 0 degrees |
| `antenna.element` | What each element is | `isotropic`, `hertzian`, `dipole`, `j-pole` | `dipole` |
| `antenna.elements` | Number of elements | whole number, 1 to 32 | 1 |
| `antenna.elevation_cursor_deg` | Cursor on the elevation cut | 0 to 360 degrees | 60 degrees |
| `antenna.floor_db` | Lowest level shown with `scale = db` | -60 to -10 dB | -30 dB |
| `antenna.frequency` | Sets λ, the sizes in metres and the match of a `j-pole`, not the pattern | 1 MHz to 100 GHz | 300 MHz |
| `antenna.hertzian_length_wl` | Length of a `hertzian` dipole; changes only its radiation resistance | 0.005 to 0.1 wavelengths | 0.02 wavelengths |
| `antenna.length_wl` | Length of a `dipole` | 0.05 to 3 wavelengths | 0.5 wavelengths |
| `antenna.phase_deg` | Phase step α from one element to the next | -180 to 180 degrees | 0 degrees |
| `antenna.pitch_deg` | Camera of the 3-D view, height | -85.9 to 85.9 degrees | 24.06 degrees |
| `antenna.readout_panel` | Readout panel open | `auto` or on, off | `auto` |
| `antenna.scale` | Scale of the patterns | `field`, `power`, `db` | `field` |
| `antenna.spacing_wl` | Spacing of neighbours | 0.05 to 2 wavelengths | 0.5 wavelengths |
| `antenna.started_from` | Example whose text the panel shows; loads nothing | `none` or a title that `examples antenna` lists | `Half-wave dipole` |
| `antenna.steer_deg` | Beam angle from the array axis; sets `phase_deg`, and follows it | 0 to 180 degrees | 90 degrees |
| `antenna.taper` | Amplitudes of the elements | `uniform`, `binomial` | `uniform` |
| `antenna.view` | Polar cuts, surface, animated wave map, or how the `j-pole` is matched | `cuts`, `3-d`, `wave`, `match` | `cuts` |
| `antenna.wave_plane` | Plane of the wave map | `x-y`, `x-z` | `x-y` |
| `antenna.yaw_deg` | Camera of the 3-D view, turned about z | -360 to 360 degrees | 35.52 degrees |

### `antenna.clock`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `antenna.clock.playing` | Animation runs | on, off | on |
| `antenna.clock.speed` | Periods per second on the screen | 0.02 to 3 | 0.5 |
| `antenna.clock.t` | Time, in periods | 0 to 1e9 | 0 |

### `antenna.j_pole`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `antenna.j_pole.feeder_z0` | Impedance of the feeder at the tap | 10 to 1000 ohm | 50 ohm |
| `antenna.j_pole.radiator_wl` | Wire above the section; resonant a little under λ/2 | 0.4 to 0.6 wavelengths | 0.4722 wavelengths |
| `antenna.j_pole.section_wl` | Section, from the short to its open top | 0.05 to 0.4 wavelengths | 0.2529 wavelengths |
| `antenna.j_pole.spacing` | Distance of the section's two wires, from centre to centre | 1 mm to 500 mm | 24 mm |
| `antenna.j_pole.tap_wl` | Height of the feed point over the short, at most `section_wl` | 0.001 to 0.4 wavelengths | 0.0191 wavelengths |
| `antenna.j_pole.velocity_factor` | Wave speed on the section / speed of light | 0.5 to 1 | 1 |
| `antenna.j_pole.wire_diameter` | Diameter of its wires. `spacing` stays at least 1.1 times as large | 100 µm to 100 mm | 6 mm |

### `antenna.show`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `antenna.show.marks` | Beam, half-power points and nulls | on, off | on |
| `antenna.show.pattern_plot` | Array factor against ψ, or the pattern of one element | on, off | on |
| `antenna.show.side_cuts` | Small cuts beside the 3-D and wave views | on, off | on |
| `antenna.show.sketch` | Sketch of the dipole or array | on, off | on |
| `antenna.show.times_r` | Wave map times r, so that far waves stay visible | on, off | on |

## Field 3-D: `field`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.azimuth_deg` | Turn of the emitter about z, after roll and tilt | -180 to 180 degrees | 0 degrees |
| `field.box_half_wl` | Half the side of the box | 1 to 12 wavelengths | 4 wavelengths |
| `field.controls_panel` | Left panel open | `auto` or on, off | `auto` |
| `field.linked` | Take element, array and frequency from the Antennas tab | on, off | on |
| `field.position` | Centre of the emitter [x, y, z], inside the box | a list of 3, each -12 to 12 wavelengths | [0, 0, 0] |
| `field.readout_panel` | Readout panel open | `auto` or on, off | `auto` |
| `field.roll_deg` | Turn of the emitter about its own z′, done first | -180 to 180 degrees | 0 degrees |
| `field.started_from` | Example whose text the panel shows; loads nothing | `none` or a title that `examples field` lists | `Antennas-tab emitter, centred` |
| `field.tilt_deg` | Tilt of the emitter's z′ toward +x | 0 to 180 degrees | 0 degrees |
| `field.axis` | Array along x′, or end to end along z′. Only with linked = false | `side-by-side`, `collinear` | `side-by-side` |
| `field.element` | What each element is. Only with linked = false | `isotropic`, `hertzian`, `dipole`, `j-pole` | `dipole` |
| `field.elements` | Number of elements. Only with linked = false | whole number, 1 to 32 | 1 |
| `field.frequency` | Frequency. Only with linked = false | 1 MHz to 100 GHz | 300 MHz |
| `field.length_wl` | Length of a dipole. Only with linked = false | 0.05 to 3 wavelengths | 0.5 wavelengths |
| `field.phase_deg` | Phase step from one element to the next. Only with linked = false | -180 to 180 degrees | 0 degrees |
| `field.section_gap_wl` | Distance of the section's two wires, drawn only. Only with linked = false and element = j-pole | 1e-6 to 0.5 wavelengths | 0.015 wavelengths |
| `field.section_wl` | Section under a J-pole, drawn only. Only with linked = false and element = j-pole | 0.05 to 0.4 wavelengths | 0.25 wavelengths |
| `field.spacing_wl` | Spacing of neighbours. Only with linked = false | 0.05 to 2 wavelengths | 0.5 wavelengths |
| `field.taper` | Amplitudes of the elements. Only with linked = false | `uniform`, `binomial` | `uniform` |

### `field.camera`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.camera.distance_wl` | Distance of the camera from the point it looks at | 0.3 to 200 wavelengths | 18.4 wavelengths |
| `field.camera.pitch_deg` | Camera, height | -88.8 to 88.8 degrees | 27.5 degrees |
| `field.camera.projection` | With or without perspective | `perspective`, `orthographic` | `perspective` |
| `field.camera.target_wl` | Point the camera looks at | a list of 3, each -100 to 100 wavelengths | [0, 0, 0] |
| `field.camera.yaw_deg` | Camera, turned about z | -360 to 360 degrees | -35.52 degrees |

### `field.clock`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.clock.playing` | Animation runs | on, off | on |
| `field.clock.speed` | Periods per second on the screen | 0.02 to 3 | 0.4 |
| `field.clock.t` | Time, in periods | 0 to 1e9 | 0 |

### `field.flow`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.flow.colour` | Colour by \|S\|·r², or plain | `power`, `plain` | `power` |
| `field.flow.on` | Layer: packets along the mean power flow | on, off | off |
| `field.flow.packets` | How many packets | `600`, `1500`, `3000` | 1500 |
| `field.flow.streamlines` | Lines of mean power flow | on, off | off |
| `field.flow.trails` | Trails behind the packets | on, off | on |

### `field.glyphs`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.glyphs.colour` | Colour by size or by phase | `magnitude`, `phase` | `magnitude` |
| `field.glyphs.density` | How many arrows | `sparse`, `mid`, `dense` | `mid` |
| `field.glyphs.field` | E, ηH or both | `e`, `h`, `both` | `e` |
| `field.glyphs.length` | Length by size, with the spreading taken out, or logarithmic | `true`, `times-r`, `log` | `times-r` |
| `field.glyphs.offset_wl` | Distance of the plane from the emitter | -24 to 24 wavelengths | 0 wavelengths |
| `field.glyphs.on` | Layer: arrows and ellipses | on, off | off |
| `field.glyphs.outline` | Outlines of the arrows | on, off | on |
| `field.glyphs.show` | Field at this instant, path of its tip, or mean power flow | `arrows`, `ellipses`, `power-flow` | `arrows` |
| `field.glyphs.where` | On a plane, or everywhere | `y-z`, `x-z`, `x-y`, `3-d` | `x-z` |

### `field.lines`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.lines.loops` | Lines between two moments without field | whole number, 2 to 16 | 6 |
| `field.lines.on` | Layer: lines of E, for one wire or several in one line | on, off | off |
| `field.lines.planes` | Planes through the wire that have lines | whole number, 1 to 12 | 1 |

### `field.probe`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.probe.inset` | Plot along the ray through the point | on, off | on |
| `field.probe.offset_wl` | Place of the point from the emitter; `beam` is 1.5 λ out on the main beam | `beam` or a list of 3, each -24 to 24 wavelengths | `beam` |
| `field.probe.on` | Layer: E, H and power at one point | on, off | off |

### `field.shells`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.shells.brightness` | Bright by \|E\| or by \|E\|² | `field`, `power` | `field` |
| `field.shells.every` | Crests only, or troughs too | `wavelength`, `half-wavelength` | `wavelength` |
| `field.shells.floor_db` | Lowest level of the painted pattern | -50 to -10 dB | -30 dB |
| `field.shells.on` | Layer: wavefronts and pattern | on, off | off |
| `field.shells.opacity` | Opacity of the shells | 0.1 to 1 | 0.35 |
| `field.shells.pattern` | Pattern painted on a sphere or the walls | `off`, `sphere`, `walls` | `off` |
| `field.shells.wavefronts` | Surfaces of constant phase, moving out | on, off | on |

### `field.show`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.show.arrows` | Arrows for z′, the array axis and the main beam | on, off | on |
| `field.show.box` | Edges and ticks of the box | on, off | on |
| `field.show.emitter` | Wires of the emitter | on, off | on |
| `field.show.floor` | Floor grid | on, off | on |
| `field.show.gizmo` | Small x, y, z axes in the corner | on, off | on |

### `field.slice`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.slice.detail` | Resolution of the slice | `low`, `mid`, `high` | `mid` |
| `field.slice.offset_wl` | Distance of the plane from the emitter | -24 to 24 wavelengths | 0 wavelengths |
| `field.slice.on` | Layer: field on a plane | on, off | on |
| `field.slice.opacity` | Opacity of the slice | 0.2 to 1 | 0.9 |
| `field.slice.plane` | Plane of the slice | `y-z`, `x-z`, `x-y` | `x-z` |
| `field.slice.quantity` | What is drawn: a component, \|E\|, power, energy density; `scalar` for isotropic elements | `ex`, `ey`, `ez`, `hx`, `hy`, `hz`, `amplitude`, `power`, `energy`, `scalar` | `ez` |
| `field.slice.times_r` | Times r (r² for power and energy), so that far waves stay visible | on, off | off |
| `field.slice.weak_fades` | Weak field becomes see-through | on, off | on |

### `field.swing`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `field.swing.degrees` | How far the beam swings to either side | 5 to 75 degrees | 45 degrees |
| `field.swing.detail` | Pixels: 200, 320 or 480 per side | `low`, `mid`, `high` | `mid` |
| `field.swing.on` | Layer: Ez × r of a row whose beam swings; `field.phase_deg` does not count for it | on, off | off |
| `field.swing.periods` | Time to swing there and back, in periods of the wave | 20 to 1000 periods | 100 periods |

## Ultrasound: `ultrasound`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.controls_panel` | Left panel open | `auto` or on, off | `auto` |
| `ultrasound.readout_panel` | Readout panel open | `auto` or on, off | `auto` |
| `ultrasound.started_from` | Example whose text the panel shows; loads nothing | `none` or a title that `examples ultrasound` lists | `8×8 air array, focused` |
| `ultrasound.view` | Open view | `beam`, `3-d`, `time-domain`, `imaging` | `beam` |

### `ultrasound.array`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.array.columns` | Elements along x. Only with layout = grid | whole number, 1 to 20 | 8 |
| `ultrasound.array.dead_elements` | Elements switched off, counted from 0 | a list of at most 400, each whole number, 0 to 399 | none |
| `ultrasound.array.diameter` | Radiating face of one element | 10 nm to 3 m | 9 mm |
| `ultrasound.array.frequency` | Frequency | 20 kHz to 1 GHz | 40 kHz |
| `ultrasound.array.layout` | Arrangement of the elements | `line`, `grid`, `hex`, `spiral` | `grid` |
| `ultrasound.array.output` | Pressure amplitude of one element at 1 m on its axis, without absorption | 1 µPa to 10 MPa | 2.7 Pa |
| `ultrasound.array.pitch` | Distance between centres of neighbours | 100 nm to 2 m | 10 mm |
| `ultrasound.array.rows` | Elements along y. Only with layout = grid | whole number, 1 to 20 | 8 |
| `ultrasound.array.elements` | Number of elements. Only with layout = line or spiral | whole number, 1 to 128 in a line, to 256 in a spiral | 64 |
| `ultrasound.array.rings` | Rings round the middle element. Only with layout = hex | whole number, 0 to 10 | 4 |

### `ultrasound.beam`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.beam.array_from_behind` | Array mirrored, as when wiring it | on, off | off |
| `ultrasound.beam.beam_lines` | Lines along the beam and grating lobes | on, off | on |
| `ultrasound.beam.close_up` | Map near the focus only | on, off | off |
| `ultrasound.beam.contrast` | Raise it to see weak waves | 1 to 20 | 2 |
| `ultrasound.beam.full_colour` | Pressure at full colour | `auto` or 1 µPa to 1 TPa | `auto` |
| `ultrasound.beam.low_picture` | Picture below | `pattern`, `along-the-beam` | `pattern` |
| `ultrasound.beam.map_height` | How far the map reaches | `auto` or 1 µm to 100 m | `auto` |
| `ultrasound.beam.near_field_end` | End of the near field | on, off | on |
| `ultrasound.beam.outline` | −6 dB outline | on, off | on |
| `ultrasound.beam.pattern_far_away` | Pattern far away instead of at the target's range | on, off | off |
| `ultrasound.beam.picture` | All pictures, or one alone | `all` or `map`, `plane`, `array`, `pattern`, `along` | `all` |
| `ultrasound.beam.range_db` | Range of the level colours | 15 to 60 dB | 40 dB |
| `ultrasound.beam.scale_re_peak` | Colour bar relative to the peak, without units | on, off | off |
| `ultrasound.beam.show` | Pressure now, level below the peak, or level in real units | `wave`, `db`, `absolute-db` | `wave` |
| `ultrasound.beam.side_picture` | Picture on the right | `target-plane`, `array` | `target-plane` |

### `ultrasound.clock`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.clock.playing` | Animation runs | on, off | on |
| `ultrasound.clock.speed` | Speed of the animation | 0.02 to 3 | 1 |
| `ultrasound.clock.t` | Time of the animation, in seconds at speed 1 | 0 to 1e9 | 0 |

### `ultrasound.drive`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.drive.law` | Phases: flat, steered, focused, traps, two foci | `flat`, `steer`, `focus`, `twin`, `vortex`, `bottle`, `two-foci` | `focus` |
| `ultrasound.drive.phase_steps` | Phases per cycle that the driver can make; 0 is exact | whole number, 0 to 64 | 0 |
| `ultrasound.drive.target` | Focus [x, y, z]; the laws `flat` and `steer` have none | [x, y, z] in metres, with x and y up to ±1000 and z above 0, up to 1000 | [0, 0, 0.1] |
| `ultrasound.drive.azimuth_deg` | Direction in which the beam leans, round the axis from +x. Only with law = steer | -180 to 180 degrees | 0 degrees |
| `ultrasound.drive.off_axis_deg` | Beam angle from the axis. Only with law = steer | -90 to 90 degrees | 20 degrees |
| `ultrasound.drive.target_2` | Second focus [x, y, z]. Only with law = two-foci | [x, y, z] in metres, with x and y up to ±1000 and z above 0, up to 1000 | [0.0162, 0, 0.1] |
| `ultrasound.drive.turns` | Turns of phase round the axis. Only with law = vortex | whole number, -4 to 4 | 1 |

### `ultrasound.imaging`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.imaging.bandwidth` | −6 dB bandwidth of the transducer / frequency | 0.01 to 1 | 0.05 |
| `ultrasound.imaging.burst_cycles` | Length of the burst in cycles | 1 to 64 | 8 |
| `ultrasound.imaging.chosen_point` | Chosen reflector, counted from 0 | whole number, 0 to 1999 | 0 |
| `ultrasound.imaging.colours` | Colour map | `heat`, `grey` | `heat` |
| `ultrasound.imaging.depth_gain` | Take out spreading and absorption, noise too | on, off | on |
| `ultrasound.imaging.ghosts` | Mark where grating lobes put copies | on, off | on |
| `ultrasound.imaging.half_angle_deg` | Half the angle of the image. No effect while `scan.path = sector`, which sets it | 5.8 to 74.4 degrees | 45.26 degrees |
| `ultrasound.imaging.image_seconds` | Time per image on the screen | 0.5 to 20 s | 2.5 s |
| `ultrasound.imaging.lines` | Lines of a `sector` | whole number, 9 to 241 | 101 |
| `ultrasound.imaging.map_only` | Map alone | on, off | off |
| `ultrasound.imaging.method` | How the image is made | `sector`, `plane-waves`, `total-focus`, `one-shot`, `x-y-slice` | `sector` |
| `ultrasound.imaging.pair` | The `pair` side by side or one behind the other | `across`, `along` | `across` |
| `ultrasound.imaging.pair_gap` | Gap of the `pair`, in units of λ·range/aperture | 0.2 to 5 | 1.5 |
| `ultrasound.imaging.plane_waves` | Shots with `plane-waves` | whole number, 1 to 31 | 11 |
| `ultrasound.imaging.plate_tilt_deg` | Tilt of the `plate` | -40.1 to 40.1 degrees | 0 degrees |
| `ultrasound.imaging.range` | Depth of the image | follows the wavelength | 1.032 m |
| `ultrasound.imaging.range_db` | Range of the image colours | 10 to 80 dB | 40 dB |
| `ultrasound.imaging.receive_window` | Weights of the receivers | `none`, `hann` | `none` |
| `ultrasound.imaging.scene` | Reflectors | `point`, `pair`, `phantom`, `plate`, `pipe`, `rods`, `custom` | `phantom` |
| `ultrasound.imaging.scene_range` | Range the scene was laid out for | follows the wavelength | 1.032 m |
| `ultrasound.imaging.send_focus` | Focus when sending, `sector` | `plane` or a length; follows the wavelength | 515.8 mm |
| `ultrasound.imaging.slice_depth` | Depth of an `x-y-slice` | follows the wavelength | 515.8 mm |
| `ultrasound.imaging.slice_points` | Points per side of an `x-y-slice` | whole number, 11 to 81 | 41 |
| `ultrasound.imaging.snr_db` | Strongest echo over the noise at one receiver | `no-noise` or -20 to 81 dB | 40 dB |
| `ultrasound.imaging.true_delays` | True delays; off: phases only | on, off | on |
| `ultrasound.imaging.truth` | Mark the real places | on, off | on |
| `ultrasound.imaging.points` | Own reflectors, each [x, depth, echo in dB, group]. Only with scene = custom | a list; x and depth up to 100 m | none |

### `ultrasound.medium`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.medium.humidity` | Relative humidity, 0.5 is 50 %. Only with name = air | 0 to 1 | 0.5 |
| `ultrasound.medium.name` | Medium | `air`, `water`, `soft-tissue`, `steel`, `aluminium` | `air` |
| `ultrasound.medium.temperature_c` | Temperature. Only with name = air or water | air -20 to 50, water 0 to 60 °C | 20 °C |

### `ultrasound.scan`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.scan.pass_seconds` | Time of one pass on the screen | 1 to 30 s | 6 s |
| `ultrasound.scan.path` | Path the target moves on | `off`, `sector`, `circle`, `raster` | `off` |
| `ultrasound.scan.half_angle_deg` | Half the angle of the sector. Only with path = sector | 1.2 to 80 degrees | 34.38 degrees |
| `ultrasound.scan.height` | Height of the raster. Only with path = raster | 0 m to 1 km | 86.4 mm |
| `ultrasound.scan.lines` | Lines of the raster. Only with path = raster | whole number, 1 to 40 | 6 |
| `ultrasound.scan.radius` | Radius of the circle. Only with path = circle | 0 m to 1 km | 32.4 mm |
| `ultrasound.scan.width` | Width of the raster. Only with path = raster | 0 m to 1 km | 86.4 mm |

### `ultrasound.space`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.space.aim` | Line to the target | on, off | on |
| `ultrasound.space.array` | The array | on, off | on |
| `ultrasound.space.bead` | Bead in a trap; no force is computed | on, off | on |
| `ultrasound.space.box` | The box | on, off | on |
| `ultrasound.space.phase_key` | Key to the phase colours | on, off | on |
| `ultrasound.space.range_db` | Range of the level colours | 15 to 70 dB | 40 dB |
| `ultrasound.space.scale_re_peak` | Colour bar relative to the peak, without units | on, off | off |
| `ultrasound.space.scan_path` | Path of the scan | on, off | on |
| `ultrasound.space.show` | Slices as wave or as level | `wave`, `db` | `wave` |
| `ultrasound.space.slice_opacity` | Opacity of the slices | 0 to 1 | 0.85 |
| `ultrasound.space.slice_xy` | Slice x–y, through the target | on, off | on |
| `ultrasound.space.slice_xz` | Slice x–z | on, off | on |
| `ultrasound.space.slice_yz` | Slice y–z | on, off | on |
| `ultrasound.space.surface_12db` | Surface 12 dB below the peak | on, off | on |
| `ultrasound.space.surface_3db` | Surface 3 dB below the peak | on, off | off |
| `ultrasound.space.surface_6db` | Surface 6 dB below the peak | on, off | on |
| `ultrasound.space.surface_by_phase` | Surfaces coloured by phase | on, off | off |
| `ultrasound.space.surface_level_db` | One more surface, at this level re peak | `none` or -30 to -0.5 dB | `none` |
| `ultrasound.space.surface_opacity` | Opacity of the surfaces | 0 to 1 | 0.8 |
| `ultrasound.space.wavefront_periods` | Distance of the crests in time | 1 to 20 periods | 6 periods |
| `ultrasound.space.wavefronts` | One crest per element | on, off | off |

### `ultrasound.space.camera`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.space.camera.distance` | Distance of the camera; `auto` shows the whole box | `auto` or a length; the box sets the limits | `auto` |
| `ultrasound.space.camera.pitch_deg` | Camera, height | -88.8 to 88.8 degrees | 20.63 degrees |
| `ultrasound.space.camera.projection` | With or without perspective | `perspective`, `orthographic` | `perspective` |
| `ultrasound.space.camera.target` | Point the camera looks at; `auto` is the middle | `auto` or a list of 3, each -10 km to 10 km | `auto` |
| `ultrasound.space.camera.yaw_deg` | Camera, turned about z | -360 to 360 degrees | -41.25 degrees |

### `ultrasound.time`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `ultrasound.time.board_reflects` | Hard plane between the elements | on, off | on |
| `ultrasound.time.brightness` | Brightness of the map | 0.3 to 30 | 1 |
| `ultrasound.time.brush_wl` | Size of the brush | 0.2 to 4 wavelengths | 0.8 wavelengths |
| `ultrasound.time.chirp_span` | Sweep of a `chirp` / frequency | 0 to 0.6 | 0.3 |
| `ultrasound.time.cycles` | Length of the burst in cycles | 1.5 to 20 | 4 |
| `ultrasound.time.grid` | Grid of the solver | `fast`, `normal`, `fine` | `normal` |
| `ultrasound.time.hold_crossings` | Fading of the glow, in crossings of the map | 0.3 to 30 crossings | 2.5 crossings |
| `ultrasound.time.map_only` | Map alone | on, off | off |
| `ultrasound.time.mouse` | What the mouse does | `read`, `draw`, `erase` | `read` |
| `ultrasound.time.obstacle` | Obstacle | `none` or `wall`, `cylinder`, `corner`, `slit`, `two targets`, `two rods`, `layer` | `cylinder` |
| `ultrasound.time.obstacle_at` | Place of the obstacle [x, z]; `target` is the target of the drive | `target` or a list of 2, each -1 km to 1 km | `target` |
| `ultrasound.time.obstacle_material` | What the obstacle is made of; the choice depends on the medium | `rigid`, `absorber`, `co2`, `helium` | `rigid` |
| `ultrasound.time.obstacle_turn_deg` | Turn of the obstacle | -45.8 to 45.8 degrees | 0 degrees |
| `ultrasound.time.paint` | Dabs painted by hand, each [x, z, radius, material]; the material `none` erases | a list of at most 5000, each [x, z, radius up to 2 m, material], with a material of none, rigid, absorber, co2, helium | none |
| `ultrasound.time.q` | Resonance of a `transducer` | 1 to 40 | 12 |
| `ultrasound.time.receiver` | All columns summed, or one, counted from 0 | `all` or whole number, 0 to the number of columns less one | `all` |
| `ultrasound.time.shot_spacing_trips` | Time between shots | `auto` or 0.1 to 2 two-way trips | `auto` |
| `ultrasound.time.show` | Wave, wave over its fading peak, or the largest pressure so far | `wave-glow`, `wave`, `peak`, `peak-db` | `wave-glow` |
| `ultrasound.time.signal` | What the elements send | `burst`, `transducer`, `chirp`, `continuous` | `burst` |
| `ultrasound.time.true_delays` | Elements start late as needed; off: phases only | on, off | on |

## Acoustics: `acoustics`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.controls_panel` | Left panel open | `auto` or on, off | `auto` |
| `acoustics.detail` | Fineness of the mesh: edges up to 1/4, 1/6 or 1/8 of a wavelength, or as many unknowns as `unknowns` allows | `coarse`, `medium`, `fine`, `limit` | `medium` |
| `acoustics.frequency` | Frequency | 100 Hz to 250 kHz | 40 kHz |
| `acoustics.microphone` | Chosen microphone, by its name | a name | `m8` |
| `acoustics.readout_panel` | Readout panel open | `auto` or on, off | `auto` |
| `acoustics.solve_on` | Where the matrix is solved; `auto` takes the card if it is there and worth it | `auto`, `processor`, `card` | `auto` |
| `acoustics.sound` | Who sends in the Scene view: the chosen microphone, or all of them steered | `microphone`, `array` | `microphone` |
| `acoustics.speed_of_sound` | Speed of sound; `auto`: from the temperature | `auto` or 100 to 7000 m/s | `auto` |
| `acoustics.started_from` | Example whose text the panel shows; loads nothing | `none` or a title that `examples acoustics` lists | `bat16` |
| `acoustics.temperature` | Temperature of the air, which sets the speed of sound | -40 to 85 °C | 20 °C |
| `acoustics.unknowns` | Most unknowns with detail = limit | whole number, 500 to 40000 | 10000 |
| `acoustics.view` | Open view | `scene`, `pattern`, `array`, `study` | `scene` |

### `acoustics.array`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.array.calibrated` | Show delay and sum with the solved patterns taken into account | on, off | on |
| `acoustics.array.echo_deg` | Direction of the echo along the line of microphones, from straight ahead; the steered array points there too | -90 to 90 degrees | 20 degrees |
| `acoustics.array.echoes` | Echoes that the false copies are counted over, here and in a study: tilted up to 30° either way, or 75° to 90° over the edge beside the microphones | `in-front`, `along-the-board` | `in-front` |
| `acoustics.array.ideal` | Show the plain beam with nothing around the microphones | on, off | on |
| `acoustics.array.noise_db` | Noise that the sharp way reckons with, below the echo at one microphone | 3 to 60 dB | 20 dB |
| `acoustics.array.plain` | Show delay and sum | on, off | on |
| `acoustics.array.range_db` | Range of the plots | 10 to 80 dB | 40 dB |
| `acoustics.array.sharp` | Show Capon's method with the solved patterns | on, off | on |
| `acoustics.array.tilt_deg` | Direction of the echo about that line | -90 to 90 degrees | 0 degrees |
| `acoustics.array.weights` | Weights over the array | `even`, `hann`, `hamming`, `chebyshev` | `chebyshev` |

### `acoustics.b1`: a block

The name is the part's own; every one of its kind has these.

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.b1.x` | Place of its middle, from the middle of the board | -500 mm to 500 mm | 0 m |
| `acoustics.b1.y` | Place of its middle | -500 mm to 500 mm | 0 m |
| `acoustics.b1.depth` | Size along y. Only with kind = board or block | 500 µm to 500 mm | 8 mm |
| `acoustics.b1.height` | Height. Only with kind = block or can | 200 µm to 100 mm | 5 mm |
| `acoustics.b1.kind` | What it is. A `body` has a `file` (.stl or .step) and a `scale` besides | `board`, `block`, `can`, `body`, `microphone` | `block` |
| `acoustics.b1.lift` | Gap between the board and the part. Only with kind = block, can or body | 0 m to 50 mm | 0 m |
| `acoustics.b1.on` | Off: not there when the sound is solved. Only with kind = block, can or body | on, off | on |
| `acoustics.b1.side` | Face of the board it is on | `top`, `bottom` | `top` |
| `acoustics.b1.turn_deg` | Turn about the upright axis. Only with kind = block or body | -180 to 180 degrees | 0 degrees |
| `acoustics.b1.width` | Size along x. Only with kind = board or block | 500 µm to 500 mm | 12 mm |

### `acoustics.board`: the board

The name is the part's own; every one of its kind has these.

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.board.corner` | Radius of the corners. Only with kind = board | 0 m to 50 mm | 2 mm |
| `acoustics.board.depth` | Size along y. Only with kind = board or block | 500 µm to 500 mm | 85 mm |
| `acoustics.board.kind` | What it is. A `body` has a `file` (.stl or .step) and a `scale` besides | `board`, `block`, `can`, `body`, `microphone` | `board` |
| `acoustics.board.outline` | Corners of a board that is no rectangle, in units of width and depth. Only with kind = board | a list of at most 4000, each a list of 2, each -0.5 to 0.5 | none |
| `acoustics.board.thickness` | Thickness of the board. Only with kind = board | 200 µm to 20 mm | 1.6 mm |
| `acoustics.board.width` | Size along x. Only with kind = board or block | 500 µm to 500 mm | 130 mm |
| `acoustics.board.x` | Place of its middle, from the middle of the board | -500 mm to 500 mm | 0 m |
| `acoustics.board.y` | Place of its middle | -500 mm to 500 mm | 0 m |

### `acoustics.c1`: a can

The name is the part's own; every one of its kind has these.

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.c1.diameter` | Diameter. Only with kind = can | 500 µm to 100 mm | 12.5 mm |
| `acoustics.c1.height` | Height. Only with kind = block or can | 200 µm to 100 mm | 20 mm |
| `acoustics.c1.kind` | What it is. A `body` has a `file` (.stl or .step) and a `scale` besides | `board`, `block`, `can`, `body`, `microphone` | `can` |
| `acoustics.c1.lift` | Gap between the board and the part. Only with kind = block, can or body | 0 m to 50 mm | 0 m |
| `acoustics.c1.on` | Off: not there when the sound is solved. Only with kind = block, can or body | on, off | on |
| `acoustics.c1.side` | Face of the board it is on | `top`, `bottom` | `top` |
| `acoustics.c1.x` | Place of its middle, from the middle of the board | -500 mm to 500 mm | -30 mm |
| `acoustics.c1.y` | Place of its middle | -500 mm to 500 mm | -12 mm |

### `acoustics.camera`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.camera.distance` | Distance of the camera | 5 mm to 5 m | 240.7 mm |
| `acoustics.camera.pitch_deg` | Camera, height angle | -88.8 to 88.8 degrees | 27.5 degrees |
| `acoustics.camera.projection` | With or without perspective | `perspective`, `orthographic` | `perspective` |
| `acoustics.camera.target` | Point the camera turns about | a list of 3, each -10 to 10 m | [0, 0, 0.01083] |
| `acoustics.camera.yaw_deg` | Camera, turn | -360 to 360 degrees | -135.8 degrees |

### `acoustics.clock`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.clock.playing` | Animation runs | on, off | on |
| `acoustics.clock.speed` | Periods per second on the screen | 0.02 to 3 | 0.5 |
| `acoustics.clock.t` | Time, in periods | 0 to 1e9 | 0 |

### `acoustics.m1`: a microphone

The name is the part's own; every one of its kind has these.

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.m1.kind` | What it is. A `body` has a `file` (.stl or .step) and a `scale` besides | `board`, `block`, `can`, `body`, `microphone` | `microphone` |
| `acoustics.m1.radius` | Radius of the opening. Only with kind = microphone | 50 µm to 50 mm | 500 µm |
| `acoustics.m1.side` | Face of the board it is on | `top`, `bottom` | `top` |
| `acoustics.m1.x` | Place of its middle, from the middle of the board | -500 mm to 500 mm | -32.17 mm |
| `acoustics.m1.y` | Place of its middle | -500 mm to 500 mm | 30 mm |

### `acoustics.pattern`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.pattern.look` | Balloon, or a map over direction | `balloon`, `map` | `balloon` |
| `acoustics.pattern.plate` | Show the same microphone on an endless plate | on, off | on |
| `acoustics.pattern.range_db` | Range below the loudest direction | 10 to 80 dB | 30 dB |

### `acoustics.show`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.show.colours` | Colours for the level in dB, or for the wave itself | `level`, `wave` | `level` |
| `acoustics.show.mesh` | Triangles that were solved | on, off | off |
| `acoustics.show.names` | Names beside the parts | on, off | on |
| `acoustics.show.range_db` | Range of the level colours | 10 to 80 dB | 40 dB |
| `acoustics.show.surface` | Sound as colours on the surface | on, off | on |

### `acoustics.slice`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.slice.at` | Place of the plane along the axis across it | -500 mm to 500 mm | 30 mm |
| `acoustics.slice.on` | Slice through the air | on, off | on |
| `acoustics.slice.plane` | Plane of the slice | `y-z`, `x-z`, `x-y` | `x-z` |
| `acoustics.slice.reach` | How far the slice goes past the board | 0 m to 200 mm | 40 mm |
| `acoustics.slice.tiles` | Borders of the tiles the slice is worked out in | on, off | off |

### `acoustics.study`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.study.calibrated_on` | Patterns the beam knows: those of the drawing, or each board's own | `drawing`, `each-board` | `drawing` |
| `acoustics.study.figure` | Number on show | `typical`, `worst`, `typical-added`, `worst-added`, `pointing`, `gain`, `width` | `worst` |
| `acoustics.study.kind` | Steps through sizes, or random changes | `sweep`, `random` | `sweep` |
| `acoustics.study.method` | Beam that is judged | `plain`, `calibrated`, `sharp` | `plain` |
| `acoustics.study.runs` | Number of random runs | whole number, 1 to 20000 | 100 |
| `acoustics.study.seed` | Start of the random numbers; the same gives the same runs | whole number, 0 to 1e6 | 1 |
| `acoustics.study.sizes` | All sizes at once, see below | a list of at most 12 | — |

### `acoustics.study.sizes.N`

`N` counts from 0. `sweep` and `monte` fill the list. The units follow from the name: metres, degrees,
Hz, °C or dB.

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.study.sizes.N.count` | Steps of a sweep | whole number, 2 to 200 | 9 |
| `acoustics.study.sizes.N.from` | First value of a sweep | -500 mm to 500 mm | -34 mm |
| `acoustics.study.sizes.N.name` | Size that changes, such as `c1.x`, `c*.height`, `frequency`, `temperature`, `m1.gain` | a name | `c1.x` |
| `acoustics.study.sizes.N.spread` | Standard deviation of a random change | 0 m to 500 mm | 500 µm |
| `acoustics.study.sizes.N.to` | Last value of a sweep | -500 mm to 500 mm | -26 mm |

### `acoustics.turntable`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `acoustics.turntable.distance` | Distance of the balloon's camera | 1 to 40 | 3.7 |
| `acoustics.turntable.pitch_deg` | Balloon's camera, height angle | -88.8 to 88.8 degrees | 24.06 degrees |
| `acoustics.turntable.target` | Point the balloon's camera turns about; the balloon has radius 1 | a list of 3, each -50 to 50 | [0, 0, 0.22] |
| `acoustics.turntable.yaw_deg` | Balloon's camera, turn | -360 to 360 degrees | -60.16 degrees |

## Look: `look`

| Setting | Meaning | Values | Default |
|---|---|---|---|
| `look.ambient` | Light from everywhere | 0 to 1 | 0.32 |
| `look.background` | Background of every scene. Two colours make a gradient | `theme`, `white`, `"#102030"` or `"#102030,#ffffff"`, with the quotes | `theme` |
| `look.edges` | Ink outlines | 0 to 3 | 0 |
| `look.floor` | Ground grid | on, off | off |
| `look.fog` | Fog | 0 to 1 | 0 |
| `look.glass` | -1 solid surfaces, 0 usual, 1 only their rims | -1 to 1 | 0 |
| `look.gloss` | High: highlights small and sharp | 4 to 120 | 28 |
| `look.haze` | Reddens a low, fixed sun | 0 to 3 | 0 |
| `look.no_captions` | Leave out captions in the scene | on, off | off |
| `look.notation` | How readouts write numbers | `automatic`, `decimal`, `exponential`, `scientific`, `engineering` | `automatic` |
| `look.rim` | Bright edges against the background | 0 to 1 | 0 |
| `look.rings` | Height rings, a wavelength apart | on, off | off |
| `look.shadow` | Shadow on the ground, with a fixed sun | 0 to 1 | 0 |
| `look.shine` | Strength of highlights | 0 to 3 | 1 |
| `look.style` | A named look; sets everything here but `theme`, `notation` and `no_captions` | `default`, `paper`, `studio`, `golden`, `noon`, `blueprint`, `phosphor`, `xray` | `default` |
| `look.sun` | Direct light | 0 to 2 | 1 |
| `look.sun_azimuth` | Direction of the fixed sun, degrees from +x toward +y; setting it fixes the sun | -360 to 360 | -120 |
| `look.sun_elevation` | Height of the fixed sun above the ground, degrees; setting it fixes the sun | 0 to 90 | 45 |
| `look.sun_follows_camera` | Light beside the viewer; off: a sun fixed in the scene | on, off | on |
| `look.theme` | Dark or light window | `dark`, `light`, `system` | `system` |
