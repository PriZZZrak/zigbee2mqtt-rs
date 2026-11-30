"""Check that a Git change keeps the two root README files in sync."""

import re
import subprocess
import sys
from pathlib import Path


READMES = ("README.md", "README.ru.md")
SWITCH = "[English](README.md) | [Русский](README.ru.md)"


def outline(name):
    text = Path(name).read_text(encoding="utf-8")
    if text.splitlines()[:3] != ["# zigbee2mqtt-rs", "", SWITCH]:
        sys.exit(f"{name}: missing language switch below the title")

    fence = r"^```([^\n]*)\n(.*?)^```[ \t]*$"
    code = re.findall(fence, text, re.M | re.S)
    prose = re.sub(fence, "", text, flags=re.M | re.S)
    headings = re.findall(r"^(#{1,6})[ \t]+\S", prose, re.M)
    links = re.findall(r"\[[^\]\n]+\]\(([^)\s]+)\)", prose)
    if len(headings) < 2:
        sys.exit(f"{name}: missing README sections")
    return headings, links, code


if len(sys.argv) != 2:
    sys.exit("Usage: python3 tools/docs/check-readmes.py <base-revision>")

for name in READMES:
    if not Path(name).is_file():
        sys.exit(f"Missing {name}")

changed = subprocess.check_output(
    ["git", "diff", "--name-only", "--no-renames", sys.argv[1], "--", *READMES],
    text=True,
).splitlines()
if len(changed) == 1:
    sys.exit(f"Update both README files in the same change (changed: {changed[0]})")

english, russian = map(outline, READMES)
for label, left, right in zip(("heading levels", "link targets", "code blocks"), english, russian):
    if left != right:
        sys.exit(f"README mismatch: {label}")

print("Bilingual README check passed")
