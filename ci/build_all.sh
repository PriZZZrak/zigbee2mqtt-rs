#!/usr/bin/env bash
# Builds the Docker image for every architecture in ARCHES on this one machine and publishes the
# multi-arch image to every registry in IMAGES, as ci/build.sh does after one run per machine.
#
#   ./ci/build_all.sh [--no-push]
#
# The binaries are cross-compiled by ci/cross-build.sh to static musl executables
# (target/cross/bin/<arch>/zigbee2mqtt-rs), then each image is assembled from its binary by the Dockerfile's `prebuilt`
# stage (BINARY=prebuilt). Nothing runs emulated: the image is `scratch` plus files, and the
# assets stage runs on the build platform. Each image gets `<hash>-<arch>`, then `<hash>` and
# `latest` are (re)created from all of them, and `<version>` (Cargo.toml's, e.g. `0.9.1`) unless
# it already exists (ci/lib.sh). --no-push only builds the local images
# (`<first image>:<hash>-<arch>`).
#
# Override the targets with IMAGES="registry/a registry/b" (or IMAGE=... for a single one) and the
# architectures with ARCHES="amd64 arm64 armv7 armv6".
# Requires what ci/cross-build.sh does, `docker login` to every registry, and the buildx plugin.
set -euo pipefail

push=1
case "${1:-}" in
    "") ;;
    --no-push) push= ;;
    *) echo "usage: $0 [--no-push]" >&2; exit 1 ;;
esac

cd "$(dirname "$0")/.."
source ci/lib.sh

./ci/cross-build.sh

for arch in ${ARCHES}; do
    echo "Building $(local_tag "${arch}")"
    docker build --platform "$(docker_platform "${arch}")" --build-arg BINARY=prebuilt \
        --build-context "bin=${BIN_DIR}" -t "$(local_tag "${arch}")" .
done

if [[ -z "${push}" ]]; then
    echo "Built (not pushed): $(for arch in ${ARCHES}; do printf '%s ' "$(local_tag "${arch}")"; done)"
    exit 0
fi

for image in "${images[@]}"; do
    for arch in ${ARCHES}; do
        push_arch "${image}" "${arch}"
    done
    publish_manifest "${image}"
done
