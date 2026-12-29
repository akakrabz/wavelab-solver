#!/usr/bin/env python3
"""Write docs/settings.md from what the program itself says.

    scripts/settings-doc.py [PROGRAM] [--check]

Names and defaults come from `get`, allowed values from the program's own error
messages. Only the meanings are written here, in ABOUT. --check writes nothing:
it tries every number at its limits and one step beyond.
"""

import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABS = {
    "smith": "Smith chart",
    "media": "Waves in media",
    "line": "Transmission line",
    "antenna": "Antennas",
    "field": "Field 3-D",
    "ultrasound": "Ultrasound",
    "acoustics": "Acoustics",
    "look": "Look",
}
# Parts go by names that people give; these stand for all of their kind.
BEFORE = {"acoustics": ["part add block b1", "set acoustics.b1.x 0", "set acoustics.b1.y 0"]}
PARTS = {"board": "the board", "b1": "a block", "c1": "a can", "m1": "a microphone"}
PLAIN = ("array", "camera", "clock", "pattern", "show", "slice", "study", "turntable")
BAD = '[["?"]]'  # no setting takes this
NUMBER = r"-?[0-9.]+(?:e-?[0-9]+)?"

# Meanings. A name that starts with `*.` counts in every tab.
ABOUT = {
    "*.controls_panel": "Left panel open",
    "*.readout_panel": "Readout panel open",
    "*.started_from": "Example whose text the panel shows; loads nothing",
    "*.playing": "Animation runs",
    "smith.z0": "Reference impedance of the chart",
    "smith.frequency": "Turns wavelengths into metres",
    "smith.velocity_factor": "Wave speed on the line / speed of light",
    "smith.lengths_in_metres": "Show lengths in metres beside wavelengths",
    "smith.tool": "What the mouse does",
    "smith.selected": "Chosen point, by its number `N` in `smith.points.N`",
    "smith.compass_circles": "Circles of constant \\|Γ\\|, each given by its \\|Γ\\|",
    "smith.points": "All points at once, see below",
    "smith.points.N.name": "Name on the chart",
    "smith.points.N.gamma": "Place, as [real, imaginary] part of Γ",
    "smith.points.N.impedance": "Load in ohm, [R, X]. It keeps its ohms when `smith.z0` changes; `none` keeps the place",
    "smith.points.N.colour": "Colour",
    "smith.points.N.visible": "Drawn or hidden",
    "smith.points.N.note": "How the point was made",
    "smith.view.center": "Γ at the middle of the view, [real, imaginary]",
    "smith.view.zoom": "Enlargement, 1 fits the chart",
    "smith.show.impedance_grid": "Circles of constant r and x",
    "smith.show.admittance_grid": "Circles of constant g and b",
    "smith.show.grid_labels": "Numbers on the grid",
    "smith.show.rim": "Angle and wavelength scales round the edge",
    "smith.show.swr_circle": "SWR circle of the chosen point",
    "smith.show.radial": "Line from the centre through the chosen point to the rim",
    "smith.show.rx_curves": "Constant r and x through the chosen point",
    "smith.show.admittance_twin": "The point's admittance, opposite on the SWR circle",
    "smith.show.extrema": "Voltage maximum and minimum",
    "smith.show.snap": "Mouse snaps to points",
    "smith.show.cursor_readout": "Values under the mouse",
    "smith.input.point_as": "How the two numbers in the input boxes are meant",
    "smith.input.point": "The two numbers in the input boxes",
    "smith.input.move_wl": "Length in the move calculator",
    "smith.input.move_toward": "Direction in the move calculator",
    "smith.input.stub": "Kind of stub in the matching calculator",
    "smith.construction.kind": "Construction drawn on the chart",
    "smith.construction.from": "Start, as Γ",
    "smith.construction.to": "Other end of the ruler, as Γ",
    "smith.construction.distance_wl": "Length moved, positive toward the generator",
    "smith.construction.loss_db": "Loss of the line over that length, one way",
    "smith.construction.load": "Load to match, as Γ",
    "smith.construction.solution": "Which of the two solutions",
    "smith.construction.stub": "Stub in parallel or in series",
    "media.scene": "One medium, or a boundary between two",
    "media.signal": "Continuous wave or a short burst",
    "media.view": "Graph, or E and H drawn in 3-D (one medium only)",
    "media.frequency": "Frequency",
    "media.pulse_cycles": "Length of the burst",
    "media.fit_window": "Fit the z axis to the wave; `window_wl` has no effect meanwhile",
    "media.window_wl": "Length of the z axis",
    "media.medium.eps_r": "Relative permittivity of the medium; at a boundary, of the second one",
    "media.medium.mu_r": "Relative permeability of the medium; at a boundary, of the second one",
    "media.medium.conductivity": "Conductivity σ of the medium; at a boundary, of the second one",
    "media.medium.last_conductivity": "σ that comes back when the Lossless box is cleared",
    "media.medium_1.eps_r": "Relative permittivity of the first medium, where the wave comes from",
    "media.medium_1.mu_r": "Relative permeability of the first medium",
    "media.medium_1.conductivity": "Conductivity σ of the first medium",
    "media.medium_1.last_conductivity": "σ that comes back when the Lossless box is cleared",
    "media.show.e": "Electric field",
    "media.show.h": "Magnetic field, times \\|η\\|",
    "media.show.envelope": "Envelope of the wave, e^(−αz)",
    "media.show.reference": "The same wave with σ = 0, dashed",
    "media.show.markers": "Skin depth and wavelength",
    "media.show.parts": "Incident and reflected wave apart, at a boundary",
    "media.show.power": "Power plot",
    "media.clock.speed": "Periods per second on the screen",
    "media.clock.t": "Time, in periods",
    "line.mode": "Standing waves, or a step or pulse",
    "line.z0": "Characteristic impedance",
    "line.frequency": "Frequency, sinusoidal",
    "line.length_wl": "Length of the line, sinusoidal",
    "line.loss_db": "One-way loss of the whole line, sinusoidal",
    "line.velocity_factor": "Wave speed on the line / speed of light",
    "line.generator_voltage": "Open-circuit voltage of the generator, peak value",
    "line.generator_r": "Generator resistance, sinusoidal",
    "line.generator_x": "Generator reactance, sinusoidal",
    "line.load": "Kind of load, sinusoidal",
    "line.load_r": "Resistance of a `custom` load",
    "line.load_x": "Reactance of a `custom` load",
    "line.probe": "Place of the probe along the line; 0 is the generator",
    "line.pulse": "Pulse instead of a step, transient",
    "line.pulse_width_delays": "Pulse width in one-way delays",
    "line.shown_delays": "Time axis of the transient plots, in one-way delays",
    "line.transient_length": "Length of the line, transient",
    "line.transient_generator_r": "Generator resistance, transient",
    "line.transient_load_r": "Load resistance, transient",
    "line.transient_load_open": "Open end instead of the load resistance",
    "line.show.parts": "Forward and reflected wave apart",
    "line.show.envelope": "Standing-wave envelope",
    "line.show.current": "Current",
    "line.show.impedance": "R and X seen toward the load",
    "line.clock.speed": "Periods per second on the screen",
    "line.clock.t": "Time, in periods",
    "line.transient_clock.speed": "One-way delays per second on the screen",
    "line.transient_clock.t": "Time, in one-way delays",
    "antenna.element": "What each element is",
    "antenna.length_wl": "Length of a `dipole`",
    "antenna.hertzian_length_wl": "Length of a `hertzian` dipole; changes only its radiation resistance",
    "antenna.frequency": "Sets λ, the sizes in metres and the match of a `j-pole`, not the pattern",
    "antenna.j_pole.wire_diameter": "Diameter of its wires. `spacing` stays at least 1.1 times as large",
    "antenna.j_pole.spacing": "Distance of the section's two wires, from centre to centre",
    "antenna.j_pole.velocity_factor": "Wave speed on the section / speed of light",
    "antenna.j_pole.radiator_wl": "Wire above the section; resonant a little under λ/2",
    "antenna.j_pole.section_wl": "Section, from the short to its open top",
    "antenna.j_pole.tap_wl": "Height of the feed point over the short, at most `section_wl`",
    "antenna.j_pole.feeder_z0": "Impedance of the feeder at the tap",
    "antenna.elements": "Number of elements",
    "antenna.spacing_wl": "Spacing of neighbours",
    "antenna.phase_deg": "Phase step α from one element to the next",
    "antenna.steer_deg": "Beam angle from the array axis; sets `phase_deg`, and follows it",
    "antenna.axis": "Array along x, or end to end along z",
    "antenna.taper": "Amplitudes of the elements",
    "antenna.view": "Polar cuts, surface, animated wave map, or how the `j-pole` is matched",
    "antenna.scale": "Scale of the patterns",
    "antenna.floor_db": "Lowest level shown with `scale = db`",
    "antenna.cut_phi_deg": "Plane of the elevation cut, φ",
    "antenna.elevation_cursor_deg": "Cursor on the elevation cut",
    "antenna.azimuth_cursor_deg": "Cursor on the azimuth cut",
    "antenna.active_cursor": "Cursor that the readout follows",
    "antenna.wave_plane": "Plane of the wave map",
    "antenna.yaw_deg": "Camera of the 3-D view, turned about z",
    "antenna.pitch_deg": "Camera of the 3-D view, height",
    "antenna.show.pattern_plot": "Array factor against ψ, or the pattern of one element",
    "antenna.show.sketch": "Sketch of the dipole or array",
    "antenna.show.side_cuts": "Small cuts beside the 3-D and wave views",
    "antenna.show.marks": "Beam, half-power points and nulls",
    "antenna.show.times_r": "Wave map times r, so that far waves stay visible",
    "antenna.clock.speed": "Periods per second on the screen",
    "antenna.clock.t": "Time, in periods",
    "field.linked": "Take element, array and frequency from the Antennas tab",
    "field.element": "What each element is",
    "field.length_wl": "Length of a dipole",
    "field.section_wl": "Section under a J-pole, drawn only",
    "field.section_gap_wl": "Distance of the section's two wires, drawn only",
    "field.elements": "Number of elements",
    "field.spacing_wl": "Spacing of neighbours",
    "field.phase_deg": "Phase step from one element to the next",
    "field.axis": "Array along x′, or end to end along z′",
    "field.taper": "Amplitudes of the elements",
    "field.frequency": "Frequency",
    "field.position": "Centre of the emitter [x, y, z], inside the box",
    "field.tilt_deg": "Tilt of the emitter's z′ toward +x",
    "field.azimuth_deg": "Turn of the emitter about z, after roll and tilt",
    "field.roll_deg": "Turn of the emitter about its own z′, done first",
    "field.box_half_wl": "Half the side of the box",
    "field.camera.target_wl": "Point the camera looks at",
    "field.camera.distance_wl": "Distance of the camera from the point it looks at",
    "field.camera.yaw_deg": "Camera, turned about z",
    "field.camera.pitch_deg": "Camera, height",
    "field.camera.projection": "With or without perspective",
    "field.show.box": "Edges and ticks of the box",
    "field.show.floor": "Floor grid",
    "field.show.emitter": "Wires of the emitter",
    "field.show.arrows": "Arrows for z′, the array axis and the main beam",
    "field.show.gizmo": "Small x, y, z axes in the corner",
    "field.slice.on": "Layer: field on a plane",
    "field.slice.plane": "Plane of the slice",
    "field.slice.offset_wl": "Distance of the plane from the emitter",
    "field.slice.quantity": "What is drawn: a component, \\|E\\|, power, energy density; `scalar` for isotropic elements",
    "field.slice.detail": "Resolution of the slice",
    "field.slice.opacity": "Opacity of the slice",
    "field.slice.weak_fades": "Weak field becomes see-through",
    "field.slice.times_r": "Times r (r² for power and energy), so that far waves stay visible",
    "field.glyphs.on": "Layer: arrows and ellipses",
    "field.glyphs.show": "Field at this instant, path of its tip, or mean power flow",
    "field.glyphs.field": "E, ηH or both",
    "field.glyphs.where": "On a plane, or everywhere",
    "field.glyphs.offset_wl": "Distance of the plane from the emitter",
    "field.glyphs.density": "How many arrows",
    "field.glyphs.length": "Length by size, with the spreading taken out, or logarithmic",
    "field.glyphs.colour": "Colour by size or by phase",
    "field.glyphs.outline": "Outlines of the arrows",
    "field.lines.on": "Layer: lines of E, for one wire or several in one line",
    "field.lines.loops": "Lines between two moments without field",
    "field.lines.planes": "Planes through the wire that have lines",
    "field.swing.on": "Layer: Ez × r of a row whose beam swings; `field.phase_deg` does not count for it",
    "field.swing.degrees": "How far the beam swings to either side",
    "field.swing.periods": "Time to swing there and back, in periods of the wave",
    "field.swing.detail": "Pixels: 200, 320 or 480 per side",
    "field.flow.on": "Layer: packets along the mean power flow",
    "field.flow.packets": "How many packets",
    "field.flow.colour": "Colour by \\|S\\|·r², or plain",
    "field.flow.trails": "Trails behind the packets",
    "field.flow.streamlines": "Lines of mean power flow",
    "field.shells.on": "Layer: wavefronts and pattern",
    "field.shells.wavefronts": "Surfaces of constant phase, moving out",
    "field.shells.every": "Crests only, or troughs too",
    "field.shells.opacity": "Opacity of the shells",
    "field.shells.brightness": "Bright by \\|E\\| or by \\|E\\|²",
    "field.shells.pattern": "Pattern painted on a sphere or the walls",
    "field.shells.floor_db": "Lowest level of the painted pattern",
    "field.probe.on": "Layer: E, H and power at one point",
    "field.probe.offset_wl": "Place of the point from the emitter; `beam` is 1.5 λ out on the main beam",
    "field.probe.inset": "Plot along the ray through the point",
    "field.clock.speed": "Periods per second on the screen",
    "field.clock.t": "Time, in periods",
    "ultrasound.view": "Open view",
    "ultrasound.clock.speed": "Speed of the animation",
    "ultrasound.clock.t": "Time of the animation, in seconds at speed 1",
    "ultrasound.array.layout": "Arrangement of the elements",
    "ultrasound.array.columns": "Elements along x",
    "ultrasound.array.rows": "Elements along y",
    "ultrasound.array.elements": "Number of elements",
    "ultrasound.array.rings": "Rings round the middle element",
    "ultrasound.array.pitch": "Distance between centres of neighbours",
    "ultrasound.array.diameter": "Radiating face of one element",
    "ultrasound.array.frequency": "Frequency",
    "ultrasound.array.output": "Pressure amplitude of one element at 1 m on its axis, without absorption",
    "ultrasound.array.dead_elements": "Elements switched off, counted from 0",
    "ultrasound.medium.name": "Medium",
    "ultrasound.medium.temperature_c": "Temperature",
    "ultrasound.medium.humidity": "Relative humidity, 0.5 is 50 %",
    "ultrasound.drive.law": "Phases: flat, steered, focused, traps, two foci",
    "ultrasound.drive.off_axis_deg": "Beam angle from the axis",
    "ultrasound.drive.azimuth_deg": "Direction in which the beam leans, round the axis from +x",
    "ultrasound.drive.target": "Focus [x, y, z]; the laws `flat` and `steer` have none",
    "ultrasound.drive.target_2": "Second focus [x, y, z]",
    "ultrasound.drive.turns": "Turns of phase round the axis",
    "ultrasound.drive.phase_steps": "Phases per cycle that the driver can make; 0 is exact",
    "ultrasound.scan.path": "Path the target moves on",
    "ultrasound.scan.pass_seconds": "Time of one pass on the screen",
    "ultrasound.scan.half_angle_deg": "Half the angle of the sector",
    "ultrasound.scan.radius": "Radius of the circle",
    "ultrasound.scan.width": "Width of the raster",
    "ultrasound.scan.height": "Height of the raster",
    "ultrasound.scan.lines": "Lines of the raster",
    "ultrasound.beam.show": "Pressure now, level below the peak, or level in real units",
    "ultrasound.beam.range_db": "Range of the level colours",
    "ultrasound.beam.contrast": "Raise it to see weak waves",
    "ultrasound.beam.picture": "All pictures, or one alone",
    "ultrasound.beam.close_up": "Map near the focus only",
    "ultrasound.beam.outline": "−6 dB outline",
    "ultrasound.beam.beam_lines": "Lines along the beam and grating lobes",
    "ultrasound.beam.near_field_end": "End of the near field",
    "ultrasound.beam.pattern_far_away": "Pattern far away instead of at the target's range",
    "ultrasound.beam.array_from_behind": "Array mirrored, as when wiring it",
    "ultrasound.beam.side_picture": "Picture on the right",
    "ultrasound.beam.low_picture": "Picture below",
    "ultrasound.beam.map_height": "How far the map reaches",
    "ultrasound.beam.full_colour": "Pressure at full colour",
    "ultrasound.beam.scale_re_peak": "Colour bar relative to the peak, without units",
    "ultrasound.space.show": "Slices as wave or as level",
    "ultrasound.space.range_db": "Range of the level colours",
    "ultrasound.space.slice_xz": "Slice x–z",
    "ultrasound.space.slice_yz": "Slice y–z",
    "ultrasound.space.slice_xy": "Slice x–y, through the target",
    "ultrasound.space.slice_opacity": "Opacity of the slices",
    "ultrasound.space.surface_3db": "Surface 3 dB below the peak",
    "ultrasound.space.surface_6db": "Surface 6 dB below the peak",
    "ultrasound.space.surface_12db": "Surface 12 dB below the peak",
    "ultrasound.space.surface_level_db": "One more surface, at this level re peak",
    "ultrasound.space.surface_opacity": "Opacity of the surfaces",
    "ultrasound.space.surface_by_phase": "Surfaces coloured by phase",
    "ultrasound.space.wavefronts": "One crest per element",
    "ultrasound.space.wavefront_periods": "Distance of the crests in time",
    "ultrasound.space.scan_path": "Path of the scan",
    "ultrasound.space.bead": "Bead in a trap; no force is computed",
    "ultrasound.space.array": "The array",
    "ultrasound.space.box": "The box",
    "ultrasound.space.aim": "Line to the target",
    "ultrasound.space.phase_key": "Key to the phase colours",
    "ultrasound.space.scale_re_peak": "Colour bar relative to the peak, without units",
    "ultrasound.space.camera.target": "Point the camera looks at; `auto` is the middle",
    "ultrasound.space.camera.distance": "Distance of the camera; `auto` shows the whole box",
    "ultrasound.space.camera.yaw_deg": "Camera, turned about z",
    "ultrasound.space.camera.pitch_deg": "Camera, height",
    "ultrasound.space.camera.projection": "With or without perspective",
    "ultrasound.time.show": "Wave, wave over its fading peak, or the largest pressure so far",
    "ultrasound.time.brightness": "Brightness of the map",
    "ultrasound.time.hold_crossings": "Fading of the glow, in crossings of the map",
    "ultrasound.time.map_only": "Map alone",
    "ultrasound.time.signal": "What the elements send",
    "ultrasound.time.cycles": "Length of the burst in cycles",
    "ultrasound.time.chirp_span": "Sweep of a `chirp` / frequency",
    "ultrasound.time.q": "Resonance of a `transducer`",
    "ultrasound.time.true_delays": "Elements start late as needed; off: phases only",
    "ultrasound.time.shot_spacing_trips": "Time between shots",
    "ultrasound.time.board_reflects": "Hard plane between the elements",
    "ultrasound.time.obstacle": "Obstacle",
    "ultrasound.time.obstacle_material": "What the obstacle is made of; the choice depends on the medium",
    "ultrasound.time.obstacle_at": "Place of the obstacle [x, z]; `target` is the target of the drive",
    "ultrasound.time.obstacle_turn_deg": "Turn of the obstacle",
    "ultrasound.time.paint": "Dabs painted by hand, each [x, z, radius, material]; the material `none` erases",
    "ultrasound.time.mouse": "What the mouse does",
    "ultrasound.time.brush_wl": "Size of the brush",
    "ultrasound.time.receiver": "All columns summed, or one, counted from 0",
    "ultrasound.time.grid": "Grid of the solver",
    "ultrasound.imaging.scene": "Reflectors",
    "ultrasound.imaging.points": "Own reflectors, each [x, depth, echo in dB, group]",
    "ultrasound.imaging.scene_range": "Range the scene was laid out for",
    "ultrasound.imaging.chosen_point": "Chosen reflector, counted from 0",
    "ultrasound.imaging.pair": "The `pair` side by side or one behind the other",
    "ultrasound.imaging.pair_gap": "Gap of the `pair`, in units of λ·range/aperture",
    "ultrasound.imaging.plate_tilt_deg": "Tilt of the `plate`",
    "ultrasound.imaging.method": "How the image is made",
    "ultrasound.imaging.range": "Depth of the image",
    "ultrasound.imaging.half_angle_deg": "Half the angle of the image. No effect while `scan.path = sector`, which sets it",
    "ultrasound.imaging.lines": "Lines of a `sector`",
    "ultrasound.imaging.plane_waves": "Shots with `plane-waves`",
    "ultrasound.imaging.send_focus": "Focus when sending, `sector`",
    "ultrasound.imaging.slice_depth": "Depth of an `x-y-slice`",
    "ultrasound.imaging.slice_points": "Points per side of an `x-y-slice`",
    "ultrasound.imaging.burst_cycles": "Length of the burst in cycles",
    "ultrasound.imaging.bandwidth": "−6 dB bandwidth of the transducer / frequency",
    "ultrasound.imaging.snr_db": "Strongest echo over the noise at one receiver",
    "ultrasound.imaging.true_delays": "True delays; off: phases only",
    "ultrasound.imaging.receive_window": "Weights of the receivers",
    "ultrasound.imaging.range_db": "Range of the image colours",
    "ultrasound.imaging.colours": "Colour map",
    "ultrasound.imaging.depth_gain": "Take out spreading and absorption, noise too",
    "ultrasound.imaging.truth": "Mark the real places",
    "ultrasound.imaging.ghosts": "Mark where grating lobes put copies",
    "ultrasound.imaging.image_seconds": "Time per image on the screen",
    "ultrasound.imaging.map_only": "Map alone",
    "acoustics.view": "Open view",
    "acoustics.frequency": "Frequency",
    "acoustics.temperature": "Temperature of the air, which sets the speed of sound",
    "acoustics.speed_of_sound": "Speed of sound; `auto`: from the temperature",
    "acoustics.detail": "Fineness of the mesh: edges up to 1/4, 1/6 or 1/8 of a wavelength, or as many unknowns as `unknowns` allows",
    "acoustics.unknowns": "Most unknowns with detail = limit",
    "acoustics.solve_on": "Where the matrix is solved; `auto` takes the card if it is there and worth it",
    "acoustics.sound": "Who sends in the Scene view: the chosen microphone, or all of them steered",
    "acoustics.microphone": "Chosen microphone, by its name",
    "acoustics.show.surface": "Sound as colours on the surface",
    "acoustics.show.colours": "Colours for the level in dB, or for the wave itself",
    "acoustics.show.range_db": "Range of the level colours",
    "acoustics.show.mesh": "Triangles that were solved",
    "acoustics.show.names": "Names beside the parts",
    "acoustics.slice.on": "Slice through the air",
    "acoustics.slice.plane": "Plane of the slice",
    "acoustics.slice.at": "Place of the plane along the axis across it",
    "acoustics.slice.reach": "How far the slice goes past the board",
    "acoustics.slice.tiles": "Borders of the tiles the slice is worked out in",
    "acoustics.pattern.look": "Balloon, or a map over direction",
    "acoustics.pattern.range_db": "Range below the loudest direction",
    "acoustics.pattern.plate": "Show the same microphone on an endless plate",
    "acoustics.array.echo_deg": "Direction of the echo along the line of microphones, from straight ahead; the steered array points there too",
    "acoustics.array.tilt_deg": "Direction of the echo about that line",
    "acoustics.array.plain": "Show delay and sum",
    "acoustics.array.calibrated": "Show delay and sum with the solved patterns taken into account",
    "acoustics.array.sharp": "Show Capon's method with the solved patterns",
    "acoustics.array.ideal": "Show the plain beam with nothing around the microphones",
    "acoustics.array.echoes": "Echoes that the false copies are counted over, here and in a study: tilted up to 30° either way, or 75° to 90° over the edge beside the microphones",
    "acoustics.array.weights": "Weights over the array",
    "acoustics.array.noise_db": "Noise that the sharp way reckons with, below the echo at one microphone",
    "acoustics.array.range_db": "Range of the plots",
    "acoustics.study.kind": "Steps through sizes, or random changes",
    "acoustics.study.runs": "Number of random runs",
    "acoustics.study.seed": "Start of the random numbers; the same gives the same runs",
    "acoustics.study.method": "Beam that is judged",
    "acoustics.study.calibrated_on": "Patterns the beam knows: those of the drawing, or each board's own",
    "acoustics.study.figure": "Number on show",
    "acoustics.study.sizes": "All sizes at once, see below",
    "acoustics.study.sizes.N.name": "Size that changes, such as `c1.x`, `c*.height`, `frequency`, `temperature`, `m1.gain`",
    "acoustics.study.sizes.N.from": "First value of a sweep",
    "acoustics.study.sizes.N.to": "Last value of a sweep",
    "acoustics.study.sizes.N.count": "Steps of a sweep",
    "acoustics.study.sizes.N.spread": "Standard deviation of a random change",
    "acoustics.clock.speed": "Periods per second on the screen",
    "acoustics.clock.t": "Time, in periods",
    "acoustics.camera.target": "Point the camera turns about",
    "acoustics.camera.distance": "Distance of the camera",
    "acoustics.camera.projection": "With or without perspective",
    "acoustics.camera.yaw_deg": "Camera, turn",
    "acoustics.camera.pitch_deg": "Camera, height angle",
    "acoustics.turntable.target": "Point the balloon's camera turns about; the balloon has radius 1",
    "acoustics.turntable.distance": "Distance of the balloon's camera",
    "acoustics.turntable.yaw_deg": "Balloon's camera, turn",
    "acoustics.turntable.pitch_deg": "Balloon's camera, height angle",
    "acoustics.PART.kind": "What it is. A `body` has a `file` (.stl or .step) and a `scale` besides",
    "acoustics.PART.x": "Place of its middle, from the middle of the board",
    "acoustics.PART.y": "Place of its middle",
    "acoustics.PART.width": "Size along x",
    "acoustics.PART.depth": "Size along y",
    "acoustics.PART.height": "Height",
    "acoustics.PART.thickness": "Thickness of the board",
    "acoustics.PART.corner": "Radius of the corners",
    "acoustics.PART.outline": "Corners of a board that is no rectangle, in units of width and depth",
    "acoustics.PART.diameter": "Diameter",
    "acoustics.PART.radius": "Radius of the opening",
    "acoustics.PART.turn_deg": "Turn about the upright axis",
    "acoustics.PART.lift": "Gap between the board and the part",
    "acoustics.PART.side": "Face of the board it is on",
    "acoustics.PART.on": "Off: not there when the sound is solved",
    "look.theme": "Dark or light window",
    "look.notation": "How readouts write numbers",
    "look.style": "A named look; sets everything here but `theme`, `notation` and `no_captions`",
    "look.background": "Background of every scene. Two colours make a gradient",
    "look.sun_follows_camera": "Light beside the viewer; off: a sun fixed in the scene",
    "look.sun_azimuth": "Direction of the fixed sun, degrees from +x toward +y; setting it fixes the sun",
    "look.sun_elevation": "Height of the fixed sun above the ground, degrees; setting it fixes the sun",
    "look.sun": "Direct light",
    "look.ambient": "Light from everywhere",
    "look.shine": "Strength of highlights",
    "look.gloss": "High: highlights small and sharp",
    "look.rim": "Bright edges against the background",
    "look.haze": "Reddens a low, fixed sun",
    "look.shadow": "Shadow on the ground, with a fixed sun",
    "look.fog": "Fog",
    "look.edges": "Ink outlines",
    "look.glass": "-1 solid surfaces, 0 usual, 1 only their rims",
    "look.rings": "Height rings, a wavelength apart",
    "look.floor": "Ground grid",
    "look.no_captions": "Leave out captions in the scene",
}
# where the program says less than a reader needs
VALUES = {
    "look.background": "`theme`, `white`, `\"#102030\"` or `\"#102030,#ffffff\"`, with the quotes",
    "smith.points": "a list of at most 1000",
    "acoustics.study.sizes": "a list of at most 12",
    "acoustics.study.sizes.N.name": "a name",
    "acoustics.microphone": "a name",
    "smith.points.N.name": "any text",
    "smith.points.N.note": "any text",
    "ultrasound.imaging.points": "a list; x and depth up to 100 m",
}
# limits that move with other settings; an error tells the present ones
WAVE = "follows the wavelength"
DEPENDS = {
    "ultrasound.array.elements": "whole number, 1 to 128 in a line, to 256 in a spiral",
    "ultrasound.medium.temperature_c": "air -20 to 50, water 0 to 60 °C",
    "ultrasound.imaging.range": WAVE,
    "ultrasound.imaging.scene_range": WAVE,
    "ultrasound.imaging.slice_depth": WAVE,
    "ultrasound.imaging.send_focus": f"`plane` or a length; {WAVE}",
    "ultrasound.time.receiver": "`all` or whole number, 0 to the number of columns less one",
    "smith.selected": "`none` or whole number, 0 to the number of points less one",
    "ultrasound.space.camera.distance": "`auto` or a length; the box sets the limits",
}


