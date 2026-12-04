import { useCallback, useEffect, useState } from 'react';

import { useAdapter } from '../lib/adapter';
import type { NoteBacklink } from '../lib/adapter/types';

/**
 * 反向链接面板：显示哪些笔记通过 [[链接]] 指向当前笔记。
 * 数据来自 note_entity（entity_type = 'note'），由保存时的
 * resolveNoteLinksFromBody 结构化提取。
 */
export function NoteBacklinks({ userId, noteId }: { userId: string; noteId: string }) {
  const adapter = useAdapter();
  const [links, setLinks] = useState<NoteBacklink[]>([]);
  const [error, setError] = useState(false);

  const reload = useCallback(() => {
    adapter.notes
      .listBacklinks(userId, 'note', noteId)
      .then((rows) => {
        setLinks(rows);
        setError(false);
      })
      .catch(() => setError(true));
  }, [adapter, userId, noteId]);

  useEffect(() => {
    reload();
  }, [reload]);

  if (error) {
    return (
      <div style={{ color: 'var(--danger, #dc2626)', fontSize: 13, marginTop: 12 }}>
        反向链接加载失败
        <button
          type="button"
          onClick={reload}
          style={{ marginLeft: 8, background: 'none', border: 'none', color: 'var(--accent, #059669)', cursor: 'pointer' }}
        >
          重试
        </button>
      </div>
    );
  }

  if (links.length === 0) return null;

  return (
    <div
      className="card"
      style={{ marginTop: 16, padding: 14 }}
      data-testid="note-backlinks"
    >
      <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 8 }}>
        🔗 反向链接（{links.length}）
      </div>
      {links.map((l) => (
        <a
          key={l.note_id}
          href={`#/notes/${l.note_id}`}
          style={{
            display: 'block', padding: '4px 0', fontSize: 13,
            color: 'var(--text-muted, #6b7280)', textDecoration: 'none',
          }}
        >
          📄 {l.note_title}
          {l.snippet && (
            <span style={{ color: 'var(--text-muted, #9ca3af)' }}> — {l.snippet.slice(0, 60)}…</span>
          )}
        </a>
      ))}
    </div>
  );
}
