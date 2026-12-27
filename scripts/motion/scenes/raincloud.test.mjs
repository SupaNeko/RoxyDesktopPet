import test from 'node:test'
import assert from 'node:assert/strict'
import { cloudParts } from './raincloud.mjs'
import { cloudFrame, cloudPose } from '../../../src/lib/cloudMotion.ts'

test('小云团分别出现，从不同方向向中间靠近', () => {
  const start=cloudParts(.3), finish=cloudParts(1)
  assert.deepEqual(cloudParts(0),[])
  assert.equal(start.length,3)
  assert.equal(finish.length,7)
  assert.ok(start[0].x < finish[0].x && start[1].x > finish[1].x)
  assert.ok(finish.every(p=>Math.abs(p.x)<28))
  for (let i=0;i<finish.length;i++) {
    assert.ok(Math.abs(finish[i].radius-cloudParts(2)[i].radius)<1e-6)
  }
})

test('聚拢只播一次，第二段可重复播放', () => {
  const indices = [-1,0,1/72,71/72,1,143/72,2,2.5,3,100].map(t=>cloudFrame(t,72))
  assert.deepEqual(indices,[-1,0,1,71,72,143,72,108,72,72])
  assert.throws(()=>cloudFrame(0,0))
})

test('乌云按绝对时间直线匀速飞出窗口，跳帧不会改变速度', () => {
  const timing = {gather:800, formed:3800, launch:5300, speed:155, x:134, y:25}
  assert.deepEqual(cloudPose(3800,timing),{x:134,y:25,time:1})
  assert.equal(cloudPose(5299,timing).x,134)
  for (const ms of [0,32,64,95,520,1100,1520,2011]) {
    const pos=cloudPose(ms+5300,timing)
    assert.equal(pos.y,25)
    assert.equal(pos.x,134+155*ms/1000)
  }
  assert.ok(cloudPose(6820,timing).x-40>320)
  assert.throws(()=>cloudPose(0,{...timing,formed:6000}))
  assert.throws(()=>cloudPose(0,{...timing,speed:0}))
})
