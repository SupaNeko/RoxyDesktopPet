import fs from 'node:fs'
import path from 'node:path'
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'
import { createHash } from 'node:crypto'

export const here = path.dirname(fileURLToPath(import.meta.url))
export const root = path.resolve(here, '../..')
export const read = name => fs.readFileSync(path.join(here, name))
export const hash = buf => createHash('sha256').update(buf).digest('hex')
const require = createRequire(import.meta.url)
export function playwright() {
  // 优先使用本地依赖，其次查找已有的 Playwright CLI。无需给桌宠增加运行时依赖。
  const appData = process.env.APPDATA
  const global = appData && path.join(appData, 'npm/node_modules')
  for (const name of [
    process.env.MOTION_PLAYWRIGHT, 'playwright', 'playwright-core',
    global && path.join(global,'playwright'),
    global && path.join(global,'@playwright/cli/node_modules/playwright')
  ].filter(Boolean)) {
    try { return require(name) } catch (e) { if (e.code !== 'MODULE_NOT_FOUND') throw e }
  }
  throw new Error('未找到 Playwright。可用 MOTION_PLAYWRIGHT 指向已有的 playwright 模块目录')
}

export async function launch() {
  const { chromium } = playwright()
  const options = { headless: true, args: ['--disable-extensions', '--disable-background-networking','--disable-gpu'] }
  if (process.env.MOTION_BROWSER) return chromium.launch({ ...options, executablePath:process.env.MOTION_BROWSER })
  for (const channel of ['chrome', 'msedge', undefined]) {
    try { return await chromium.launch({ ...options, channel }) }
    catch (e) { if (!channel) throw e }
  }
}
