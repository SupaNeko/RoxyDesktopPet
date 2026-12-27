import { isThumbnail, presets } from './actionIcons';
import type { LocalAction, LocalActionDraft, LocalActionStatus } from './types';

// 这段固定说明不插入任何本机路径、参数或用户配置。
export const writingGuide =
  '请为 Windows 编写独立运行的一次性脚本，实现【填写目标】。使用我本机已有的【解释器或环境】，不依赖洛琪希 SDK 或 MCP。给出所需依赖、手动测试方法，以及桌宠设置中要填的程序绝对路径、逐项参数、工作目录和建议超时。脚本自行管理业务配置，重复执行先检查目标状态，等待需有上限。确认目标达成后才以 0 退出，失败返回非零。可向标准输出逐行打印 ROXY 加一个空格和 UTF-8 JSON，字段 type 为 progress 或 result，message 为简短中文，及时刷新。不要输出凭据。先提供可在终端独立验证的版本。';

export const runLabels: Record<LocalActionStatus, string> = {
  running: '运行中',
  success: '成功',
  failed: '失败',
  cancelled: '已取消',
  timedOut: '超时',
};

export function actionDraft(action?: LocalAction): LocalActionDraft {
  if (!action) return { name: '', program: '', args: [], cwd: '', timeoutSec: 180 };
  const { id, name, icon, program, args, cwd, timeoutSec } = action;
  return { id, name, icon, program, args: [...args], cwd: cwd ?? '', timeoutSec };
}

export function sameCommand(action: LocalAction, draft: LocalActionDraft): boolean {
  return (
    action.program === draft.program &&
    (action.cwd ?? '') === (draft.cwd ?? '') &&
    action.args.length === draft.args.length &&
    action.args.every((arg, i) => arg === draft.args[i])
  );
}

export function workingDirectory({ program, cwd }: LocalActionDraft): string {
  if (cwd) return cwd;
  const end = Math.max(program.lastIndexOf('/'), program.lastIndexOf('\\'));
  if (end < 0) return '程序所在目录';
  return program.slice(0, end === 2 && program[1] === ':' ? 3 : end);
}

export function validateAction(draft: LocalActionDraft): LocalActionDraft {
  const name = draft.name.trim();
  const absolute = /^(?:[a-z]:[\\/]|[\\/]{2}[^\\/]+[\\/][^\\/]+)/i;
  if (!name || [...name].length > 80) throw Error('请填写 1 至 80 个字的动作名称');
  if (
    draft.icon !== undefined &&
    !presets.some((item) => item.key === draft.icon) &&
    !isThumbnail(draft.icon)
  )
    throw Error('请选择内置图标或重新选择图片');
  if (!absolute.test(draft.program) || !/\.exe$/i.test(draft.program))
    throw Error('请选择 .exe 程序的绝对路径，脚本文件请放在参数中');
  if (draft.cwd?.trim() && !absolute.test(draft.cwd))
    throw Error('请填写工作目录的绝对路径，或留空使用程序所在目录');
  if (!Number.isInteger(draft.timeoutSec) || draft.timeoutSec < 1 || draft.timeoutSec > 3600)
    throw Error('超时须为 1 至 3600 秒的整数');
  // 显式投影，不向保存接口携带信任、置顶或运行状态，保留空参数和所有空格。
  return {
    id: draft.id,
    icon: draft.icon,
    name,
    program: draft.program,
    args: [...draft.args],
    cwd: draft.cwd?.trim() ? draft.cwd : undefined,
    timeoutSec: draft.timeoutSec,
  };
}
