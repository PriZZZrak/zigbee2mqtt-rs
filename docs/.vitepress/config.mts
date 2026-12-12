import path from 'node:path'
import { defineConfig } from 'vitepress'

const repo = 'https://github.com/founek2/zigbee2mqtt-rs'

/** Pages of docs/ that are working notes, not part of the site. */
const internal = [
  'architecture.md',
  'device-porting-plan.md',
  'matter-plan.md',
  'migration.md',
  'notes/**',
  // hand-written notes of a device, shown on its page
  'devices/notes/**',
]

/** True when `file` (relative to docs/) is a page of the site. */
function isPage(file: string): boolean {
  if (!file.endsWith('.md')) return false
  return !internal.some((p) =>
    p.endsWith('/**') ? file.startsWith(p.slice(0, -2)) : file === p,
  )
}

/**
 * Relative links to what is not a page of the site (code, the skills, internal notes, data
 * files) go to GitHub, so the Markdown keeps links that work when it is read in the repository.
 */
function githubLink(href: string, page: string): string | undefined {
  if (/^([a-z]+:|#|\/)/i.test(href)) return undefined
  const [target, hash] = href.split('#')
  if (!target) return undefined
  const resolved = path.posix.normalize(path.posix.join(path.posix.dirname(page), target))
  const outside = resolved.startsWith('../')
  if (!outside && isPage(resolved)) return undefined
  const inRepo = outside ? resolved.slice(3) : `docs/${resolved}`
  const kind = target.endsWith('/') ? 'tree' : 'blob'
  return `${repo}/${kind}/main/${inRepo.replace(/\/$/, '')}${hash ? `#${hash}` : ''}`
}

export default defineConfig({
  title: 'zigbee2mqtt-rs',
  description: 'zigbee2mqtt in Rust: the same MQTT and WebSocket API in a single small binary',
  base: '/zigbee2mqtt-rs/',
  // VitePress doesn't prefix `head` links with `base`
  head: [
    ['link', { rel: 'icon', href: '/zigbee2mqtt-rs/favicon.ico', sizes: '16x16 32x32 48x48' }],
    ['link', { rel: 'icon', type: 'image/png', href: '/zigbee2mqtt-rs/icon-192.png', sizes: '192x192' }],
    ['link', { rel: 'apple-touch-icon', href: '/zigbee2mqtt-rs/apple-touch-icon.png' }],
  ],
  cleanUrls: true,
  // the hash map of every page (4000+ device pages) in one cached file, not inlined in each page
  metaChunk: true,
  srcExclude: internal,
  // the device list is one large page
  vite: { build: { chunkSizeWarningLimit: 2000 } },

  markdown: {
    // Shiki has no Rhai grammar; Rust's is close enough
    languageAlias: { rhai: 'rust' },
    config(md) {
      const render = md.renderer.rules.link_open
      md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
        const token = tokens[idx]
        const href = token.attrGet('href')
        const github = href ? githubLink(href, env.relativePath) : undefined
        if (github) {
          token.attrSet('href', github)
          token.attrSet('target', '_blank')
          token.attrSet('rel', 'noreferrer')
        }
        return render ? render(tokens, idx, options, env, self) : self.renderToken(tokens, idx, options)
      }
    },
  },

  themeConfig: {
    nav: [
      { text: 'Guide', link: '/guide/getting-started' },
      { text: 'Devices', link: '/devices/' },
      { text: 'Reference', link: '/reference/compatibility' },
    ],
    sidebar: [
      {
        text: 'Guide',
        items: [
          { text: 'Getting started', link: '/guide/getting-started' },
          { text: 'Docker', link: '/guide/docker' },
          { text: 'Coordinators', link: '/guide/coordinators' },
          { text: 'Configuration', link: '/guide/configuration' },
          { text: 'OTA updates', link: '/guide/ota' },
          { text: 'Home Assistant', link: '/guide/home-assistant' },
        ],
      },
      {
        text: 'Devices',
        items: [
          { text: 'Supported devices', link: '/devices/' },
          { text: 'Support new devices', link: '/device-support/support-new-devices' },
          { text: 'Device script API', link: '/device-support/script-api' },
        ],
      },
      {
        text: 'Reference',
        items: [
          { text: 'Compatibility', link: '/reference/compatibility' },
          { text: 'MQTT / WebSocket API', link: '/reference/api' },
        ],
      },
      {
        text: 'Development',
        items: [{ text: 'Code layout', link: '/development/code-layout' }],
      },
    ],
    socialLinks: [{ icon: 'github', link: repo }],
    editLink: {
      pattern: `${repo}/edit/main/docs/:path`,
      text: 'Edit this page on GitHub',
    },
    search: { provider: 'local' },
    outline: [2, 3],
  },
})
