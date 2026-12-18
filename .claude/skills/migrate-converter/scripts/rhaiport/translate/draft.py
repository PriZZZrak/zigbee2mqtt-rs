"""Drafts: in a draft (`translating(defn, draft=True)`), a part that doesn't translate becomes a
gap marked `// TODO(port): <reason>` with herdsman's source of it, in the place the part would
take, instead of failing the whole definition. The script stays valid Rhai, so `validate` and
`compare` run on it and show what the gaps still change."""

import json
from collections.abc import Callable
from typing import Any, TypeVar

from ..errors import Unsupported
from .context import current

MARK = "TODO(port)"
T = TypeVar("T")


def drafting() -> bool:
    """Whether the definition being translated is a draft (no outside of a translation)."""
    try:
        return current().draft
    except LookupError:
        return False


def js_source(v: Any) -> str:
    """A dumped value as herdsman's JavaScript, roughly: functions as their source."""
    if isinstance(v, dict):
        if set(v) == {"fn"}:
            return str(v["fn"])
        return "{ " + ", ".join(f"{k}: {js_source(x)}" for k, x in v.items()) + " }"
    if isinstance(v, list):
        return "[" + ", ".join(js_source(x) for x in v) + "]"
    return json.dumps(v)


def gap(reason: str, source: str | None = None) -> str:
    """A marked gap: Rhai comment lines (an item of any list, or a configure step), counted."""
    current().gaps += 1
    lines = [f"// {MARK}: {' '.join(reason.split())[:120]}"]
    for line in dedent(source or "").splitlines():
        lines.append(f"// | {line}".rstrip())
    return "\n".join(lines)


def is_gap(item: object) -> bool:
    return isinstance(item, str) and item.startswith("//")


def attempt(f: Callable[[], T], source: str | None = None, reason: str | None = None) -> T | str:
    """`f()`; in a draft, an Unsupported becomes a gap with `source` (and `reason` in place of
    the error's)."""
    if not drafting():
        return f()
    try:
        return f()
    except Unsupported as e:
        return gap(reason or str(e), source)


def dedent(src: str) -> str:
    """herdsman's source with the indentation of its continuation lines removed (the first line
    of a dumped function starts at column 0, the rest keep the device file's indentation)."""
    lines = src.splitlines()
    rest = [x for x in lines[1:] if x.strip()]
    cut = min((len(x) - len(x.lstrip()) for x in rest), default=0)
    if lines and lines[-1].strip() in ("}", "})", "};", "]") and rest:
        # the closing line belongs one level out of the body
        cut = min(cut, len(lines[-1]) - len(lines[-1].lstrip()))
    return "\n".join([lines[0], *(x[cut:] for x in lines[1:])]) if lines else ""


def unsupported(reason: str, source: str | None = None) -> str:
    """Unsupported(reason); in a draft, a gap."""
    if not drafting():
        raise Unsupported(reason)
    return gap(reason, source)
