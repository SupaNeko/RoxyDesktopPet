import assert from 'node:assert/strict'
import { test } from 'node:test'
import { locateEyes, trackFrames } from './track.mjs'
import { registerHeads } from './register.mjs'

// 只使用小型合成色块，不依赖私有制作资料、浏览器或模型。
const w = 80, h = 64
const blank = () => Buffer.alloc(w * h * 4)
function face(dx = 0, tint = 0) {
  const data = blank()
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const iris = Math.abs(y - 28) < 4 && Math.abs(Math.abs(x - 40 - dx) - 14) < 4
    data.set(iris ? [25 + tint, 110, 222, 255] : [230 + tint, 202, 175, 255], 4 * (y * w + x))
  }
  return data
}

test('双眼均可见时返回原片坐标，完全透明时拒绝猜测', () => {
  assert.deepEqual(locateEyes(face(), w, h).slice(0, 2), [40.5, 28.5])
  assert.equal(locateEyes(blank(), w, h), undefined)
})

test('停帧噪声共享一次定位，累积的细微变化仍会更新', async () => {
  const { marks } = await trackFrames([0, 2, 4, 6, 7, 8].map(t => face(0, t)), w, h)
  assert.deepEqual(marks, [0, 3])
})

test('短暂遮挡在前后已知值之间补定位，长遮挡和首尾缺失要求校准', async () => {
  const { gaps, track } = await trackFrames([face(-4), blank(), blank(), blank(), face(4)], w, h)
  assert.deepEqual(gaps, [1, 2, 3])
  assert.deepEqual(track.map(p => p[0]), [36.5, 38.5, 40.5, 42.5, 44.5])
  for (const list of [[blank(), face()], [face(), blank()], [face(), ...Array(4).fill(blank()), face()]])
    await assert.rejects(trackFrames(list, w, h), /请补充校准值/)
})

test('手工关键点和完全遮挡均优先于自动定位，下一帧可重新出现', async () => {
  const keys = { 0: [42, 29, .2, -.12], 1: null }
  const { track } = await trackFrames([face(), face(), face()], w, h, { keys })
  assert.deepEqual(track[0], keys[0])
  assert.equal(track[1], null)
  assert.deepEqual(track[2].slice(0, 2), [40.5, 28.5])
})

test('在读取图集前拒绝错误的帧号、缩放和裁切线', async () => {
  const clip = { width: w, height: h, frames: [{}] }
  for (const keys of [[], { 1: null }, { length: null }, { 0: [0, 0, 0, 0] }, { 0: [0, NaN, .2, 0] }])
    await assert.rejects(registerHeads('.', clip, { keys }), /帧号|播放帧/)
  await assert.rejects(registerHeads('.', clip, { clipY: h + 1 }), /遮挡线/)
})