class Program:
    def __init__(self, path):
        self.path = os.path.abspath(path)
        self.dir = tempfile.TemporaryDirectory()

    start = []

    def run(self, *lines):
        """What the console prints for these commands."""
        lines = (*self.start, *lines)
        file = Path(self.dir.name, "commands.txt")
        file.write_text("\n".join(lines) + "\n")
        env = dict(os.environ, XDG_STATE_HOME=self.dir.name, LANG="C.UTF-8")
        done = subprocess.run(
            [self.path, "--run", str(file)],
            cwd=self.dir.name, env=env, capture_output=True, text=True, timeout=120,
        )
        return done.stdout + done.stderr

    def get(self, name, *before):
        rows = re.findall(r"^(\S+) += (.*)$", self.run(*before, f"get {name}"), re.M)
        return dict(rows)

    def rule(self, name, *before):
        """What must be typed for `name`, and why it may not count now."""
        said = self.run(*before, f"set {name} {BAD}")
        found = re.search(re.escape(name) + r" must be (.*); got", said)
        idle = re.search(re.escape(name) + r" only counts with (.*)", said)
        return found and found[1], idle and idle[1]


def choices(rule):
    if rule == "true or false":
        return ["off", "on"]
    m = re.match(r"one of (.*)", rule or "")
    return m[1].split(", ") if m else []


