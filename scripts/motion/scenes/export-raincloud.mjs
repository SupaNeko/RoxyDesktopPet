// 构建独立云体。上半段是一次性聚拢，下半段是可循环的翻卷，不包含平移。
import fs from 'node:fs'
import path from 'node:path'
import { launch } from '../browser.mjs'
import { writeAnimation, writeAtlases, writePng } from '../../frames/png.mjs'
import { cloudBox } from './raincloud.mjs'

const dir = process.argv[2]
if (!dir || process.argv.length !== 3) throw Error('用法：node scripts/motion/scenes/export-raincloud.mjs 新目录')
if (fs.existsSync(dir)) throw Error('输出目录已存在，请另选新目录')
const scale = 3, fps = 24, cycle = 72
const width = cloudBox.width * scale, height = cloudBox.height * scale
const frames = [], time = i => Math.round(i * 1e6 / fps)
const rect = { x: width, y: height, width: 0, height: 0 }
let right = 0, bottom = 0
const source = fs.readFileSync(new URL('raincloud.mjs', import.meta.url), 'utf8')
const template = fs.readFileSync(new URL('../../frames/preview.html', import.meta.url), 'utf8')
const browser = await launch()
try {
  const page = await browser.newPage()
  await page.evaluate(async ({source, width, height, scale}) => {
    const { drawCloud } = await import('data:text/javascript;charset=utf-8,' + encodeURIComponent(source))
    const canvas = document.createElement('canvas')
    canvas.width = width
    canvas.height = height
    const ctx = canvas.getContext('2d', {willReadFrequently: true})
    ctx.scale(scale, scale)
    window.frameAt = time => {
      ctx.clearRect(0,0,width/scale,height/scale)
      drawCloud(ctx,time)
      const pixels = ctx.getImageData(0,0,width,height).data
      let result = ''
      for (let i=0; i<pixels.length; i+=8192)
        result += String.fromCharCode(...pixels.subarray(i,i+8192))
      return btoa(result)
    }
  }, {source, width, height, scale})
  fs.mkdirSync(dir)
  fs.mkdirSync(path.join(dir, 'frames'))
  let firstRolling
  for (let i=0; i<=cycle*2; i++) {
    const pixels = Buffer.from(await page.evaluate(t => window.frameAt(t), i / cycle), 'base64')
    if (i === cycle) firstRolling = pixels
    if (i === cycle*2) {
      if (!pixels.equals(firstRolling)) throw Error('云层的循环段接缝异常')
      break
    }
    for (let j=0; j<pixels.length; j+=4) {
      if (!pixels[j+3]) continue
      const x = (j/4)%width, y = Math.floor(j/4/width)
      rect.x = Math.min(x,rect.x)
      rect.y = Math.min(y,rect.y)
      right = Math.max(right,x+1)
      bottom = Math.max(bottom,y+1)
    }
    const file = 'frames/' + String(i).padStart(4,'0') + '.png'
    writePng(path.join(dir,file), pixels, width, height)
    frames.push({file, sourceFrame:i, startUs:time(i), durationUs:time(i+1)-time(i)})
  }
} finally {
  await browser.close()
}
if (rect.x <= 0 || rect.y <= 0 || right >= width || bottom >= height) throw Error('云体超出画幅')
rect.width = right - rect.x
rect.height = bottom - rect.y
const pages = writeAtlases(dir,frames,width,rect)
const data = {
  version:1, width, height, sourceFrames:frames.length, durationUs:time(frames.length), loop:false,
  anchor:{x:width/2,y:height/2}, rect, pages, frames, scale,
  segments:{gather:[0,cycle], rolling:[cycle,cycle*2]},
}
writeAnimation(dir,frames,width,height,false)
fs.writeFileSync(path.join(dir,'animation.json'), JSON.stringify(data,null,2)+'\n')
fs.writeFileSync(path.join(dir,'preview.html'), template.replace('/*ANIMATION*/null',JSON.stringify(data)))
console.log('已导出云体，聚拢和翻卷各',cycle,'帧，翻卷段首尾一致。')
