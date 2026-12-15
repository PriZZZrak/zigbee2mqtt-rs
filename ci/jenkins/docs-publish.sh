#!/usr/bin/env bash
# Publishes the documentation site ci/jenkins/docs-build.sh built (docs/.vitepress/dist) to
# GitHub Pages: replaces the `gh-pages` branch with one commit holding the site. The repository's
# Pages setting deploys that branch (Settings → Pages → Source: Deploy from a branch, gh-pages,
# / (root)) to https://founek2.github.io/zigbee2mqtt-rs/.
#
#   ci/jenkins/docs-publish.sh [<tag>]   TAG_NAME by default (Jenkins), named in the commit
#
# Needs GITHUB_TOKEN (a token allowed to write the repository's contents) and git.
set -euo pipefail

cd "$(dirname "$0")/../.."

repo=founek2/zigbee2mqtt-rs
site=docs/.vitepress/dist
ref=${1:-${TAG_NAME:-$(git rev-parse --short HEAD)}}
: "${GITHUB_TOKEN:?GITHUB_TOKEN is needed}"
[[ -f $site/index.html ]] || { echo "error: no site in $site, run ci/jenkins/docs-build.sh" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp -r "$site/." "$work/"
# served as it is: no Jekyll processing (it would drop files starting with `_`)
touch "$work/.nojekyll"

cd "$work"
git init --quiet --initial-branch=gh-pages
git add --all
git -c user.name="Jenkins" -c user.email="jenkins@users.noreply.github.com" \
    commit --quiet -m "docs: site of $ref"
# the token in a header, so it never shows in a URL or the log
auth=$(printf 'x-access-token:%s' "$GITHUB_TOKEN" | base64 -w0)
git -c http.extraHeader="Authorization: Basic $auth" \
    push --quiet --force "https://github.com/$repo.git" gh-pages
echo "Published the site of $ref to gh-pages"
