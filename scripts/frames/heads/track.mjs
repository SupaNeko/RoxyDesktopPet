// 从透明正面动作中找两只蓝色虹膜。坐标始终相对未裁切的原片，排图集时不需要重算。
// 眨眼、侧脸或遮挡时可提供人工定位帧。长时间看不到眼睛时拒绝猜测。
export const eyes = [434, 632, 606, 617]
export const center = [(eyes[0] + eyes[2]) / 2, (eyes[1] + eyes[3]) / 2]
const { atan2, hypot, abs, max, min, round } = Math

export function locateEyes(pixels, width, height, prior) {
  const map = new Uint8Array(width * height)
  const queue = new Int32Array(map.length)
  for (let p = 0; p < map.length; p++) {
    const i = 4 * p
    const r = pixels[i], g = pixels[i + 1], b = pixels[i + 2]
    if (pixels[i + 3] > 127 && b > 74 && b > r + 51 && b > g + 14 && g > r + 9) map[p] = 1
  }
  const regions = []
  for (let p = 0; p < map.length; p++) {
    if (!map[p]) continue
    queue[0] = p
    map[p] = 0
    let count = 1, left = width, top = height, right = 0, bottom = 0
    let blue = 0
    for (let i = 0; i < count; i++) {
      const at = queue[i], x = at % width, y = Math.floor(at / width)
      left = min(x, left); right = max(x, right)
      top = min(y, top); bottom = max(y, bottom)
      blue += pixels[at * 4 + 1] - pixels[at * 4]
      for (const n of [at - 1, at + 1, at - width, at + width]) {
        if ((x === 0 && n === at - 1) || (x === width - 1 && n === at + 1)) continue
        if (!map[n]) continue
        map[n] = 0
        queue[count++] = n
      }
    }
    const w = right - left + 1, h = bottom - top + 1
    if (count < 24 || w < 5 || w > width / 5 || h < w * .4 || h > w * 1.9 ||
        count < .38 * w * h || blue < count * 26) continue
    regions.push({ x: (left + right + 1) / 2, y: (top + bottom + 1) / 2, w, h, count })
  }

  let best = 0, result
  for (const a of regions) for (const b of regions) {
    if (a.x >= b.x || abs(a.y - b.y) > (b.x - a.x) * .9) continue
    const d = hypot(b.x - a.x, b.y - a.y)
    if (min(a.w, b.w) < d * .18 || max(a.w, b.w) > d * .55) continue
    const cx = (a.x + b.x) / 2, cy = (a.y + b.y) / 2
    // 排除头发高光、披肩和宝石。鼻梁及眼下应该有肤色。
    let skin = 0
    for (let j = 0; j < 6; j++) for (let i = -3; i <= 3; i++) {
      const x = round(cx + .08 * (i * (b.x - a.x) - j * (b.y - a.y)))
      const y = round(cy + .08 * (j * (b.x - a.x) + i * (b.y - a.y)))
      if (x < 0 || x >= width || y < 0 || y >= height) continue
      const k = 4 * (y * width + x)
      if (pixels[k + 3] > 128 && pixels[k] > 180 && pixels[k] > pixels[k + 2] + 18) skin++
    }
    if (skin < 17) continue
    const shift = prior ? hypot(cx - prior[0], cy - prior[1]) / d : 0
    const score = min(a.count, b.count) * skin / (1 + shift + 3 * abs(a.h - b.h) / d)
    if (score > best) {
      best = score
      result = [cx, cy, d / hypot(eyes[2] - eyes[0], eyes[3] - eyes[1]),
        atan2(b.y - a.y, b.x - a.x) - atan2(eyes[3] - eyes[1], eyes[2] - eyes[0])]
    }
  }
  return result
}

// 用眼睛初值把落在同一格的原生停帧合在一起标定，防止视频解码噪声让耳尖颤动。
function difference(a, b) {
  let error = 0, visible = 0
  for (let i = 0; i < a.length; i += 12) {
    if (a[i + 3] < 50 && b[i + 3] < 50) continue
    error += abs(a[i + 3] - b[i + 3]) + abs(a[i] - b[i])
    visible++
  }
  return error / max(1, visible)
}

// 对齐眼角、鼻梁及两侧的刘海。每次都从绝对参考立绘开始，避免向后逐帧累积偏差。
export function registration(reference, stride) {
  const samples = []
  for (let y = 497; y < 695; y += 5) for (let x = 309; x < 715; x += 5) {
    if (y < 580 - (x - 330) * .26) continue
    const i = 4 * (y * stride + x)
    if (!reference[i + 3]) continue
    samples.push([x + .5 - center[0], y + .5 - center[1], reference[i], reference[i + 2]])
  }
  return (p, width, initial) => {
    function score([cx, cy, scale, angle]) {
      const a = scale * Math.cos(angle), b = scale * Math.sin(angle)
      let error = 0
      for (const [x, y, r, blue] of samples) {
        const px = Math.floor(cx + x * a - y * b), py = Math.floor(cy + y * a + x * b)
        const i = 4 * (px + width * py)
        error += px < 0 || px >= width || i < 0 || i >= p.length ? 130 :
          min(130, abs(r - p[i]) + abs(blue - p[i + 2]) * .6)
      }
      return error / samples.length + 48 * abs(angle - initial[3]) + 55 * abs(scale / initial[2] - 1)
    }
    let best = initial, cost = score(initial)
    for (const step of [1, .5, .25, .125]) {
      for (let n = 0; n < 4; n++) {
        const before = best
        for (const [i, change] of [4, 4, .019, .026].entries()) {
          const ref = best
          for (const dir of [-1, 1]) {
            const candidate = [...ref]
            candidate[i] += change * dir * step * (i === 3 ? 1 : initial[2])
            const next = score(candidate)
            if (next < cost) { best = candidate; cost = next }
          }
        }
        if (before === best) break
      }
    }
    return best
  }
}

// 可选手工校准值为 [双眼中点 x, y, 相对立绘倍率, 相对立绘弧度]，null 表示完全遮挡。
export async function trackFrames(frames, width, height, { keys = {}, fit, maxGap = 3, hold = 4.5 } = {}) {
  const track = [], marks = [], gaps = []
  let last, prior
  for await (const p of frames) {
    const i = track.length
    if (Object.hasOwn(keys, i)) prior = keys[i]
    else if (!last || difference(p, last) > hold || !prior) {
      const eyes = locateEyes(p, width, height, prior)
      prior = eyes && fit ? fit(p, width, eyes) : eyes
    }
    // 和最近一次用于定位的原画比较，避免慢动作每一小步都在阈值以下导致耳朵停在原地。
    if (!last || prior !== track[i - 1]) {
      marks.push(i)
      last = p
    }
    track.push(prior)
  }
  for (let i = 0; i < track.length; i++) {
    if (track[i] !== undefined) continue
    const start = i - 1
    while (track[i] === undefined && i < track.length) i++
    if (!track[start] || !track[i] || i - start - 1 > maxGap)
      throw Error('无法定位第 ' + (start + 1) + '～' + (i - 1) + ' 帧的眼睛，请补充校准值')
    for (let n = start + 1; n < i; n++) {
      const t = (n - start) / (i - start)
      track[n] = track[start].map((v, j) => v * (1 - t) + track[i][j] * t)
      gaps.push(n)
    }
  }
  return { track, marks, gaps }
}
