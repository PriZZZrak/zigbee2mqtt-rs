#!/bin/sh
# Run the full real-error differential: Node oracle, Rust replay, report.
#
# Usage:
#   tools/virtual-node/differential.sh <fixture.json> <out-dir> [artifact-dir]
#
# Requires the pinned upstream packages under .upstream/ (or set PACKAGE_ROOT /
# HERDSMAN_DIR) and a generated artifact (tools/artifact-generator/generate.js).
set -eu

fixture=${1:?fixture json}
out=${2:?output directory}
artifact=${3:-target/converter-artifact}
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
package=${PACKAGE_ROOT:-$root/.upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters}
herdsman=${HERDSMAN_DIR:-$root/.upstream/zigbee2mqtt/node_modules/zigbee-herdsman}
external=${EXTERNAL_CONVERTER:-$root/tools/bench/fixtures/external/L101Ze_z2m.js}

mkdir -p "$out"
node "$root/tools/virtual-node/run.mjs" \
	--fixture "$fixture" \
	--package "$package" \
	--external "$external" \
	--out "$out/node.json"
(
	cd "$root"
	cargo run -q -p z2m-rs --bin converter_differential -- \
		--fixture "$fixture" \
		--artifact "$artifact" \
		--herdsman "$herdsman" \
		--external "$external" \
		--out "$out/rust.json"
)
node "$root/tools/virtual-node/diff.mjs" "$out/rust.json" "$out/node.json" \
	--out "$out/report.json"
printf 'report: %s\n' "$out/report.json"
