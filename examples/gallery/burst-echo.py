#!/usr/bin/env python3
"""burst-echo.gif: a 40 kHz burst, a hard rod, and the echo that tells its distance."""

from moving import make

# The third shot is filmed: the trace of the shot before it is there from the start, so no scale moves.
CROSSING = 534.3  # µs that sound takes across the map
SHOT = 698.5  # µs between shots: 0.585 times there and back, with the burst
STEP = 7.0  # µs per frame, 0.28 of a period
FIRST = 2 * SHOT + 8

setup = """
example ultrasound burst
set ultrasound.clock.playing off
set ultrasound.drive.target [0, 0, 0.08]
set ultrasound.time.show wave
set ultrasound.time.brightness 1.7
set ultrasound.time.board_reflects off
set ultrasound.time.shot_spacing_trips 0.585
""".split("\n")

# one second of the clock is a crossing / 2.2
times = [FIRST + STEP * i for i in range(int((SHOT - 10) / STEP))]
frames = [[f"set ultrasound.clock.t {t * 2.2 / CROSSING:.5f}"] for t in times]

YELLOW = ("f0d642", "b4a23c", "7a6f33")  # the echo mark, and its soft edges
WHITE = ("e8e8e8", "b8b8b8")

make("burst-echo", setup, frames, "640x540", 1.4, fps=20, hold=1.2, width=800, colours=76, keys=YELLOW + WHITE)
