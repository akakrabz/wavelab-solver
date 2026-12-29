# The code

One Cargo workspace. `crates/app` is the program, each tab has a crate of its own, and the mathematics stands in crates
without a window, so that it can be tested alone.

| Crate | Holds |
|---|---|
| `app` | the program `wavelab-solver`: window, tabs, commands, project files, demos, lessons, pictures |
| `smith-chart`, `wave-sim`, `tline-viz`, `antenna-sim`, `field3d`, `ultrasound`, `acoustics` | one tab each: its state, its views, its panels, its settings |
| `lab-ui` | what the tabs share: plots, polar plots, number formats, colours, the 3-D scene, the list of settings |
| `rf-core` | lines, matching, plane waves, transients, antennas, near fields, the J-pole |
| `sonic-core` | ultrasonic arrays: drive phases, fields, grating lobes, echoes, a 2-D wave simulation |
| `parts` | boards, cans, blocks and bodies, the import of KiCad, STEP and STL files, and the surface mesh |
| `sound-solver` | sound round rigid bodies by boundary elements, on the processor or an NVIDIA card |
| `mic-array` | what each microphone hears from every direction, beams, sweeps and random changes |
| `console`, `terminal` | the console: line editor, history, the socket to the app; finding a terminal to open it in |
| `vitals` | processor, memory and graphics card for `usage` and `system` |
| `gpu-bench` | the solver that `benchmark` times |
| `profile` | the recorder behind `performance`, and the file for Perfetto |

## Build and check

```sh
cargo run --release                                    # the program
cargo test --workspace                                 # needs no display, graphics card or terminal
cargo clippy --workspace --all-targets -- -D warnings
```

Two scripts compare the program with calculations written a second time in Python. They need numpy and scipy, take
`--quick`, and end with exit code 1 if a number is off.

| Script | Compares |
|---|---|
| `scripts/check-numbers.py` | what `report` prints on every tab but Acoustics, for hundreds of settings, with formulas from the literature |
| `scripts/check-acoustics.py` | the sound solver with exact answers for a sphere and a piston, and with a separate wave simulation of a board with a can; [how good that is](../pilots/acoustics/README.md) |

## See where the time goes

`performance 5 trace.pftrace` records five seconds; [how to read it](console.md#performance). To see a part of your own
code in it, put `profiling::scope!("what it does");` at its beginning: the mark ends with the block. egui and eframe have
such marks already. One costs less than a nanosecond while nothing is recorded, and 0.15 µs while something is.

## Add a tab

1. Write a crate with its own state and a function that draws it.
2. Implement `Module` for a small wrapper in `crates/app/src`, and add it to `modules` in `app.rs`.
3. List its settings once in a `settings.rs`, as the other crates do. Then `get`, `set` and project files know them.
4. Say what each setting means in `scripts/settings-doc.py`, and run it to renew [settings.md](settings.md).

Tabs talk through `module::Request`: "Show on Smith chart" sends a load that way, and the first tab that accepts it is
shown.

## Add a demo

1. Write `demos/TAB/NAME.txt`. It begins with one line each of `# Title`, `# See: …`, `# Why: …` and `# Try: …`; then come
   the commands, `new` first. A command in backticks can be clicked in the app. `NAME` must differ from all others.
2. `scripts/demos.sh NAME` makes its picture. A line `# Picture: 1200x900 light 2` in the file sets pixels, theme and zoom.
3. `scripts/demos-doc.py` renews [demos.md](demos.md).
4. `cargo test -p wavelab-solver -- demos --include-ignored` runs all demos.

## Add a lesson

Write `lessons/TAB/N-NAME.txt`, or `lessons/start/N-NAME.txt` if it belongs to no tab. `N` is its place in the row. The
remarks on the right are not part of the file.

```
# Title
# About: what the reader can do at the end.
new
tab line

## Title of a step
# Text. Each line that begins with `# ` is a paragraph.
# Point: Z₀                                  a ring goes round the control with exactly this label
set line.z0 75                               commands of a step run when it opens

## Your turn
# Change the load until nothing comes back.
# Goal: line.load_r 74..76                   a setting, and a range, a number, a list or a word
# Answer: set line.load_r 75                 what the button Show me runs
```

A lesson has 5 to 9 steps of 25 to 80 words, and at least two goals. A step with a goal needs an answer. `# Goal: open line`
asks for a tab. **Next** keeps what the reader did, so a step that builds on a goal sets that value again.

`cargo test -p wavelab-solver -- lessons --include-ignored` takes every lesson, step by step: labels, goals, answers, Back
and the commands in the texts. A debug build and the tests read the folders `LESSONS=…` and `DEMOS=…` at run time, so a
new text needs no build. A lesson is a command file too: `wavelab-solver --run` plays it from top to bottom.

## Release

The `version` in `Cargo.toml` decides. Raise it, describe the changes in `CHANGELOG.md`, and push to `master`. Once all
checks have passed, GitHub makes the tag and the release, with `CHANGELOG.md` as its text. A push that leaves the version as
it is only runs the checks.

## Pictures

`scripts/gallery.sh` makes the still pictures of the [gallery](gallery.md) again, `scripts/gallery.sh vortex` one of them.
The moving ones need Python 3 and ffmpeg:

```sh
python3 examples/gallery/beam-sweep.py --program target/release/wavelab-solver --out beam-sweep.gif
```
