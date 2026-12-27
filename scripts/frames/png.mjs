import fs from 'node:fs'
import path from 'node:path'
import { crc32, deflateSync, inflateSync } from 'node:zlib'

const signature=Buffer.from([137,80,78,71,13,10,26,10])
const u32=n=>{const b=Buffer.alloc(4);b.writeUInt32BE(n);return b}
function chunk(type, ...parts) {
  const bytes=Buffer.concat([Buffer.from(type),...parts])
  return Buffer.concat([u32(bytes.length-4),bytes,u32(crc32(bytes))])
}
const header=(w,h)=>chunk('IHDR',u32(w),u32(h),Buffer.from([8,6,0,0,0]))
const end=chunk('IEND')

// 全部用 RGBA8 和行内差分。相同压缩数据还可以直接装入 APNG。
export function writePng(file,pixels,w,h) {
  const stride=4*w, rows=Buffer.allocUnsafe((stride+1)*h)
  for(let y=0;y<h;y++){
    const a=y*stride,b=a+y
    rows[b]=1
    for(let x=0;x<stride;x++)rows[b+1+x]=pixels[a+x]-(x<4?0:pixels[a+x-4])
  }
  const idat=deflateSync(rows,{level:4})
  fs.writeFileSync(file,Buffer.concat([signature,header(w,h),chunk('IDAT',idat),end]))
}

// 仅解析上面自己输出的单个 IDAT 块，避免反复打开源视频。
function imageData(file) {
  const buf=fs.readFileSync(file)
  if(buf.toString('ascii',37,41)!=='IDAT')throw Error('中间 PNG 不符合预期')
  return buf.subarray(41,41+buf.readUInt32BE(33))
}

export function writeAnimation(folder,frames,w,h,loop) {
  const fd=fs.openSync(path.join(folder,'animation.png'),'wx')
  let seq=0
  try{
    fs.writeFileSync(fd,Buffer.concat([signature,header(w,h),chunk('acTL',u32(frames.length),u32(loop?0:1))]))
    for(const frame of frames){
      const ctl=Buffer.alloc(26)
      ctl.writeUInt32BE(seq++,0);ctl.writeUInt32BE(w,4);ctl.writeUInt32BE(h,8)
      // 从绝对时间换算，避免 24 fps 的小数帧长不断积累误差。
      const rate=Math.min(24000,Math.floor(65534000000/frame.durationUs))
      if(rate<1)throw Error('单帧停留时间超出 APNG 上限')
      const ticks=t=>Math.round(t*rate/1e6)
      ctl.writeUInt16BE(Math.max(1,ticks(frame.startUs+frame.durationUs)-ticks(frame.startUs)),20)
      ctl.writeUInt16BE(rate,22)
      fs.writeFileSync(fd,chunk('fcTL',ctl))
      const data=imageData(path.join(folder,frame.file))
      // 整张替换，不能把先前的帽檐留在新帧的透明区。
      fs.writeFileSync(fd,seq===1?chunk('IDAT',data):chunk('fdAT',u32(seq++),data))
    }
    fs.writeFileSync(fd,end)
  }finally{fs.closeSync(fd)}
}

// 所有姿势共享一个裁剪范围。相邻格子用 2 px 的透明边隔开，超大图集自动分页。
export function writeAtlases(dir,frames,w,rect,edge=4096){
  const cw=rect.width+4,ch=rect.height+4
  // 均分图块，避免第一页装满、最后一页却只剩零星几格。加倍时旧页可以原样复用。
  if(!frames.length)return []
  if(!Number.isInteger(edge)||edge<Math.max(cw,ch)||edge>4096)throw Error('图集边长不足以放下一帧，或超过 4096')
  const maxCols=Math.floor(edge/cw),maxRows=Math.floor(edge/ch)
  const pageCount=Math.ceil(frames.length/(maxCols*maxRows))
  const perPage=Math.ceil(frames.length/pageCount)
  const ncol=Math.min(maxCols,Math.max(Math.ceil(perPage/maxRows),Math.ceil(Math.sqrt(perPage*ch/cw))))
  const pages=[]
  for(let base=0;base<frames.length;base+=perPage){
    const batch=frames.slice(base,base+perPage)
    const width=cw*Math.min(batch.length,ncol),height=ch*Math.ceil(batch.length/ncol)
    const atlas=Buffer.alloc(4*width*height)
    for(const [i,frame] of batch.entries()){
      const x=i%ncol*cw+2,y=Math.floor(i/ncol)*ch+2
      const rows=inflateSync(imageData(path.join(dir,frame.file)))
      for(let row=0;row<rect.height;row++){
        const src=(row+rect.y)*(w*4+1)+1,dst=((y+row)*width+x)*4
        for(let k=4;k<(rect.x+rect.width)*4;k++)rows[src+k]+=rows[src+k-4]
        rows.copy(atlas,dst,src+4*rect.x,src+4*(rect.x+rect.width))
      }
      frame.sprite={page:pages.length,x,y}
    }
    const file='atlas-'+pages.length+'.png'
    writePng(path.join(dir,file),atlas,width,height)
    pages.push({file,width,height})
  }
  return pages
}
