// 用本机 FFmpeg 解码，Node 负责抠像、挑帧和打包。无需联网或模型。
import fs from 'node:fs'
import path from 'node:path'
import { spawn, execFileSync } from 'node:child_process'
import { once } from 'node:events'
import { fileURLToPath } from 'node:url'
import { bounds, difference, keyFrame, measureKey, subjectFilter } from './matte.mjs'
import { writeAnimation, writeAtlases, writePng } from './png.mjs'

const here=path.dirname(fileURLToPath(import.meta.url))
const maxFrames=1800
function tool(name) {
  const local=path.resolve(here,'../../voice/runtime/Library/bin',name+'.exe')
  return process.env[name.toUpperCase()] || (fs.existsSync(local)?local:name)
}
function options(args) {
  const input=args[0]
  if(!input||input==='--help')throw Error('用法：node scripts/frames/extract.mjs 视频 [--out 新目录] [--key auto|green|blue|none] [--merge balanced|careful|none] [--max-edge 1280] [--atlas-edge 4096] [--all-subjects] [--loop]')
  const opt={input:path.resolve(input),key:'auto',merge:'balanced',maxEdge:1280,atlasEdge:4096,loop:false,all:false}
  if(!fs.statSync(opt.input,{throwIfNoEntry:false})?.isFile())throw Error('找不到视频文件')
  for(let i=1;i<args.length;i++){
    switch(args[i]){
      case '--out': opt.out=path.resolve(args[++i]);break
      case '--key': opt.key=args[++i];break
      case '--merge': opt.merge=args[++i];break
      case '--max-edge': opt.maxEdge=Number(args[++i]);break
      case '--atlas-edge': opt.atlasEdge=Number(args[++i]);break
      case '--all-subjects': opt.all=true;break
      case '--loop': opt.loop=true;break
      default: throw Error('未知参数：'+args[i])
    }
  }
  if(!Number.isInteger(opt.atlasEdge)||opt.atlasEdge<64||opt.atlasEdge>4096)throw Error('图集最长边必须在 64～4096 以内')
  if(!['auto','green','blue','none'].includes(opt.key)||!['balanced','careful','none'].includes(opt.merge)||
     !Number.isInteger(opt.maxEdge)||opt.maxEdge<64||opt.maxEdge>4092)throw Error('请检查颜色、合帧模式或最长边（64～4092）')
  if(!opt.out){
    const p=path.parse(opt.input),root=path.join(p.dir,p.name+'-frames')
    opt.out=root
    for(let n=2;fs.existsSync(opt.out);n++)opt.out=root+'-'+n
  }
  if(fs.existsSync(opt.out))throw Error('目标已存在，请另选新目录：'+opt.out)
  return opt
}

// 很小的 APNG 有时会被 FFmpeg 按单张 PNG 打开，明确识别首个动画控制块。
function demuxer(file) {
  if(!/\.a?png$/i.test(file))return []
  const fd=fs.openSync(file,'r'),head=Buffer.alloc(41)
  try{ fs.readSync(fd,head,0,head.length,0) }finally{ fs.closeSync(fd) }
  return head.toString('ascii',37,41)==='acTL'?['-f','apng','-ignore_loop','1']:[]
}

function probe(opt) {
  const args=['-v','error','-protocol_whitelist','file,pipe','-select_streams','v:0','-read_intervals','%+#'+(maxFrames+2),
    '-show_entries','stream=width,height,avg_frame_rate,nb_frames,duration:stream_side_data=rotation:frame=best_effort_timestamp_time,duration_time,pkt_duration_time',
    '-of','json',...demuxer(opt.input),opt.input]
  const {streams,frames}=JSON.parse(execFileSync(tool('ffprobe'),args,{timeout:90000,maxBuffer:12*1024*1024,windowsHide:true}))
  const v=streams?.[0]
  if(!v||!frames?.length) throw Error('没有解码到视频画面')
  if(frames.length>maxFrames||+v.nb_frames>maxFrames) throw Error('请先裁成不超过 '+maxFrames+' 帧的短片')
  let {width,height}=v
  if(v.side_data_list?.some(t=>Math.abs(t.rotation)%180===90))[width,height]=[height,width]
  const scale=Math.min(1,opt.maxEdge/Math.max(width,height))
  const w=Math.round(width*scale),h=Math.round(height*scale)
  if(w<8||h<8||w*h*frames.length>800e6)throw Error('尺寸不适合短动画，请裁短或设置更小的 --max-edge')
  const [a,b]=v.avg_frame_rate.split('/').map(Number)
  const origin=Number(frames[0].best_effort_timestamp_time)
  const times=frames.map((f,i)=>{
    const t=Number(f.best_effort_timestamp_time)-origin
    return Math.round(1e6*(Number.isFinite(t)?t:i*b/a))
  })
  const last=frames.at(-1)
  const remaining=+v.duration-times.at(-1)/1e6
  const step=Number(last.duration_time)||Number(last.pkt_duration_time)||(remaining>0?remaining:b/a)
  times.push(times.at(-1)+Math.round(step*1e6))
  if(times.some((t,i)=>!Number.isSafeInteger(t)||(i>0&&t<=times[i-1])))throw Error('时间戳不递增，无法保留原始节奏')
  return {w,h,times}
}

