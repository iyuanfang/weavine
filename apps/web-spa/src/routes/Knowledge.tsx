import { useCallback, useEffect, useState } from 'react';
import { MobileMenuButton } from '../components/MobileMenuButton';
import { isTauri, useAdapter } from '../lib/adapter';
import { knowledgeTags, type FetchedKnowledge, type Knowledge } from '../lib/adapter/types';
import { MountedFilesSection } from '../components/MountedFilesSection';
import { useUserId } from '../lib/auth';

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
};

export function Knowledge() {
  const adapter = useAdapter();
  const userId = useUserId() ?? '';
  const [query, setQuery] = useState('');
  const [items, setItems] = useState<Knowledge[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [form, setForm] = useState(emptyForm);
  const [editing, setEditing] = useState<Knowledge | null>(null);
  const [composerOpen, setComposerOpen] = useState(false);
  const [fetching, setFetching] = useState(false);
  const [reader, setReader] = useState<{ item: Knowledge; text: string } | null>(null);

  const reload = useCallback(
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

  useEffect(() => {
    const timer = window.setTimeout(() => void reload(query.trim()), 200);
    return () => window.clearTimeout(timer);
  }, [query, reload]);

  const quickCollect = useCallback(
    async (payload: SharePayload) => {
      if (!userId || !payload.url.startsWith('http')) return;
      try {
        await adapter.knowledge.create(userId, {
          title: payload.title || payload.url,
          url: payload.url,
          source: payload.url.includes('mp.weixin.qq.com') ? 'wechat' : 'share',
        });
        await reload(query.trim());
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
      }
    },
    [adapter, userId, query, reload],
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
        });
      }
      setComposerOpen(false);
      await reload(query.trim());
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const remove = async (item: Knowledge) => {
    if (!window.confirm(`删除「${item.title}」？`)) return;
    try {
      await adapter.knowledge.delete(userId, item.id);
      await reload(query.trim());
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

  return (
    <div className="page page--wide">
      <header className="page-header">
        <MobileMenuButton />
        <div>
          <h1 className="page-title">知识库</h1>
          <p className="page-subtitle">收藏链接、保存原文 · 共 {items.length} 条</p>
        </div>
        <button type="button" className="btn btn-primary" onClick={openCreate}>
          ＋ 收藏链接
        </button>
      </header>

      <input
        className="input-base"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder="搜索标题、链接、标签或原文内容…"
        style={{ marginBottom: 16 }}
      />

      {isTauri && <MountedFilesSection />}

      {error && (
        <div className="card" style={{ color: 'var(--danger, #dc2626)', marginBottom: 12 }}>
          {error}
        </div>
      )}

      {loading && <p style={{ color: 'var(--text-muted)' }}>加载中…</p>}

      {!loading && items.length === 0 && (
        <div className="card" style={{ color: 'var(--text-muted)' }}>
          还没有收藏。点右上角「收藏链接」，或在手机上把公众号文章分享到 Weavine。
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
