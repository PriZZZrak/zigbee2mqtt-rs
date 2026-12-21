# Shared by the scripts of ci/: the cross-compiled binaries' directory, and (ci/build.sh,
# ci/build_all.sh) publishing per-architecture images and the
# multi-arch `<hash>`, `latest` and `<version>` manifests (`<version>`: the root package's version
# in Cargo.toml, e.g. `0.9.1`, created once and never overwritten). Source it after
# `set -euo pipefail` and `cd` to the repository root. Needs cargo, jq and docker buildx.
#
# Settings (environment):
#   IMAGES  the images to publish to, space separated (IMAGE=... for a single one)
#   ARCHES  the architectures a complete image has (docker naming: amd64, arm64; armv7 and
#           armv6 are docker's linux/arm/v7 and linux/arm/v6)

IMAGES="${IMAGES:-${IMAGE:-docker-registry-write.iotdomu.cz/founek2/zigbee2mqtt-rs docker.io/founek2/zigbee2mqtt-rs}}"
ARCHES="${ARCHES:-amd64 arm64 armv7 armv6}"
read -ra images <<<"${IMAGES}"

# ci/cross-build.sh's target directory: its own, so cross's containers don't share build scripts
# with the host's builds in ./target. CROSS_TARGET_DIR moves it to a directory that outlives the
# checkout (a CI cache, e.g. a persistent volume): a release then compiles only the workspace's
# crates, not its dependencies. Cargo locks it while building, so jobs may share it.
CROSS_TARGET_DIR="${CROSS_TARGET_DIR:-target/cross}"
# What the build leaves in the checkout (never in the shared cache, which another job may be
# writing): the binaries, bin/<arch>/zigbee2mqtt-rs, and the release's archives (dist/)
BIN_DIR=target/cross/bin
DIST_DIR=target/cross/dist

# The architecture of this machine (named as in ARCHES): the one whose binaries run here.
host_arch() {
    case "$(uname -m)" in
        x86_64) echo amd64 ;;
        aarch64|arm64) echo arm64 ;;
        armv7l) echo armv7 ;;
        armv6l) echo armv6 ;;
        *) echo "unsupported machine '$(uname -m)'" >&2; exit 1 ;;
    esac
}

# The docker platform of an architecture of ARCHES.
docker_platform() {
    case "$1" in
        armv7) echo linux/arm/v7 ;;
        armv6) echo linux/arm/v6 ;;
        *) echo "linux/$1" ;;
    esac
}

GIT_HASH="$(git rev-parse --short HEAD)"
VERSION="$(cargo metadata --no-deps --format-version 1 \
    | jq -r '.packages[] | select(.name == "zigbee2mqtt-rs") | .version')"
if [[ -z "${VERSION}" ]]; then
    echo "error: no version of the zigbee2mqtt-rs package in Cargo.toml" >&2
    exit 1
fi
if [[ -n "$(git status --porcelain)" ]]; then
    echo "warning: working tree is dirty, image ${GIT_HASH} will not match the commit" >&2
fi

# The local tag a build of ARCH gets before it is published.
local_tag() {
    echo "${images[0]}:${GIT_HASH}-$1"
}

# Pushes the local build of ARCH ($2) to IMAGE ($1) as `<hash>-<arch>`.
push_arch() {
    local image="$1" arch="$2"
    local built tag
    built="$(local_tag "${arch}")"
    tag="${image}:${GIT_HASH}-${arch}"
    if [[ "${tag}" != "${built}" ]]; then
        docker tag "${built}" "${tag}"
    fi
    echo "Pushing ${tag}"
    docker push "${tag}"
}

# Whether TAG ($1) is in the registry. Fails (exits) when the registry can't tell, so a tag that
# must not be overwritten isn't taken as missing.
tag_exists() {
    local out
    if out="$(docker buildx imagetools inspect "$1" 2>&1)"; then
        return 0
    elif grep -qi "not found" <<<"${out}"; then
        return 1
    fi
    echo "error: can't tell whether $1 exists:" >&2
    echo "${out}" >&2
    exit 1
}

# (Re)creates IMAGE's ($1) `<hash>` manifest from every `<hash>-<arch>` of ARCHES in the
# registry; once all of them are there (so these are always multi-arch) also `latest`, and
# `<version>` unless it already exists (a released version is never replaced).
publish_manifest() {
    local image="$1"
    local sources=() arch tag
    for arch in ${ARCHES}; do
        tag="${image}:${GIT_HASH}-${arch}"
        if docker buildx imagetools inspect "${tag}" >/dev/null 2>&1; then
            echo "Found ${tag}"
            sources+=("${tag}")
        else
            echo "Missing ${tag}, skipping"
        fi
    done

    if [[ ${#sources[@]} -eq 0 ]]; then
        echo "error: no ${image}:${GIT_HASH}-<arch> in the registry" >&2
        exit 1
    fi

    local tags=(-t "${image}:${GIT_HASH}") all_arches
    read -ra all_arches <<<"${ARCHES}"
    if [[ ${#sources[@]} -eq ${#all_arches[@]} ]]; then
        tags+=(-t "${image}:latest")
        echo "All architectures present, publishing ${image}:${GIT_HASH} and ${image}:latest"
        if tag_exists "${image}:${VERSION}"; then
            echo "${image}:${VERSION} already exists, left unchanged"
        else
            tags+=(-t "${image}:${VERSION}")
            echo "Publishing ${image}:${VERSION}"
        fi
    else
        echo "Not all architectures present (${ARCHES}), publishing ${image}:${GIT_HASH} only, latest unchanged"
    fi

    # assembled in the registry from the per-arch manifests, nothing is pulled
    docker buildx imagetools create "${tags[@]}" "${sources[@]}"
}
