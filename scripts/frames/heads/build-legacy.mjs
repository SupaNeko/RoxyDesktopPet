// 将项目已有的带帽原片转换一次，给两种无帽头型共用。原片和发布图集均不在这里覆盖。
import fs from 'node:fs'
import path from 'node:path'
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { root } from '../../motion/browser.mjs'
import { ff, rawFrames } from '../../motion/media.mjs'
import { writePng } from '../png.mjs'
import { registration, trackFrames } from './track.mjs'
import { peekTrack, splitHat, unhat } from './legacy.mjs'

const folder = path.resolve(root, process.argv[2] || 'artifacts/heads/export')
if (fs.existsSync(folder)) throw Error('请提供新输出目录，以免覆盖已确认的素材')
const source = path.join(root, 'artifacts/pose-motion')
const concept = path.join(root, 'artifacts/pose-concepts/hatless-standing')
const assets = path.join(folder, 'assets')
const kit = path.join(assets, 'heads')
const read = file => JSON.parse(fs.readFileSync(file, 'utf8'))
const json = (file, data) => fs.writeFileSync(file, JSON.stringify(data) + '\n', { flag: 'wx' })
const rgba = file => ff(['-i', file, '-frames:v', '1', '-pix_fmt', 'rgba', '-f', 'rawvideo', 'pipe:1'])
const calm = rgba(path.join(root, 'public/roxy-calm.png'))
const bare = rgba(path.join(concept, 'roxy-hatless.png'))
assert.equal(bare.length, 1070 * 1470 * 4)
assert.equal(bare.length, calm.length)
fs.mkdirSync(kit, { recursive: true })

function crop(name, pixels, width) {
  let l = width, t = Infinity, r = 0, b = 0
  for (let j = 0; j < pixels.length; j += 4) {
    if (!pixels[j + 3]) continue
    const x = j / 4 % width, y = Math.floor(j / (width * 4))
    l = Math.min(l, x); r = Math.max(r, x)
    t = Math.min(t, y); b = Math.max(b, y)
  }
  const w = r - l + 1, h = b - t + 1
  const image = Buffer.alloc(w * h * 4)
  for (let y = 0; y < h; y++) {
    const k = ((y + t) * width + l) * 4
    pixels.copy(image, y * w * 4, k, k + 4 * w)
  }
  writePng(path.join(kit, name + '.png'), image, w, h)
  return [l, t]
}

// 以平静表情为基准只替换改过的像素。眼睛、嘴、身体和法杖沿用原有八张表情。
const clear = Buffer.alloc(calm.length), hair = Buffer.alloc(calm.length)
for (let i = 0; i < calm.length; i += 4) {
  if (calm.readUInt32LE(i) === bare.readUInt32LE(i)) continue
  clear[i + 3] = 255
  bare.copy(hair, i, i, i + 4)
}
const offsets = { clear: crop('clear', clear, 1070), hair: crop('hair', hair, 1070) }
for (const [name, file] of Object.entries({
  hat: path.join(root, 'public/roxy-calm.png'),
  bare: path.join(concept, 'roxy-hatless.png'),
  cat: path.join(concept, 'roxy-hatless-cat-v2.png'),
})) {
  ff(['-i', file, '-vf', 'crop=640:640:146:147,scale=156:156:flags=lanczos', '-frames:v', '1',
    path.join(kit, 'face-' + name + '.png')])
}
const ears = read(path.join(concept, 'ear-kit-v2/anchors.json')).ears.map(({ side, file, pivot }) => {
  const pixels = rgba(path.join(concept, 'ear-kit-v2', file))
  assert.equal(pixels.length, calm.length)
  return { pivot, offset: crop(side, pixels, 1070) }
})
const fit = registration(calm, 1070)
const count = 121, S = 640
const guide = {
  sit: { 71: [276, 343.7, .342, .104], 92: [266.2, 335, .34, -.117] },
  stand: {},
}
const rounded = point => point && point.map(v => +v.toFixed(5))
const fileOf = clip => path.join(source, clip === 'sit' ? 'roxy-sit-frames' : 'roxy-stand-fixed-frames', 'frames/%04d.png')

