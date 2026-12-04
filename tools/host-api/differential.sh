#!/bin/sh
# Differential replay for the converter host API families.
#
# The fixture exercises saveClusterAttributeKeyValue (Bitron configure),
# report (Schneider), writeStructured (Livolo) and zclCommand (generic
# zclcommand). Node and Rust must produce the same host calls.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
fixture="$root/tools/virtual-node/fixtures/host-api-families.json"
artifact=${ARTIFACT:-"$root/target/converter-artifact"}
upstream=${UPSTREAM:-"$root/.upstream/zigbee2mqtt/node_modules"}
out=${OUT:-"$root/target/host-api-differential"}
mkdir -p "$out"

node "$root/tools/virtual-node/run.mjs" \
	--fixture "$fixture" \
	--package "$upstream/zigbee-herdsman-converters" \
	--out "$out/node.json"

cargo run -q -p z2m-rs --bin converter_differential -- \
	--fixture "$fixture" \
	--artifact "$artifact" \
	--herdsman "$upstream/zigbee-herdsman" \
	--external "" \
	--out "$out/rust.json"

node "$root/tools/virtual-node/diff.mjs" "$out/rust.json" "$out/node.json" \
	--out "$out/report.json"
