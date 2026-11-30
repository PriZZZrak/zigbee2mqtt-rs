#!/bin/sh
# Positive and negative Virtual Node differential self-test.
#
# Usage: tools/virtual-node/selftest.sh [out-dir] [artifact-dir]
#
# Produces:
#   positive-report.json  — expected MATCH
#   negative-report.json  — expected DIFF at result.temperature
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
out=${1:-/tmp/z2m-virtual-node-selftest}
artifact=${2:-target/converter-artifact}
package=${PACKAGE_ROOT:-$root/.upstream/zigbee2mqtt/node_modules/zigbee-herdsman-converters}
herdsman=${HERDSMAN_DIR:-$root/.upstream/zigbee2mqtt/node_modules/zigbee-herdsman}
external=${EXTERNAL_CONVERTER:-$root/tools/bench/fixtures/external/L101Ze_z2m.js}
fixture=$root/tools/virtual-node/fixtures/sz-t04-lytko.json

mkdir -p "$out"
node "$root/tools/virtual-node/run.mjs" \
	--fixture "$fixture" --package "$package" --external "$external" \
	--out "$out/node.json"
(
	cd "$root"
	cargo run -q -p z2m-rs --bin converter_differential -- \
		--fixture "$fixture" --artifact "$artifact" --herdsman "$herdsman" \
		--external "$external" --out "$out/rust.json"
)
node "$root/tools/virtual-node/diff.mjs" "$out/rust.json" "$out/node.json" \
	--out "$out/positive-report.json"
node - "$out/node.json" "$out/node-negative.json" <<'NODE'
const fs = require("node:fs");
const source = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
const target = source.cases.find((entry) => entry.id === "sz-t04-report");
if (!target) throw new Error("sz-t04-report missing");
target.result.temperature = Number(target.result.temperature) + 0.1;
target.published[0].temperature = target.result.temperature;
fs.writeFileSync(process.argv[3], `${JSON.stringify(source, null, 2)}\n`);
NODE
if node "$root/tools/virtual-node/diff.mjs" "$out/rust.json" \
	"$out/node-negative.json" --out "$out/negative-report.json"; then
	echo "negative differential unexpectedly matched" >&2
	exit 1
fi
node - "$out/negative-report.json" <<'NODE'
const fs = require("node:fs");
const report = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
if (report.verdict !== "DIFF") throw new Error(`expected DIFF, got ${report.verdict}`);
const paths = report.differences.map((entry) => entry.path);
if (!paths.some((path) => path.includes("result.temperature"))) {
  throw new Error(`temperature difference missing: ${JSON.stringify(paths)}`);
}
console.log(JSON.stringify({
  positive: "MATCH",
  negative: report.verdict,
  negativeDifference: paths.find((path) => path.includes("result.temperature")),
  negativeDifferences: paths.length,
}));
NODE
printf 'reports: %s\n' "$out"
