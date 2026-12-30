import { invoke, isTauri } from '@tauri-apps/api/core';
import type { ControlPose, PetControlsRequest, PetControlsView } from './petControls';
import type {
  ActionPathKind,
  ActionBookStatus,
  LocalActionChange,
  LocalActionNotice,
  LocalActionSnapshot,
  QuickAction,
  AppSettings,
  AgentRun,
  LearningHome,
  StudyChange,
  StudyEdit,
  AppWindow,
  HardwareStats,
  McpServerRequest,
  McpServerStatus,
  McpToolInfo,
  MemoryDocument,
  Message,
  Mood,
  NowPlaying,
  PetEmotion,
  PetHead,
  PetHitTestLayout,
  QuizAnswerResult,
  VoiceRuntime,
  StudyHistory,
  TaskbarApp,
  Todo,
  ToolHookStatus,
  ToolHookToolInfo,
  UsageSummary,
  VoiceMode,
  WordGroup,
  WordItem,
} from './types';

export const inTauri = () => typeof window !== 'undefined' && isTauri();
const preview = () => import('./preview');

export async function getSettings(): Promise<AppSettings> {
  return inTauri() ? invoke('get_settings') : { ...(await preview()).settings };
}

export async function setPetHead(head: PetHead): Promise<PetHead> {
  if (inTauri()) return invoke('set_pet_head', { head });
  const { settings } = await preview();
  return (settings.pet_head = head);
}

export async function saveSettings(request: AppSettings): Promise<AppSettings> {
  return inTauri() ? invoke('save_settings', { request }) : (await preview()).save(request);
}

export async function getMood(): Promise<Mood> {
  return inTauri() ? invoke('get_mood') : (await preview()).mood;
}

export async function listMemories(): Promise<MemoryDocument[]> {
  return inTauri() ? invoke('list_memories') : [...(await preview()).documents];
}

export async function updateMemoryDocument(
  id: MemoryDocument['id'],
  body: string,
  revision: number,
): Promise<MemoryDocument> {
  return inTauri()
    ? invoke('update_memory_document', { id, body, revision })
    : (await preview()).updateDocument(id, body, revision);
}

export async function listMainSessionHistory(
  oldest?: Pick<Message, 'id' | 'created_at'>,
  limit = 50,
): Promise<Message[]> {
  return inTauri()
    ? invoke('list_main_session_history', {
        before: oldest?.created_at,
        beforeId: oldest?.id,
        limit,
      })
    : [];
}

export async function sendMessage(content: string): Promise<Message> {
  return inTauri() ? invoke('send_text_message', { content }) : (await preview()).reply(content);
}

export async function getVoiceRuntime(checkOutput: boolean): Promise<VoiceRuntime> {
  return inTauri()
    ? invoke<VoiceRuntime>('get_voice_runtime', { checkOutput })
    : { listening: false, output: checkOutput ? (await preview()).voiceOutput : null };
}

export async function setVoiceInputMode(mode: VoiceMode): Promise<VoiceMode> {
  if (inTauri()) return invoke('set_voice_input_mode', { mode });
  (await preview()).settings.voice_input_mode = mode;
  return mode;
}

export async function startVoiceListening(): Promise<void> {
  if (inTauri()) await invoke('start_voice_listening');
}
export async function stopVoiceListening(): Promise<void> {
  if (inTauri()) await invoke('stop_voice_listening');
}
export async function listMicrophoneDevices(): Promise<string[]> {
  return inTauri() ? invoke('list_microphone_devices') : [];
}
export async function beginShortcutCapture(): Promise<void> {
  if (!inTauri()) throw Error('请在桌面应用中设置快捷键');
  await invoke('begin_shortcut_capture');
}
export async function cancelShortcutCapture(): Promise<void> {
  if (inTauri()) await invoke('cancel_shortcut_capture');
}
export async function testVoiceOutput(emotion: PetEmotion): Promise<void> {
  if (inTauri()) await invoke('test_voice_output', { emotion });
}
export async function listTodos(): Promise<Todo[]> {
  return inTauri() ? invoke('list_todos') : [];
}
export async function deleteTodo(id: string): Promise<boolean> {
  return inTauri() ? invoke('delete_todo', { id }) : true;
}

export async function openAppWindow(label: AppWindow): Promise<void> {
  if (inTauri()) await invoke('open_app_window', { label });
  else location.search = '?view=' + label;
}

export async function getUsageStats(): Promise<UsageSummary[]> {
  return inTauri() ? invoke('get_usage_stats') : (await preview()).usage;
}
export async function openPetMenu(x: number, y: number): Promise<void> {
  if (inTauri()) await invoke('show_pet_menu', { x, y });
}

