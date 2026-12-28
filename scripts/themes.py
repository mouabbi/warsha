"""Writes crates/warsha-core/src/theme/collection.txt from the folder `ghostty` of
https://github.com/mbadolato/iTerm2-Color-Schemes (commit 76947939522a9f595f907b032e9afc0f9ccdd3d1).

Usage: python3 -I scripts/themes.py <folder ghostty> > crates/warsha-core/src/theme/collection.txt
Each line: name, tab, background, foreground and the 16 ANSI colours as RRGGBB without a gap.
"""

import re
import sys
from pathlib import Path

# Govi's presets have these names too.
OURS = "Paper Graphite Midnight Phosphor Nord Ember Snow Linen".split() + ["Tokyo Night"]

lines = []
for file in Path(sys.argv[1]).iterdir():
    colours = {}
    for line in file.read_text(encoding="utf-8").splitlines():
        key, _, value = (part.strip() for part in line.partition("="))
        if key == "palette":
            number, _, value = value.partition("=")
            key = int(number)
        colours[key] = value
    wanted = [colours[key] for key in ("background", "foreground", *range(16))]
    assert all(re.fullmatch("#[0-9a-fA-F]{6}", colour) for colour in wanted), file
    name = file.name.strip()
    assert name.isprintable(), file
    if name in OURS:
        name += " (iTerm2)"
    lines.append(name + "\t" + "".join(colour[1:].lower() for colour in wanted))
sys.stdout.reconfigure(encoding="utf-8", newline="\n")
print("\n".join(sorted(lines, key=lambda line: (line.split("\t")[0].casefold(), line))))