def collect(program, tab):
    """Every setting of a tab: name -> (default, rule, when it counts, how to get there)."""
    found = {}
    program.start = BEFORE.get(tab, [])
    now = program.get(tab)
    if tab == "acoustics":
        ours = lambda g: g in PARTS or g in PLAIN
        now = {n: v for n, v in now.items() if n.count(".") == 1 or ours(n.split(".")[1])}
    rules = {name: program.rule(name)[0] for name in now}
    for name, value in now.items():
        found[name] = (value, rules[name], None, [])
    if tab == "look":
        return found
    # a choice can take others away
    for name in now:
        for word in choices(rules[name]) if not name.endswith("started_from") else []:
            choice = f"set {name} {word}"
            for gone in now.keys() - program.get(tab, choice).keys():
                why = program.rule(gone, choice)[1]
                if "=" in (why or ""):
                    found[gone] = (now[gone], rules[gone], why, [])
    groups = {name.rsplit(".", 1)[0] for name in now}
    for group in sorted(groups):
        said = program.run(f"set {group}.zzzzzzzzzzzzzzzzzz 1")
        keys = re.search(r" has (.*)", said)[1].split(", ")
        for key in keys:
            name = f"{group}.{key}"
            # other parts, and sizes that this kind of part does not have
            if tab == "acoustics" and (group == tab or group.split(".")[1] in PARTS):
                continue
            below = any(n.startswith(name + ".") for n in now)
            if name in now or below and key not in ("points", "sizes"):
                continue
            rule, why = program.rule(name)
            # find the neighbour that brings it to life
            steps = [
                f"set {n} {w}"
                for n in now
                if n.rsplit(".", 1)[0] == group and not n.endswith("started_from")
                for w in choices(rules[n])
            ]
            default, first = None, []
            for choice in [] if rule else steps:
                rule, _ = program.rule(name, choice)
                if rule:
                    default, first = program.get(name, choice).get(name), [choice]
                    break
            needs = re.match(r"(\S+) = (\S+)$", why or "")
            if not rule and needs:
                # what it waits for has a neighbour to wait for as well
                before = f"set {group}.{needs[1]} {needs[2]}"
                rules_now = {n: program.rule(n, before)[0] for n in program.get(group, before) if n not in now}
                for n, w in ((n, w) for n, r in rules_now.items() for w in choices(r)):
                    choice = [before, f"set {n} {w}"]
                    rule, _ = program.rule(name, *choice)
                    if rule:
                        default, first = program.get(name, *choice).get(name), choice
                        why += " and " + program.rule(name, before)[1]
                        break
            found[name] = (default, rule, why, first)
    return found