export async function toggleProactiveEnabled(): Promise<boolean> {
  if (inTauri()) return invoke('toggle_proactive_enabled');
  const { settings } = await preview();
  return (settings.proactive_enabled = !settings.proactive_enabled);
}

export async function toggleStudyEnabled(): Promise<boolean> {
  if (inTauri()) return invoke('toggle_study_enabled');
  const { settings } = await preview();
  return (settings.study_enabled = !settings.study_enabled);
}

export async function setMousePassthrough(enabled: boolean): Promise<void> {
  if (inTauri()) await invoke('set_mouse_passthrough', { enabled });
}
export async function getMousePassthrough(): Promise<boolean> {
  return inTauri() ? invoke('get_mouse_passthrough') : false;
}

export async function petAtTaskbar(): Promise<boolean> {
  return inTauri() ? invoke('pet_at_taskbar') : false;
}

export async function dockPetForPeek(): Promise<void> {
  if (inTauri()) await invoke('dock_pet_for_peek');
}

export type GlideStep = 'moved' | 'edge' | 'paused' | 'detached';
export async function glidePet(delta: number): Promise<GlideStep> {
  return inTauri() ? invoke('glide_pet', { delta }) : 'paused';
}

export async function setPetControls(request: PetControlsRequest | null): Promise<void> {
  if (inTauri()) await invoke('set_pet_controls', { request });
}

export async function getPetControls(): Promise<PetControlsView | null> {
  if (inTauri()) return invoke('get_pet_controls');
  return {
    pose: 'standing', head: 'hat', canPeek: true, left: false,
    rail: { x: 8, y: 57, width: 36, height: 78 },
    menu: { x: 52, y: 22, width: 132, height: 154 },
  };
}

export async function setPoseMenu(open: boolean): Promise<void> {
  if (inTauri()) await invoke('set_pose_menu', { open });
}

export async function choosePetPose(pose: ControlPose): Promise<void> {
  if (inTauri()) await invoke('choose_pet_pose', { pose });
}

export async function updatePetHitTestLayout(request: PetHitTestLayout): Promise<void> {
  if (inTauri()) await invoke('update_pet_hit_test_layout', { request });
}

export async function listToolHookSupport(): Promise<ToolHookToolInfo[]> {
  return inTauri() ? invoke('list_tool_hook_support') : [];
}
export async function writeToolHookConfig(tool: string, item: string): Promise<ToolHookStatus> {
  return inTauri()
    ? invoke('write_tool_hook_config', { tool, item })
    : { status: 'not_configured', detail: '非 Tauri 环境' };
}
export async function removeToolHookConfig(tool: string, item: string): Promise<ToolHookStatus> {
  return inTauri()
    ? invoke('remove_tool_hook_config', { tool, item })
    : { status: 'not_configured', detail: '非 Tauri 环境' };
}
export async function testToolHook(tool: string): Promise<void> {
  if (inTauri()) await invoke('test_tool_hook', { tool });
}

export async function listMcpServers(): Promise<McpServerStatus[]> {
  return inTauri() ? invoke('list_mcp_servers') : [];
}
export async function addMcpServer(request: McpServerRequest): Promise<McpServerStatus> {
  if (!inTauri()) throw Error('请在桌面应用中配置 MCP 服务');
  return invoke('add_mcp_server', { request });
}
export async function updateMcpServer(
  id: number,
  request: McpServerRequest,
): Promise<McpServerStatus> {
  if (!inTauri()) throw Error('请在桌面应用中配置 MCP 服务');
  return invoke('update_mcp_server', { id, request });
}
export async function removeMcpServer(id: number): Promise<boolean> {
  return inTauri() ? invoke('remove_mcp_server', { id }) : true;
}
export async function setMcpServerEnabled(
  id: number,
  enabled: boolean,
): Promise<McpServerStatus | null> {
  return inTauri() ? invoke('set_mcp_server_enabled', { id, enabled }) : null;
}
export async function listMcpServerTools(id: number): Promise<McpToolInfo[]> {
  return inTauri() ? invoke('list_mcp_server_tools', { id }) : [];
}

export async function getTaskbarApps(): Promise<TaskbarApp[]> {
  return inTauri() ? invoke('get_taskbar_apps') : [];
}
export async function getHardwareStats(): Promise<HardwareStats> {
  return inTauri()
    ? invoke('get_hardware_stats')
    : {
        cpu_usage_percent: 0,
        memory_used_mb: 0,
        memory_total_mb: 0,
        gpu_name: null,
        gpu_usage_percent: null,
        gpu_memory_used_mb: null,
        gpu_memory_total_mb: null,
        gpu_temperature_celsius: null,
      };
}
export async function getNowPlaying(): Promise<NowPlaying | null> {
  return inTauri() ? invoke('get_now_playing') : null;
}

// ---- 日语学习模式 ----

