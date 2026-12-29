#!/usr/bin/env python3
"""hertz-loops.gif: field lines grow out of a half-wave dipole, close up and leave it as loops."""

from moving import make

FRAMES = 36  # one period

setup = ["demo hertz-loops", "pause"]
frames = [[f"set field.clock.t {i / FRAMES:.5f}"] for i in range(FRAMES)]

make("hertz-loops", setup, frames, "600x400", 1.1, fps=15, colours=96)
