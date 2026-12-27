// 新动作直接使用无帽、无猫耳的透明底片。只导出轨迹和留白，不复制动画或重绘角色。
import fs from 'node:fs'
import path from 'node:path'
import { ff } from '../../motion/media.mjs'
import { root } from '../../motion/browser.mjs'
import { center, registration, trackFrames } from './track.mjs'

const rgba = file => ff(['-i', file, '-frames:v', '1', '-pix_fmt', 'rgba', '-f', 'rawvideo', 'pipe:1'])
function* readSprites(folder, { frames, pages, width, height, rect }) {
  let active = -1, decoded
  for (const { sprite: { page, x, y } } of frames) {
    const sheet = pages[page]
    if (page !== active) {
      decoded = rgba(path.join(folder, sheet.file))
      if (decoded.length !== sheet.width * sheet.height * 4) throw Error('原始图集尺寸不符')
      active = page
    }
    const p = Buffer.alloc(width * height * 4)
    for (let row = 0; row < rect.height; row++) {
      const i = ((row + y) * sheet.width + x) * 4
      decoded.copy(p, ((row + rect.y) * width + rect.x) * 4, i, i + rect.width * 4)
    }
    yield p
  }
}

// 取每一行两个极点。先把帽子和耳朵还原到同一个双眼坐标系，再计算动作中的最大留白。
const kitFolder = path.join(root, 'src/assets/pet/heads')
function outline(name, offset) {
  const png = path.join(kitFolder, name + '.png')
  const w = fs.readFileSync(png).readUInt32BE(16)
  const pixels = rgba(png), edges = []
  for (let i = 0; i < pixels.length; i += 4 * w) {
    let start = w, end = -1
    for (let x = 0; x < w; x++) if (pixels[i + x * 4 + 3]) {
      start = Math.min(start, x)
      end = x
    }
    if (end < 0) continue
    for (const x of [start, end + 1]) edges.push([offset[0] + x, offset[1] + i / (4 * w)])
  }
  return edges
}

function headOutline() {
  const { hat, ears } = JSON.parse(fs.readFileSync(path.join(kitFolder, 'kit.json'), 'utf8'))
  const [x, y, scale, angle] = hat.at
  const a = Math.cos(-angle) / scale, b = Math.sin(-angle) / scale
  const points = outline('back', hat.back).map(([u, v]) =>
    [(u - x) * a - (v - y) * b, (u - x) * b + (v - y) * a])
  // 大幅歪头时，一侧耳尖会伸到帽子的包围框外。覆盖快速抖耳的整个活动区间。
  for (const [i, { pivot: [px, py], offset }] of ears.entries()) {
    const edge = outline(i === 0 ? 'left' : 'right', offset)
    for (let degrees = -15; degrees <= 15; degrees += 3) {
      const c = Math.cos(degrees * Math.PI / 180), s = Math.sin(degrees * Math.PI / 180)
      for (const [u, v] of edge) points.push([
        px - center[0] + (u - px) * c - (v - py) * s,
        py - center[1] + (u - px) * s + (v - py) * c,
      ])
    }
  }
  return points
}

let kitPoints
export function headBounds(positions, rect, clipY) {
  const points = kitPoints ??= headOutline()
  let left = rect.x, top = rect.y, right = left + rect.width, bottom = top + rect.height
  for (const pose of positions) {
    if (pose === null) continue
    const [x, y, scale, angle] = pose
    const a = scale * Math.cos(angle), b = scale * Math.sin(angle)
    for (const [u, v] of points) {
      const px = x + u * a - v * b, py = y + u * b + v * a
      left = Math.min(left, Math.floor(px - 2))
      top = Math.min(top, Math.floor(py - 2))
      right = Math.max(right, Math.ceil(px + 2))
      bottom = Math.max(bottom, Math.min(clipY ?? Infinity, Math.ceil(py + 2)))
    }
  }
  return { x: left, y: top, width: right - left, height: bottom - top }
}

export async function registerHeads(input, clip, options = {}) {
  const { width, height } = clip
  if (!options || Array.isArray(options) || typeof options !== 'object')
    throw Error('校准文件应为包含 keys 或 clipY 的 JSON 对象')
  const { clipY, keys = {} } = options
  if (!keys || typeof keys !== 'object' || Array.isArray(keys))
    throw Error('keys 应使用从零开始的播放帧序号作为键')
  if (clipY !== undefined && (!Number.isInteger(clipY) || clipY < 0 || clipY > height))
    throw Error('遮挡线应为原画布内的整数坐标')
  for (const [key, value] of Object.entries(keys)) {
    if (!/^(0|[1-9]\d*)$/.test(key) || !clip.frames[key] ||
        (value !== null && (!Array.isArray(value) || value.length !== 4 ||
        !value.every(Number.isFinite) || value[2] <= 0)))
      throw Error('头部校准值无效，帧号 ' + key)
  }
  const fit = registration(rgba(path.join(root, 'public/roxy-calm.png')), 1070)
  const { track, gaps } = await trackFrames(readSprites(input, clip), width, height, { keys, fit })
  const positions = track.map((point, i) => {
    if (point === null) return null
    const previous = track[i - 1]
    if (previous && !Object.hasOwn(keys, i) && !Object.hasOwn(keys, i - 1)) {
      const jump = Math.hypot(point[0] - previous[0], point[1] - previous[1]) / previous[2]
      if (jump > 145 || Math.abs(point[3] - previous[3]) > .28 || Math.abs(point[2] / previous[2] - 1) > .18)
        throw Error('第 ' + i + ' 帧头部移动过大，请检查并提供校准值')
    }
    return point.map(v => +v.toFixed(5))
  })
  if (gaps.length) console.warn('短暂遮挡使用了相邻定位值，请检查这些帧', gaps)
  return { positions, clipY, bounds: headBounds(positions, clip.rect, clipY) }
}