const demoStudy = () => import('./learningPreview');

export async function getLearningHome(): Promise<LearningHome> {
  return inTauri() ? invoke('get_learning_home') : (await demoStudy()).home();
}
export async function listGroupWords(groupId: string): Promise<WordItem[]> {
  return inTauri() ? invoke('list_group_words', { groupId }) : (await demoStudy()).list(groupId);
}
export async function setStudyGroup(groupId: string | null): Promise<void> {
  if (inTauri()) await invoke('set_study_group', { groupId });
  else (await demoStudy()).choose(groupId);
}
export async function applyStudyChange(
  groupId: string,
  edit: StudyEdit,
  revision?: number,
): Promise<string> {
  return inTauri()
    ? invoke('apply_study_change', { groupId, edit, revision })
    : (await demoStudy()).apply(groupId, edit, revision);
}
export async function listStudyChanges(beforeId: number): Promise<StudyChange[]> {
  return inTauri() ? invoke('list_study_changes', { beforeId }) : [];
}
export async function undoStudyChange(changeId: number): Promise<string> {
  return inTauri() ? invoke('undo_study_change', { changeId }) : (await demoStudy()).undo(changeId);
}
export async function reimportWordGroups(): Promise<WordGroup[]> {
  return inTauri() ? invoke('reimport_word_groups') : (await demoStudy()).home().groups;
}
export async function organizeStudy(instruction: string): Promise<number> {
  if (!inTauri()) throw Error('请在桌面应用中使用后台整理');
  return invoke('organize_study', { instruction });
}
export async function dismissStudyGuide(id: number): Promise<string> {
  return inTauri() ? invoke('dismiss_study_guide', { id }) : (await demoStudy()).dismissGuide(id);
}
export async function practiceNow(): Promise<void> {
  if (!inTauri()) throw Error('请在桌面应用中开始复习');
  await invoke('practice_now');
}
export async function listAgentRuns(): Promise<AgentRun[]> {
  return inTauri() ? invoke('list_agent_runs') : (await demoStudy()).tasks;
}
export async function cancelAgentRun(id: number): Promise<void> {
  if (inTauri()) await invoke('cancel_agent_run', { id });
  else (await demoStudy()).cancel(id);
}
export async function answerQuiz(quizId: string, selectedIndex: number): Promise<QuizAnswerResult> {
  if (!inTauri())
    return {
      status: 'ok',
      correct_index: 0,
      selected_index: selectedIndex,
      is_correct: selectedIndex === 0,
    };
  return invoke('answer_quiz', { quizId, selectedIndex });
}

export async function listStudyHistory(): Promise<StudyHistory> {
  return inTauri() ? invoke('list_study_history') : { messages: [], quizzes: [] };
}

export async function dismissQuiz(quizId: string): Promise<void> {
  if (inTauri()) await invoke('dismiss_quiz', { quizId });
}

export async function getLocalActions(): Promise<LocalActionSnapshot> {
  return inTauri() ? invoke('get_local_actions') : (await preview()).localActions;
}

export async function updateLocalActions(
  revision: number,
  change: LocalActionChange,
): Promise<void> {
  if (inTauri()) await invoke('update_local_actions', { revision, change });
  else (await preview()).changeLocalActions(revision, change);
}

export async function chooseLocalActionPath(kind: ActionPathKind): Promise<string | null> {
  if (!inTauri()) throw Error('文件选择器只在桌面应用中可用，预览时可以手动输入路径');
  return invoke('choose_local_action_path', { kind });
}

// 翻书只管理面板。桌宠窗口拿不到动作列表，也没有启动脚本的权限。
export async function getActionBook(): Promise<ActionBookStatus> {
  return inTauri() ? invoke('get_action_book') : { available: false, open: false };
}

export async function setActionBookOpen(open: boolean): Promise<void> {
  if (inTauri()) await invoke('set_action_book_open', { open });
}

export async function dragActionBook(): Promise<void> {
  if (inTauri()) await invoke('drag_action_book');
}

export async function resetActionBook(): Promise<void> {
  if (inTauri()) await invoke('reset_action_book');
}

export async function listQuickActions(): Promise<QuickAction[]> {
  return inTauri() ? invoke('list_quick_actions') : [];
}

export async function runLocalAction(id: string): Promise<void> {
  if (!inTauri()) throw Error('浏览器预览无法启动本机程序');
  await invoke('run_local_action', { id });
}

export async function cancelLocalAction(id: string, runId: string): Promise<void> {
  if (!inTauri()) throw Error('浏览器预览没有运行中的动作');
  await invoke('cancel_local_action', { id, runId });
}

export async function takeLocalActionNotices(): Promise<LocalActionNotice[]> {
  return inTauri() ? invoke('take_local_action_notices') : [];
}
