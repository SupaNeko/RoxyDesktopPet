// 仅绘制云体。按动作时间重绘，生成的透明帧不含角色、光圈、雨或飞行轨迹。
// 默认画幅 192 × 64，云心为 (96,32)。聚拢和飞行分开，便于按不同成片重定时。
export const cloudBox = { width: 192, height: 64, centerX: 96, centerY: 32 }

const clamp = t => Math.max(0, Math.min(1, t))
function ease(t, start, end) {
  const u = clamp((t - start) / (end - start))
  return u * u * (3 - 2 * u)
}
const lerp = (a, b, t) => a + t * (b - a)
const { PI, sin, cos } = Math

// 每股云先各自卷起，再从左右和上方汇合。大团升起时，前景小团从下方翻上来。
// 起止时刻、起止位置、弧高、最终半径、翻滚方向。时间以全部聚拢为 1。
const groups = [
  [.02, .76, -57,  5, -15, -.8, -9,  11.9,  1],
  [.12, .88,  55, -4,  15,   1,  9,  12.8, -1],
  [.08, .94,   9,-15,  -2,  -4,  9,  15.1, -1],
  [.34, .95, -78, -9, -27, 4.1, 10,   8.4,  1],
  [.43, .98,  69,  9,  27, 4.3,-11,   8.8, -1],
  [.41, .94, -30, 16, -10, 6.1, -7,   9.9, -1],
  [.55,1.00,  31, 13, 7.5, 5.8, -5,  10.6,  1],
]

export function cloudParts(time) {
  const parts = []
  for (const [i, [a,b,sx,sy,dx,dy,bend,size,dir]] of groups.entries()) {
    if (time <= a) continue
    const u = ease(time, a, b)
    const curl = sin(u * PI)
    const seed = ease(time, a, a + .13)
    const volume = seed * (.31 + .42 * u + .27 * ease(time, b - .31, b))
    // 成云后的翻卷恰好以 1 为周期。移动时间再长，也只需循环播放成云的那段。
    const phase = i * 2.67 + time * 2 * PI
    const x = lerp(sx, dx, u) + dir * curl * 4.2
    const y = lerp(sy, dy, u) + bend * curl + .7 * sin(phase) * seed
    const radius = size * volume * (1 + .03 * cos(phase))
    if (radius < .16) continue
    const tilt = dir * ((1 - u) * .48 + .07 * sin(phase))
    parts.push({ x, y, radius, dir, tilt, phase, i })
  }
  return parts
}

const pathCache = new Map()
function path(d) {
  if (!pathCache.has(d)) pathCache.set(d, new Path2D(d))
  return pathCache.get(d)
}

// 所有团只在外缘描墨线。接触后原来的交叠线自然消失，保留连续的内侧卷云。
const outline = 'M-11.9 1.1C-12 -2.1 -10 -4.2 -7.6 -4.5C-6.5 -8.4 -3.5 -10.1 .3 -9.8C4 -9.6 6 -7.6 6.7 -5.1C11 -4.8 13 -1.7 12.4 1.6C12 4.1 9.6 5.8 7 5.8C5.3 8.1 1.6 8.8 -.9 7.4C-3.4 8.7 -7.5 7.5 -8.4 5.5C-10.7 5 -11.9 3.3 -11.9 1.1Z'
const highlight = 'M-11 .3C-11 -2.8 -9 -3.6 -7.5 -3.5L-6.5 -2.8C-5.4 -10.5 4 -10.9 6 -4.4C4 -6.5 1.1 -6.5 -.2 -5.3C-1.6 -7.1 -5 -5.2 -5.4 -2C-7.3 -2.9 -9.7 -1.3 -11 .3Z'
const under = 'M-13 1Q-9 5 -5 2Q-4 0 -2.6 .1C-4.1 2.6 -1.9 4 1.4 3.6Q5.1 3.2 6.1 .9Q10.5 1.8 13 -2.8L14 10H-14Z'
const low = 'M-13 2.2Q-10 6 -7 4.7Q-4.4 7 -1 5.5Q4 7.3 6.4 4.2Q12 4 13 0L14 10H-14Z'
const curl = 'M1.2 -.3C2.8 -3.5 5.7 -4.4 8.3 -3.1C5.6 -3.2 3.6 -2.8 1.2 -.3Z'
function tones(t) {
  const storm = ease(t, .19, .94)
  const tone = (a,b) => 'rgb(' + a.map((v,i) => Math.round(lerp(v,b[i],storm))).join(',') + ')'
  return {
    contour:tone([92,102,135], [48,50,75]),
    top:tone([234,244,255], [167,177,202]),
    middle:tone([178,194,221], [105,113,145]),
    shade:tone([141,154,189], [77,81,114]),
    base:tone([110,120,158], [60,63,90]),
    rim:tone([249,253,255], [206,218,235]),
  }
}

export function drawCloud(ctx, time, x = cloudBox.centerX, y = cloudBox.centerY) {
  const parts = cloudParts(time)
  if (!parts.length) return
  const p = tones(time)
  ctx.save()
  ctx.translate(x,y)
  ctx.lineJoin = 'round'
  ctx.lineCap = 'round'
  const body = path(outline)
  for (const pass of ['silhouette','volume']) {
    for (const part of parts) {
      const {x, y, radius, tilt, dir, phase, i} = part
      const scale = radius / 10
      ctx.save()
      ctx.translate(x,y)
      ctx.rotate(tilt)
      ctx.scale(scale * dir, scale * (i >= 3 ? .84 : 1))
      if (pass === 'silhouette') {
        ctx.strokeStyle = p.contour
        ctx.lineWidth = Math.min(4.2,1.9 / scale)
        ctx.stroke(body)
      } else {
        const grad = ctx.createLinearGradient(0,-10,0,6)
        grad.addColorStop(0, i < 3 ? p.top : p.middle)
        grad.addColorStop(.61, i < 3 ? p.middle : p.shade)
        grad.addColorStop(1, p.shade)
        ctx.fillStyle = grad
        ctx.fill(body)
        ctx.clip(body)
        ctx.translate(.32*cos(phase),.42*sin(phase))
        ctx.fillStyle = p.shade
        ctx.fill(path(under))
        ctx.fill(path(curl))
        ctx.fillStyle = p.base
        ctx.fill(path(low))
        ctx.fillStyle = i < 3 ? p.rim : p.top
        ctx.globalAlpha *= i < 3 ? .54 : .34
        ctx.fill(path(highlight))
        if (i < 3) {
          ctx.strokeStyle = p.rim
          ctx.lineWidth = .64
          ctx.stroke(path('M-4.8 -7.3 Q-2.2 -9.6 .7 -8.9'))
        }
      }
      ctx.restore()
    }
  }
  ctx.restore()
}
