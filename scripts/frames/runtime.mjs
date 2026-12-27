// 从提取工具生成的完整制作目录导出播放素材。保留原始时间戳、脚底锚点和透明度。
import fs from 'node:fs'
import path from 'node:path'
import { launch } from '../motion/browser.mjs'
import { registerHeads } from './heads/register.mjs'

const [input, output, headMode, calibration] = process.argv.slice(2)
if (!input || !output || process.argv.length > 6)
  throw Error('用法：node scripts/frames/runtime.mjs 完整制作目录 新播放目录 [--hatless [校准文件.json]]')
if (headMode && headMode !== '--hatless') throw Error('无帽底片请使用 --hatless [校准文件.json]')
if (fs.existsSync(output)) throw Error('目标目录已存在，请使用新目录')
const data = JSON.parse(fs.readFileSync(path.join(input, 'animation.json'), 'utf8'))
if (!data.pages.length || !data.frames.length ||
    data.pages.some((p, i) => p.file !== 'atlas-' + i + '.png') ||
    data.frames.some(f => !Number.isInteger(f.sprite.page) || !data.pages[f.sprite.page])) {
  throw Error('图集文件名或页号无效')
}

async function encode(view, page) {
  const source = fs.readFileSync(path.join(input, page.file))
  const encoded = await view.evaluate(async ({ png, width, height }) => {
    async function decode(url) {
      const image = new Image()
      image.src = url
      await image.decode()
      if (image.width !== width || image.height !== height) throw Error('图集大小与清单不符')
      return image
    }
    const canvas = document.createElement('canvas')
    canvas.width = width
    canvas.height = height
    const ctx = canvas.getContext('2d', { willReadFrequently: true })
    ctx.drawImage(await decode('data:image/png;base64,' + png), 0, 0)
    const before = ctx.getImageData(0, 0, width, height).data
    const url = canvas.toDataURL('image/webp', 0.9)
    if (!url.startsWith('data:image/webp;base64,')) throw Error('浏览器不支持编码 WebP')
    ctx.clearRect(0, 0, width, height)
    ctx.drawImage(await decode(url), 0, 0)
    const after = ctx.getImageData(0, 0, width, height).data
    for (let i = 3; i < before.length; i += 4) {
      if (before[i] !== after[i]) throw Error('压缩改变了透明度，已中止导出')
    }
    return url.split(',')[1]
  }, { png: source.toString('base64'), width: page.width, height: page.height })
  return Buffer.from(encoded, 'base64')
}

const heads = headMode ? await registerHeads(input, data, calibration ? JSON.parse(fs.readFileSync(calibration, 'utf8')) : {}) : undefined
const browser = await launch()
const results = []
try {
  const view = await browser.newPage()
  for (const page of data.pages) {
    results.push(await encode(view, page))
    page.file = page.file.replace(/\.png$/, '.webp')
  }
} finally {
  await browser.close()
}

for (const frame of data.frames) delete frame.file
const json = JSON.stringify(data)
fs.mkdirSync(output)
for (const [i, page] of data.pages.entries())
  fs.writeFileSync(path.join(output, page.file), results[i], { flag: 'wx' })
fs.writeFileSync(path.join(output, 'animation.json'), json, { flag: 'wx' })
const headJSON = heads ? JSON.stringify(heads) : ''
if (heads) fs.writeFileSync(path.join(output, 'heads.json'), headJSON, { flag: 'wx' })
const bytes = results.reduce((sum, atlas) => sum + atlas.length, Buffer.byteLength(json) + Buffer.byteLength(headJSON))
console.log('已导出 %d 个姿势，%d 页，共 %s MiB，透明度校验通过', data.frames.length,
  data.pages.length, (bytes / 1048576).toFixed(2))
