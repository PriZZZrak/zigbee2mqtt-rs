#!/usr/bin/env bash
# Cross-compiles the static release binary for every architecture in ARCHES (docker naming:
# amd64, arm64) with cross (https://github.com/cross-rs/cross), into
# target/cross/bin/<arch>/zigbee2mqtt-rs: the `bin` build context of the Dockerfile's `prebuilt`
# stage (ci/build_all.sh) and the binaries of the GitHub release (ci/jenkins/github-release.sh).
# ci/docs-data.sh --prebuilt generates the documentation's data with the one of this machine's
# architecture instead of compiling a debug build.
# A second run on the same commit finds everything built and only copies the binaries again.
#
#   ./ci/cross-build.sh
#
# Requires cross (`cargo install cross --git https://github.com/cross-rs/cross`) with docker or
# podman for its build containers.
set -euo pipefail

cd "$(dirname "$0")/.."
source ci/lib.sh

if ! command -v cross >/dev/null; then
    echo "cross is missing: cargo install cross --git https://github.com/cross-rs/cross" >&2
    exit 1
fi

# The Rust target of a docker architecture.
rust_target() {
    case "$1" in
        amd64) echo x86_64-unknown-linux-musl ;;
        arm64) echo aarch64-unknown-linux-musl ;;
        *) echo "unsupported architecture '$1'" >&2; exit 1 ;;
    esac
}

for arch in ${ARCHES}; do
    target="$(rust_target "${arch}")"
    echo "Compiling ${target}"
    # the release settings of the Dockerfile's `build` stage
    cross build --release --locked --target "${target}" --target-dir "${CROSS_TARGET_DIR}" \
        --bin zigbee2mqtt-rs \
        --config profile.release.lto=true \
        --config profile.release.codegen-units=1 \
        --config 'profile.release.opt-level="s"' \
        --config profile.release.strip=true
    binary="${CROSS_TARGET_DIR}/${target}/release/zigbee2mqtt-rs"
    # musl links statically; fail on any shared library dependency (scratch has none)
    if readelf -d "${binary}" | grep -q '(NEEDED)'; then
        echo "error: ${binary} is not static" >&2
        exit 1
    fi
    mkdir -p "${BIN_DIR}/${arch}"
    cp "${binary}" "${BIN_DIR}/${arch}/zigbee2mqtt-rs"
done
