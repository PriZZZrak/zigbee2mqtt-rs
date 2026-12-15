#!/usr/bin/env bash
# Creates the GitHub release of a release tag of the main package (`zigbee2mqtt-rs-{version}`,
# pushed by ci/release.sh) with the notes of ci/release-notes.sh, and uploads the binaries
# ci/cross-build.sh built: `zigbee2mqtt-rs-{version}-linux-{arch}.tar.gz` (the binary, README and
# LICENSE) for each of ARCHES, and their `SHA256SUMS`. Run again on the same tag, it rewrites the
# notes and replaces the files.
#
#   ci/jenkins/github-release.sh [<tag>]   TAG_NAME by default (Jenkins)
#
# Needs GITHUB_TOKEN (a token allowed to write the repository's contents), curl and jq.
set -euo pipefail

cd "$(dirname "$0")/../.."
source ci/lib.sh

repo=founek2/zigbee2mqtt-rs
api=https://api.github.com/repos/$repo
tag=${1:-${TAG_NAME:?usage: $0 <tag> (or TAG_NAME)}}
version=${tag#zigbee2mqtt-rs-}
: "${GITHUB_TOKEN:?GITHUB_TOKEN is needed}"

# the notes need the previous release's tag and the commits since: a CI checkout may have
# neither (the repository is public, so no credentials)
if [[ "$(git rev-parse --is-shallow-repository)" == true ]]; then
    git fetch --quiet --unshallow "https://github.com/$repo.git"
fi
git fetch --quiet --tags --force "https://github.com/$repo.git"

# A GitHub API call: prints the response, fails on any status but 2xx.
github() {
    local out status url arg
    for arg in "$@"; do
        if [[ $arg == https://* ]]; then url=$arg; fi
    done
    out=$(mktemp)
    status=$(curl -sS -o "$out" -w '%{http_code}' \
        -H "Authorization: Bearer $GITHUB_TOKEN" \
        -H "Accept: application/vnd.github+json" \
        -H "X-GitHub-Api-Version: 2022-11-28" "$@")
    if [[ $status != 2* ]]; then
        echo "error: GitHub answered HTTP $status for $url:" >&2
        cat "$out" >&2
        rm -f "$out"
        return 1
    fi
    cat "$out"
    rm -f "$out"
}

# --- the files ---------------------------------------------------------------------------------
dist="${CROSS_TARGET_DIR}/dist/$version"
rm -rf "$dist"
mkdir -p "$dist"
assets=()
for arch in ${ARCHES}; do
    binary="${BIN_DIR}/${arch}/zigbee2mqtt-rs"
    [[ -x $binary ]] || { echo "error: $binary is missing, run ci/cross-build.sh" >&2; exit 1; }
    name="zigbee2mqtt-rs-$version-linux-$arch"
    mkdir -p "$dist/$name"
    cp "$binary" README.md LICENSE "$dist/$name/"
    tar -czf "$dist/$name.tar.gz" -C "$dist" "$name"
    rm -rf "${dist:?}/$name"
    assets+=("$name.tar.gz")
done
(cd "$dist" && sha256sum "${assets[@]}" > SHA256SUMS)
assets+=(SHA256SUMS)

# --- the release -------------------------------------------------------------------------------
release=$(jq -n --arg tag "$tag" --arg name "zigbee2mqtt-rs $version" \
    --arg body "$(ci/release-notes.sh "$tag")" '{tag_name: $tag, name: $name, body: $body}')
# 404 when there is none yet (the only expected failure)
if existing=$(github "$api/releases/tags/$tag" 2>/dev/null); then
    id=$(jq -r .id <<<"$existing")
    echo "Updating the release of $tag"
    response=$(github -X PATCH "$api/releases/$id" -d "$release")
else
    echo "Creating the release of $tag"
    response=$(github -X POST "$api/releases" -d "$release")
fi
id=$(jq -r .id <<<"$response")
upload_url=$(jq -r '.upload_url | sub("\\{.*\\}$"; "")' <<<"$response")

for asset in "${assets[@]}"; do
    # a file of the same name from an earlier run is replaced
    old=$(github "$api/releases/$id/assets?per_page=100" \
        | jq -r --arg name "$asset" '.[] | select(.name == $name) | .id')
    if [[ -n $old ]]; then
        github -X DELETE "$api/releases/assets/$old" >/dev/null
    fi
    echo "Uploading $asset"
    github -X POST "$upload_url?name=$asset" -H "Content-Type: application/octet-stream" \
        --data-binary "@$dist/$asset" >/dev/null
done
echo "Released: $(jq -r .html_url <<<"$response")"
