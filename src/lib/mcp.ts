import type { McpServerRequest } from './types';

export function emptyMcpForm(): McpServerRequest {
  return {
    name: '',
    transport: 'remote',
    command: '',
    args: '',
    env: '',
    url: '',
    headers: '',
    timeout_seconds: 120,
  };
}

function parseJson(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    throw new Error('JSON 格式有误，请检查双引号、逗号和括号。');
  }
}

function asObject(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value))
    throw new Error('请提供一个 JSON 对象。');
  return value as Record<string, unknown>;
}

function argumentsList(value: unknown): string[] {
  if (!Array.isArray(value) || value.some((item) => typeof item !== 'string'))
    throw new Error('args 应为字符串数组。');
  return value;
}

function toPairs(raw: string): Record<string, string> | undefined {
  const result = new Map<string, string>();
  const keys = new Set<string>();
  for (const line of raw.split('\n').map((s) => s.trim())) {
    if (!line || line.startsWith('#')) continue;
    const sep = line.indexOf('=');
    const key = line.slice(0, sep).trim();
    if (sep < 1 || !key || keys.has(key.toLowerCase()))
      throw new Error('请检查每行的 KEY=VALUE 格式和重复键名。');
    keys.add(key.toLowerCase());
    result.set(key, line.slice(sep + 1).trim());
  }
  return result.size ? Object.fromEntries(result) : undefined;
}

function toLines(raw: unknown): string {
  if (raw === undefined) return '';
  return Object.entries(asObject(raw))
    .map(([key, value]) => {
      if (
        !key.trim() ||
        key.trim().startsWith('#') ||
        /[\n\r=]/.test(key) ||
        !['number', 'boolean', 'string'].includes(typeof value) ||
        /[\n\r]/.test(String(value))
      )
        throw new Error('环境变量和请求头应为单行键值。');
      return key + '=' + String(value);
    })
    .join('\n');
}

function timeout(value: unknown): number {
  if (typeof value !== 'number' || !Number.isInteger(value) || value < 1 || value > 3600)
    throw new Error('请填写 1 至 3600 秒的整数超时。');
  return value;
}

export function mcpFormToJson(form: McpServerRequest): string {
  const { name, command, url } = form;
  const base = { name, timeout: timeout(form.timeout_seconds) };
  if (form.transport === 'remote')
    return JSON.stringify({ ...base, url, headers: toPairs(form.headers) }, null, 2);
  const raw = form.args.trim();
  const args = raw.startsWith('[')
    ? argumentsList(parseJson(raw))
    : raw.split(/\s+/).filter(Boolean);
  return JSON.stringify({ ...base, command, args, env: toPairs(form.env) }, null, 2);
}

// 只用于编辑模式切换。保存时由 Rust 重新校验，已存储的凭据留在后端。
export function mcpJsonToForm(raw: string): McpServerRequest {
  let data = asObject(parseJson(raw));
  let name = '';
  if ('mcpServers' in data) {
    const entries = Object.entries(asObject(data.mcpServers));
    if (entries.length !== 1) throw new Error('请一次导入一个服务器配置。');
    name = entries[0][0];
    data = asObject(entries[0][1]);
  }
  if (data.name !== undefined && typeof data.name !== 'string') throw new Error('名称应为文本。');
  const form = emptyMcpForm();
  form.name = typeof data.name === 'string' && data.name.trim() ? data.name : name;
  form.timeout_seconds = timeout(data.timeout ?? data.timeout_seconds ?? 120);
  if (typeof data.url === 'string' && data.command === undefined) {
    form.url = data.url;
    form.headers = toLines(data.headers);
  } else if (typeof data.command === 'string' && data.url === undefined) {
    form.transport = 'stdio';
    form.command = data.command;
    form.args = JSON.stringify(argumentsList(data.args ?? []));
    form.env = toLines(data.env);
  } else throw new Error('请指定一项连接方式，远程用 url，本地用 command。');
  return form;
}
