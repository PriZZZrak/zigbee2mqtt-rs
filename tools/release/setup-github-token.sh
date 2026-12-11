#!/usr/bin/env bash
# Store a GitHub token for release publishing, once.
#
#   tools/release/setup-github-token.sh
#
# The token is read without echo, written to
# ~/.config/zigbee2mqtt-rs/github.env with mode 600, and validated against the
# repository. Override the location with GITHUB_TOKEN_FILE.
set -euo pipefail

repo=${GITHUB_REPOSITORY:-PriZZZrak/zigbee2mqtt-rs}
config=${GITHUB_TOKEN_FILE:-$HOME/.config/zigbee2mqtt-rs/github.env}

install -d -m 700 "$(dirname "$config")"
printf 'GitHub token for %s (input hidden): ' "$repo" >&2
IFS= read -r -s token || true
printf '\n' >&2
[ -n "${token:-}" ] || { echo "error: empty token" >&2; exit 1; }

(umask 077; printf 'GITHUB_TOKEN=%s\n' "$token" > "$config")
chmod 600 "$config"
unset token
echo "saved $config (mode 600)"

token=$(sed -n 's/^GITHUB_TOKEN=//p' "$config")
code=$(curl -sS -o /dev/null -w '%{http_code}' \
  -H "Authorization: Bearer $token" \
  -H 'Accept: application/vnd.github+json' \
  "https://api.github.com/repos/$repo")
if [ "$code" = 200 ]; then
  echo "token-ok: can read $repo"
else
  echo "error: token check returned HTTP $code; replace $config" >&2
  exit 1
fi
