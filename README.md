# Field solver

Plan and first pilots for an open field and circuit simulator that ships as one Linux AppImage:
a Rust window with a command console, a line solver, connected circuit blocks, noise and eye diagrams,
and [Palace](https://github.com/awslabs/palace) inside for 3D fields.

**Status:** planning. There is no app here yet, only the [plan](docs/plan.md) and four pilots that test its risky parts.

![Sketch of the main window](docs/img/window.png)

## Pilots

| Pilot | Question | Answer |
|---|---|---|
| [appimage](pilots/appimage) | Can a Rust window like this ship as one file? | Yes: Wavelab became one 5.8 MB AppImage that starts. Palace inside is not tested yet |
| [eye](pilots/eye) | Can Monte Carlo alone make an eye diagram? | No: an error rate of 1e-12 needs hours per board; the statistical method takes under a second |
| [fill-in](pilots/fill-in) | How much memory does a 3D problem need? | 16 GB to factor 2.5 million unknowns whole, 1.4 GB the way Palace does it (factors only) |
| [precision](pilots/precision) | Would a home-made single-precision solver work? | Only after a tree-cotree split of the equations. Optional now that Palace does the 3D work |

![Statistical eye](pilots/eye/eye.png)

## Run them

You need gcc and Python 3 with numpy, scipy and matplotlib. Nothing here uses the graphics card.

```sh
python3 pilots/fill-in/run.py --quick      # a few seconds; leave out --quick for the full run
python3 pilots/precision/split.py          # about a minute
python3 pilots/eye/eye.py                  # under a minute
python3 pilots/eye/eye.py --bits 1e10 --boards 2000    # the numbers in the plan
bash pilots/appimage/pack.sh ../wavelab         # needs cargo and curl; give the path of your wavelab checkout
```

## Notes

- This repository is meant to use SHA-256 hashes, like Wavelab. Cargo 1.100 cannot fetch such a repository as a
  git dependency, so Wavelab should come in as a submodule when the code starts:
  `git submodule add https://github.com/akakrabz/wavelab`
- No licence is chosen yet. The plan suggests MIT, the same as Wavelab.
- The noise, jitter and board spreads in the eye pilot are assumed values, not measurements.
