#!/bin/sh
# Stage the Corresponding Source for a public bridge IPK, at the checkout
# used to build that IPK. Run from the repository root.
set -eu
out=${1:?output archive}
version=${2:?package version}
if ! git diff --quiet HEAD --; then
	echo 'Build public packages from a clean source checkout.' >&2
	exit 1
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

stage="$work/zigbee2mqtt-rs-$version"
mkdir -p "$stage/upstream" "$stage/.cargo"
git archive HEAD | tar -xf - -C "$stage"
git rev-parse HEAD > "$stage/GIT_COMMIT"

(
	cd "$stage"
	cargo vendor --locked --versioned-dirs vendor > .cargo/config.toml
)

for project in zigbee-herdsman zigbee-herdsman-converters; do
	case "$project" in
		zigbee-herdsman) ref=c1a54e3d52858fa0055aeaf1cf74c3dac65e9811; key=zigbeeHerdsman ;;
		zigbee-herdsman-converters) ref=c18c32d94c77f683fa768618d1fd32b348fdd7b9; key=zigbeeHerdsmanConverters ;;
	esac
	archive="$stage/upstream/$project-$ref.tar.gz"
	curl -fsSL "https://codeload.github.com/Koenkk/$project/tar.gz/$ref" -o "$archive"
	tar -xOzf "$archive" "$project-$ref/package.json" > "$work/package.json"
	pinned=$(node -p 'require("./packaging/converter-release.json")[process.argv[1]]' "$key")
	actual=$(node -p 'require(process.argv[1]).version' "$work/package.json")
	if [ "$pinned" != "$actual" ]; then
		echo "$project source: expected $pinned, found $actual" >&2
		exit 1
	fi
done

tar -czf "$out" -C "$work" "zigbee2mqtt-rs-$version"
