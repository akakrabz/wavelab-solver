#!/usr/bin/env python3
"""line-bounce.gif: a pulse runs to and fro between a small generator resistance and a large load."""

from moving import make

STEPS = 16  # frames per one-way delay
DELAYS = 6

setup = f"""
example line pulse
set line.transient_clock.playing off
set line.transient_generator_r 10
set line.transient_load_r 200
set line.pulse_width_delays 0.3
set line.shown_delays {DELAYS}
set line.probe 1
""".split("\n")

frames = [[f"set line.transient_clock.t {i / STEPS:.4f}"] for i in range(DELAYS * STEPS + 1)]

make("line-bounce", setup, frames, "640x600", 1.4, fps=20, hold=0.5)
