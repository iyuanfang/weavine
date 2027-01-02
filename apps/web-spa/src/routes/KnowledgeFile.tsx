import { useEffect, useMemo, useState } from 'react';
import { Link, useNavigate, useSearchParams } from 'react-router-dom';

import { MobileMenuButton } from '../components/MobileMenuButton';
import { MarkdownView } from '../components/MarkdownView';
import { isTauri, useAdapter } from '../lib/adapter';
import { useUserId } from '../lib/auth';
import { mdEditorUrl } from '../lib/md-path';
import type { NoteBacklink } from '../lib/adapter/types';

/**
 * 本地文件阅读页（`/knowledge/file?path=<绝对路径>`）。
 *
 * 以前点开文件是弹一个 modal，每次都要等列表加载、等索引重扫；现在直接导航
 * 到这一页，只做一件事：读这一个文件。正文按 markdown 渲染（含 [[双链]]），
 * 下面列出「被哪些笔记引用」，顶部可以直接进编辑器原位修改。
 */

function baseName(p: string): string {
  const parts = p.split(/[\\/]/).filter(Boolean);
  return parts.length > 0 ? parts[parts.length - 1] : p;
}

export function KnowledgeFilePage() {
  const adapter = useAdapter();
  const userId = useUserId() ?? '';
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const path = params.get('path') ?? '';

  const [text, setText] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [backlinks, setBacklinks] = useState<NoteBacklink[]>([]);

  useEffect(() => {
    if (!isTauri || !userId || !path) {
      setLoading(false);
      if (!path) setError('缺少文件路径');
      return;
    }
    let cancelled = false;
    setLoading(true);
    setError(null);
    setBacklinks([]);
    adapter.mountedFiles
      .readFile(userId, path)
      .then((t) => {
        if (!cancelled) setText(t);
      })
      .catch((e) => {
        if (!cancelled) setError(e instanceof Error ? e.message : String(e));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    adapter.mountedFiles
      .backlinks(userId, path)
      .then((rows) => {
        if (!cancelled) setBacklinks(rows);
      })
      .catch(() => {
        // 没有索引/反向链接失败不影响阅读
      });
    return () => {
      cancelled = true;
    };
  }, [adapter, userId, path]);

  const heading = useMemo(() => {
    const m = (text ?? '').match(/^#\s+(.+)$/m);
    return m ? m[1].trim() : '';
  }, [text]);
  const title = heading || baseName(path) || '文件';

  return (
    <div className="page page--wide">
      <header className="page-header">
        <MobileMenuButton />
        <div style={{ minWidth: 0 }}>
          <h1 className="page-title" style={{ wordBreak: 'break-all' }}>{title}</h1>
          <p className="page-subtitle" style={{ wordBreak: 'break-all' }}>{path}</p>
        </div>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexShrink: 0 }}>
          <button type="button" className="btn btn-secondary" onClick={() => navigate('/knowledge?tab=files')}>
            返回文件库
          </button>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => navigate(mdEditorUrl(path))}
            disabled={!path}
            title="用编辑器打开，原位保存"
          >
            编辑
          </button>
        </div>
      </header>

      {loading && <p style={{ color: 'var(--text-muted)' }}>加载中…</p>}
      {error && (
        <div className="card" style={{ color: 'var(--danger, #dc2626)' }}>
          {error}
        </div>
      )}
      {!loading && !error && text !== null && (
        <div className="card">
          <MarkdownView body={text} />
        </div>
      )}

      {backlinks.length > 0 && (
        <div className="card" style={{ marginTop: 12, padding: 14 }}>
          <div style={{ fontSize: 13, fontWeight: 600, marginBottom: 8 }}>
            🔗 被这些笔记引用（{backlinks.length}）
          </div>
          {backlinks.map((l) => (
            <Link
              key={l.note_id}
              to={`/notes/${l.note_id}`}
              style={{
                display: 'block',
                padding: '4px 0',
                fontSize: 13,
                color: 'var(--text-muted, #6b7280)',
                textDecoration: 'none',
              }}
            >
              📄 {l.note_title}
              {l.snippet && (
                <span style={{ color: 'var(--text-muted, #9ca3af)' }}>
                  {' '}
                  — {l.snippet.slice(0, 60)}…
                </span>
              )}
            </Link>
          ))}
        </div>
      )}
    </div>
  );
}