#!/usr/bin/env bash
# Generates what the documentation site (docs/) renders from the sources, with cargo only (no
# node), so it can run where Rust is installed and the site be built elsewhere:
#
#   devices    docs/devices/devices.json: the device pages, from the bundled definitions
#   reference  docs/reference/settings.json: the settings reference, from the settings' doc
#              comments; docs/guide/help.txt: the command line of the getting started page
#
#   ci/docs-data.sh [devices|reference]...   all of them by default
#
# docs/package.json's `npm run devices` / `npm run reference` call it; the Jenkinsfile runs it on
# the Rust agent and hands the files to the site's build (ci/jenkins/docs-build.sh).
set -euo pipefail

cd "$(dirname "$0")/.."

parts=("$@")
if [[ ${#parts[@]} -eq 0 ]]; then
    parts=(devices reference)
fi
for part in "${parts[@]}"; do
    case $part in
        devices)
            cargo run --locked --bin print-definition -- --site docs/devices/devices.json ;;
        reference)
            cargo run --locked --bin print-definition -- --settings docs/reference/settings.json
            cargo run --locked --bin zigbee2mqtt-rs -- --help > docs/guide/help.txt ;;
        *) echo "usage: $0 [devices|reference]..." >&2; exit 1 ;;
    esac
done
