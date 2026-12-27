// 旧片的帽檐与头发已经合成。本文件只用于离线转换旧素材，新无帽片不用经过这个步骤。
import { center } from './track.mjs'

const { min, max, round, floor, cos, sin, hypot } = Math
const S = 640, W = 1070
const fade = (t, a, b) => {
  const u = min(1, max(0, (t - a) / (b - a)))
  return u * u * (3 - u * 2)
}
function line(points, x) {
  for (let i = 1; i < points.length; i++) {
    const [l, a] = points[i - 1], [r, b] = points[i]
    if (x <= r) return a + (b - a) * max(0, (x - l) / (r - l))
  }
  return points.at(-1)[1]
}

// 原片里杖头藏到帽檐后面时实际缺少一段。以白色上端和下托中心为标记，用原立绘补出这段。
const staffKeys = {
  sit: [
    [0, 402, 76, 395, 193], [5, 401, 72, 394, 189], [6, 400, 70, 394, 188],
    [8, 398, 67, 394, 184], [10, 397, 66, 394, 181], [12, 414, 73, 402, 190],
    [14, 428, 82, 408, 199], [16, 444, 97, 413, 210], [18, 457, 109, 417, 220],
    [20, 461, 127, 410, 234], [22, 463, 142, 405, 245], [24, 463, 160, 397, 256],
    [26, 439, 158, 379, 259], [28, 415, 163, 354, 263], [30, 388, 173, 328, 275],
    [32, 357, 185, 299, 287], [34, 327, 202, 270, 305], [36, 291, 220, 242, 327],
    [38],
  ],
  stand: [
    [86, 463, 169, 427, 265], [88, 428, 107, 413, 216],
    [90, 384, 73, 387, 189], [92, 364, 61, 374, 178], [94, 367, 65, 376, 183],
    [96, 377, 82, 381, 199], [98, 399, 117, 393, 234], [100, 404, 117, 397, 234],
    [102, 407, 117, 398, 234], [104, 404, 116, 396, 234],
    [106, 402, 116, 395, 233],
  ],
}

function staffPose(clip, frame) {
  const key = staffKeys[clip]?.findLast(([f]) => f <= frame)
  if (!key?.[1]) return
  const [, a, b, x, y] = key
  return [x, y, hypot(x - a, y - b) / 339, Math.atan2(a - x, y - b) - Math.atan2(20, 338)]
}

// 变换只作用于头顶小块和被挡住的杖头。按预乘透明度取九个子样，保留呆毛边缘。
function local([x, y, s, angle], [u, v]) {
  const a = cos(angle) / s, b = sin(angle) / s
  return (i, j) => [u + a * (i + .5 - x) + b * (j + .5 - y), v - b * (i + .5 - x) + a * (j + .5 - y)]
}
function sample(p, u, v) {
  let r = 0, g = 0, b = 0, a = 0
  for (let i = -1; i <= 1; i++) {
    let k = (floor(v + i) * W + floor(u) - 1) * 4
    for (let j = -1; j <= 1; j++, k += 4) {
      const alpha = p[k + 3]
      a += alpha; r += p[k] * alpha; g += p[k + 1] * alpha; b += p[k + 2] * alpha
    }
  }
  return a ? [r / a, g / a, b / a, a / 9] : [0, 0, 0, 0]
}
function mix(p, j, pixel, w) {
  const a = p[j + 3] * (1 - w), b = pixel[3] * w, alpha = a + b
  if (!alpha) return p.fill(0, j, j + 4)
  for (let i = 0; i < 3; i++) p[j + i] = round((p[j + i] * a + pixel[i] * b) / alpha)
  p[j + 3] = round(alpha)
}
function hairEdge(pixels, j) {
  let nearby = 0
  for (let i = -2; i <= 2; i++) for (let k = -2; k <= 2; k++) {
    if (i * i + k * k > 5) continue
    const p = j + (i * S + k) * 4
    if (pixels[p + 3] > 80 && pixels[p + 2] > pixels[p] + 40 && pixels[p + 2] > pixels[p + 1] + 21)
      nearby += 1 / (1 + i * i + k * k)
  }
  const blue = fade(pixels[j + 2] - pixels[j], 9, 47)
  const line = 1 - fade(pixels[j], 8, 35)
  return min(1, max(blue, nearby * (.67 + line * .29)))
}

