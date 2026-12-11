#!/usr/bin/env bash
# Create or update a GitHub Release and upload its assets.
#
# The token comes from GITHUB_TOKEN, GH_TOKEN, or
# ~/.config/zigbee2mqtt-rs/github.env (a single GITHUB_TOKEN=... line).
# The file must not be group/world readable. Never commit the token.
#
# Usage:
#   tools/release/publish-github-release.sh \
#     --tag v0.1.2-rc1 \
#     --title "zigbee2mqtt-rs 0.1.2-rc1" \
#     --notes backups/20261211-rc1-deploy/release-notes-rc1.md \
#     --prerelease \
#     --asset backups/20261211-rc1-deploy/zigbee2mqtt-rs_0.1.2~rc1-r1_aarch64_cortex-a53.ipk \
#     --asset ...
#
# Re-running is safe: an existing release is updated and assets whose size and
# sha256 digest match are left untouched.
set -euo pipefail

API=${GITHUB_API_URL:-https://api.github.com}
UPLOAD=${GITHUB_UPLOAD_URL:-https://uploads.github.com}

die() { printf 'error: %s\n' "$*" >&2; exit 1; }
info() { printf '%s\n' "$*" >&2; }

token=${GITHUB_TOKEN:-${GH_TOKEN:-}}
config=${GITHUB_TOKEN_FILE:-$HOME/.config/zigbee2mqtt-rs/github.env}
if [ -z "$token" ] && [ -f "$config" ]; then
  mode=$(stat -c '%a' "$config")
  case "$mode" in
    600|400) ;;
    *) die "$config must be mode 600 (found $mode)" ;;
  esac
  while IFS='=' read -r key value; do
    [ "$key" = GITHUB_TOKEN ] || continue
    value=${value%$'\r'}
    value=${value%\"}; value=${value#\"}
    value=${value%\'}; value=${value#\'}
    token=$value
  done < "$config"
fi
[ -n "$token" ] || die "no GitHub token: set GITHUB_TOKEN or write $config with mode 600"

repo=${GITHUB_REPOSITORY:-}
if [ -z "$repo" ]; then
  remote=$(git remote get-url origin 2>/dev/null || true)
  case "$remote" in
    git@github.com:*) repo=${remote#git@github.com:}; repo=${repo%.git} ;;
    https://github.com/*) repo=${remote#https://github.com/}; repo=${repo%.git} ;;
    ssh://git@github.com/*) repo=${remote#ssh://git@github.com/}; repo=${repo%.git} ;;
    *) die "cannot derive the GitHub repository from origin; set GITHUB_REPOSITORY" ;;
  esac
fi
[ "$(printf '%s' "$repo" | grep -c '/')" -eq 1 ] || die "invalid repository '$repo'"

tag=
title=
notes=
prerelease=false
assets=()

while [ $# -gt 0 ]; do
  case "$1" in
    --tag) tag=${2:?}; shift 2 ;;
    --title) title=${2:?}; shift 2 ;;
    --notes) notes=${2:?}; shift 2 ;;
    --prerelease) prerelease=true; shift ;;
    --asset) assets+=("${2:?}"); shift 2 ;;
    -h|--help) sed -n '2,30p' "$0"; exit 0 ;;
    *) die "unknown argument: $1" ;;
  esac
done

[ -n "$tag" ] || die "--tag is required"
[ -n "$title" ] || title=$tag
[ -n "$notes" ] || die "--notes is required"
[ -f "$notes" ] || die "notes file not found: $notes"
for asset in "${assets[@]}"; do
  [ -f "$asset" ] || die "asset not found: $asset"
  case "$(basename "$asset")" in
    *~*) die "GitHub replaces '~' in asset names; rename $(basename "$asset") before uploading" ;;
  esac
done

auth=(-H "Authorization: Bearer $token" -H 'Accept: application/vnd.github+json' -H 'X-GitHub-Api-Version: 2022-11-28')

request() { # method url [json]
  local method=$1 url=$2 data=${3-} body code
  body=$(mktemp)
  if [ -n "$data" ]; then
    code=$(curl -sS -o "$body" -w '%{http_code}' -X "$method" \
      -H 'Content-Type: application/json' "${auth[@]}" --data "$data" "$url")
  else
    code=$(curl -sS -o "$body" -w '%{http_code}' -X "$method" "${auth[@]}" "$url")
  fi
  REQUEST_CODE=$code
  REQUEST_BODY=$(cat "$body")
  rm -f "$body"
}

