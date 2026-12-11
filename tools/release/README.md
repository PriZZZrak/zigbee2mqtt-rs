# GitHub release publishing

The `zigbee2mqtt-rs package` workflow now creates the GitHub Release for every
`v*` tag (the workflow already has `contents: write`), using curated notes from
`docs/releases/<tag>.md` when present and `--generate-notes` otherwise. It
uploads the ipk, `.meta`, source archive and `SHA256SUMS` after the signed feed
update.

`publish-github-release.sh` is the manual escape hatch: it creates or updates a
release for an existing tag, for example when the tag build ran before the
release step existed. The signed opkg feed is still updated by the package
workflow.

## One-time token setup

Create a fine-grained personal access token for `PriZZZrak/zigbee2mqtt-rs`:

- Repository access: only `PriZZZrak/zigbee2mqtt-rs`.
- Permissions: **Contents: Read and write** (Metadata is read-only and
  implicit). A classic token with the `repo` scope also works.

Run the interactive setup once (the token is not echoed):

```sh
tools/release/setup-github-token.sh
```

It stores the token outside the repository at
`~/.config/zigbee2mqtt-rs/github.env` with mode 600 and validates access to
the repository. To write the file by hand instead:

```sh
install -d -m 700 "$HOME/.config/zigbee2mqtt-rs"
(umask 077; printf 'GITHUB_TOKEN=%s\n' 'github_pat_…' \
  > "$HOME/.config/zigbee2mqtt-rs/github.env")
chmod 600 "$HOME/.config/zigbee2mqtt-rs/github.env"
```

Do not commit the token, paste it into tracked files, or add it to the router.
The script refuses a token file that is group/world readable. For CI, pass the
token as the `GITHUB_TOKEN` environment variable instead.

Verify the token and list the repository:

```sh
token=$(sed -n 's/^GITHUB_TOKEN=//p' "$HOME/.config/zigbee2mqtt-rs/github.env")
curl -fsS -H "Authorization: Bearer $token" \
  https://api.github.com/repos/PriZZZrak/zigbee2mqtt-rs >/dev/null \
  && echo token-ok
```

## Publishing

```sh
tools/release/publish-github-release.sh \
  --tag v0.1.2-rc1 \
  --title "zigbee2mqtt-rs 0.1.2-rc1" \
  --notes path/to/release-notes.md \
  --prerelease \
  --asset path/to/zigbee2mqtt-rs_0.1.2~rc1-r1_aarch64_cortex-a53.ipk \
  --asset path/to/zigbee2mqtt-rs_0.1.2~rc1-r1_aarch64_cortex-a53.ipk.meta \
  --asset path/to/zigbee2mqtt-rs_0.1.2~rc1-r1_aarch64_cortex-a53.source.tar.gz \
  --asset path/to/zigbee2mqtt-windfront_2.15.5_all.ipk \
  --asset path/to/SHA256SUMS
```

The script is idempotent: re-running updates the release body and replaces an
asset only when its size or sha256 digest differs. Release assets are expected
to be immutable once published; use a new tag for a behavior change.

GitHub rewrites `~` in asset names (it becomes `.`), so prerelease packages
named `0.1.2~rc1-r1` must be renamed to `0.1.2-rc1-r1` before upload. The tag
workflow does this automatically before generating `SHA256SUMS`; the manual
script refuses a `~` in an asset name. The package metadata and the signed feed
keep the `~` version.

## Validation

After publishing, check that the release page lists the same SHA-256 values as
the local `SHA256SUMS` and that the prerelease flag matches the tag
(`*-rc*` → prerelease).
