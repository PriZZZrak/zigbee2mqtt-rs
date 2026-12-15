// What the site was built from: the release tag ci/jenkins/docs-build.sh passes in `DOCS_REF`
// (`zigbee2mqtt-rs-0.12.0`, pushed by ci/release.sh), or the working tree otherwise.

import fs from 'node:fs'

export const repo = 'https://github.com/founek2/zigbee2mqtt-rs'

const tagPrefix = 'zigbee2mqtt-rs-'

/** The main package's version in Cargo.toml (the `[package]` table's `version`). */
function cargoVersion(): string {
  const toml = fs.readFileSync(new URL('../../Cargo.toml', import.meta.url), 'utf8')
  const pkg = toml.slice(toml.indexOf('\n[package]'))
  const version = /^version\s*=\s*"([^"]+)"/m.exec(pkg)?.[1]
  if (!version) throw new Error('no [package] version in Cargo.toml')
  return version
}

const env = process.env.DOCS_REF ?? ''
const tag = /^zigbee2mqtt-rs-\d/.test(env) ? env : undefined

/** The git ref links into the repository point at: the release tag, or `main`. */
export const ref = tag ?? 'main'

/** Shown in the nav bar: `v0.12.0` for a release, `v0.12.0 (dev)` for any other build. */
export const versionLabel = tag ? `v${tag.slice(tagPrefix.length)}` : `v${cargoVersion()} (dev)`

/** Where the version in the nav bar links to: the tag's files, or main's. */
export const versionLink = `${repo}/tree/${ref}`

/** A file or directory (`crates/devices/`, `README.md`) of the repository at `ref`. */
export function repoLink(inRepo: string, hash?: string): string {
  const kind = inRepo.endsWith('/') ? 'tree' : 'blob'
  return `${repo}/${kind}/${ref}/${inRepo.replace(/\/$/, '')}${hash ? `#${hash}` : ''}`
}