// 探头包含跨段复用的图块，按已发布的图块编号读原始无损页，避免重采样。
function* peekFrames(clip) {
  let last, sheet
  const { rect } = clip
  for (const { sprite: { x, y, page } } of clip.frames) {
    if (page !== last) {
      last = page
      sheet = rgba(path.join(source, 'peek-docked', 'atlas-' + page + '.png'))
      assert.equal(sheet.length, 4 * clip.pages[page].width * clip.pages[page].height)
    }
    const p = Buffer.alloc(S * S * 4)
    for (let row = 0; row < rect.height; row++) {
      const i = ((row + y) * clip.pages[page].width + x) * 4
      sheet.copy(p, ((row + rect.y) * S + rect.x) * 4, i, i + 4 * rect.width)
    }
    yield p
  }
}

for (const name of ['sit', 'stand', 'peek']) {
  const clip = read(path.join(root, 'src/assets/pet', name, 'animation.json'))
  const peek = name === 'peek'
  const { rect } = clip
  const dir = path.join(folder, name)
  const dest = path.join(assets, name)
  fs.mkdirSync(dir); fs.mkdirSync(dest)
  // 新探头由独立中间原画构成，缩回还会复用抬头页。旧试片的时间和页序只适用于首次转换。
  if (peek && clip.segments?.watch) {
    const current = path.join(root, 'src/assets/pet/peek')
    const track = read(path.join(current, 'heads.json'))
    assert.equal(track.positions.length, clip.frames.length)
    assert.equal(track.alternate.length, clip.pages.length)
    for (const file of ['heads.json', ...track.alternate])
      fs.copyFileSync(path.join(current, file), path.join(dest, file))
    continue
  }
  const frames = () => peek ? peekFrames(clip) : rawFrames(fileOf(name), S, count)
  const positions = (peek ? clip.frames.map(f => peekTrack(f.sourceFrame)) :
    (await trackFrames(frames(), S, S, { fit, keys: guide[name], hold: 10, maxGap: 0 })).track).map(rounded)
  assert.equal(positions.length, clip.frames.length)
  if (name === 'sit') {
    const [x, y, s, a] = positions.at(-1)
    guide.stand[0] = [x, y + 40, s, a]
    const { back, front } = splitHat(rgba(fileOf(name).replace('%04d', '0041')))
    const hat = { back: crop('back', back, S), front: crop('front', front, S), at: positions[41] }
    json(path.join(kit, 'kit.json'), { ...offsets, ears, hat })
  }
  let pageNo = -1, atlas, i = 0
  const savePage = () => {
    if (!atlas) return
    const { width, height } = clip.pages[pageNo]
    writePng(path.join(dir, 'atlas-' + pageNo + '.png'), atlas, width, height)
  }
  for await (const p of frames()) {
    const { sprite: { page, x, y } } = clip.frames[i]
    const { width, height } = clip.pages[page]
    if (page !== pageNo) {
      savePage()
      assert.equal(page, pageNo + 1)
      pageNo = page
      atlas = Buffer.alloc(4 * width * height)
    }
    const dst = unhat(p, bare, positions[i], name, i)
    for (let row = 0; row < S; row++) {
      for (let col = 0; col < S; col++) {
        const k = (row * S + col) * 4
        if (peek && row >= clip.anchor.y && dst[k + 3] !== p[k + 3]) throw Error('探头越过任务栏')
        if ((!p[k + 3] && dst[k + 3] > 16) &&
            (col < rect.x || col >= rect.x + rect.width || row < rect.y || row >= rect.y + rect.height))
          throw Error(name + ' 第 ' + i + ' 帧超出图块 ' + col + ',' + row)
      }
    }
    for (let row = 0; row < rect.height; row++) {
      const k = ((row + rect.y) * S + rect.x) * 4
      dst.copy(atlas, ((y + row) * width + x) * 4, k, k + rect.width * 4)
    }
    i++
  }
  savePage()
  assert.equal(i, positions.length)
  const pages = clip.pages.map((p, i) => ({ ...p, file: 'atlas-' + i + '.png' }))
  json(path.join(dir, 'animation.json'), { ...clip, pages })
  const out = path.join(dir, 'packed')
  execFileSync(process.execPath, [path.join(root, 'scripts/frames/runtime.mjs'), dir, out], { stdio: 'inherit' })
  const alternate = clip.pages.map(({ file }, i) => {
    const name = 'bare-' + i + '.webp'
    fs.copyFileSync(path.join(out, file), path.join(dest, name))
    return name
  })
  json(path.join(dest, 'heads.json'), { positions, alternate, clipY: peek ? clip.anchor.y : undefined })
}
console.log('只需将以下目录内容合入 src/assets/pet，原图集继续保留。', assets)
