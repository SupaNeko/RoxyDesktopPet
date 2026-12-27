import { getCurrentWindow } from '@tauri-apps/api/window';
import { inTauri } from './api';

// Tauri 启动时已创建各个隐藏窗口。第一次真正显示或再次切回时才加载页面数据。
export function onWindowActive(refresh: () => void) {
  let disposed = false;
  let focused = false;
  function handle() {
    focused = true;
    refresh();
  }
  window.addEventListener('focus', handle);
  if (!inTauri()) handle();
  else
    void getCurrentWindow()
      .isVisible()
      .catch(() => true)
      .then((visible) => {
        if (visible && !disposed && !focused) handle();
      });
  return () => {
    disposed = true;
    window.removeEventListener('focus', handle);
  };
}
