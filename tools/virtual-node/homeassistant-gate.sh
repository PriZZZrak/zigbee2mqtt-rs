#!/bin/sh
# Home Assistant discovery gate.
#
# Regenerates (or verifies) the upstream golden fixture and runs the Rust
# full-payload comparison. Requires the pinned `.upstream/zigbee2mqtt` tree and
# the local tsx toolchain for --update/--check; the Rust test itself needs
# neither.
#
# Usage:
#   tools/virtual-node/homeassistant-gate.sh            # run the golden test
#   tools/virtual-node/homeassistant-gate.sh --update   # regenerate golden
#   tools/virtual-node/homeassistant-gate.sh --check    # golden is current
#   tools/virtual-node/homeassistant-gate.sh --live retained.txt
#
# `--live` compares the pinned upstream output for the real Lytko/SZ-T04
# fixture with a `mosquitto_sub -v -t 'homeassistant/#'` capture.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
tsx=${TSX:-tsx}
fixture="$root/tools/virtual-node/fixtures/homeassistant-golden.json"
golden="$root/crates/z2m-rs/tests/fixtures/homeassistant-golden.json"
oracle="$root/tools/virtual-node/homeassistant-oracle.mjs"
tsconfig="$root/.upstream/zigbee2mqtt/tsconfig.json"

generate() {
	out=$1
	(cd "$root" && "$tsx" --tsconfig "$tsconfig" "$oracle" \
		--fixture "$fixture" \
		--coordinator 0x00124b0024c16b95 \
		--out "$out" >/dev/null)
}

case "${1:-}" in
--update)
	generate "$golden"
	printf 'updated %s\n' "$golden"
	;;
--check)
	tmp=$(mktemp)
	trap 'rm -f "$tmp"' EXIT
	generate "$tmp"
	if ! cmp -s "$tmp" "$golden"; then
		printf 'golden fixture is stale; run %s --update\n' "$0" >&2
		exit 1
	fi
	printf 'golden fixture is current\n'
	;;
--live)
	retained=${2:?retained topic dump}
	tmp=$(mktemp)
	trap 'rm -f "$tmp"' EXIT
	(cd "$root" && "$tsx" --tsconfig "$tsconfig" "$oracle" \
		--fixture "$root/tools/virtual-node/fixtures/homeassistant-multi-endpoint.json" \
		--out "$tmp" >/dev/null)
	node "$root/tools/virtual-node/homeassistant-compare.mjs" "$tmp" "$retained" --json
	;;
"")
	(cd "$root" && cargo test -p z2m-rs --test homeassistant upstream_golden_payloads_match)
	;;
*)
	printf 'usage: %s [--update|--check|--live retained.txt]\n' "$0" >&2
	exit 2
	;;
esac
