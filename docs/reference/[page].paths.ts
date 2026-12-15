// The settings reference (one page, VitePress dynamic routes), from settings.json.
import path from 'node:path'
import { readSettings, renderSettings } from './settings-render'

const dir = path.dirname(new URL(import.meta.url).pathname)

export default {
  watch: ['./settings.json'],
  paths() {
    return [{ params: { page: 'settings' }, content: renderSettings(readSettings(dir)) }]
  },
}
