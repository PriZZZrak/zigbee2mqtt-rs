"""batch: emit, validate and compare many definitions at once; copy only the identical ones.

Each model goes through the same steps as a hand port:

1. emit translates it into OUT/<brand>/ (skipped with the reason when something isn't translatable);
2. `zigbee2mqtt-rs validate` loads every emitted script (failures are reported and dropped);
3. cmp diffs it against herdsman-converters.

--apply copies the scripts that compare identical to crates/devices/definitions/<brand>/ (never overwriting a
script). Everything else stays in OUT for a look. Prints a JSON report."""

import argparse
import re
import shutil
import subprocess
from dataclasses import dataclass
from pathlib import Path

from ..dump import Definition, by_model, defs_path, load
from ..errors import Unsupported
from ..paths import DEVICES, ROOT, brand_folder
from ..translate import translate
from . import command, read_models, report
from .cmp import Result, compare_model
from .emit import write


def add_parser(sub) -> None:
    p = command(sub, __doc__, run)
    p.add_argument("models_file", help="one model per line (e.g. `node js/coverage.js --missing | cut -f2`)")
    p.add_argument("--out", required=True, help="a scratch directory (its scripts are deleted first)")
    p.add_argument("--apply", action="store_true", help="copy the identical scripts to crates/devices/definitions/")
    p.add_argument("--defs", help="the dump (default $RHAIPORT_DEFS)")


def scratch(out: Path) -> None:
    """Empties `out` of scripts: never crates/devices/definitions/ (where --apply copies to)."""
    if out.is_relative_to(DEVICES) or DEVICES.is_relative_to(out):
        raise SystemExit(f"--out {out}: a scratch directory outside {DEVICES}, not containing it")
    out.mkdir(parents=True, exist_ok=True)
    for f in out.rglob("*.rhai"):
        f.unlink()


def validate(out: Path) -> dict[str, list[str]]:
    """`zigbee2mqtt-rs validate` over `out`: {failed script: errors}."""
    r = subprocess.run(
        ["cargo", "run", "-q", "--bin", "zigbee2mqtt-rs", "--", "validate", str(out)],
        cwd=ROOT,
        capture_output=True,
        text=True,
    )
    invalid: dict[str, list[str]] = {}
    current = None
    # `ok   <path> [MODEL, ..]` / `FAIL <path>` + indented errors
    for line in r.stdout.splitlines():
        m = re.match(r"(ok|FAIL)\s+(\S+)", line)
        if m:
            current = m.group(2) if m.group(1) == "FAIL" else None
            if current:
                invalid[current] = []
        elif current and line.strip():
            invalid[current].append(line.strip())
    return invalid


@dataclass
class DryRun:
    """What a batch would copy: `files` (model -> script under OUT) that passed `validate`."""

    skipped: list[tuple[str, str]]
    invalid: dict[str, list[str]]
    files: dict[str, Path]
    results: list[Result]

    def models(self, status: str) -> list[str]:
        return sorted(r.model for r in self.results if r.status == status)


def dry_run(defs: dict[str, Definition], models: list[str], out: Path) -> DryRun:
    """Steps 1 to 3 into the scratch directory `out`."""
    scratch(out)
    skipped, files = [], {}
    for m in models:
        try:
            # into <out>/<brand>/ as under crates/devices/definitions/, so `import "local";` finds the vendor's base module
            script = translate(defs[m])
            files[m] = write(script, out / brand_folder(script.vendor)).relative_to(out)
        except Unsupported as e:
            skipped.append((m, str(e)))
    invalid = validate(out) if files else {}
    for path in invalid:
        Path(path).unlink()
    files = {m: f for m, f in files.items() if (out / f).exists()}
    return DryRun(skipped, invalid, files, [compare_model(defs[m], out) for m in files])


def run(a: argparse.Namespace) -> None:
    defs = by_model(load(defs_path(a.defs)))
    out = Path(a.out).resolve()
    models = read_models(a.models_file)
    missing = [m for m in models if m not in defs]
    if missing:
        raise SystemExit(f"not in the dump: {', '.join(missing)}")
    r = dry_run(defs, models, out)
    copied, exists = [], []
    if a.apply:
        for model in r.models("identical"):
            target = DEVICES / r.files[model]
            if target.exists():
                exists.append(str(target.relative_to(ROOT)))
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(out / r.files[model], target)
            copied.append(str(target.relative_to(ROOT)))
    report(
        {
            "skipped": r.skipped,
            "invalid": r.invalid,
            "different": {x.model: x.detail.strip() for x in r.results if x.status == "different"},
            "identical": r.models("identical"),
            "uncompared": r.models("uncompared"),
            "copied": copied,
            "exists": exists,
        }
    )
