import { describe, it, expect } from 'vitest';
import { mcpFormToJson, mcpJsonToForm, emptyMcpForm } from './mcp';

describe('MCP 编辑模式切换', () => {
  it('保留含空格的命令参数、掩码和等号', () => {
    const form = mcpJsonToForm(
      JSON.stringify({
        mcpServers: {
          工具: {
            command: 'demo',
            args: ['a b', 'D:\\demo x'],
            env: { KEY: 'a=b==', TOKEN: '••••••' },
            timeout: 15,
          },
        },
      }),
    );
    expect(form.name).toBe('工具');
    expect(form.timeout_seconds).toBe(15);
    expect(JSON.parse(form.args)).toEqual(['a b', 'D:\\demo x']);
    expect(mcpJsonToForm(mcpFormToJson(form))).toEqual(form);
  });
  it('保留远程服务的地址和请求头', () => {
    const form = {
      ...emptyMcpForm(),
      name: '天气',
      url: 'https://example.test/••••••',
      headers: 'X-Auth=••••••',
    };
    expect(mcpJsonToForm(mcpFormToJson(form))).toEqual(form);
  });
  it('遇到有歧义或格式损坏的配置时留在原来的编辑模式', () => {
    for (const raw of [
      'bad',
      '{"mcpServers":{}}',
      '{"command":"a","args":[1]}',
      '{"url":"a","command":"b"}',
      '{"url":"a","timeout":0}',
    ]) {
      expect(() => mcpJsonToForm(raw)).toThrow();
    }
    expect(() => mcpFormToJson({ ...emptyMcpForm(), headers: 'Key=1\nkey=2' })).toThrow();
  });
});