PREFIX = [(1e12, "T"), (1e9, "G"), (1e6, "M"), (1e3, "k"), (1, ""), (1e-3, "m"), (1e-6, "µ"), (1e-9, "n")]


def number(text, unit):
    x = float(text)
    if unit in ("Hz", "m", "Pa") and x != 0:
        size, letter = next((p for p in PREFIX if abs(x) >= 0.9999 * p[0]), PREFIX[-1])
        return f"{x / size:.4g} {letter}{unit}"
    short = f"{x:.0f}" if x == int(x) and abs(x) < 1e6 else f"{x:.4g}"
    short = re.sub(r"e([+-])0*", lambda m: "e" + m[1].strip("+"), short)
    return f"{short} {unit}".strip()


def unit_of(rule):
    m = re.search(rf"between {NUMBER} and {NUMBER} ?([^,;(]*)", rule or "")
    return m[1].strip() if m else ""


def limits(rule):
    """Whole numbers only? And the least and the most, if it is a range."""
    m = re.match(rf"(?:\".*\" or |0 or )?(a whole number )?between ({NUMBER}) and ({NUMBER})", rule or "")
    return m and (bool(m[1]), float(m[2]), float(m[3]))


def values(name, rule):
    if name in VALUES:
        return VALUES[name]
    if name in DEPENDS:
        return DEPENDS[name]
    if name.endswith(".started_from"):
        return f"`none` or a title that `examples {name.split('.')[0]}` lists"
    if rule is None:
        return "—"
    unit = unit_of(rule)

    def span(m):
        lo, hi = number(m[1], unit), number(m[2], unit)
        if unit and lo.endswith(" " + unit) and hi.endswith(" " + unit):
            lo = lo[: -len(unit) - 1]
        return f"{lo} to {hi}"

    text = re.sub("true or false|on or off", "on, off", rule)
    text = re.sub(rf"between ({NUMBER}) and ({NUMBER}){re.escape(" " + unit if unit else "")}", span, text)
    text = re.sub(r"one of (.*)", lambda m: ", ".join(f"`{w}`" for w in m[1].split(", ")), text)
    text = re.sub(r'"([^"]*)"', r"`\1`", text)
    text = text.replace("a whole number ", "whole number, ").replace("|", "\\|")
    return text


