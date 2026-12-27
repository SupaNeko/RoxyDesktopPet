import type { MemoryDocument } from './types';

export type Editor = { base: MemoryDocument; draft: string; newer?: MemoryDocument };
export const dirty = (editor: Editor) => editor.base.body !== editor.draft;
export const startEditor = (base: MemoryDocument): Editor => ({ base, draft: base.body });

// 自动整理和用户编辑可能并发。无改动的编辑器跟随最新版本，有草稿的保留基线用于乐观锁校验。
export function reconcileEditors(editors: Editor[], documents: MemoryDocument[]): Editor[] {
  return documents.map((doc) => {
    const current = editors.find((e) => e.base.id === doc.id);
    if (!current) return startEditor(doc);
    if ((current.newer ?? current.base).revision > doc.revision) return current;
    if (!dirty(current) || current.draft === doc.body) return startEditor(doc);
    return doc.revision === current.base.revision ? current : { ...current, newer: doc };
  });
}

export function adoptVersion(editor: Editor, keepDraft: boolean): Editor {
  const next = editor.newer ?? editor.base;
  return { base: next, draft: keepDraft ? editor.draft : next.body };
}

export function documentLength(body: string) {
  return [...body].length;
}