const seam = [[250, 665], [316, 637], [360, 568], [433, 539],
  [495, 558], [542, 545], [590, 495], [658, 507], [713, 557], [762, 597]]
const lowered = [[250, 665], [320, 639], [357, 602], [405, 572], [465, 570],
  [489, 665], [565, 665], [575, 555], [601, 553], [658, 549], [714, 586], [762, 604]]

export function unhat(src, portrait, head, clip, frame) {
  const dst = Buffer.from(src)
  if (!head) return dst
  const point = local(head, center)
  const staff = staffPose(clip, frame)
  const pole = staff && local(staff, [865, 467])
  const behind = clip === 'sit' && frame >= 24 && frame < 38
  const tucked = behind && frame >= 28
  const cap = clip === 'peek' ? 544 : S
  const lift = clip === 'stand' && frame >= 90 && frame < 98
  const bend = clip !== 'stand' ? 0 : frame < 88 ? -15 : frame < 90 ? -18 :
    frame < 92 ? -2 : frame < 96 ? 6 : frame < 98 ? 3 : 0
  const pitch = clip === 'stand' ? fade(frame, 26, 32) * (1 - fade(frame, 47, 50)) :
    clip === 'sit' ? fade(frame, 56, 64) * (1 - fade(frame, 71, 76)) : 0
  for (let y = 0; y < min(cap, head[1] + 97); y++) for (let x = 0; x < S; x++) {
    // 起身翻腕时杖头从帽檐下方绕到前面。轮廓还在原片内，沿接触线保留。
    if (clip === 'stand' && frame >= 82 && frame < 86) {
      const border = frame < 84 ? [[354, 323], [384, 315], [393, 313], [409, 303], [434, 277]] :
        [[380, 291], [389, 278], [405, 272], [419, 264], [433, 252], [451, 224], [458, 216]]
      if (x >= (frame < 84 ? 352 : 383) && y >= line(border, x)) continue
    }
    const j = (y * S + x) * 4, [u, v] = point(x, y)
    const [px, sy] = pole ? pole(x, y) : [-1, -1]
    const sx = px - bend * fade(sy, 495, 715)
    const shaft = pole && sy > 610 && Math.abs(sx - 841 + (sy - 699) * .19) < 44
    const join = lift ? 806 : 741
    if (shaft && sy > join && !tucked) continue
    const replace = pole && sx > (sy < 548 ? 782 : 796) && sx < W + 2 && sy < join
    const outer = u < 335 || u > 696
    const high = (1 - pitch) * line(seam, u) + pitch * line(lowered, u)
    let w = 1 - fade(v, high - 19 + pitch * 8, high + 31 - pitch * 19)
    if (pitch > .2 && u > 485 && u < 570 && v < 671) {
      w = max(w, fade(u, 485, 495) * (1 - fade(u, 563, 570)) * (1 - fade(v, 651, 671)))
    }
    // 低头时原片的刘海被帽檐压到眉毛下，只清理落在浅色额头上的蓝色发梢。
    const remnant = pitch && u > 578 && u < 619 && v > 541 && v < 580 &&
      src[j + 2] > src[j] + 18 && src[j + 2] > 98
    if (remnant) w = max(w, pitch * (1 - fade(v, 567, 580)))
    const side = (u < 260 && v < 772) || (u > 731 && v < 704)
    if (outer && side && v > high - 19 && src[j + 3]) {
      const keep = hairEdge(src, j)
      const dark = max(src[j], src[j + 1], src[j + 2]) < 118
      if (dark || replace || (behind && u > 716)) w = max(w, 1 - keep)
    }
    // 杖头从右耳下方收进辫子后，原视频里从帽檐下露出的一小截也需要移除。
    if (tucked && x > 338 && y > 237 && y < 323 && src[j + 3])
      w = max(w, 1 - hairEdge(src, j))
    if (!w && !replace) continue
    if (shaft && !behind && sy > 640) {
      const ink = sx < 796 ? [0, 0, 0, 0] : sample(portrait, sx, sy)
      mix(dst, j, ink, 1 - fade(sy, join - 25, join))
      continue
    }
    if (w) {
      const crown = u > 188 && u < (v < 548 ? 782 : 805) && v >= 208 && v < 745
      const color = crown ? sample(portrait, u, remnant ? min(v, 555) : v) : [0, 0, 0, 0]
      if (u < 315 && v > high - 28 && src[j + 3])
        w = w * (1 - hairEdge(src, j) * (1 - color[3] / 255))
      if (u > 742 && v < 637 && v > 533) w = max(w, fade(u, 742, 760) * (1 - fade(v, 615, 637)))
      mix(dst, j, color, w)
    }
    if (replace && sy > -2 && !(tucked && x < 328 && y > 275)) {
      const ink = sample(portrait, sx, sy)
      mix(dst, j, ink, behind ? (1 - dst[j + 3] / 255) : ink[3] / 255)
    }
  }
  return dst
}

