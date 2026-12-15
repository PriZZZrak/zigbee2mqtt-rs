#!/usr/bin/env bash
# Prints the GitHub release notes (Markdown) of a release tag of the main package
# (`zigbee2mqtt-rs-{version}`, pushed by ci/release.sh): the commits since the previous release
# tag grouped by their conventional-commit type, the crates released with it, how to install it
# and the comparison with the previous release. The release workflow (.github/workflows/release.yml)
# runs it; run it locally to preview the notes.
#
# Usage: ci/release-notes.sh <tag>   e.g. ci/release-notes.sh zigbee2mqtt-rs-0.12.0
set -euo pipefail

cd "$(dirname "$0")/.."

repo=https://github.com/founek2/zigbee2mqtt-rs
prefix=zigbee2mqtt-rs-
tag=${1:?usage: $0 <tag>}
if ! [[ $tag =~ ^${prefix}[0-9] ]]; then
    echo "not a release tag of the main package: $tag" >&2
    exit 1
fi
git rev-parse -q --verify "refs/tags/$tag" >/dev/null || { echo "no tag $tag" >&2; exit 1; }
version=${tag#"$prefix"}

# The release before this one: the highest version below it among the main package's tags.
previous=$(git tag -l "${prefix}[0-9]*" --sort=-v:refname \
    | awk -v t="$tag" 'found { print; exit } $0 == t { found = 1 }')
range=${previous:+$previous..}$tag

# Section of a commit subject `type(scope)!: text`; `!` or a `BREAKING CHANGE` footer is breaking.
declare -A sections=()
order=(breaking feat fix perf docs other)
declare -A titles=(
    [breaking]="⚠️ Breaking changes" [feat]="Features" [fix]="Fixes"
    [perf]="Performance" [docs]="Documentation" [other]="Other changes"
)
while IFS=$'\x1f' read -r -d $'\x1e' sha subject body; do
    sha=${sha#$'\n'}
    if [[ $subject =~ ^([a-z]+)(\(([^\)]*)\))?(!)?:[[:space:]]*(.*)$ ]]; then
        type=${BASH_REMATCH[1]} scope=${BASH_REMATCH[3]} bang=${BASH_REMATCH[4]} text=${BASH_REMATCH[5]}
    else
        type= scope= bang= text=$subject
    fi
    case $type in
        feat|fix|perf|docs) section=$type ;;
        *) section=other ;;
    esac
    if [ -n "$bang" ] || [[ $body == *"BREAKING CHANGE"* ]]; then section=breaking; fi
    line="- ${scope:+**$scope:** }$text ([${sha:0:7}]($repo/commit/$sha))"
    sections[$section]+="$line"$'\n'
done < <(git log --no-merges --format='%H%x1f%s%x1f%b%x1e' "$range")

echo "## Changes"
echo
any=
for s in "${order[@]}"; do
    [ -n "${sections[$s]:-}" ] || continue
    any=1
    echo "### ${titles[$s]}"
    echo
    printf '%s\n' "${sections[$s]}"
done
[ -n "$any" ] || { echo "No changes."; echo; }

# The crates ci/release.sh published and tagged on the same commit.
crates=$(git tag --points-at "$tag" | grep -v -xF "$tag" | grep "^${prefix}[a-z]" | sort || true)
if [ -n "$crates" ]; then
    echo "### Crates released with it"
    echo
    while read -r t; do
        name=${t%-*} ver=${t##*-}
        echo "- [\`$name\` $ver](https://crates.io/crates/$name/$ver)"
    done <<<"$crates"
    echo
fi

cat <<EOF
## Install

- Docker: \`docker.io/founek2/zigbee2mqtt-rs:$version\` (or \`:latest\`), in place of \`koenkk/zigbee2mqtt\`
- Cargo: \`cargo install zigbee2mqtt-rs --version $version --locked\`

Your zigbee2mqtt data directory is used as it is. See the [documentation](https://founek2.github.io/zigbee2mqtt-rs/).

EOF
if [ -n "$previous" ]; then
    echo "**Full changelog**: [${previous#"$prefix"}...$version]($repo/compare/$previous...$tag)"
else
    echo "**Full changelog**: [$version]($repo/commits/$tag)"
fi
