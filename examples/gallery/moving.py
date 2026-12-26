"""Frames from wavelab-solver, then one looping GIF. Needs the program, python3 and ffmpeg."""

import argparse
import os
import shutil
import subprocess
import tempfile


def make(name, setup, frames, size, scale, fps, hold=0.0, width=None, dither="none", colours=256, keys=()):
    """setup: command lines; frames: one list of command lines per frame; hold: seconds the last frame stays;
    width: of the GIF in pixels, if smaller than the frames; keys: rare colours that must be in the palette."""
    p = argparse.ArgumentParser(description=f"Make {name}.gif")
    p.add_argument("--program", default=os.environ.get("WAVELAB_SOLVER", "wavelab-solver"))
    p.add_argument("--out", default=f"{name}.gif")
    p.add_argument("--keep", metavar="FOLDER", help="keep the frames here, and use those that are there already")
    p.add_argument("--every", type=int, default=1, help="only every n-th frame, for a quick look")
    p.add_argument("--small", action="store_true", help="1 pixel per point, for a quick look")
    a = p.parse_args()
    folder = os.path.abspath(a.keep or tempfile.mkdtemp(prefix=name))
    os.makedirs(folder, exist_ok=True)
    try:
        frames = frames[:: a.every]
        files = [os.path.join(folder, f"{i:03}.png") for i in range(len(frames))]
        lines = ["theme dark", "set look.no_captions on", *setup]
        for file, commands in zip(files, frames):
            if not os.path.exists(file):
                lines += [*commands, f'picture "{file}" {size} {1 if a.small else scale}']
        script = os.path.join(folder, "frames.txt")
        with open(script, "w") as f:
            f.write("\n".join(lines) + "\n")
        subprocess.run([a.program, "--run", script], check=True, stdout=subprocess.DEVNULL)

        chain = []
        if width:
            chain.append(f"scale={width}:-2:flags=lanczos")
        if hold:
            chain.append(f"tpad=stop_mode=clone:stop_duration={hold}")
        chain = ",".join(chain) or "null"
        rate = fps / a.every
        source = ["-framerate", str(rate), "-i", os.path.join(folder, "%03d.png")]
        palette = os.path.join(folder, "palette.png")
        ff = ["ffmpeg", "-v", "error", "-y"]
        # a strip below the picture for each key colour, seen by the palette only
        strips = "".join(f",pad=iw:ih+16:color=0x{k}" for k in keys)
        many = f"{chain}{strips},palettegen=max_colors={colours}:stats_mode=full:reserve_transparent=1"
        subprocess.run([*ff, *source, "-vf", many, "-update", "1", palette], check=True)
        use = f"[0]{chain}[a];[a][1]paletteuse=dither={dither}:diff_mode=rectangle"
        subprocess.run([*ff, *source, "-i", palette, "-lavfi", use, "-loop", "0", a.out], check=True)
        print(f"{a.out}: {len(files)} frames, {os.path.getsize(a.out) / 1e6:.2f} MB")
    finally:
        if not a.keep:
            shutil.rmtree(folder)
