import { useCallback, useEffect, useState } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';
import { useInfiniteList, useScrollSentinel } from '../lib/useInfiniteList';
import { MobileMenuButton } from '../components/MobileMenuButton';
import { isTauri, useAdapter } from '../lib/adapter';
import {
  knowledgeTags,
  type FetchedKnowledge,
  type HubItem,
  type Knowledge,
} from '../lib/adapter/types';
import { MountedFilesSection } from '../components/MountedFilesSection';
import { useUserId } from '../lib/auth';
import { mdEditorUrl } from '../lib/md-path';

/**
 * 知识库 hub —— 「笔记 / 收藏链接 / 本地文件」三类内容的统一入口。
 *
 * 三类东西存储各自独立（Note 云同步、Knowledge 云同步、MountedFileIndex 桌面
 * 本地），这里只是把它们按同一个视图呈现：一个搜索框、一个按时间排序的混合
 * 列表 + 分类 tab。Obsidian 里一个 vault 就是全部笔记；对应的概念在织遇里
 * 就是「知识库」这个伞。
 */

type HubTab = 'all' | 'notes' | 'links' | 'files';

const HUB_TABS: { key: HubTab; label: string; desktopOnly?: boolean }[] = [
  { key: 'all', label: '全部' },
  { key: 'notes', label: '📝 笔记' },
  { key: 'links', label: '🔗 收藏链接' },
  { key: 'files', label: '📄 本地文件', desktopOnly: true },
];

function kindMeta(kind: HubItem['kind']): { icon: string; label: string } {
  switch (kind) {
    case 'note':
      return { icon: '📝', label: '笔记' };
    case 'link':
      return { icon: '🔗', label: '链接' };
    case 'file':
      return { icon: '📄', label: '文件' };
  }
}

function shortDate(iso: string): string {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleDateString('zh-CN', { month: 'numeric', day: 'numeric' });
}

interface SharePayload {
  url: string;
  title?: string;
}

function parseShare(raw: unknown): SharePayload | null {
  if (typeof raw === 'string') {
    try {
      return parseShare(JSON.parse(raw));
    } catch {
      return raw.startsWith('http') ? { url: raw } : null;
    }
  }
  if (raw && typeof raw === 'object') {
    const obj = raw as Record<string, unknown>;
    const url = typeof obj.url === 'string' ? obj.url : null;
    if (url) {
      return { url, title: typeof obj.title === 'string' ? obj.title : undefined };
    }
  }
  return null;
}

const emptyForm = {
  url: '',
  title: '',
  tags: '',
  summary: '',
  text: '',
  site_name: '',
  supersedes_id: '',
};

