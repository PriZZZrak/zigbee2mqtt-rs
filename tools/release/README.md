# GitHub release publishing

`publish-github-release.sh` creates a GitHub Release for an existing tag and
uploads the verified package assets. The signed opkg feed is updated by the
package workflow; this script covers the GitHub Release page only.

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

## Validation

After publishing, check that the release page lists the same SHA-256 values as
the local `SHA256SUMS` and that the prerelease flag matches the tag
(`*-rc*` → prerelease).