async function* decode(input,w,h,n) {
  const p=spawn(tool('ffmpeg'),['-nostdin','-v','error','-xerror','-protocol_whitelist','file,pipe',...demuxer(input),'-i',input,
    '-map','0:v:0','-an','-vf','scale='+w+':'+h+':flags=lanczos','-fps_mode','passthrough',
    '-frames:v',String(n+1),'-pix_fmt','rgba','-f','rawvideo','pipe:1'],
    {windowsHide:true,stdio:['ignore','pipe','pipe'],timeout:240000})
  let err='',index=0,offset=0,buf=Buffer.allocUnsafe(w*h*4)
  p.stderr.on('data',chunk=>{err=(err+chunk).slice(-800)})
  const done=once(p,'close').catch(e=>[-1,e.message])
  try{
    for await(const block of p.stdout){
      for(let start=0;start<block.length;){
        const take=Math.min(buf.length-offset,block.length-start)
        block.copy(buf,offset,start,start+take);start+=take;offset+=take
        if(offset===buf.length){
          if(index>=n)throw Error('实际解码帧数超过预期')
          yield buf;index++;offset=0;buf=Buffer.allocUnsafe(w*h*4)
        }
      }
    }
    const [code,why]=await done
    if(code!==0||offset||index!==n)throw Error('解码不完整 '+index+'/'+n+'。'+(err||why||''))
  }finally{if(p.exitCode===null)p.kill()}
}

const label=i=>String(i).padStart(4,'0')+'.png'
async function extract(opt,dir){
  const {w,h,times}=probe(opt)
  const n=times.length-1,frames=[],measurements=[]
  const filter=subjectFilter(w,h)
  // 全局差异和局部峰值两项任一越线，就换下一张姿势。
  const limits={balanced:[.023,.125],careful:[.009,.07],none:[0,0]}[opt.merge]
  let key,prev,i=0,x=w,y=h,right=-1,bottom=-1,first
  for(const folder of ['frames','poses'])fs.mkdirSync(path.join(dir,folder))
  for await(const pixels of decode(opt.input,w,h,n)){
    if(i===0)key=measureKey(pixels,w,h,opt.key)
    keyFrame(pixels,key)
    if(!opt.all&&key)filter(pixels)
    const box=bounds(pixels,w,h)
    if(box){
      first??=box;x=Math.min(x,box.left);y=Math.min(y,box.top)
      right=Math.max(right,box.right);bottom=Math.max(bottom,box.bottom)
    }
    const file='frames/'+label(i)
    writePng(path.join(dir,file),pixels,w,h)
    const diff=prev?difference(pixels,prev,w,h):{mean:1,peak:1}
    const keep=diff.mean>=limits[0]||diff.peak>=limits[1]||i===n-1||(Boolean(box)!==Boolean(measurements.at(-1)?.box))
    if(keep){
      const pose='poses/'+label(frames.length)
      fs.copyFileSync(path.join(dir,file),path.join(dir,pose))
      frames.push({file:pose,sourceFrame:i,startUs:times[i],durationUs:0})
      prev=pixels
    }
    frames.at(-1).durationUs=times[i+1]-frames.at(-1).startUs
    measurements.push({i,atUs:times[i],box,kept:keep,mean:+diff.mean.toFixed(5),peak:+diff.peak.toFixed(5)})
    if(++i%60===0)console.log('已处理 '+i+'/'+n+' 帧')
  }
  if(!first)throw Error('未找到前景，请检查幕布颜色')
  const rect={x,y,width:right-x+1,height:bottom-y+1}
  const anchor={x:Math.round((first.left+first.right+1)/2),y:first.bottom+1}
  writeAnimation(dir,frames,w,h,opt.loop)
  const pages=writeAtlases(dir,frames,w,rect,opt.atlasEdge)
  const data={version:1,width:w,height:h,sourceFrames:n,durationUs:times[n],loop:opt.loop,anchor,rect,pages,frames}
  fs.writeFileSync(path.join(dir,'animation.json'),JSON.stringify(data,null,2)+'\n')
  fs.writeFileSync(path.join(dir,'analysis.json'),JSON.stringify({key,thresholds:limits,measurements},null,2)+'\n')
  const tpl=fs.readFileSync(path.join(here,'preview.html'),'utf8')
  fs.writeFileSync(path.join(dir,'preview.html'),tpl.replace('/*ANIMATION*/null',JSON.stringify(data)))
  return {width:w,height:h,n,poses:frames.length,seconds:data.durationUs/1e6,rect,pages:pages.length}
}

async function main(){
  const opt=options(process.argv.slice(2))
  const parent=path.dirname(opt.out)
  fs.mkdirSync(parent,{recursive:true})
  const temp=fs.mkdtempSync(path.join(parent,'.sprite-'))
  try{
    const result=await extract(opt,temp)
    if(fs.existsSync(opt.out))throw Error('输出目录刚被占用')
    fs.renameSync(temp,opt.out)
    console.log(JSON.stringify(result),'\n保存到 '+opt.out)
  }catch(e){
    // 只释放本次创建的临时目录；源文件和既有输出不参加清理。
    if(path.dirname(temp)===parent&&path.basename(temp).startsWith('.sprite-')&&
       fs.lstatSync(temp,{throwIfNoEntry:false})?.isDirectory()&&fs.realpathSync(temp)===path.join(fs.realpathSync(parent),path.basename(temp)))
      fs.rmSync(temp,{recursive:true,force:true})
    throw e
  }
}
main().catch(e=>{console.error(e.message);process.exitCode=1})
