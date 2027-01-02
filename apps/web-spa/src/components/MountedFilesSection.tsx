import { useCallback, useEffect, useRef, useState } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';

import { isTauri, useAdapter } from '../lib/adapter';
import { mdEditorUrl } from '../lib/md-path';
import { useUserId } from '../lib/auth';
import { useInfiniteList, useScrollSentinel } from '../lib/useInfiniteList';
import {
  type IndexedFile,
  type MountedFolderInfo,
} from '../lib/adapter/types';

/**
 * 挂载文件夹索引（桌面专属）——文件不动位置，织遇只建索引。
 *
 * 用户把已有的 md 笔记库（Obsidian/手写/任何工具产出的 .md 文件）原位挂载，
 * 织遇扫描建索引（标题/标签/mtime/正文缓存），知识库搜索统一覆盖
 * 「链接收藏 + 挂载文件」两类。文件永远不被织遇移动/改名/重写。
 *
 * 点文件标题**导航**到 md 编辑器页面并切到预览模式（`/md-editor?path=…&mode=preview`），
 * 不再弹 modal：阅读就是编辑器的一个模式，切到编辑就能原位改。
 *
 * 列表分页：每页 50 个文件，滚动到底部自动加载下一页（不再一次塞 200 个）。
 */
const FILE_PAGE = 50;

export function MountedFilesSection() {
  const adapter = useAdapter();
  const navigate = useNavigate();
  const userId = useUserId() ?? '';
  const [folders, setFolders] = useState<MountedFolderInfo[]>([]);
  const [filter, setFilter] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshKey, setRefreshKey] = useState(0);
  const bumpRefresh = useCallback(() => setRefreshKey((k) => k + 1), []);
  const [searchParams] = useSearchParams();
  const wikiTarget = searchParams.get('wiki');
  const openTarget = searchParams.get('open');
  const handledTarget = useRef<string | null>(null);
  const lastScanRef = useRef(0);

  const isDesktop = isTauri;

  const reloadFolders = useCallback(async () => {
    if (!isDesktop) return;
    try {
      const f = await adapter.mountedFiles.listFolders(userId);
      setFolders(f);
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, [adapter, userId, isDesktop]);

  useEffect(() => {
    void reloadFolders();
  }, [reloadFolders, refreshKey]);

  const fileList = useInfiniteList<IndexedFile>({
    fetcher: async (cursor) => {
      if (!isDesktop || !userId) return { items: [], cursor: null, has_more: false };
      const offset = cursor ? Number(cursor) : 0;
      const raw = await adapter.mountedFiles.search(userId, filter.trim(), FILE_PAGE, offset);
      // useInfiniteList dedupes on `id`; files are keyed by their path.
      const items = raw.map((f) => ({ ...f, id: f.path }));
      const more = items.length >= FILE_PAGE;
      return {
        items,
        cursor: more ? String(offset + FILE_PAGE) : null,
        has_more: more,
      };
    },
    resetTrigger: `${userId}|${filter.trim()}|${refreshKey}`,
  });

  const sentinelRef = useScrollSentinel(fileList.fetchMore, {
    enabled: isDesktop && folders.length > 0,
    isLoading: fileList.isLoading,
    hasMore: fileList.hasMore,
  });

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
      bumpRefresh();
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
      lastScanRef.current = Date.now();
      bumpRefresh();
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
      bumpRefresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  /** 点文件标题 → md 编辑器的预览模式（不是弹窗）。 */
  const openFile = (f: IndexedFile) => {
    navigate(mdEditorUrl(f.path, { preview: true }));
  };

  /** 用织遇自带的 md 编辑器打开这个文件——原位编辑、原位保存，路径不变。 */
  const editFile = (f: IndexedFile) => {
    navigate(mdEditorUrl(f.path));
  };

  // 外部改动自动进索引：回到页面（focus）时最多每 60 秒重扫一次。
  // Rust 侧只在 mtime 变化时才重读正文，这里只走目录 + stat；但一个几千篇的
  // 库每次 focus 都扫一遍仍然卡，所以加了节流。
  const refreshRef = useRef(bumpRefresh);
  refreshRef.current = bumpRefresh;
  const silentRescan = useCallback(async () => {
    if (!isDesktop) return;
    if (Date.now() - lastScanRef.current < 60_000) return;
    lastScanRef.current = Date.now();
    try {
      await adapter.mountedFiles.rescan(userId);
      refreshRef.current();
    } catch {
      // 静默失败：手动「重新扫描」仍然可用
    }
  }, [adapter, userId, isDesktop]);

  useEffect(() => {
    if (!isDesktop) return;
    const onFocus = () => void silentRescan();
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [isDesktop, silentRescan]);

  // 笔记里的 [[file:标题]] / [[路径/带斜杠]] 点进来时，解析后直接打开编辑器预览。
  // `?open=<绝对路径>`（旧链接 / 全局图谱）直接跳。
  useEffect(() => {
    if (!isDesktop) return;
    const target = openTarget ?? wikiTarget;
    if (!target) return;
    const key = `${openTarget ? 'open' : 'wiki'}:${target}`;
    if (handledTarget.current === key) return;
    let cancelled = false;
    (async () => {
      try {
        if (openTarget) {
          handledTarget.current = key;
          navigate(mdEditorUrl(openTarget, { preview: true }));
          return;
        }
        const file = await adapter.mountedFiles.resolve(userId, target);
        handledTarget.current = key;
        if (cancelled || !file) return;
        navigate(mdEditorUrl(file.path, { preview: true }));
      } catch {
        // 链接指向的文件不在库里（或者已被移除）——保持安静，不打断页面
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [adapter, userId, wikiTarget, openTarget, navigate, isDesktop]);

  if (!isDesktop) return null;

  const total = folders.reduce((n, f) => n + f.file_count, 0);
  const files = fileList.items;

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
            {files.length === 0 && !fileList.isLoading && (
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
            {fileList.hasMore && files.length > 0 && (
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => void fileList.fetchMore()}
                disabled={fileList.isLoading}
                style={{ display: 'block', margin: '8px auto', fontSize: 12 }}
              >
                {fileList.isLoading ? '加载中…' : '加载更多'}
              </button>
            )}
            <div ref={sentinelRef} style={{ height: 1 }} />
          </div>
        </>
      )}

      {folders.length === 0 && (
        <div style={{ fontSize: 13, color: 'var(--text-muted, #6b7280)' }}>
          已有 .md 笔记库（Obsidian / 手写均可）？点「挂载文件夹」原位接入——
          文件不搬家、不被修改，织遇只建索引供搜索。
        </div>
      )}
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