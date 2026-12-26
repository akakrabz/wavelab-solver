# The console

Wavelab Solver has two windows: the app with its tabs, and a console in your own terminal. A command that you type
changes the app at once. A button that you click shows up in the console as the command it runs. So you can click, type,
or put commands in a file.

`help` lists the commands, `help set` explains one. The first letters of a command are enough if they are unique.
**Tab** completes commands, tabs, settings and file names. **↑** and **↓** bring back earlier lines, **Ctrl+R** searches
them. A space ends a word, so put quotes round a name with spaces: `save "my line"`. `#` starts a comment.

## Commands

| Project | Example |
|---|---|
| Save every tab to a file, `my-line.wavelab` | `save my-line` |
| Save again to the open file | `save` |
| Open a project; the ending may be left out | `load my-line` |
| Which file is open, and what changed since | `project` |
| Start over | `new` |
| Bring back what was open before; list what there is | `restore`, `sessions` |
| Save the open tab, without its side panels, as a PNG: 900 × 600 points, 3 pixels per point | `picture line.png 900x600 3` |

| Tabs and settings | Example |
|---|---|
| List the tabs, show one | `tabs`, `tab line` |
| List a tab's examples, load one by number or by a part of its title | `examples line`, `example line short` |
| List the [demos](demos.md), or those of one tab | `demo`, `demo line` |
| Open one, the one after it, any one | `demo NAME`, `demo next`, `demo random` |
| Bring back what was open before the demos | `demo end` |
| Print one setting, a group, or the whole open tab | `get line.z0`, `get line.show`, `get` |
| Change a setting | `set line.z0 75` |
| Defaults for one tab | `reset line` |
| Print the numbers of the readout panel | `report` |
| Run or hold the animation; where nothing moves, they do nothing | `play`, `pause` |
| Colours of the window | `theme dark` |
| How readouts write numbers | `notation engineering` |

