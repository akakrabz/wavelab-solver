#!/usr/bin/env python3
"""beam-sweep.gif: eight dipoles; the phase from one to the next swings, and the beam swings with it."""

from math import cos, pi

from moving import make

FRAMES = 48
PERIODS = 6  # of the wave in one swing, a whole number so that the loop closes
LARGEST = 100  # degrees of phase from one dipole to the next

setup = """
example field steered
set field.clock.playing off
set field.show.arrows off
set field.show.box off
set field.show.gizmo off
set field.slice.times_r on
set field.slice.weak_fades off
set field.slice.opacity 1
set field.shells.on on
set field.shells.wavefronts off
set field.shells.pattern walls
set field.camera.projection orthographic
set field.camera.distance_wl 21.5
set field.camera.pitch_deg 27
set field.camera.target_wl [0.85, 0.85, 0]
""".split("\n")

frames = [
    [
        f"set field.phase_deg {LARGEST * cos(2 * pi * i / FRAMES):.3f}",
        f"set field.clock.t {PERIODS * i / FRAMES:.5f}",
    ]
    for i in range(FRAMES)
]

make("beam-sweep", setup, frames, "560x500", 1.1, fps=15, colours=176, keys=("e8e8e8", "a0a4a8"))