def shown(value, rule):
    if value is None:
        return "—"
    if value in ("true", "false"):
        return "on" if value == "true" else "off"
    if value.startswith('"'):
        return f"`{value[1:-1]}`" if value != '""' else "empty"
    if value.startswith("["):
        parts = re.sub(NUMBER, lambda m: f"{float(m[0]):.4g}", value)
        return parts if parts != "[]" else "none"
    return number(value, unit_of(rule))


def about(name):
    tab, _, rest = name.partition(".")
    if tab == "acoustics" and rest.split(".")[0] in PARTS:
        name = "acoustics.PART." + rest.split(".")[1]
    for key in (re.sub(r"\.\d+\.", ".N.", name), "*." + rest, "*." + name.rsplit(".", 1)[1]):
        if key in ABOUT:
            return key, ABOUT[key]
    return None, None


def write(program):
    out = [
        "# Settings",
        "",
        "<!-- Written by scripts/settings-doc.py. Change that, not this file. -->",
        "",
        f"Every setting of {program.run('version').strip()}: what `get` prints and `set` changes. How to type them:",
        "[console.md](console.md#settings).",
        "",
        "- The name of the open tab may be left out: `set z0 75` on the Transmission line tab is `set line.z0 75`.",
        "- *Default* is the value in a new project, rounded to four digits; `get` prints all of them.",
        "- `set` accepts the unit of the setting with a prefix, such as `2.4GHz` or `0.075k`. dB, degrees and wavelengths",
        "  take no prefix.",
        "- Limits in degrees are rounded to 0.1. *follows the wavelength*: the error message tells the present limits.",
        "- Names ending in `_wl` are in wavelengths, `_deg` in degrees, `_db` in dB, `_c` in °C.",
        "- *Only with kind = move* means that the setting exists only while `kind` in the same group is `move`.",
        "  At other times `get` leaves it out and `set` refuses it.",
        "- A list that holds text needs single quotes round the whole list: `'[[0, 0.05, 0.01, \"rigid\"]]'`.",
        "- `controls_panel`, `readout_panel` and `started_from` are kept by the window. You rarely set them.",
        "",
    ]
    used, missing, total = set(), [], 0
    for tab, title in TABS.items():
        found = collect(program, tab)
        total += len(found)
        out += [f"## {title}: `{tab}`", ""]
        groups = {}
        for name in found:
            group = re.sub(r"\.\d+$", ".N", name.rsplit(".", 1)[0])
            groups.setdefault(group, []).append(name)
        for group in sorted(groups):
            kind = PARTS.get(group.partition(".")[2]) if tab == "acoustics" else None
            if kind:
                out += [f"### `{group}`: {kind}", "", "The name is the part's own; every one of its kind has these.", ""]
            elif group != tab:
                out += [f"### `{group}`", ""]
            if group == "acoustics.study.sizes.N":
                out += [
                    "`N` counts from 0. `sweep` and `monte` fill the list. The units follow from the name: metres, degrees,",
                    "Hz, °C or dB.",
                    "",
                ]
            elif group.endswith(".N"):
                out += [
                    "`N` counts from 0. A command can replace the whole list, which also makes points:",
                    "",
                    "```",
                    """set smith.points '[{ name = "A", gamma = [0.2, 0.1] }, { name = "B", gamma = [0.5, -0.1] }]'""",
                    "```",
                    "",
                ]
            out += ["| Setting | Meaning | Values | Default |", "|---|---|---|---|"]
            for name in groups[group]:
                default, rule, why, _ = found[name]
                key, text = about(name)
                used.add(key)
                if text is None:
                    missing.append(name)
                    text = "—"
                if why:
                    text += f". Only with {why}"
                name = re.sub(r"\.\d+\.", ".N.", name)
                out.append(f"| `{name}` | {text} | {values(name, rule)} | {shown(default, rule)} |")
            out.append("")
    (ROOT / "docs" / "settings.md").write_text("\n".join(out).rstrip() + "\n")
    print(f"{total} settings written to docs/settings.md")
    for name in missing:
        print(f"No meaning yet: {name}. Add it to ABOUT in scripts/settings-doc.py")
    for name in sorted(set(ABOUT) - used):
        print(f"Not a setting any more: {name}. Take it out of ABOUT")
    return not missing


