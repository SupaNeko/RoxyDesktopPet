// 只在片头采样一次，避免压缩噪点造成抠像阈值逐帧漂移。
const clamp = x => Math.min(1, Math.max(0, x))
const smooth = (a,b,x) => { const t=clamp((x-a)/(b-a)); return t*t*(3-2*t) }
const byte = x => Math.min(255,Math.max(0,Math.round(x)))

export function measureKey(pixels,w,h,mode='auto') {
  if (mode==='none') return null
  const samples=[]
  for (let y=1;y<h;y+=Math.max(1,Math.floor(h/128))) {
    for (const x of [Math.floor(w*.015),Math.floor(w*.985)]) {
      const i=4*(y*w+x)
      samples.push([...pixels.subarray(i,i+4)])
    }
  }
  const [r,g,b,a]=[0,1,2,3].map(k=>samples.map(p=>p[k]).sort((x,y)=>x-y)[samples.length>>1])
  const blue=mode==='auto'? b>g : mode==='blue'
  const dominance=blue? b-Math.max(g,r) : g-Math.max(b,r)
  if (mode==='auto' && a<16) return null
  if (dominance<55) throw Error('画面两侧未检测到指定的纯色幕。原本已透明或希望保留背景时用 --key none。')
  return {blue,screen:[r,g,b],lum:.299*r+.587*g+.114*b,
          strength:blue?b-(r+g)/2:g-(r+b)/2}
}

// 色度用于判断前后景，借助全分辨率亮度恢复被 4:2:0 采样吃掉的深色描边。
export function keyFrame(p,key) {
  if(!key) return
  const {blue,lum,strength}=key
  const c=blue?2:1, s=3-c, lumaWeight=blue ? .114 : .587
  for (let i=0;i<p.length;i+=4) {
    const d=p[i+c]-(p[i]+p[i+s])*.5
    // 只中和幕布色占优的像素，不把金色滚边、肤色或发色一并去饱和。
    if (d<=1 || p[i+c]<=Math.max(p[i],p[i+s])) continue
    const y=.299*p[i]+.587*p[i+1]+.114*p[i+2]
    const core=clamp((strength*.795-d)/(strength*.72))
    if(core<.12 && Math.abs(y-lum)<18) { p.writeUInt32LE(0,i);continue }
    const contrast=y<lum?(lum-y)/Math.max(22,lum-26):(y-lum)/Math.max(22,246-lum)
    let a=Math.max(smooth(.49,.88,core),clamp((.2*core+.8*contrast-.095)/.81))
    if (Math.abs(y-lum)<Math.min(38,.37*lum) && d>strength*.24) a*=smooth(.14,.63,a)
    if (a<.025) { p.writeUInt32LE(0,i);continue }
    const spill=(d-.5)*smooth(2,20,d)
    let adjust=0
    if(a<1) {
      const original=(y-(1-a)*lum)/Math.max(.1,a)
      adjust=(y<lum ? Math.max(12,Math.min(61,original)) : Math.min(251,original))-y
    }
    p[i]=byte(p[i]+lumaWeight*spill+adjust)
    p[i+s]=byte(p[i+s]+lumaWeight*spill+adjust)
    p[i+c]=byte(Math.min(p[i+c]-(1-lumaWeight)*spill+adjust,Math.max(p[i],p[i+s])+1))
    p[i+3]=byte(a*p[i+3])
  }
}

// 固定画布上取主连通域，连同它附近的独立小块（例如悬浮宝石、发饰）一起保留。
// 不按每帧的外接矩形裁剪或缩放。多主体素材用 --all-subjects 跳过这一步。
export function subjectFilter(w,h) {
  const count=w*h, label=new Int32Array(count), queue=new Int32Array(count)
  const radius=Math.max(3, Math.round(.055*Math.min(w,h)))
  return p=>{
    label.fill(0)
    let id=0,main=0,largest=0
    for(let i=0;i<count;i++) {
      if(label[i]||p[4*i+3]<12) continue
      label[i]=++id
      queue[0]=i
      let end=1
      for(let k=0;k<end;k++){
        const at=queue[k], x=at%w
        for(let j=at-w;j<=at+w;j+=w){
          if(j<0||j>=count) continue
          for(let q=j-(x>0?1:0);q<=j+(x<w-1?1:0);q++){
            if(!label[q]&&p[4*q+3]>=12){label[q]=id;queue[end++]=q}
          }
        }
      }
      if(end>largest){largest=end;main=id}
    }
    if(main===0||id===1) return
    // 从主体边界向外搜索，保留落在邻域内的整块细节。
    const keep=new Uint8Array(id+1)
    keep[main]=1
    let n=0
    for(let i=0;i<count;i++) if(label[i]===main) queue[n++]=i
    let start=0
    for(let step=0;step<radius && start<n;step++) {
      const limit=n
      while(start<limit) {
        const at=queue[start++], x=at%w
        for(let dir=0;dir<4;dir++){
          if((dir===0&&!x)||(dir===1&&x===w-1))continue
          const q=at+(dir===0?-1:dir===1?1:dir===2?-w:w)
          if(q<0||q>=count) continue
          if(!label[q]){label[q]=-1;queue[n++]=q}
          else if(label[q]>0)keep[label[q]]=1
        }
      }
    }
    for(let i=0;i<count;i++)if(label[i]<=0||!keep[label[i]])p.writeUInt32LE(0,i*4)
  }
}

export function bounds(p,w,h) {
  let left=w,top=h,right=-1,bottom=-1
  for(let i=3;i<p.length;i+=4){
    if(!p[i])continue
    const n=i>>2,x=n%w,y=(n/w)|0
    left=Math.min(left,x);top=Math.min(top,y);right=Math.max(right,x);bottom=Math.max(bottom,y)
  }
  return right<0 ? null : {left,top,right,bottom}
}

// 对比上一张真正选中的画，慢动作不会被无限吞并。局部差异防止把眨眼当成静帧。
export function difference(p,ref,w,h) {
  const step=Math.max(8,Math.round(Math.min(w,h)/24))
  const cols=Math.ceil(w/step),cells=new Float64Array(cols*Math.ceil(h/step))
  let total=0,active=0,peak=0
  for(let i=0;i<p.length;i+=4){
    const a=p[i+3],b=ref[i+3]
    if(!(a||b))continue
    const d=(Math.abs(a-b)*255+Math.abs(p[i]*a-ref[i]*b)+
      Math.abs(p[i+1]*a-ref[i+1]*b)+Math.abs(p[i+2]*a-ref[i+2]*b))/(4*255*255)
    const k=i>>2
    const j=((k%w/step)|0)+cols*((k/(w*step))|0)
    cells[j]+=d
    peak=Math.max(peak,cells[j])
    total+=d
    active+=Math.max(a,b)/255
  }
  return {mean:total/Math.max(1,active),peak:peak/(step*step)}
}
