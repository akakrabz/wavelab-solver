#!/usr/bin/env python3
"""Write docs/demos.md from the files in demos/ and their pictures.

    scripts/demos-doc.py [--check]

--check writes nothing and ends with 1 if docs/demos.md is out of date.
"""

import html
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PAGE = ROOT / "docs/demos.md"
# folder and title, in the order of the app's tabs
TABS = {
    "smith": "Smith chart",
    "waves": "Waves in media",
    "line": "Transmission line",
    "antennas": "Antennas",
    "field": "Field 3-D",
    "ultrasound": "Ultrasound",
    "acoustics": "Acoustics",
}
HEADER = ("# ", "# See: ", "# Why: ", "# Try: ")


def read(file):
    """Title, what to see, why, and what to try."""
    lines = file.read_text(encoding="utf-8").splitlines()
    words = []
    for i, start in enumerate(HEADER):
        line = lines[i] if i < len(lines) else ""
        text = line[len(start) :].strip()
        if not line.startswith(start) or not text:
            sys.exit(f"{file.relative_to(ROOT)}, line {i + 1}: it must be `{start}` and a text; got `{line}`")
        words.append(text)
    return words


def cell(tab, file):
    title, *words = (html.escape(t, quote=False) for t in read(file))
    see, why, change = (re.sub("`([^`]*)`", r"<code>\1</code>", t) for t in words)
    picture = f"img/demos/{tab}-{file.stem}.png"
    lines = ['<td width="50%" valign="top">']
    if (ROOT / "docs" / picture).exists():
        lines.append(f'<a href="../demos/{tab}/{file.name}"><img src="{picture}" alt="{html.escape(title)}"></a><br>')
    lines += [
        f"<b>{title}</b><br>",
        f"{see}<br>",
        f"<b>Why</b> {why}<br>",
        f"<b>Try</b> {change}<br>",
        f"<code>demo {file.stem}</code>",
        "</td>",
    ]
    return lines


def page():
    found = {tab: sorted((ROOT / "demos" / tab).glob("*.txt")) for tab in TABS}
    found = {tab: files for tab, files in found.items() if files}
    count = sum(map(len, found.values()))
    link = lambda title: re.sub(r"[^a-z0-9-]", "", title.lower().replace(" ", "-"))
    out = [
        "# Demos",
        "",
        "<!-- Made by scripts/demos-doc.py from the files in demos/. -->",
        "",
        f"{count} ready scenes, one picture each. Click a picture for its commands.",
        "",
        "- In the window: **Demos**, beside the File menu. The console says what to see, why it is so, and",
        "  what to try; **Next** and **Back** walk through all of them, **End demos** brings back what was open before.",
        "- In the console: `demo` lists them, `demo NAME` opens one, `demo next`, `demo random`, `demo commands`, `demo end`.",
        "- From the start: `wavelab-solver --demo NAME`.",
        "",
        " · ".join(f"[{TABS[tab]}](#{link(TABS[tab])}) ({len(files)})" for tab, files in found.items()),
    ]
    for tab, files in found.items():
        out += ["", f"## {TABS[tab]}", "", "<table>"]
        for i in range(0, len(files), 2):
            out.append("<tr>")
            for file in files[i : i + 2]:
                out += cell(tab, file)
            out.append("</tr>")
        out.append("</table>")
    return "\n".join(out) + "\n"


text = page()
if "--check" in sys.argv[1:]:
    old = PAGE.read_text(encoding="utf-8") if PAGE.exists() else ""
    if old != text:
        sys.exit("docs/demos.md is out of date: run scripts/demos-doc.py")
elif sys.argv[1:]:
    sys.exit(__doc__)
else:
    PAGE.write_text(text, encoding="utf-8")
    print(PAGE.relative_to(ROOT))
