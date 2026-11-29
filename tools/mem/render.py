#!/usr/bin/env python3
"""Render MEM-001 JSONL samples as a Markdown table and an SVG chart.

Stdlib only; no plotting dependency. Usage:
  python3 tools/mem/render.py target/mem-001/replay.jsonl target/mem-001
"""

import json
import sys
from pathlib import Path


def load(path):
    rows = []
    for line in Path(path).read_text().splitlines():
        line = line.strip()
        if line:
            rows.append(json.loads(line))
    return rows


def graph(rows, key, path, title, colour):
    points = [
        (r["iteration"], r[key] / 1024.0)
        for r in rows
        if r.get("phase") == "replay" and r.get(key) is not None
    ]
    if len(points) < 2:
        return
    width, height, left, top, bottom = 720, 220, 60, 20, 35
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    xmin, xmax = min(xs), max(xs)
    ymin, ymax = min(ys), max(ys)
    if ymax == ymin:
        ymax = ymin + 1
    span_x = max(1, xmax - xmin)
    span_y = max(1e-9, ymax - ymin)
    coords = []
    for x, y in points:
        px = left + (x - xmin) / span_x * (width - left - 20)
        py = top + (1 - (y - ymin) / span_y) * (height - top - bottom)
        coords.append(f"{px:.1f},{py:.1f}")
    labels = "".join(
        f'<text x="8" y="{top + i * (height - top - bottom) / 4:.1f}" '
        f'font-size="10" fill="#444">{ymax - i * span_y / 4:.1f}</text>'
        for i in range(5)
    )
    svg = f'''<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">
<text x="{left}" y="14" font-size="12" fill="#222">{title} (MiB)</text>
{labels}
<line x1="{left}" y1="{height - bottom}" x2="{width - 20}" y2="{height - bottom}" stroke="#bbb"/>
<polyline fill="none" stroke="{colour}" stroke-width="2" points="{' '.join(coords)}"/>
<text x="{width - 180}" y="{height - 8}" font-size="10" fill="#444">iteration {xmin}..{xmax}</text>
</svg>'''
    Path(path).write_text(svg)


def main():
    source = Path(sys.argv[1])
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    rows = load(source)
    replay = [r for r in rows if r.get("phase") in {"replay", "idle"}]
    lines = [
        "| pass | phase | iteration | RSS MiB | VmSize MiB | Rust live MiB | JS heap MiB | anon MiB | pending | timers | GC |",
        "|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for r in replay:
        lines.append(
            "| {pass} | {phase} | {iteration} | {rss:.1f} | {vm:.1f} | {rust} | {heap} | {anon:.1f} | {pending} | {timers} | {gc} |".format(
                **r,
                rss=(r.get("rss_kb") or 0) / 1024.0,
                vm=(r.get("vm_kb") or 0) / 1024.0,
                rust=(
                    f'{r["rust_alloc_live_bytes"] / 1048576.0:.1f}'
                    if r.get("rust_alloc_live_bytes") is not None
                    else "-"
                ),
                heap=(
                    f'{r["js_heap_live_bytes"] / 1048576.0:.1f}'
                    if r.get("js_heap_live_bytes") is not None
                    else "-"
                ),
                anon=(r.get("anonymous_kb") or 0) / 1024.0,
                pending=r.get("pending_jobs", "-"),
                timers=r.get("active_timers", "-"),
                gc=r.get("gc_collections", "-"),
            )
        )
    Path(out / "table.md").write_text("\n".join(lines) + "\n")
    graph(rows, "rss_kb", out / "rss.svg", "RSS", "#1f77b4")
    graph(rows, "vm_kb", out / "vmsize.svg", "VmSize", "#ff7f0e")
    heap_rows = [dict(r, heap_kb=(r.get("js_heap_live_bytes") or 0) / 1024.0) for r in rows]
    graph(heap_rows, "heap_kb", out / "jsheap.svg", "JS heap live", "#2ca02c")
    print(f"wrote {out/'table.md'} and charts")


if __name__ == "__main__":
    main()
