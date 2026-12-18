"""draft: a starting point for hand ports: each script with what doesn't translate marked.

Writes OUT/<brand>/<model>.rhai: everything that translates, and in the place of each part that
doesn't (a converter, an extend, an expose, a datapoint, a meta key, a configure statement) a
gap, `// TODO(port): <reason>` with herdsman's source of it. The scripts stay valid Rhai, so
`zigbee2mqtt-rs validate` checks them (one that fails is reported and renamed to
`<model>.rhai.invalid`, so the directory still loads) and
`compare MODEL --dir OUT` shows what the gaps still change. Only into a scratch directory, never
crates/devices/definitions/: port the gaps, then move the script there (SKILL.md step 3).

Prints the drafts ({model: {"path", "gaps"}}), the definitions that couldn't be drafted at all
(`failed`, with the reason) and the scripts that failed to validate (`invalid`)."""

import argparse
from pathlib import Path

from ..dump import by_model, defs_path, load
from ..errors import Unsupported
from ..paths import brand_folder
from ..translate import translate
from . import command, out_dir, read_models, report
from .batch import scratch, validate
from .emit import write


def add_parser(sub) -> None:
    p = command(sub, __doc__, run)
    p.add_argument("models", nargs="*", help="models to draft")
    p.add_argument("--models-file", help="one model per line")
    p.add_argument("--out", help="a scratch directory, its scripts deleted first (default $RHAIPORT_OUT)")
    p.add_argument("--no-validate", action="store_true", help="skip `zigbee2mqtt-rs validate`")
    p.add_argument("--defs", help="the dump (default $RHAIPORT_DEFS)")


def run(a: argparse.Namespace) -> None:
    out = out_dir(a.out)
    if out is None:
        raise SystemExit("draft writes into a scratch directory: pass --out or set RHAIPORT_OUT")
    defs = by_model(load(defs_path(a.defs)))
    models = read_models(a.models_file) if a.models_file else a.models
    missing = [m for m in models if m not in defs]
    if missing:
        raise SystemExit(f"not in the dump: {', '.join(missing)}")
    scratch(out)
    drafts: dict[str, dict] = {}
    failed: dict[str, str] = {}
    for m in models:
        try:
            script = translate(defs[m], draft=True)
        except Unsupported as e:  # a part the draft can't leave out
            failed[m] = str(e)
            continue
        # into <out>/<brand>/, as under crates/devices/definitions/
        path: Path = write(script, out / brand_folder(script.vendor))
        gaps = script.text.count("// TODO(port): ")
        drafts[m] = {"path": str(path), "gaps": gaps}
    invalid = {} if a.no_validate else validate(out)
    for failed_path in invalid:
        Path(failed_path).rename(f"{failed_path}.invalid")
    report({"drafts": drafts, "failed": failed, "invalid": invalid})