api_error() {
  python3 -c 'import json,sys
try:
    d=json.loads(sys.stdin.read())
    print(d.get("message","unknown error"))
except Exception:
    print("unparsable response")' <<<"$REQUEST_BODY"
}

# Validate the token before touching the release.
request GET "$API/repos/$repo"
[ "$REQUEST_CODE" = 200 ] || die "token cannot read $repo: $(api_error)"

payload=$(python3 - "$tag" "$title" "$notes" "$prerelease" <<'PY'
import json, sys
tag, title, notes, pre = sys.argv[1:5]
print(json.dumps({
    "tag_name": tag,
    "name": title,
    "body": open(notes, encoding="utf-8").read(),
    "prerelease": pre == "true",
    "draft": False,
}))
PY
)

request GET "$API/repos/$repo/releases/tags/$tag"
if [ "$REQUEST_CODE" = 404 ]; then
  info "creating release $tag in $repo"
  request POST "$API/repos/$repo/releases" "$payload"
  [ "$REQUEST_CODE" = 201 ] || die "create failed ($REQUEST_CODE): $(api_error)"
elif [ "$REQUEST_CODE" = 200 ]; then
  release_id=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])' <<<"$REQUEST_BODY")
  info "updating release $tag (id $release_id)"
  update=$(python3 - "$tag" "$title" "$notes" "$prerelease" <<'PY'
import json, sys
tag, title, notes, pre = sys.argv[1:5]
print(json.dumps({
    "name": title,
    "body": open(notes, encoding="utf-8").read(),
    "prerelease": pre == "true",
    "draft": False,
}))
PY
)
  request PATCH "$API/repos/$repo/releases/$release_id" "$update"
  [ "$REQUEST_CODE" = 200 ] || die "update failed ($REQUEST_CODE): $(api_error)"
else
  die "release lookup failed ($REQUEST_CODE): $(api_error)"
fi

release_id=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["id"])' <<<"$REQUEST_BODY")
html_url=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["html_url"])' <<<"$REQUEST_BODY")
request GET "$API/repos/$repo/releases/$release_id/assets?per_page=100"
[ "$REQUEST_CODE" = 200 ] || die "asset list failed ($REQUEST_CODE): $(api_error)"
existing=$(mktemp)
printf '%s' "$REQUEST_BODY" > "$existing"

for asset in "${assets[@]}"; do
  name=$(basename "$asset")
  size=$(stat -c '%s' "$asset")
  sha=$(sha256sum "$asset" | cut -d' ' -f1)
  read -r asset_id remote_size remote_digest < <(python3 - "$existing" "$name" <<'PY'
import json, sys
assets = json.load(open(sys.argv[1]))
for item in assets:
    if item["name"] == sys.argv[2]:
        print(item["id"], item["size"], item.get("digest") or "-")
        break
else:
    print("- - -")
PY
)
  if [ "$asset_id" != "-" ]; then
    if [ "$remote_size" = "$size" ] && { [ "$remote_digest" = "sha256:$sha" ] || [ "$remote_digest" = "-" ]; }; then
      info "asset $name already present (size $size), skipping"
      continue
    fi
    info "replacing asset $name"
    request DELETE "$API/repos/$repo/releases/assets/$asset_id"
    [ "$REQUEST_CODE" = 204 ] || die "delete asset failed ($REQUEST_CODE): $(api_error)"
  fi
  info "uploading $name ($size bytes)"
  body=$(mktemp)
  code=$(curl -sS -o "$body" -w '%{http_code}' -X POST \
    "${auth[@]}" -H 'Content-Type: application/octet-stream' \
    --data-binary "@$asset" "$UPLOAD/repos/$repo/releases/$release_id/assets?name=$name")
  REQUEST_BODY=$(cat "$body")
  rm -f "$body"
  [ "$code" = 201 ] || die "upload of $name failed ($code): $(api_error)"
done

rm -f "$existing"
info "release: $html_url"