function HubCard({
  item,
  onOpenNote,
  onOpenFile,
}: {
  item: HubItem;
  onOpenNote: (id: string) => void;
  onOpenFile: (path: string) => void;
}) {
  const meta = kindMeta(item.kind);
  const date = shortDate(item.updated_at);
  const titleNode =
    item.kind === 'link' && item.url ? (
      <a
        href={item.url}
        target="_blank"
        rel="noreferrer"
        style={{ fontWeight: 600, fontSize: 15, color: 'inherit', textDecoration: 'none' }}
      >
        {item.title}
      </a>
    ) : (
      <button
        type="button"
        onClick={() => (item.kind === 'note' ? onOpenNote(item.id) : onOpenFile(item.id))}
        style={{
          background: 'none',
          border: 0,
          padding: 0,
          fontWeight: 600,
          fontSize: 15,
          cursor: 'pointer',
          textAlign: 'left',
          color: 'var(--text, #1f2937)',
        }}
      >
        {item.title}
      </button>
    );

  return (
    <div className="card">
      <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8 }}>
        <div style={{ minWidth: 0 }}>
          <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
            <span style={{ fontSize: 12, color: 'var(--text-muted, #6b7280)', flexShrink: 0 }}>
              {meta.icon} {meta.label}
            </span>
            {titleNode}
            {item.superseded_at && (
              <span
                className="badge badge--muted"
                style={{ fontSize: 11, color: 'var(--text-muted, #6b7280)' }}
                title={`已被更新的版本取代（${shortDate(item.superseded_at)}）`}
              >
                ⚠ 已过时
              </span>
            )}
          </div>
          {item.kind === 'link' && item.url && (
            <a
              href={item.url}
              target="_blank"
              rel="noreferrer"
              style={{ fontSize: 12, color: 'var(--accent)', wordBreak: 'break-all' }}
            >
              {item.url}
            </a>
          )}
          {item.kind === 'file' && item.subtitle && (
            <div style={{ fontSize: 12, color: 'var(--text-muted, #6b7280)', wordBreak: 'break-all' }}>
              {item.subtitle}
            </div>
          )}
        </div>
        <div style={{ fontSize: 12, color: 'var(--text-muted, #9ca3af)', flexShrink: 0 }}>{date}</div>
      </div>
      {item.snippet && (
        <p style={{ fontSize: 13, color: 'var(--text-muted, #6b7280)', margin: '8px 0 0' }}>
          {item.snippet}
        </p>
      )}
      {item.tags.length > 0 && (
        <div style={{ display: 'flex', gap: 6, marginTop: 8, flexWrap: 'wrap' }}>
          {item.tags.map((tag) => (
            <span
              key={tag}
              style={{
                background: 'var(--surface-muted, #f1f5f9)',
                borderRadius: 12,
                padding: '2px 8px',
                fontSize: 12,
              }}
            >
              #{tag}
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

export function Knowledge() {
  const adapter = useAdapter();
  const userId = useUserId() ?? '';
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams();

  const rawTab = searchParams.get('tab');
  const hasOpenParam = Boolean(searchParams.get('open') || searchParams.get('wiki'));
  let tab: HubTab = 'all';
  if (rawTab === 'notes' || rawTab === 'links') tab = rawTab;
  else if (rawTab === 'files' && isTauri) tab = 'files';
  if (hasOpenParam && isTauri) tab = 'files';

  const setTab = (next: HubTab) => {
    const p = new URLSearchParams(searchParams);
    if (next === 'all') p.delete('tab');
    else p.set('tab', next);
    p.delete('open');
    p.delete('wiki');
    p.delete('q');
    setSearchParams(p, { replace: true });
  };

  const [query, setQuery] = useState(() => searchParams.get('q') ?? '');

  // 从全局搜索跳过来时带着 q=<关键词>：填进搜索框（同页导航时也要生效）。
  useEffect(() => {
    const q = searchParams.get('q');
    if (q !== null) setQuery(q);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [searchParams]);
  const [refreshKey, setRefreshKey] = useState(0);
  const bumpRefresh = useCallback(() => setRefreshKey((k) => k + 1), []);

  const [items, setItems] = useState<Knowledge[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [form, setForm] = useState(emptyForm);
  const [editing, setEditing] = useState<Knowledge | null>(null);
  const [composerOpen, setComposerOpen] = useState(false);
  const [fetching, setFetching] = useState(false);
  const [reader, setReader] = useState<{ item: Knowledge; text: string } | null>(null);

  // Debounced search term shared by the hub (all/notes tabs) and the links tab.
  const [debouncedQuery, setDebouncedQuery] = useState('');
  useEffect(() => {
    const t = window.setTimeout(() => setDebouncedQuery(query.trim()), 200);
    return () => window.clearTimeout(t);
  }, [query]);

  const reloadLinks = useCallback(
    async (q: string) => {
      if (!userId) return;
      setLoading(true);
      setError(null);
      try {
        const result = await adapter.knowledge.list(userId, q);
        setItems(result.items);
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      } finally {
        setLoading(false);
      }
    },
    [adapter, userId],
  );

  // Hub list is paginated — 50 per page, next page loads when the sentinel
  // scrolls into view. The notes tab asks the backend for kind=note
  // specifically, so thousands of mounted files cannot starve the notes view.
  const HUB_PAGE = 50;
  const hubList = useInfiniteList<HubItem>({
    fetcher: async (cursor) => {
      if (!userId || (tab !== 'all' && tab !== 'notes')) {
        return { items: [], cursor: null, has_more: false };
      }
      const offset = cursor ? Number(cursor) : 0;
      const items = await adapter.knowledge.hub(
        userId,
        debouncedQuery || null,
        tab === 'notes' ? 'note' : null,
        HUB_PAGE,
        offset,
      );
      const more = items.length >= HUB_PAGE;
      return {
        items,
        cursor: more ? String(offset + HUB_PAGE) : null,
        has_more: more,
      };
    },
    resetTrigger: `${userId}|${tab}|${debouncedQuery}|${refreshKey}`,
  });
  const hubItems = hubList.items;
  const hubLoading = hubList.isLoading;

  useEffect(() => {
    if (tab === 'links') void reloadLinks(debouncedQuery);
  }, [tab, debouncedQuery, refreshKey, reloadLinks]);

  const hubSentinelRef = useScrollSentinel(hubList.fetchMore, {
    enabled: (tab === 'all' || tab === 'notes') && hubItems.length > 0,
    isLoading: hubList.isLoading,
    hasMore: hubList.hasMore,
  });

  const quickCollect = useCallback(
    async (payload: SharePayload) => {
      if (!userId || !payload.url.startsWith('http')) return;
      try {
        await adapter.knowledge.create(userId, {
          title: payload.title || payload.url,
          url: payload.url,
          source: payload.url.includes('mp.weixin.qq.com') ? 'wechat' : 'share',
        });
        bumpRefresh();
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      }
    },
    [adapter, userId, bumpRefresh],
  );

  // Android share sheet → MainActivity emits `weavine:knowledge-share`.
  // Web fallback: `/knowledge?share_url=…&share_title=…`.
  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const shared = parseShare({
      url: params.get('share_url'),
      title: params.get('share_title') ?? undefined,
    });
    if (shared) {
      window.history.replaceState({}, '', window.location.pathname);
      void quickCollect(shared);
    }
    if (!isTauri) return;
    // Kotlin stages the Android share sheet as a one-shot JSON file.
    void adapter.knowledge
      .takeShare()
      .then((pending) => pending && quickCollect({ url: pending.url, title: pending.title ?? undefined }))
      .catch(() => undefined);
    const onFocus = () => {
      void adapter.knowledge
        .takeShare()
        .then((pending) => pending && quickCollect({ url: pending.url, title: pending.title ?? undefined }))
        .catch(() => undefined);
    };
    window.addEventListener('focus', onFocus);
    let unlisten: (() => void) | undefined;
    void import('@tauri-apps/api/event')
      .then(({ listen }) =>
        listen<unknown>('weavine:knowledge-share', (event) => {
          const payload = parseShare(event.payload);
          if (payload) void quickCollect(payload);
        }),
      )
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      window.removeEventListener('focus', onFocus);
      unlisten?.();
    };
  }, [adapter, quickCollect]);

  const openCreate = () => {
    setEditing(null);
    setForm(emptyForm);
    setComposerOpen(true);
  };

  const openEdit = (item: Knowledge) => {
    setEditing(item);
    setForm({
      url: item.url,
      title: item.title,
      tags: knowledgeTags(item).join(', '),
      summary: item.summary,
      text: '',
      site_name: item.site_name ?? '',
      supersedes_id: '',
    });
    setComposerOpen(true);
  };

  // 「更正」：基于这条收藏新建一条修正版，旧条目被标记为过时。
  const openCorrect = (item: Knowledge) => {
    setEditing(null);
    setForm({
      url: item.url,
      title: item.title,
      tags: knowledgeTags(item).join(', '),
      summary: item.summary,
      text: '',
      site_name: item.site_name ?? '',
      supersedes_id: item.id,
    });
    setComposerOpen(true);
  };

  const doFetch = async () => {
    if (!form.url.trim()) return;
    setFetching(true);
    setError(null);
    try {
      const fetched: FetchedKnowledge = await adapter.knowledge.fetch(form.url.trim());
      setForm((f) => ({
        ...f,
        title: f.title || fetched.title,
        summary: f.summary || fetched.summary,
        text: fetched.text,
        site_name: f.site_name || fetched.site_name || '',
      }));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setFetching(false);
    }
  };

  const save = async () => {
    if (!form.url.trim()) {
      setError('请填写链接');
      return;
    }
    const tags = form.tags
      .split(/[,，]/)
      .map((t) => t.trim())
      .filter(Boolean);
    try {
      if (editing) {
        await adapter.knowledge.update(userId, editing.id, {
          title: form.title || form.url,
          url: form.url,
          summary: form.summary,
          tags,
          site_name: form.site_name || null,
        });
      } else {
        await adapter.knowledge.create(userId, {
          title: form.title || form.url,
          url: form.url,
          summary: form.summary,
          tags,
          site_name: form.site_name || null,
          source: form.url.includes('mp.weixin.qq.com') ? 'wechat' : 'manual',
          text: form.text || undefined,
          supersedes_id: form.supersedes_id || null,
        });
      }
      setComposerOpen(false);
      bumpRefresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const remove = async (item: Knowledge) => {
    if (!window.confirm(`删除「${item.title}」？`)) return;
    try {
      await adapter.knowledge.delete(userId, item.id);
      bumpRefresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const openOriginal = async (item: Knowledge) => {
    try {
      let text = item.file_path ? await adapter.knowledge.readFile(userId, item.id) : null;
      if (!text) {
        text = await adapter.knowledge.download(userId, item.id);
      }
      if (!text) {
        setError('未找到原文文件');
        return;
      }
      const content = await adapter.knowledge.readFile(userId, item.id);
      setReader({ item, text: content ?? text });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const visibleTabs = HUB_TABS.filter((t) => !t.desktopOnly || isTauri);
  const notesOnly = tab === 'notes' ? hubItems.filter((it) => it.kind === 'note') : hubItems;

  return (
    <div className="page page--wide">
      <header className="page-header">
        <MobileMenuButton />
        <div>
          <h1 className="page-title">知识库</h1>
          <p className="page-subtitle">
            {tab === 'all' &&
              (hubLoading && hubItems.length === 0
                ? '加载中…'
                : `笔记 · 收藏链接${isTauri ? ' · 本地文件' : ''} · 已加载 ${hubItems.length} 条${hubList.hasMore ? '（下拉加载更多）' : ''}`)}
            {tab === 'notes' &&
              (hubLoading && hubItems.length === 0
                ? '加载中…'
                : `手写笔记 · 已加载 ${hubItems.filter((i) => i.kind === 'note').length} 篇${hubList.hasMore ? '（下拉加载更多）' : ''}`)}
            {tab === 'links' && `收藏的链接 · 共 ${items.length} 条`}
            {tab === 'files' && '本地 .md 文件夹索引（文件留在原位，织遇只建索引）'}
          </p>
        </div>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          {(tab === 'all' || tab === 'notes') && (
            <>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => navigate('/notes/graph')}
                title="全局笔记图谱：[[双向链接]] 关系"
              >
                🕸️ 图谱
              </button>
              <button
                type="button"
                className="btn btn-secondary"
                onClick={() => navigate('/notes')}
                title="笔记列表（按关联实体筛选）"
              >
                全部笔记
              </button>
              <button type="button" className="btn btn-secondary" onClick={() => navigate('/notes/new')}>
                + 新建笔记
              </button>
            </>
          )}
          <button type="button" className="btn btn-primary" onClick={openCreate}>
            ＋ 收藏链接
          </button>
        </div>
      </header>

      <div style={{ display: 'flex', gap: 6, marginBottom: 12, flexWrap: 'wrap' }}>
        {visibleTabs.map((t) => (
          <button
            key={t.key}
            type="button"
            className={t.key === tab ? 'btn btn-primary' : 'btn btn-secondary'}
            onClick={() => setTab(t.key)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {tab !== 'files' && (
        <input
          className="input-base"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="搜索笔记、收藏链接、本地文件（标题 / 正文 / 标签 / URL）…"
          style={{ marginBottom: 16 }}
        />
      )}

      {error && (
        <div className="card" style={{ color: 'var(--danger, #dc2626)', marginBottom: 12 }}>
          {error}
        </div>
      )}

      {isTauri && tab === 'files' && <MountedFilesSection />}

      {(tab === 'all' || tab === 'notes') && (
        <>
          {hubLoading && hubItems.length === 0 && <p style={{ color: 'var(--text-muted)' }}>加载中…</p>}
          {!hubLoading && notesOnly.length === 0 && (
            <div className="card" style={{ color: 'var(--text-muted)' }}>
              {query.trim()
                ? '没有匹配的条目。'
                : tab === 'notes'
                  ? '还没有笔记。点右上角「+ 新建笔记」写第一条。'
                  : '还没有内容。写一条笔记、收藏一个链接，或在桌面端挂载本地 md 文件夹。'}
            </div>
          )}
          <div style={{ display: 'grid', gap: 12 }}>
            {notesOnly.map((it) => (
              <HubCard
                key={`${it.kind}:${it.id}`}
                item={it}
                onOpenNote={(id) => navigate(`/notes/${id}`)}
                onOpenFile={(path) => navigate(mdEditorUrl(path, { preview: true }))}
              />
            ))}
          </div>
          {hubList.hasMore && notesOnly.length > 0 && (
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => void hubList.fetchMore()}
              disabled={hubLoading}
              style={{ display: 'block', margin: '12px auto' }}
            >
              {hubLoading ? '加载中…' : '加载更多'}
            </button>
          )}
          <div ref={hubSentinelRef} style={{ height: 1 }} />
        </>
      )}

      {tab === 'links' && (
        <>
          {loading && <p style={{ color: 'var(--text-muted)' }}>加载中…</p>}
          {!loading && items.length === 0 && (
            <div className="card" style={{ color: 'var(--text-muted)' }}>
              {query.trim()
                ? '没有匹配的链接。'
                : '还没有收藏。点右上角「收藏链接」，或在手机上把公众号文章分享到 Weavine。'}
            </div>
          )}
          <div style={{ display: 'grid', gap: 12 }}>
            {items.map((item) => (
              <div className="card" key={item.id}>
                <div style={{ display: 'flex', justifyContent: 'space-between', gap: 8 }}>
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontWeight: 600, fontSize: 15 }}>{item.title}</div>
                    <a
                      href={item.url}
                      target="_blank"
                      rel="noreferrer"
                      style={{ fontSize: 12, color: 'var(--accent)', wordBreak: 'break-all' }}
                    >
                      {item.url}
                    </a>
                  </div>
                  <div style={{ display: 'flex', gap: 6, flexShrink: 0 }}>
                    <button type="button" className="btn" onClick={() => openEdit(item)}>
                      标签
                    </button>
                    <button
                      type="button"
                      className="btn"
                      onClick={() => openCorrect(item)}
                      title="基于这条收藏新建一个修正版，这条会被标记为「已过时」"
                    >
                      更正
                    </button>
                    <button type="button" className="btn" onClick={() => void openOriginal(item)}>
                      原文
                    </button>
                    <button type="button" className="btn" onClick={() => void remove(item)}>
                      删除
                    </button>
                  </div>
                </div>
                {item.summary && (
                  <p style={{ fontSize: 13, color: 'var(--text-muted)', margin: '8px 0 0' }}>
                    {item.summary}
                  </p>
                )}
                <div style={{ display: 'flex', gap: 6, marginTop: 8, flexWrap: 'wrap' }}>
                  {knowledgeTags(item).map((tag) => (
                    <span
                      key={tag}
                      style={{
                        background: 'var(--surface-muted, #f1f5f9)',
                        borderRadius: 12,
                        padding: '2px 8px',
                        fontSize: 12,
                      }}
                    >
                      #{tag}
                    </span>
                  ))}
                  {item.file_path && <span style={{ fontSize: 12, color: '#16a34a' }}>已存原文</span>}
                </div>
              </div>
            ))}
          </div>
        </>
      )}

      {composerOpen && (
        <div
          style={{
            position: 'fixed',
            inset: 0,
            background: 'rgba(0,0,0,.45)',
            display: 'grid',
            placeItems: 'center',
            zIndex: 1000,
          }}
          onClick={() => setComposerOpen(false)}
        >
          <div
            className="card"
            style={{ width: 'min(560px, 92vw)', maxHeight: '90vh', overflow: 'auto' }}
            onClick={(e) => e.stopPropagation()}
          >
            <h2 style={{ fontSize: 17, marginTop: 0 }}>
              {editing ? '编辑标签' : '收藏链接'}
            </h2>
            <label className="input-label">链接 *</label>
            <input
              className="input-base"
              value={form.url}
              onChange={(e) => setForm({ ...form, url: e.target.value })}
              placeholder="https://mp.weixin.qq.com/s/…"
              style={{ width: '100%' }}
            />
            {!editing && isTauri && (
              <button
                type="button"
                className="btn"
                style={{ marginTop: 8 }}
                disabled={fetching}
                onClick={() => void doFetch()}
              >
                {fetching ? '抓取中…' : '抓取标题和原文'}
              </button>
            )}
            <label className="input-label" style={{ marginTop: 12 }}>标题</label>
            <input
              className="input-base"
              value={form.title}
              onChange={(e) => setForm({ ...form, title: e.target.value })}
              style={{ width: '100%' }}
            />
            <label className="input-label" style={{ marginTop: 12 }}>标签（逗号分隔）</label>
            <input
              className="input-base"
              value={form.tags}
              onChange={(e) => setForm({ ...form, tags: e.target.value })}
              placeholder="AI, 产品, 阅读"
              style={{ width: '100%' }}
            />
            {form.summary && (
              <p style={{ fontSize: 13, color: 'var(--text-muted)' }}>{form.summary}</p>
            )}
            <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end', marginTop: 16 }}>
              <button type="button" className="btn" onClick={() => setComposerOpen(false)}>
                取消
              </button>
              <button type="button" className="btn btn-primary" onClick={() => void save()}>
                保存
              </button>
            </div>
          </div>
        </div>
      )}

      {reader && (
        <div
          style={{
            position: 'fixed',
            inset: 0,
            background: 'rgba(0,0,0,.45)',
            display: 'grid',
            placeItems: 'center',
            zIndex: 1000,
          }}
          onClick={() => setReader(null)}
        >
          <div
            className="card"
            style={{ width: 'min(760px, 94vw)', maxHeight: '88vh', overflow: 'auto' }}
            onClick={(e) => e.stopPropagation()}
          >
            <h2 style={{ fontSize: 17 }}>{reader.item.title}</h2>
            <pre style={{ whiteSpace: 'pre-wrap', fontSize: 13, lineHeight: 1.6 }}>
              {reader.text}
            </pre>
          </div>
        </div>
      )}
    </div>
  );
}
