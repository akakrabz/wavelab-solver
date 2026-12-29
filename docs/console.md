# The console

Wavelab Solver has two windows: the app with its tabs, and a console in a terminal. A command that you type changes the
app at once. A button that you click shows up in the console as the command it runs. So you can click, type, or put
commands in a file.

`help` lists the commands, `help set` explains one. The first letters of a command are enough if they are unique.
**Tab** completes commands, tabs, settings and file names. **↑** and **↓** bring back earlier lines, **Ctrl+R** searches
them. A space ends a word, so put quotes round a name with spaces: `save "my line"`. `#` starts a comment.

## The last row

| Shows | |
|---|---|
| the open tab and project | while nothing runs, with ✔ or ✖ and the time that the last long command took |
| the command that runs | with a wheel that turns, how long it has run, how much is done, and about how long it will still take |
| `cpu`, `gpu`, memory | what the app and its programs use of the computer; the small columns are the last seconds |
| the time | |

In a thin window the less important ones go first. A window of three rows still shows the newest line, the line you type
and the last row; one of a single row shows the last row while something runs.

The newest line of the output has a lighter ground, and the line you type a coloured one. Commands that come from the
window are grey. While you drag a slider, its line is replaced, not repeated.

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
| What the open demo is made of | `demo commands` |
| Bring back what was open before the demos | `demo end` |
| List the lessons of the Guide, open one, or the first one of a tab | `lesson`, `lesson smith/2`, `lesson smith` |
| Next step, the one before; do this step for me; leave | `lesson next`, `lesson back`, `lesson show`, `lesson end` |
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
| Frames per second of the open tab, and what takes the time, see [below](#performance) | `performance` |
| Record what every thread does, for Perfetto | `performance start`, `performance stop solve.pftrace` |
| What this computer has | `system` |
| Time the field solver, see [below](#graphics-card) | `benchmark` |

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

The Acoustics tab has commands of its own, such as `solve` and `import`: see [Acoustics](lab.md#acoustics).

A demo starts from the defaults and brings its own colours. `demo end` gives back your work, your theme and your look.
What you change in a demo counts as work: it is kept for `restore` when the next one opens.

A lesson starts from the defaults too, and `lesson end` gives everything back. `lesson next` goes on from what you did in the
step; `lesson back` plays the lesson again from its start to the step before.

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
mode has its own `transient_load_r`. The Transmission line, Waves and Antennas tabs keep such a value and say when it will
count; the other tabs refuse most of them and say what is missing.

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

## Graphics card

The app needs none. With an NVIDIA card, a driver from version 580 on and NVIDIA's solver libraries, the Acoustics tab
solves on the card where that is faster; the other tabs use it only for drawing. `benchmark setup` downloads the libraries
once: 620 MB, 0.9 GB unpacked, without root. NVIDIA's own licence applies to them and is saved beside them.

`benchmark` tells what the card is worth on the equations of a 3-D field problem: first on the processor, then on the card.

| Command | Takes |
|---|---|
| `benchmark`, or `benchmark quick` | seconds |
| `benchmark normal` | about a minute |
| `benchmark full` | longer, and a card with 8 GB |

Add `cpu` or `gpu` to time only one of them: `benchmark quick cpu`. Without a card or the libraries, `benchmark` says so
and times the processor alone; with `gpu` added, it fails. It runs as a program of its own: if a driver crashes, the app
stays open. [Results on an RTX 3060](gpu-bench-rtx3060.txt).

## Performance

The Render window has a part **Performance**. Its graph shows the last 120 frames: the processor's time for each, and in
front of it the graphics card's. The line is 16.7 ms, the limit for 60 frames per second.

- **Record** writes down what every thread and the graphics card do, until you press **Stop and save**. The file,
  `trace.pftrace`, lands in the folder where the app was started.
- **draw without a pause** draws frame after frame, even if nothing moves.
- **time the graphics card** can be turned off, in case a driver is slow at it.

To see a recording, drop the file on [ui.perfetto.dev](https://ui.perfetto.dev). It opens in your browser and is not
uploaded. Every thread has a row with its work; further rows show the frames, the graphics card, the processor's load and
the memory. A gap between two frames is a window at rest.

| Command | Does |
|---|---|
| `performance`, or `performance 5` | draws at full speed for 2 or 5 seconds, then prints frames per second and what took the time |
| `performance 5 beam.pftrace` | saves the recording as well |
| `performance start`, `performance stop solve.pftrace` | records anything in between, for example a `solve` |

A recording ends by itself after five million marks. A moving 3-D view at 60 frames per second makes that many in about
seven minutes.

## Which terminal opens

If you start `wavelab-solver` in a terminal, that terminal is the console. After a double click, the app opens the first
of these that works:

1. `WAVELAB_TERMINAL`, with options if you like: `WAVELAB_TERMINAL="xterm -bg navy" wavelab-solver`
2. [kitty](#kitty), if it is installed
3. your own `~/.config/xdg-terminals.list`
4. the default terminal in the settings of your desktop: KDE Plasma, GNOME, Xfce, Cinnamon, MATE, COSMIC. On Plasma this
   is System Settings, Default Applications; Konsole if nothing is set
5. `x-terminal-emulator`, the default of Debian and Ubuntu
6. `TERMINAL`
7. the `xdg-terminals.list` of your distribution (on GNOME this comes before 4)
8. the usual terminal of your desktop, then Ghostty, Alacritty, WezTerm, foot, Konsole and others

Warp and Yakuake cannot be used, because they cannot be started with a command.

**No console opens?** The window says at the bottom what was tried. Install a terminal, or name yours in
`WAVELAB_TERMINAL`. You can also make any terminal the console of the open app:

```sh
wavelab-solver console
```

With the AppImage, write its file name instead of `wavelab-solver`: `./Wavelab_Solver-x86_64.AppImage console`.

### kitty

[kitty](https://sw.kovidgoyal.net/kitty/) is the terminal we recommend. Your colours, fonts and keys stay as they are; the
app only gives the window some room round the text and closes it without a question. In kitty 0.28 or newer the console
also

- shows the picture that `picture` has saved,
- tells you on the desktop when a command of 10 seconds or more is over, if you are looking at another window,
- marks each command: **Ctrl+Shift+Z** and **Ctrl+Shift+X** jump from one to the next, **Ctrl+Shift+G** opens the output
  of the last one.

A click on the name of a saved file opens it. For the rules of a tiling window manager: the class of the window is
`wavelab-console`.

## Options

`wavelab-solver --help` lists the common ones. `--no-console` opens the window alone. The others open the window on a tab,
an example and a view; in the console, `tab`, `example` and `set` do the same.

```sh
wavelab-solver --tab smith --preset 3             # a Smith chart example, counted from 0
wavelab-solver --tab trans --preset 6 --time 2.5  # held at t = 2.5
wavelab-solver --tab ant --preset 11 --view wave  # steered array, wave map
wavelab-solver --tab field --preset 3 --view top  # its field in 3-D, from above
wavelab-solver --tab ultra --preset 18 --view 3-d --look golden --sun -150,14  # low warm sun
```

| Option | Does |
|---|---|
| `--demo NAME` | open a [demo](demos.md) |
| `--tab NAME` | open this tab: its name in the console, or the first letters of its title |
| `--preset N` | load an example of that tab, counted from 0; `example` in the console counts from 1 |
| `--time T` | hold the animations at this time |
| `--view NAME` | `3d` (waves), `parts` (line), `cuts`, `3d`, `wave` (antennas), `front`, `top`, `side`, `iso` (field), `beam`, `3-d`, `time`, `imag` (ultrasound), `scene`, `pattern`, `array`, `study` (acoustics) |
| `--cam YAW,PITCH` | camera in degrees (field, ultrasound 3-D) |
| `--layers LIST` | field: any of `slice,glyph,flow,shell,probe` |
| `--steer DEG` | ultrasound: beam angle in the x–z plane |
| `--set KEY=VALUE` | ultrasound: see [below](#named-values-of-the-ultrasound-views) |
| `--tool NAME` | Smith chart: tool, such as `compass` |
| `--theme dark\|light` | colours of the window |
| `--notation NAME` | see [Number notation](lab.md#number-notation); three letters will do |
| `--look NAME` | see [Render looks](lab.md#render-looks) |
| `--bg`, `--sun AZ,EL`, `--ambient 0–1` | change the look: background `white`, `theme`, `102030` or `102030,ffffff`; place of the sun; light from everywhere |
| `--bare on` | only the central view |

`--preset`, `--view` and `--set` act only on the tab that `--tab` names.

### Pictures

`picture` in the console saves the open tab. On the command line, `--shot FILE.png` saves a picture, prints the readout
and ends. Neither needs a window, a screen or a graphics card.

```sh
wavelab-solver --tab ultra --preset 18 --view 3-d --look paper --bare on \
        --size 420x320 --scale 6 --shot beam.png
```

`--size WxH` is in points; text is 10 to 13 points high. `--scale N` is pixels per point: text, lines and field maps are
computed at that resolution, not enlarged. `--time T` picks the instant, 0 if left out. `--font FILE.ttf` sets another
font.

### Named values of the ultrasound views

These short names work with `--set` only. In the console the same settings have the names in
[settings.md](settings.md#ultrasound-ultrasound). Switches take `on` or `off`.

| View | Keys |
|---|---|
| Beam | `pane=map\|plane\|array\|pattern\|along`, `show=wave\|db\|spl`, `range`, `contrast`, `reach` (mm), `full` (Pa at full colour), `bar=rel`, `rays`, `near`, `outline` |
| 3-D | `slices=xz+yz+xy`, `show=wave\|db`, `range`, `opacity`, `levels=3+6+12` (any dB), `surface`, `phase`, `fronts`, `path`, `board`, `frame`, `aim`, `keys`, `bar=rel`, `zoom` |
| Time domain | `at` (µs after the shot), `show=wave\|trail\|peak\|db`, `pane=map`, `obstacle`, `gain`, `cycles`, `hold`, `board`, `grid=fast\|normal\|fine` |
| Imaging | `method=sector\|planes\|total\|one\|slice`, `scene`, `map=heat\|grey`, `range`, `reach` (mm), `angle`, `cycles`, `band`, `snr`, `truth`, `ghosts`, `pane=map` |

## Where files are kept

| Folder | Holds |
|---|---|
| `~/.local/state/wavelab-solver/sessions` | the last 20 sessions for `restore`, and the copy in case of a crash |
| `~/.local/state/wavelab-solver/history` | the last 3000 lines you typed |
| `~/.cache/wavelab-solver` | NVIDIA's libraries, after `benchmark setup`: 0.9 GB |

You can delete all of them. `XDG_STATE_HOME` and `XDG_CACHE_HOME` move them, as for other programs. Projects, pictures
and logs go where you save them: a name without a folder means the folder that `folder` prints.