def check(program):
    """Set each number to its limits, then one step beyond."""
    tried, bad = 0, []
    for tab in TABS:
        for name, (_, rule, _, first) in collect(program, tab).items():
            whole, lo, hi = limits(rule) or (False, None, None)
            if lo is None or name in DEPENDS:
                continue
            tried += 1
            step = 1 if whole else (hi - lo) / 1000
            if "degrees" in rule:
                step = max(step, 0.1)
            if "degrees" in rule and program.run(*first, f"set {name} {lo!r}").count(", line "):
                # the message rounds them to 0.1
                lo, hi = lo + 0.05, hi - 0.05
            for x, fits in [(lo, True), (hi, True), (lo - step, False), (hi + step, False)]:
                said = program.run(*first, f"set {name} {int(x) if whole else x!r}")
                if (", line " not in said) != fits:
                    bad.append(f"{name} {x!r}: {said.strip()}")
    print(f"{tried} numbers set to both limits and one step beyond, {len(bad)} surprises")
    print("\n".join(bad))
    return not bad


def main():
    if {"-h", "--help"} & set(sys.argv[1:]):
        print(__doc__.strip())
        return
    args = [a for a in sys.argv[1:] if a != "--check"]
    program = Program(args[0] if args else ROOT / "target" / "debug" / "wavelab-solver")
    if not os.access(program.path, os.X_OK):
        sys.exit(f"There is no program {program.path}. Build it with `cargo build`, or name one.")
    good = check(program) if "--check" in sys.argv else write(program)
    sys.exit(0 if good else 1)


if __name__ == "__main__":
    main()
