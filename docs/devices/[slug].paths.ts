// One page per supported device (VitePress dynamic routes), from devices.json.
import fs from 'node:fs'
import path from 'node:path'
import { readDevices, renderDevice } from './render'

const dir = path.dirname(new URL(import.meta.url).pathname)

export default {
  watch: ['./devices.json', './notes/*.md'],
  paths() {
    return readDevices(dir).map((d) => {
      const notesFile = path.join(dir, 'notes', `${d.slug}.md`)
      const notes = fs.existsSync(notesFile) ? fs.readFileSync(notesFile, 'utf8') : undefined
      return {
        params: {
          slug: d.slug,
          deviceTitle: `${d.vendor} ${d.model}`,
          deviceDescription: `${d.vendor} ${d.model} (${d.description}): exposes, options and setup with zigbee2mqtt-rs, the zigbee2mqtt in Rust.`,
        },
        content: renderDevice(d, notes),
      }
    })
  },
}
