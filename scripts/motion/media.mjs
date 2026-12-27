import fs from 'node:fs'
import path from 'node:path'
import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { root } from './browser.mjs'

const exe = process.platform === 'win32' ? '.exe' : ''
const command = name => {
  const override = process.env[name.toUpperCase()]
  if (override) return override
  const local = path.join(root, 'voice/runtime/Library/bin', name + exe)
  return fs.existsSync(local) ? local : name + exe
}
export const ffmpeg = command('ffmpeg'), ffprobe = command('ffprobe')
const safe = { windowsHide:true, timeout:120000, maxBuffer:64*1024*1024 }
const flags = ['-hide_banner','-nostdin','-v','error','-xerror','-y']
export const ff = (args,opts={}) => execFileSync(ffmpeg,[...flags,...args],{ ...safe, ...opts })
export function probe(file) {
  return JSON.parse(execFileSync(ffprobe, ['-v','error','-show_entries','stream=width,height,nb_frames,codec_name,r_frame_rate,duration','-of','json',file],safe)).streams
}
export function encode(dir, size, fps, n, fmt='frames/f%04d.png', dest='preview.mp4', color='0xf6f2ed') {
  const bg = 'color=c='+color+':s='+size+'x'+size+':r='+fps+',format=rgb24[bg];[bg][0:v]overlay=shortest=1:format=rgb,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p'
  const tmp = path.join(dir,'part-'+process.pid+'-'+dest)
  ff(['-framerate', String(fps),'-start_number','0','-i',fmt,'-filter_complex', bg,'-frames:v',String(n),
    '-an','-c:v','libx264','-preset','veryfast','-crf','13','-threads','4','-pix_fmt','yuv420p',
    '-colorspace','bt709','-color_primaries','bt709','-color_trc','bt709','-movflags','+faststart',tmp],{cwd:dir})
  const streams = probe(tmp)
  const v = streams[0]
  if (streams.length !== 1 || Number(v.nb_frames)!==n || v.width!==size || v.height!==size ||
    Math.abs(Number(v.duration)-n/fps)>.003) throw new Error('预览视频的时长、帧数或画布尺寸有误')
  fs.renameSync(tmp,path.join(dir,dest))
  return v
}

// 对实际落盘的 PNG 或视频逐帧解码。流式读取，内存上限与镜头长度无关。
export async function* rawFrames(input, size, count, extra=[],filters=[]) {
  const args = [...flags,...extra,'-threads','3','-i', input,...filters,'-an','-frames:v',String(count),'-pix_fmt','rgba','-f','rawvideo','pipe:1']
  const child = spawn(ffmpeg,args, { windowsHide:true, stdio:['ignore','pipe','pipe'], timeout:120000 })
  let log = ''
  child.stderr.on('data',b => { log = (log+b).slice(-1200) })
  const done = once(child,'close').catch(e => [1,e.message])
  const frameBytes = size*size*4
  let buffer = Buffer.allocUnsafe(frameBytes), offset=0, n=0
  try {
    for await (const block of child.stdout) {
      let start=0
      while (start<block.length) {
        const len = Math.min(block.length-start, frameBytes-offset)
        block.copy(buffer,offset,start,start+len)
        offset+=len
        start+=len
        if (offset === frameBytes) {
          n++
          yield buffer
          offset=0
          buffer=Buffer.allocUnsafe(frameBytes)
        }
      }
    }
    const [code,reason] = await done
    if (code!==0 || n!==count || offset) throw new Error('实际解码 '+n+'/'+count+' 帧。'+(log || reason || '请核对尺寸和帧数'))
  } finally {
    if (child.exitCode === null) child.kill()
  }
}
export async function decode(input,size,count,consume,extra=[]) {
  let i=0
  for await (const frame of rawFrames(input,size,count,extra)) await consume(frame,i++)
}

// 多帧只启动一个编码进程，按输入管道的背压限制内存。
export async function writeSequence(dest,size,from,count,generate) {
  const args=[...flags,'-f','rawvideo','-pix_fmt','rgba','-s',size+'x'+size,'-i','pipe:0',
    '-c:v','png','-compression_level','4','-threads','2','-frames:v',String(count),'-start_number',String(from),dest]
  const child=spawn(ffmpeg,args,{windowsHide:true,stdio:['pipe','ignore','pipe'],timeout:180000})
  let log=''
  child.stderr.on('data',b=>{log=(log+b).slice(-1200)})
  child.stdin.on('error',e=>{log+=e.message})
  const done=once(child,'close').catch(e=>[1,e.message])
  let n=0
  try {
    for await (const frame of generate) {
      if (frame.length!==size*size*4 || n>=count) throw new Error('编码输入不符')
      if (child.stdin.destroyed) throw new Error('编码进程意外退出 '+log)
      if (!child.stdin.write(frame)) await Promise.race([once(child.stdin,'drain'),done])
      n++
    }
    child.stdin.end()
    const [code,reason]=await done
    if(code!==0||n!==count)throw new Error('编码帧数不符 '+(log||reason||n))
  } finally {
    if (child.exitCode===null) child.kill()
  }
}
export const png = (data,w,h=w) => ff(['-f','rawvideo','-pix_fmt','rgba','-s',w+'x'+h,'-i','pipe:0','-frames:v','1','-c:v','png','-f','image2pipe','pipe:1'],{input:data})
