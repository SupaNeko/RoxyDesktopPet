interface CloudTiming {
  gather: number;
  formed: number;
  launch: number;
  speed: number;
  x: number;
  y: number;
}

// 只用时间计算飞行位置，不按帧累加。出发后不再做缓动或透明度变化。
export function cloudPose(ms: number, timing: CloudTiming) {
  const { gather, formed, launch, speed, x, y } = timing;
  if (
    ![ms, gather, formed, launch, speed, x, y].every(Number.isFinite) ||
    !(gather < formed && formed <= launch && speed > 0)
  )
    throw Error('乌云的时序或速度不正确');
  const flight = Math.max(0, ms - launch);
  return { x: x + (speed * flight) / 1000, y, time: (ms - gather) / (formed - gather) };
}

export function cloudFrame(time: number, cycle: number) {
  if (!Number.isInteger(cycle) || cycle <= 0) throw Error('云层的循环帧数不正确');
  if (time < 0) return -1;
  const frame = Math.floor(time * cycle + 1e-8);
  return frame < cycle ? frame : cycle + (frame % cycle);
}
