import type { PetPose } from './petPosture';
import type { PetHead, PetHitTestRect } from './types';

// Q 版和普通探头共享任务栏吸附状态，不参与站立、坐下的主循环。
export type ControlPose = PetPose | 'gliding';
export const isTaskbarPose = (pose: ControlPose) => pose === 'peeking' || pose === 'gliding';

export interface PetControlsRequest {
  pose: ControlPose;
  head: PetHead;
  scale: number;
  bookRight?: number;
}

export interface PetControlsView {
  pose: ControlPose;
  head: PetHead;
  left: boolean;
  canPeek: boolean;
  rail: PetHitTestRect;
  menu: PetHitTestRect;
}

// 两个窗口收到的鼠标消息有先后。只有碰到人物像素才能打开，走过透明间隙只延续本次悬停。
export function controlsHover(show: (open: boolean) => void) {
  let body = false;
  let over = false;
  let visible = false;
  let timer: ReturnType<typeof setTimeout>;
  function dismiss() {
    clearTimeout(timer);
    body = over = false;
    if (visible) show(false);
    visible = false;
  }
  function update() {
    clearTimeout(timer);
    if (body && !visible) {
      visible = true;
      show(true);
    } else if (visible && !body && !over) {
      timer = setTimeout(dismiss, 260);
    }
  }
  return {
    pet(value: boolean) {
      body = value;
      update();
    },
    panel(value: boolean) {
      over = visible && value;
      update();
    },
    dismiss,
  };
}
