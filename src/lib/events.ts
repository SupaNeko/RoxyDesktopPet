import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { inTauri } from './api';
import type { PetDrop } from './petPosture';
import type { ControlPose, PetControlsView } from './petControls';
import type { CapturedBinding, Message, Mood, PetHead, Todo, VoiceMode, VoiceStatus } from './types';

interface AppEvents {
  'assistant-message': Message;
  'local-actions-changed': void;
  'quick-actions-changed': void;
  'action-book-changed': void;
  'local-action-notices': void;
  'voice-transcript': void;
  'voice-status': VoiceStatus;
  'pet-playback': { id: string; playing: boolean };
  'voice-input-mode-changed': VoiceMode;
  'shortcut-capture-preview': CapturedBinding;
  'shortcut-captured': CapturedBinding;
  'proactive-enabled-changed': boolean;
  'study-enabled-changed': boolean;
  'study-quiz-ttl-changed': number;
  'study-progress-changed': void;
  'study-quiz-closed': string;
  'agent-runs-changed': void;
  'pet-outfit-changed': string;
  'pet-head-changed': PetHead;
  'pet-auto-move-changed': boolean;
  'pet-hover-changed': boolean;
  'pet-controls-changed': PetControlsView | null;
  'pet-controls-hover': boolean;
  'pet-control-pointed': 'head' | 'motion' | 'menu' | null;
  'pet-controls-cover-book': boolean;
  'pet-controls-dismissed': void;
  'pet-pose-requested': ControlPose;
  'pet-dragged': void;
  'pet-tapped': void;
  'pet-position-reset': void;
  'pet-dropped': PetDrop;
  'mouse-passthrough-changed': boolean;
  'todo-created': Todo;
  'todos-changed': void;
  'mood-changed': Mood;
  'memory-documents-changed': void;
  'mcp-servers-changed': number;
}

// 某项订阅失败不影响其他订阅。即使组件在 IPC 返回前销毁，也要释放迟到的监听器。
export function subscriptionScope(onError: (error: unknown) => void) {
  let closed = false;
  const pending = new Set<UnlistenFn>();
  function register<T>(
    subscribe: (handle: (value: T) => void) => Promise<UnlistenFn>,
    handle: (value: T) => void,
  ) {
    if (closed) return;
    void subscribe((value) => {
      if (!closed) handle(value);
    })
      .then((unlisten) => {
        if (closed) unlisten();
        else pending.add(unlisten);
      })
      .catch((e) => {
        if (!closed) onError(e);
      });
  }
  function on<K extends keyof AppEvents>(event: K, handle: (payload: AppEvents[K]) => void) {
    if (inTauri())
      register<AppEvents[K]>((fn) => listen<AppEvents[K]>(event, (e) => fn(e.payload)), handle);
  }
  function close() {
    closed = true;
    for (const unlisten of pending) unlisten();
    pending.clear();
  }
  return { register, on, close };
}

// 同一窗口反复获得焦点时只应用最后一次异步读取，避免旧请求覆盖刚保存的数据。
export function latestRead<T>(
  load: () => Promise<T>,
  apply: (value: T) => void,
  fail: (error: unknown) => void,
) {
  let version = 0;
  return async () => {
    const request = ++version;
    try {
      const result = await load();
      if (request === version) apply(result);
    } catch (e) {
      if (request === version) fail(e);
    }
  };
}