| Computer and speed | Example |
|---|---|
| What the app uses now; keep reading | `usage`, `usage live` |
| Frames per second of the open tab, measured for 2 seconds | `performance` |
| What this computer has | `system` |
| Time the field solver, see [below](#benchmark) | `benchmark` |

| Console | Example |
|---|---|
| Run a command file | `run steps.txt` |
| Write what you type and click to a command file; end it | `record steps.txt`, `record stop` |
| Stop what is running | `stop` |
| Pause, print a text; both for command files | `wait 2`, `print Hello` |
| Save what the console printed | `log session.txt` |
| Show or change the folder that file names start from | `folder`, `folder ~` |
| List the projects, command files and pictures in it | `files` |
| The last 20 lines you typed | `history 20` |
| Empty the screen; open one more console | `clear`, `console` |
| Version, help, close the app | `version`, `help`, `quit` |

A demo starts in a fresh lab and brings its own colours. `demo end` gives back your work, your theme and your look. What
you change in a demo counts as work: it is kept for `restore` when the next one opens.

`save`, `picture`, `record` and `log` do not overwrite a file unless you add `--replace`: `log session.txt --replace`.
Only the open project is saved again without it.

## Settings

Every setting has a name with dots: tab, group, setting. `line.show.parts` is the switch *parts* in the group *show* of
the Transmission line tab. You may leave out the name of the open tab: `set z0 75`. [settings.md](settings.md) lists all
settings with their meaning, limits and defaults.

| Kind | Type it like this |
|---|---|
| Number | `set line.frequency 2.4e9` |
| Number with a unit | `set line.frequency 2.4GHz`, `set line.transient_length 300mm`, `set line.z0 0.075k` |
| Switch | `set line.show.parts on` |
| Word | `set line.load short` |
| List | `set field.position [0, 0, 1.5]` |
| List with text in it, in single quotes | `set smith.points '[{ name = "A", gamma = [0.2, 0.1] }]'` |
| Colour, in quotes because of the `#` | `set look.background "#102030"` |

The prefixes are f, p, n, u (or µ), m, c, k, M, G and T. A setting knows its unit: `2.4G` is enough for a frequency, and
`75 GHz` is refused for an impedance. `m` alone is metres for a length (`5m`) and milli for all else. dB, degrees and
wavelengths take no prefix. `50,5` is 50.5; `1,000` is refused, because it can be 1 or 1000.

The number boxes in the window read the same. There a number without a unit is in the unit that the box shows, and a
value beyond the limits becomes the limit, with a note under the box.

A value that does not fit changes nothing, and the message tells the limits:

```
> set line.z0 5000
line.z0 must be between 1 and 1000 ohm; got 5000
```

Some settings count only in one mode. On the line, `load_r` needs `load = custom` and `mode = sinusoidal`; the transient
mode has its own `transient_load_r`. The Transmission line, Waves and Antennas tabs accept such a value without a word,
so if `report` does not change, look at the mode. The other tabs refuse most of them and say what is missing.

The settings of `look` hold the theme, number notation, background and light for all tabs.

## Command files

A command file is a text file with one command per line. Write it by hand, let `record` write it, or start from one of
the [examples](../examples).

```
# match.txt: a quarter-wave section between 50 and 100 ohm
tab line
set load custom
set load_r 100
set load_x 0
set z0 70.71
set length_wl 0.25
report
```

- In the console: `run match.txt`.
- Without a window: `wavelab-solver --run match.txt`. It prints what the console would. To see one row of each report:
  `wavelab-solver --run match.txt | grep "Z in"`.
- No animation runs then: `report` and `picture` use the time that is set, such as `set ultrasound.clock.t 3`. In the
  time domain of Ultrasound the same setting is a later moment in a wider picture; the report and the picture both name
  theirs.
- One command to the app that is open, from any other terminal: `wavelab-solver send set line.z0 75`.

A file stops at its first error, and the message names the file and the line. `--run` and `send` then end with exit code
1, otherwise 0. A command file can run others.

## Saving and coming back

A project holds every setting of every tab. It is plain [TOML](https://toml.io): you can read, compare and write it by
hand. It needs only `format = 1` and what differs from the defaults, as in
[quarter-wave.wavelab](../examples/quarter-wave.wavelab). `save` writes all settings and drops your comments.

Before a `load`, `new`, `restore` or `quit`, the app keeps a copy of what was open, saved or not. It also keeps one
every 5 seconds in case of a crash. `restore` brings back the latest. `sessions` lists up to 20, and `restore 2` takes
the second:

```
> sessions
  1  just now        /home/me/my-line.wavelab, 1 setting not saved
  2  1 minute ago    unnamed, 4 settings not saved
```

With `--run` nothing is kept.

## Stopping

- **Ctrl+C** stops what is running, also a job that a button started. With nothing to stop it empties the line.
- `stop` does the same from another console, or as `wavelab-solver send stop`.
- **Ctrl+D** closes a console window that the app opened, and leaves the app open. In the terminal where you started the
  app, type `quit` instead. The Console button or F12 opens another console; several may be open.
- A console that closes ends its own `usage live` and `wait`. A benchmark, a download or a picture goes on.
- `quit`, or closing the app's window, ends the app and its consoles at once, whatever is still running.
- **Ctrl+L** clears the screen and keeps what is above it. `clear` erases that too.

With two apps open, the second one and its consoles are called "Wavelab Solver 2".

## Benchmark

`benchmark` solves the equations of a 3D field problem, first on the processor and then on an NVIDIA card, and says how
much faster the card is. The tabs themselves use the card only for drawing and compute on the processor.

| Command | Takes |
|---|---|
| `benchmark`, or `benchmark quick` | seconds |
| `benchmark normal` | about a minute |
| `benchmark full` | longer, and a card with 8 GB |

Add `cpu` or `gpu` to time only one of them: `benchmark quick cpu`.

The card needs an NVIDIA driver from version 580 and NVIDIA's solver libraries. `benchmark setup` downloads the
libraries once, 620 MB. Without a card or the libraries, `benchmark` says so and times the processor alone; with `gpu`
added, it fails. The benchmark runs as a program of its own: if a driver crashes, the app stays open.

## Which terminal opens

If you start `wavelab-solver` in a terminal, that terminal is the console. After a double click, the app opens the first
of these that works:

1. `WAVELAB_TERMINAL`, with options if you like: `WAVELAB_TERMINAL="xterm -bg navy" wavelab-solver`
2. your own `~/.config/xdg-terminals.list`
3. the default terminal in the settings of your desktop: KDE Plasma, GNOME, Xfce, Cinnamon, MATE, COSMIC. On Plasma this
   is System Settings, Default Applications; Konsole if nothing is set
4. `x-terminal-emulator`, the default of Debian and Ubuntu
5. `TERMINAL`
6. the `xdg-terminals.list` of your distribution (on GNOME this comes before 3)
7. the usual terminal of your desktop, then kitty, Ghostty, Alacritty, WezTerm, foot, Konsole and others

Warp and Yakuake cannot be used, because they cannot be started with a command.

**No console opens?** The window says at the bottom what was tried. Install a terminal, or name yours in
`WAVELAB_TERMINAL`. You can also make any terminal the console of the open app:

```sh
wavelab-solver console
```

With the AppImage, write its file name instead of `wavelab-solver`: `./Wavelab_Solver-x86_64.AppImage console`.
`--no-console` opens the window alone.

## Where files are kept

| Folder | Holds |
|---|---|
| `~/.local/state/wavelab-solver/sessions` | the last 20 sessions for `restore`, and the copy in case of a crash |
| `~/.local/state/wavelab-solver/history` | the last 3000 lines you typed |
| `~/.cache/wavelab-solver` | NVIDIA's libraries, after `benchmark setup`: 0.9 GB |

You can delete all of them. `XDG_STATE_HOME` and `XDG_CACHE_HOME` move them, as for other programs. Projects, pictures
and logs go where you save them: a name without a folder means the folder that `folder` prints.