// 对应原片的两个探头原画，按原来的纵向运动取样。下沉使用播放器当前的实际坐姿。
export function peekTrack(sourceFrame) {
  const ms = (sourceFrame + 181) * 1000 / 60
  if (ms < 3050) return null
  const ease = (a, b) => fade(ms, a, b)
  const quiet = ms < 6070 || ms >= 8140
  let y
  if (ms < 6070) {
    const pop = 1 - (1 - max(0, min(1, (ms - 3180) / 250))) ** 2.6
    y = 78 - 23 * pop + 6 * ease(3460, 3600) - 61 * ease(3650, 4140) +
      2.4 * (ease(4140, 4240) - ease(4240, 4370)) +
      1.1 * (ease(4750, 5050) - ease(5050, 5440)) + 78 * ease(5720, 6020)
  } else if (!quiet) {
    y = 82 * (1 - ease(6070, 6440)) + 1.8 * (ease(6440, 6520) - ease(6520, 6630)) +
      82 * ease(7770, 8090)
  } else {
    y = 78 * (1 - ease(8140, 8530)) + 2.1 * (ease(8530, 8630) - ease(8630, 8790))
  }
  const dy = y * 511 / 198
  return quiet ? [254.75, 519.5 + dy, .3504, .087] : [286.75, 496.5 + dy, .3345, -.122]
}

// 从没有挥杖遮挡的第 41 帧取出一顶可复用的帽子。补全帽底挡住的区域，
// 分开导出前后檐，新无帽动作中，前檐盖住呆毛，后檐绕到人物和道具后面。
export function splitHat(src) {
  const back = Buffer.alloc(src.length), front = Buffer.alloc(src.length)
  const brim = [[95, 254], [125, 247], [162, 237], [179, 230], [208, 218],
    [246, 203], [273, 194], [294, 188], [316, 184], [335, 183], [352, 184], [384, 188]]
  const underside = [[152, 275], [180, 278], [230, 279], [295, 275], [348, 268], [366, 263]]
  for (let y = 68; y < 288; y++) for (let x = 90; x < 445; x++) {
    const i = (y * S + x) * 4
    const edge = line(brim, x)
    if (y < edge || x < 157 || x > 369) {
      src.copy(back, i, i, i + 4)
    } else if (y < line(underside, x)) {
      const value = round(21 + fade(y - edge, 0, 57) * 14)
      back.set([value, value - 1, value + 1, 255], i)
    }
    if (x > 142 && x < 364 && y < edge && y < 285) src.copy(front, i, i, i + 4)
  }
  return { back, front }
}
