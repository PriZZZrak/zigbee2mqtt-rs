#!/usr/bin/env bash
# Generates what the documentation site (docs/) renders from the sources, with cargo only (no
# node), so it can run where Rust is installed and the site be built elsewhere:
#
#   devices    docs/devices/devices.json: the device pages, from the bundled definitions
#              (`zigbee2mqtt-rs print-definition --site`)
#   reference  docs/reference/settings.json: the settings reference, from the settings' doc
#              comments (`print-definition --settings`); docs/guide/help.txt: the command line of
#              the getting started page (`--help`)
#
#   ci/docs-data.sh [--prebuilt] [devices|reference]...   all of them by default
#
# With --prebuilt it runs the release binary ci/cross-build.sh left for this machine's
# architecture (target/cross/bin/<arch>/zigbee2mqtt-rs) instead of compiling a debug build.
#
# docs/package.json's `npm run devices` / `npm run reference` call it; the Jenkinsfile runs it on
# the Rust agent after the release build (--prebuilt) and hands the files to the site's build
# (ci/jenkins/docs-build.sh).
set -euo pipefail

cd "$(dirname "$0")/.."

# zigbee2mqtt-rs: `cargo run` by default, the cross-compiled one with --prebuilt.
run() {
    cargo run --locked --bin zigbee2mqtt-rs -- "$@"
}
if [[ ${1:-} == --prebuilt ]]; then
    shift
    source ci/lib.sh
    binary="${BIN_DIR}/$(host_arch)/zigbee2mqtt-rs"
    [[ -x $binary ]] || { echo "error: $binary is missing, run ci/cross-build.sh" >&2; exit 1; }
    run() {
        "$binary" "$@"
    }
fi

parts=("$@")
if [[ ${#parts[@]} -eq 0 ]]; then
    parts=(devices reference)
fi
for part in "${parts[@]}"; do
    case $part in
        devices)
            run print-definition --site docs/devices/devices.json ;;
        reference)
            run print-definition --settings docs/reference/settings.json
            run --help > docs/guide/help.txt ;;
        *) echo "usage: $0 [devices|reference]..." >&2; exit 1 ;;
    esac
done
