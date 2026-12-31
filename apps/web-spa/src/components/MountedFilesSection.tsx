import { useCallback, useEffect, useRef, useState } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';

import { isTauri, useAdapter } from '../lib/adapter';
import { mdEditorUrl } from '../lib/md-path';
import { useUserId } from '../lib/auth';
import {
  type IndexedFile,
  type MountedFolderInfo,
  type NoteBacklink,
} from '../lib/adapter/types';

/**
 * 挂载文件夹索引（桌面专属）——文件不动位置，织遇只建索引。
 *
 * 用户把已有的 md 笔记库（Obsidian/手写/任何工具产出的 .md 文件）原位挂载，
 * 织遇扫描建索引（标题/标签/mtime/正文缓存），知识库搜索统一覆盖
 * 「链接收藏 + 挂载文件」两类。文件永远不被织遇移动/改名/重写。
 */
export function MountedFilesSection() {
  const adapter = useAdapter();
  const navigate = useNavigate();
  const userId = useUserId() ?? '';
  const [folders, setFolders] = useState<MountedFolderInfo[]>([]);
  const [files, setFiles] = useState<IndexedFile[]>([]);
  const [filter, setFilter] = useState('');
  const [busy, setBusy] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [reader, setReader] = useState<{ path: string; title: string; text: string } | null>(null);
  const [backlinks, setBacklinks] = useState<NoteBacklink[]>([]);
  const [searchParams] = useSearchParams();
  const wikiTarget = searchParams.get('wiki');
  const openTarget = searchParams.get('open');
  const handledTarget = useRef<string | null>(null);

  const isDesktop = isTauri;

  const reload = useCallback(async () => {
    if (!isDesktop) return;
    try {
      const [f, files] = await Promise.all([
        adapter.mountedFiles.listFolders(userId),
        adapter.mountedFiles.search(userId, filter.trim()),
      ]);
      setFolders(f);
      setFiles(files);
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, [adapter, userId, filter, isDesktop]);

  useEffect(() => {
    const t = window.setTimeout(() => void reload(), 200);
    return () => window.clearTimeout(t);
  }, [reload]);

  const pickAndMount = async () => {
    setBusy(true);
    setError(null);
    try {
      const dialog = await import('@tauri-apps/plugin-dialog').catch(() => null);
      if (!dialog) { throw new Error('文件夹选择器不可用'); }
      const { open } = dialog;
      const picked = await open({ directory: true, multiple: false });
      if (typeof picked !== 'string') return;
      await adapter.mountedFiles.mount(userId, picked);
      await reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const rescan = async () => {
    setBusy(true);
    try {
      await adapter.mountedFiles.rescan(userId);
      await reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const unmount = async (path: string) => {
    setBusy(true);
    try {
      await adapter.mountedFiles.unmount(userId, path);
      await reload();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const openFile = async (f: IndexedFile) => {
    try {
      const text = await adapter.mountedFiles.readFile(userId, f.path);
      setReader({ path: f.path, title: f.title, text });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  /** 用织遇自带的 md 编辑器打开这个文件——原位编辑、原位保存，路径不变。 */
  const editFile = (f: IndexedFile) => {
    navigate(mdEditorUrl(f.path));
  };

  // 外部改动自动进索引：回到页面（focus）时重扫一次。Rust 侧只在 mtime 变化时
  // 才重读正文，所以这一步只是「走目录 + stat」，不是把整个库再读一遍。
  const reloadRef = useRef(reload);
  reloadRef.current = reload;
  const silentRescan = useCallback(async () => {
    if (!isDesktop) return;
    try {
      await adapter.mountedFiles.rescan(userId);
      await reloadRef.current();
    } catch {
      // 静默失败：手动「重新扫描」仍然可用
    }
  }, [adapter, userId, isDesktop]);

  useEffect(() => {
    if (folders.length === 0) return;
    const t = window.setTimeout(() => void silentRescan(), 400);
    return () => window.clearTimeout(t);
  }, [folders.length, silentRescan]);

  useEffect(() => {
    if (!isDesktop) return;
    const onFocus = () => void silentRescan();
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [isDesktop, silentRescan]);

  // 笔记里的 [[file:标题]] / [[路径/带斜杠]] 点进来时打开对应文件。
  useEffect(() => {
    if (!isDesktop) return;
    const target = openTarget ?? wikiTarget;
    if (!target) return;
    const key = `${openTarget ? 'open' : 'wiki'}:${target}`;
    if (handledTarget.current === key) return;
    let cancelled = false;
    (async () => {
      try {
        // `?open=<path>` 是全局图谱点文件节点过来的，路径一定是索引里的精确
        // 路径；第一次渲染时文件列表还没加载完，等列表到了再匹配。
        let file = openTarget
          ? files.find((f) => f.path === openTarget) ?? null
          : await adapter.mountedFiles.resolve(userId, target);
        if (openTarget && !file && files.length === 0) return;
        handledTarget.current = key;
        if (cancelled || !file) return;
        const text = await adapter.mountedFiles.readFile(userId, file.path);
        if (cancelled) return;
        setReader({ path: file.path, title: file.title, text });
      } catch {
        // 链接指向的文件不在库里（或者已被移除）——保持安静，不打断页面
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [adapter, userId, wikiTarget, openTarget, files, isDesktop]);

  // 反向链接：哪些笔记引用了这个文件。
  useEffect(() => {
    if (!reader) {
      setBacklinks([]);
      return;
    }
    let cancelled = false;
    adapter.mountedFiles
      .backlinks(userId, reader.path)
      .then((rows) => {
        if (!cancelled) setBacklinks(rows);
      })
      .catch(() => {
        if (!cancelled) setBacklinks([]);
      });
    return () => {
      cancelled = true;
    };
  }, [adapter, userId, reader]);

  if (!isDesktop) return null;

  const total = folders.reduce((n, f) => n + f.file_count, 0);

  return (
    <div className="card" style={{ marginBottom: 16, padding: 16 }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', marginBottom: 8 }}>
        <h3 style={{ margin: 0, fontSize: 'var(--text-base)', fontWeight: 600 }}>
          📁 文件库 <span style={{ fontSize: 12, color: 'var(--text-muted, #6b7280)', fontWeight: 400 }}>
            （文件留在原位，织遇只建索引）
          </span>
        </h3>
        <div style={{ display: 'flex', gap: 8 }}>
          <button type="button" className="btn btn-secondary" onClick={rescan} disabled={busy}>
            重新扫描
          </button>
          <button type="button" className="btn btn-primary" onClick={pickAndMount} disabled={busy}>
            挂载文件夹
          </button>
        </div>
      </div>

      {error && (
        <div style={{ color: 'var(--danger, #dc2626)', fontSize: 13, margin: '8px 0' }}>{error}</div>
      )}

      {folders.length > 0 && (
        <div style={{ marginBottom: 10 }}>
          {folders.map((f) => (
            <div
              key={f.path}
              style={{
                display: 'flex', alignItems: 'center', gap: 8, fontSize: 13,
                padding: '4px 0', color: 'var(--text-muted, #6b7280)',
              }}
            >
              <span style={{ flex: 1, wordBreak: 'break-all' }}>
                📂 {f.path} — {f.file_count} 篇
                {f.last_scan_at && ` · 上次扫描 ${f.last_scan_at.slice(0, 16).replace('T', ' ')}`}
              </span>
              <button
                type="button"
                onClick={() => unmount(f.path)}
                style={{
                  background: 'none', border: 'none', color: 'var(--danger, #dc2626)',
                  cursor: 'pointer', fontSize: 12,
                }}
              >
                卸载
              </button>
            </div>
          ))}
        </div>
      )}

      {folders.length > 0 && (
        <>
          <input
            placeholder="搜索挂载的文件（标题 / 标签 / 正文）…"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            style={{
              width: '100%', boxSizing: 'border-box', padding: '8px 12px', fontSize: 14,
              border: '1px solid var(--border, #d1d5db)', borderRadius: 8, marginBottom: 8,
            }}
          />
          <div style={{ maxHeight: 320, overflowY: 'auto' }}>
            {files.length === 0 && (
              <div style={{ fontSize: 13, color: 'var(--text-muted, #6b7280)', padding: '8px 0' }}>
                {total > 0 ? '无匹配文件' : '挂载后这里显示索引到的 .md 文件'}
              </div>
            )}
            {files.map((f) => {
              const tags = knowledgeTagsFromString(f.tags);
              return (
                <div
                  key={f.path}
                  style={{
                    display: 'flex', alignItems: 'center', gap: 8,
                    padding: '6px 4px', borderBottom: '1px solid var(--border, #eee)', fontSize: 13,
                  }}
                >
                  <span
                    style={{ flex: 1, cursor: 'pointer', wordBreak: 'break-all' }}
                    onClick={() => openFile(f)}
                    title={`打开 ${f.path}`}
                  >
                    📄 {f.title}
                    {tags.length > 0 && (
                      <span style={{ color: 'var(--text-muted, #9ca3af)' }}> · {tags.join(' / ')}</span>
                    )}
                  </span>
                  {f.missing && <span style={{ color: 'var(--danger, #dc2626)', fontSize: 12 }}>文件已消失</span>}
                  <button
                    type="button"
                    className="btn"
                    style={{ padding: '2px 8px', fontSize: 12 }}
                    onClick={() => editFile(f)}
                    disabled={Boolean(f.missing)}
                    title={`用编辑器打开 ${f.path}`}
                  >
                    编辑
                  </button>
                </div>
              );
            })}
          </div>
        </>
      )}

      {folders.length === 0 && (
        <div style={{ fontSize: 13, color: 'var(--text-muted, #6b7280)' }}>
          已有 .md 笔记库（Obsidian / 手写均可）？点「挂载文件夹」原位接入——
          文件不搬家、不被修改，织遇只建索引供搜索。
        </div>
      )}

      {reader && (
        <div
          style={{
            position: 'fixed', inset: 0, zIndex: 210, background: 'rgba(0,0,0,0.4)',
            display: 'flex', alignItems: 'center', justifyContent: 'center', padding: 20,
          }}
          onClick={() => setReader(null)}
        >
          <div
            style={{
              background: 'var(--surface, #fff)', maxWidth: 720, width: '100%',
              maxHeight: '85vh', overflowY: 'auto', borderRadius: 12, padding: 24,
            }}
            onClick={(e) => e.stopPropagation()}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 12, gap: 8 }}>
              <strong style={{ wordBreak: 'break-all' }}>{reader.title}</strong>
              <span style={{ display: 'flex', gap: 8, alignItems: 'center', flexShrink: 0 }}>
                <button
                  type="button"
                  className="btn"
                  onClick={() => {
                    setReader(null);
                    navigate(mdEditorUrl(reader.path));
                  }}
                  title="用编辑器打开，原位保存"
                >
                  编辑
                </button>
                <button
                  type="button"
                  onClick={() => setReader(null)}
                  style={{ background: 'none', border: 'none', fontSize: 18, cursor: 'pointer' }}
                >
                  ✕
                </button>
              </span>
            </div>
            <div style={{ fontSize: 12, color: 'var(--text-muted, #6b7280)', wordBreak: 'break-all', marginBottom: 12 }}>
              {reader.path}
            </div>
            {backlinks.length > 0 && (
              <div
                style={{
                  marginBottom: 12, padding: '8px 10px', borderRadius: 8,
                  background: 'var(--surface-muted, #f8fafc)', fontSize: 13,
                }}
              >
                <div style={{ fontWeight: 600, marginBottom: 4 }}>🔗 被这些笔记引用（{backlinks.length}）</div>
                {backlinks.map((l) => (
                  <button
                    key={l.note_id}
                    type="button"
                    onClick={() => {
                      setReader(null);
                      navigate(`/notes/${l.note_id}`);
                    }}
                    style={{
                      display: 'block', width: '100%', textAlign: 'left',
                      background: 'none', border: 'none', padding: '3px 0',
                      cursor: 'pointer', fontSize: 13, color: 'var(--accent, #059669)',
                    }}
                  >
                    📄 {l.note_title}
                    {l.snippet && (
                      <span style={{ color: 'var(--text-muted, #9ca3af)' }}>
                        {' '}
                        — {l.snippet.slice(0, 60)}…
                      </span>
                    )}
                  </button>
                ))}
              </div>
            )}
            <div style={{ whiteSpace: 'pre-wrap', fontSize: 14, lineHeight: 1.7 }}>{reader.text}</div>
          </div>
        </div>
      )}

      {expanded && null}
      <button
        type="button"
        onClick={() => setExpanded((v) => !v)}
        style={{ display: 'none' }}
        aria-hidden
      />
    </div>
  );
}

function knowledgeTagsFromString(tags: string): string[] {
  try {
    const parsed: unknown = JSON.parse(tags || '[]');
    return Array.isArray(parsed) ? parsed.filter((t): t is string => typeof t === 'string') : [];
  } catch {
    return [];
  }
}
