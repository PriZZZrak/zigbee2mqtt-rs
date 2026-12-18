"""status: what is left to port, in one step (docs/device-porting-plan.md, sections 3 and 9).

Dumps herdsman's definitions (`js/dump.js`, unless --defs gives a dump), lists the blockers of
each definition without a script (`blockers`), sorts them into the plan's batches (`classify`)
and runs a dry batch (`batch` without --apply) over the definitions that translate. Prints:

* the definitions left per batch and per phase (the overview's "Left" column);
* the definitions that translate as they are: `identical` ones are ready for `batch --apply`;
* the blocker families, the libraries of named converters and extends (`bosch`, `tz`) and the
  blockers, ranked by how many definitions each blocks: `alone` counts those it is the only one
  of, so building it ports them.

OUT keeps defs.json, blockers.json (for `classify --models`) and the dry batch's scripts."""

import argparse
import collections
import json
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Callable, Iterable
from pathlib import Path

from ..dump import by_model, load
from ..paths import JS, node_path
from . import command, report
from .batch import dry_run
from .blockers import not_ported
from .classify import ORDER, families, family, grouped

# a named converter or extend: `converter namron.fromZigbee.x`, `extend MUTATED m.light`
NAMED = re.compile(r"^(?:converter|extend|value converter) (?:MUTATED )?(\w+)\.")


def add_parser(sub) -> None:
    p = command(sub, __doc__, run)
    p.add_argument("--defs", help="a dump to use instead of a fresh one (not $RHAIPORT_DEFS: it may be stale)")
    p.add_argument("--out", help="a scratch directory to keep (default: a temporary one)")
    p.add_argument("--no-compare", action="store_true", help="skip the dry batch (no cargo builds)")
    p.add_argument("--top", type=int, default=25, help="blockers to list (default 25)")
    p.add_argument("--json", action="store_true", help="everything as JSON")


def dump(path: Path) -> None:
    """Every device file's definitions (`DUMP_FILES=all node js/dump.js`) into `path`."""
    with open(path, "w") as f:
        r = subprocess.run(
            ["node", str(JS / "dump.js")],
            env={**os.environ, "DUMP_FILES": "all"},
            stdout=f,
            stderr=subprocess.PIPE,
            text=True,
        )
    if r.returncode:
        raise SystemExit(f"js/dump.js failed:\n{r.stderr}")


def herdsman_version() -> str:
    package = node_path() / "zigbee-herdsman-converters" / "package.json"
    return json.loads(package.read_text())["version"]


def ranked(left: dict[str, dict], keys: Callable[[dict], Iterable[str]]) -> list[tuple[str, int, int]]:
    """(key, alone, total) by total, then alone: how many definitions have the key, and how many
    have it as their only one."""
    total: collections.Counter[str] = collections.Counter()
    alone: collections.Counter[str] = collections.Counter()
    for v in left.values():
        ks = set(keys(v))
        total.update(ks)
        if len(ks) == 1:
            alone.update(ks)
    return sorted(((k, alone[k], n) for k, n in total.items()), key=lambda x: (-x[2], -x[1], x[0]))


def library(blocker: str) -> str:
    """The library a named converter or extend comes from (`namron`, `tz`), else the family."""
    m = NAMED.match(blocker)
    return m.group(1) if m else family(blocker)


def status(defs_file: Path, out: Path, compare: bool) -> dict:
    defs = load(defs_file)
    models = by_model(defs)
    left = not_ported(defs)
    (out / "blockers.json").write_text(json.dumps(left, indent=0))
    batches = grouped(left)
    phases = collections.Counter({b[0]: 0 for b in ORDER})
    for b, ms in batches.items():
        phases[b[0]] += len(ms)
    res: dict = {
        "herdsman_converters": herdsman_version(),
        "definitions": len(models),
        "ported": len(models) - len(left),
        "left": len(left),
        "batches": batches,
        "phases": dict(phases),
        "families": ranked(left, families),
        "libraries": ranked(left, lambda v: map(library, v["blockers"])),
        "blockers": ranked(left, lambda v: v["blockers"]),
    }
    if compare:
        # the definitions without blockers translate as a whole
        r = dry_run(models, sorted(m for m, v in left.items() if not v["blockers"]), out / "batch")
        res["translate"] = {
            "identical": r.models("identical"),
            "different": {x.model: x.detail.strip() for x in r.results if x.status == "different"},
            "uncompared": r.models("uncompared"),
            "invalid": r.invalid,
        }
    return res


def show(s: dict, top: int, out: Path | None) -> None:
    print(f"zigbee-herdsman-converters {s['herdsman_converters']}: {s['definitions']} definitions,")
    print(f"{s['ported']} ported, {s['left']} left")
    print("\nLeft by batch (docs/device-porting-plan.md, section 3):")
    for b, ms in s["batches"].items():
        print(f"  {b:4} {len(ms):4}" + (f"  {', '.join(ms)}" if 0 < len(ms) <= 4 else ""))
    print("  " + ", ".join(f"{p} {n}" for p, n in s["phases"].items()) + " by phase")
    if "translate" in s:
        t = s["translate"]
        print("\nTranslating as they are:")
        print(f"  identical  {len(t['identical']):3}  {' '.join(t['identical'])}")
        for k in ("different", "uncompared", "invalid"):
            print(f"  {k:10} {len(t[k]):3}  {' '.join(t[k])}")
    print("\nBlocker families: definitions blocked by it alone / in total")
    for k, alone, total in s["families"]:
        print(f"  {alone:4} {total:4}  {k}")
    print(f"\nLibraries (the first {top}; other blockers by family): definitions blocked alone / in total")
    for k, alone, total in s["libraries"][:top]:
        print(f"  {alone:4} {total:4}  {k}")
    print(f"\nBlockers (the first {top}): definitions blocked by it alone / in total")
    for k, alone, total in s["blockers"][:top]:
        print(f"  {alone:4} {total:4}  {k}")
    if out:
        print(f"\nIn {out}: defs.json, blockers.json (`classify {out}/blockers.json --models C4`), batch/")


def run(a: argparse.Namespace) -> None:
    with tempfile.TemporaryDirectory(prefix="rhaiport-status-") as tmp:
        out = Path(a.out or tmp).resolve()
        out.mkdir(parents=True, exist_ok=True)
        defs = Path(a.defs).resolve() if a.defs else out / "defs.json"
        if not a.defs:
            print("dumping herdsman's definitions ...", file=sys.stderr)
            dump(defs)
        s = status(defs, out, not a.no_compare)
        if a.json:
            report(s)
        else:
            show(s, a.top, out if a.out else None)
