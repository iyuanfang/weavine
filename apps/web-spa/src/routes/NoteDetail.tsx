import { useEffect, useMemo, useRef, useState } from 'react';
import { EditorView } from '@codemirror/view';

import { parseTocHeadings } from '../lib/markdown-toc';
import type { MarkdownEditorHandle } from '../components/MarkdownEditor';

const NOTE_TEMPLATES: { id: string; icon: string; title: string; body: string }[] = [
  {
    id: 'meeting',
    icon: '🤝',
    title: '会议记录',
    body: `# 会议主题

**时间**：${new Date().toLocaleString('zh-CN')}
**参与人**：

## 议题
- 

## 决议
- 

## 待办
- [ ] 

`,
  },
  {
    id: 'chat',
    icon: '💬',
    title: '沟通日志',
    body: `# 沟通日志

**时间**：${new Date().toLocaleString('zh-CN')}
**渠道**：电话 / 微信 / 邮件 / 见面
**对方**：

## 关键议题
- 

## 达成共识
- 

## 待跟进
- [ ] 

`,
  },
  {
    id: 'first-meeting',
    icon: '👋',
    title: '初次见面',
    body: `# 初次见面

**日期**：
**地点**：
**介绍人**：

## 对方背景
- 

## 我的印象
- 

## 共同话题 / 兴趣点
- 

## 后续
- [ ] 

`,
  },
  {
    id: 'follow-up',
    icon: '📋',
    title: '跟进计划',
    body: `# 跟进计划

**对象**：
**背景**：

## 当前状态
- 

## 需要推动的事
- [ ] 
- [ ] 

## 卡点 / 需要支持
- 

## 下次同步时间
- 

`,
  },
  {
    id: 'project-doc',
    icon: '📘',
    title: '项目文档',
    body: `# 项目文档

**项目名称**：
**负责人**：
**状态**：

## 概述
- 

## 目标
- [ ] 

## 范围
- **包含**：
- **不包含**：

## 里程碑
| 时间 | 节点 | 负责人 |
|------|------|--------|
|      |      |        |

## 利益相关方
- 

## 风险 & 缓解
- 

## 决策记录
- 

## 参考
- 

`,
  },
  {
    id: 'idea',
    icon: '💡',
    title: '想法',
    body: `# 

## 为什么想做
- 

## 怎么做
- 

## 风险
- 

`,
  },
  {
    id: 'retro',
    icon: '🔄',
    title: '复盘',
    body: `# 

## 做得好的
- 

## 做得不好的
- 

## 下一步
- 

`,
  },
];
import { Link, useNavigate, useParams, useSearchParams } from 'react-router-dom';

import { useAdapter, isTauri } from '../lib/adapter';
import { useUserId } from '../lib/auth';
import { MarkdownView } from '../components/MarkdownView';
import { NoteBacklinks } from '../components/NoteBacklinks';
import { resolveNoteLinksFromBody, useMountedFileTitles, useNoteTitles } from '../lib/use-note-titles';
import { extractWikilinks } from '../lib/markdown';
import { MarkdownEditor, EditorToolbar } from '../components/MarkdownEditor';
import { SearchablePicker } from '../components/SearchablePicker';
import { GraphTab } from '../components/GraphTab';
import { ShareButton } from '../components/ShareButton';
import { DetailHeaderCard, EntityIconBadge } from '../components/DetailHeaderCard';
import { backTarget } from '../lib/backNavigation';
import type {
  Action,
  Contact,
  Event,
  Interaction,
  Note,
  NoteBacklink,
  NoteEntityLink,
  Project,
} from '../lib/adapter/types';

type EntityKind = 'contact' | 'project' | 'event' | 'action' | 'interaction';

const ENTITY_LABELS: Record<EntityKind, string> = {
  contact: '联系人',
  project: '项目',
  event: '日程',
  action: '待办',
  interaction: '互动',
};

function labelOf(kind: EntityKind, id: string, rosters: EntityRosters): string {
  if (!rosters.loaded) return '加载中…';
  switch (kind) {
    case 'contact':
      return rosters.contacts.find((c) => c.id === id)?.nickname ?? '(已删除)';
    case 'project':
      return rosters.projects.find((p) => p.id === id)?.title ?? '(已删除)';
    case 'event':
      return rosters.events.find((e) => e.id === id)?.title ?? '(已删除)';
    case 'action':
      return rosters.actions.find((a) => a.id === id)?.title ?? '(已删除)';
    case 'interaction':
      return rosters.interactions.find((i) => i.id === id)?.summary ?? '(已删除)';
  }
}

function entityOptions(kind: EntityKind, rosters: EntityRosters) {
  switch (kind) {
    case 'contact':
      return rosters.contacts.map((c) => ({
        id: c.id,
        label: c.nickname || c.name || '(无昵称)',
        sublabel: c.company ?? null,
      }));
    case 'project':
      return rosters.projects.map((p) => ({
        id: p.id,
        label: p.title,
        sublabel: p.stage ?? null,
      }));
    case 'event':
      return rosters.events.map((e) => ({
        id: e.id,
        label: e.title,
        sublabel: e.start_at ?? null,
      }));
    case 'action':
      return rosters.actions.map((a) => ({
        id: a.id,
        label: a.title,
        sublabel: a.status ?? null,
      }));
    case 'interaction':
      return rosters.interactions.map((i) => ({
        id: i.id,
        label: i.summary || '(空)',
        sublabel: i.channel ?? i.occurred_at?.slice(0, 10) ?? null,
      }));
  }
}

interface EntityRosters {
  contacts: Contact[];
  projects: Project[];
  events: Event[];
  actions: Action[];
  interactions: Interaction[];
  loaded: boolean;
}

function useEntityRosters(): EntityRosters {
  const adapter = useAdapter();
  const userId = useUserId();
  const [data, setData] = useState<EntityRosters>({
    contacts: [],
    projects: [],
    events: [],
    actions: [],
    interactions: [],
    loaded: false,
  });
  useEffect(() => {
    if (!userId) return;
    let cancelled = false;
    Promise.all([
      adapter.contacts.list({ user_id: userId, limit: 500 }).then((r) => r.items ?? []).catch(() => []),
      adapter.projects.list({ user_id: userId, archived: 'false', limit: 500 }).catch(() => []),
      adapter.events.list({ user_id: userId, limit: 500 }).catch(() => []),
      adapter.actions.list({
        user_id: userId,
        archived: 'false',
        limit: 500,
      }).catch(() => []),
      adapter.interactions.list({ user_id: userId, limit: 500 }).catch(() => []),
    ]).then(([c, p, e, a, i]) => {
      if (cancelled) return;
      setData({
        contacts: c as Contact[],
        projects: p as Project[],
        events: e as Event[],
        actions: a as Action[],
        interactions: i as Interaction[],
        loaded: true,
      });
    });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [userId]);
  return data;
}

interface EntityChipProps {
  link: NoteEntityLink;
  onRemove?: () => void;
  rosters: EntityRosters;
}
function EntityChip({ link, onRemove, rosters }: EntityChipProps) {
  return (
    <span className="entity-chip">
      <span className="entity-chip__kind">{ENTITY_LABELS[link.entity_type as EntityKind] ?? link.entity_type}</span>
      <span className="entity-chip__label">{labelOf(link.entity_type as EntityKind, link.entity_id, rosters)}</span>
      {onRemove && (
        <button
          type="button"
          className="entity-chip__remove"
          onClick={onRemove}
          aria-label="移除关联"
        >
          ×
        </button>
      )}
    </span>
  );
}

interface EntityPickerProps {
  rosters: EntityRosters;
  value: NoteEntityLink[];
  onChange: (next: NoteEntityLink[]) => void;
}
function EntityPicker({ rosters, value, onChange }: EntityPickerProps) {
  const [activeKind, setActiveKind] = useState<EntityKind>('contact');
  const [pickerValue, setPickerValue] = useState('');

  const addLink = (kind: EntityKind, id: string) => {
    if (!id) return;
    if (value.some((l) => l.entity_type === kind && l.entity_id === id)) return;
    onChange([...value, { entity_type: kind, entity_id: id }]);
    setPickerValue('');
  };

  const removeLink = (kind: EntityKind, id: string) => {
    onChange(value.filter((l) => !(l.entity_type === kind && l.entity_id === id)));
  };

  return (
    <div className="entity-picker">
      <div className="entity-picker__chips">
        {value.length === 0 && <span className="entity-picker__empty">未关联任何实体</span>}
        {value
          .filter(
            (l): l is NoteEntityLink & { entity_type: Exclude<NoteEntityLink['entity_type'], 'note'> } =>
              l.entity_type !== 'note',
          )
          .map((l) => (
          <EntityChip
            key={`${l.entity_type}:${l.entity_id}`}
            link={l}
            rosters={rosters}
            onRemove={() => removeLink(l.entity_type, l.entity_id)}
          />
        ))}
      </div>
      <div className="entity-picker__add">
        <div className="entity-picker__tabs">
          {(Object.keys(ENTITY_LABELS) as EntityKind[]).map((k) => (
            <button
              key={k}
              type="button"
              className={`entity-picker__tab ${activeKind === k ? 'is-active' : ''}`}
              onClick={() => {
                setActiveKind(k);
                setPickerValue('');
              }}
            >
              + {ENTITY_LABELS[k]}
            </button>
          ))}
        </div>
        <SearchablePicker
          value={pickerValue}
          onChange={(id) => addLink(activeKind, id)}
          options={entityOptions(activeKind, rosters)}
          placeholder={`搜索${ENTITY_LABELS[activeKind]}…`}
          emptyText="没有匹配项"
        />
      </div>
    </div>
  );
}

export function NoteNew() {
  const adapter = useAdapter();
  const navigate = useNavigate();
  const rosters = useEntityRosters();
  const userId = useUserId() ?? '';
  const noteTitles = useNoteTitles(userId, true);
  const mountedFileTitles = useMountedFileTitles(userId, true);
  const wikiTargets = useMemo(
    () => [...noteTitles, ...mountedFileTitles],
    [noteTitles, mountedFileTitles],
  );
  const [searchParams] = useSearchParams();
  const preContact = searchParams.get('link_contact');
  const preProject = searchParams.get('link_project');
  const preEvent = searchParams.get('link_event');
  const preAction = searchParams.get('link_action');
  const preInteraction = searchParams.get('link_interaction');
  const cloneFrom = searchParams.get('clone_from');
  const [title, setTitle] = useState('');
  const [body, setBody] = useState('');
  const [mode, setMode] = useState<'edit' | 'preview' | 'split'>('split');
  const [tocOpen, setTocOpen] = useState(false);
  const [links, setLinks] = useState<NoteEntityLink[]>(() => {
    const init: NoteEntityLink[] = [];
    if (preContact) init.push({ entity_type: 'contact', entity_id: preContact });
    if (preProject) init.push({ entity_type: 'project', entity_id: preProject });
    if (preEvent) init.push({ entity_type: 'event', entity_id: preEvent });
    if (preAction) init.push({ entity_type: 'action', entity_id: preAction });
    if (preInteraction) init.push({ entity_type: 'interaction', entity_id: preInteraction });
    return init;
  });
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const newEditorRef = useRef<MarkdownEditorHandle>(null);
  const newTocHeadings = useMemo(() => parseTocHeadings(body), [body]);
  const scrollNewToLine = (line: number) => {
    const view = newEditorRef.current?.getView();
    if (!view) return;
    try {
      const ln = view.state.doc.line(Math.min(line + 1, view.state.doc.lines));
      view.dispatch({
        effects: EditorView.scrollIntoView(ln.from, { y: 'start', yMargin: 16 }),
      });
      view.focus();
    } catch {
      // line out of range (e.g. after a delete) — silently no-op
    }
  };

  // Clone from an existing note — fetch its body + links (without the title prefix).
  useEffect(() => {
    if (!cloneFrom || !userId) return;
    let cancelled = false;
    Promise.all([
      adapter.notes.get(userId, cloneFrom),
      adapter.notes.listEntityLinks(userId, cloneFrom),
    ])
      .then(([n, ls]) => {
        if (cancelled || !n) return;
        setTitle('');
        setBody(n.body);
        setLinks(ls);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [cloneFrom, adapter, userId]);

  const onSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!title.trim() && !body.trim()) {
      setError('标题或正文不能为空');
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      const noteLinks = resolveNoteLinksFromBody(
        body,
        noteTitles,
        extractWikilinks,
      );
      const created = await adapter.notes.create(userId, {
        title: title.trim() || '（无标题）',
        body,
        entity_links: [...links, ...noteLinks],
      });
      navigate(`/notes/${created.id}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setSubmitting(false);
    }
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
if ((e.metaKey || e.ctrlKey) && e.key === 'e' && !e.shiftKey && !e.altKey) {
        e.preventDefault();
        setMode((m) => (m === 'edit' ? 'split' : m === 'split' ? 'preview' : 'edit'));
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  return (
    <div className="page note-edit">
      <header className="page-header">
        <button type="button" className="btn" onClick={() => navigate('/notes')}>
          ← 返回
        </button>
        <h1>新建笔记</h1>
      </header>
      <form onSubmit={onSubmit} className="note-edit__form">
        <input
          type="text"
          className="input-base note-edit__title"
          placeholder="标题（可选，留空则填「（无标题）」）"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          autoFocus
        />
        <div className="note-edit__tabs" role="tablist">
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'edit'}
              className={`note-edit__tab ${mode === 'edit' ? 'is-active' : ''}`}
              onClick={() => setMode('edit')}
              title="编辑 (Ctrl+E)"
            >
              编辑
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'split'}
              className={`note-edit__tab ${mode === 'split' ? 'is-active' : ''}`}
              onClick={() => setMode('split')}
              title="分屏 (Ctrl+E)"
            >
              分屏
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'preview'}
              className={`note-edit__tab ${mode === 'preview' ? 'is-active' : ''}`}
              onClick={() => setMode('preview')}
              title="预览 (Ctrl+E)"
          >
            预览
          </button>
          <span
            style={{
              marginLeft: 'auto',
              alignSelf: 'center',
              fontSize: 12,
              color: 'var(--text-muted)',
              paddingRight: 4,
            }}
          >
            Ctrl+E 切换
          </span>
        </div>
        <div style={{ display: 'flex', flex: 1, minHeight: 0 }}>
          {tocOpen && (
            <TocPanel
              headings={newTocHeadings}
              onSelect={scrollNewToLine}
              onToggle={() => setTocOpen(false)}
            />
          )}
          {!tocOpen && (
            <button
              type="button"
              onClick={() => setTocOpen(true)}
              title="展开目录"
              aria-label="展开目录"
              style={{
                alignSelf: 'flex-start',
                marginTop: 4,
                padding: '4px 6px',
                border: '1px solid var(--border, #e5e7eb)',
                background: 'var(--surface-alt, #f9fafb)',
                cursor: 'pointer',
                fontSize: 12,
                borderRadius: 4,
                color: 'var(--text-muted)',
                writingMode: 'vertical-rl',
                letterSpacing: 0.4,
              }}
            >
              ▶ 目录
            </button>
          )}
          <div style={{ flex: 1, display: 'flex', flexDirection: 'column', minWidth: 0, minHeight: 0 }}>
            {(mode === 'edit' || mode === 'split') && body.trim() === '' && (
              <div className="note-edit__templates">
                <span className="note-edit__templates-label">快速开始：</span>
                {NOTE_TEMPLATES.map((t) => (
                  <button
                    key={t.id}
                    type="button"
                    className="note-edit__template"
                    onClick={() => {
                      setBody(t.body);
                      setTitle(t.title);
                    }}
                  >
                    {t.icon} {t.title}
                  </button>
                ))}
              </div>
            )}
            {mode === 'split' && (
              <EditorToolbar
                onAction={(action) => newEditorRef.current?.runAction(action)}
              />
            )}
            <div style={{ flex: 1, display: 'flex', minWidth: 0, alignItems: 'stretch' }}>
            {(mode === 'edit' || mode === 'split') && (
              <div className="note-edit__editor" style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column" }}>
                <MarkdownEditor
                  ref={newEditorRef}
                  value={body}
                  wikilinkTitles={() => wikiTargets}
                  hideToolbar={mode === 'split'}
                  onChange={(next) => {
                    if (!title.trim()) {
                      const heading = next.match(/^\s*#\s+(.+?)\s*$/m);
                      if (heading) setTitle(heading[1].slice(0, 120));
                    }
                    setBody(next);
                  }}
                />
              </div>
            )}
            {(mode === 'preview' || mode === 'split') && (
              <div
                className="note-edit__preview"
                style={{
                  flex: 1,

                  borderLeft: mode === 'split' ? '1px solid var(--border, #e5e7eb)' : 'none',
                  minWidth: 0,
                }}
              >
                <MarkdownView body={body} />
              </div>
            )}
            </div>
          </div>
        </div>
        <div className="note-edit__section">
          <label className="note-edit__label">关联实体</label>
          <EntityPicker rosters={rosters} value={links} onChange={setLinks} />
        </div>
        {error && <p className="danger">{error}</p>}
        <div className="note-edit__actions">
          <button type="button" className="btn" onClick={() => navigate('/notes')}>
            取消
          </button>
          <button type="submit" className="btn btn-primary" disabled={submitting}>
            {submitting ? '保存中…' : '保存'}
          </button>
        </div>
      </form>
    </div>
  );
}

export function NoteDetail() {
  const { id } = useParams<{ id: string }>();
  const adapter = useAdapter();
  const userId = useUserId() ?? '';
  const navigate = useNavigate();
  const rosters = useEntityRosters();
  const [searchParams] = useSearchParams();
  const [note, setNote] = useState<Note | null | undefined>(undefined);
  const [successors, setSuccessors] = useState<NoteBacklink[]>([]);
  const noteTitles = useNoteTitles(userId, Boolean(userId) && Boolean(note));
  // 挂载文件的标题也进 [[ 补全：笔记可以直接链到文件库里的文件。
  const mountedFileTitles = useMountedFileTitles(userId, Boolean(userId) && Boolean(note));
  const wikiTargets = useMemo(
    () => [...noteTitles, ...mountedFileTitles],
    [noteTitles, mountedFileTitles],
  );
  const [mode, setMode] = useState<'edit' | 'preview' | 'split'>('preview');
  const [tocOpen, setTocOpen] = useState(false);
  const [draftTitle, setDraftTitle] = useState('');
  const [draftBody, setDraftBody] = useState('');
  const [draftLinks, setDraftLinks] = useState<NoteEntityLink[]>([]);
  const [saveStatus, setSaveStatus] = useState<'idle' | 'saving' | 'saved' | 'error'>('idle');
  const [lastSavedAt, setLastSavedAt] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const tab = searchParams.get('tab') === 'graph' ? 'graph' : 'detail';
  const fromParam = searchParams.get('from');
  const back = backTarget(fromParam, '/notes');
  const dirtyRef = useRef(false);
  const saveTokenRef = useRef(0);
  const debounceHandleRef = useRef<number | null>(null);
  const editEditorRef = useRef<MarkdownEditorHandle>(null);
  const editTocHeadings = useMemo(() => parseTocHeadings(draftBody), [draftBody]);
  const scrollEditToLine = (line: number) => {
    const view = editEditorRef.current?.getView();
    if (!view) return;
    try {
      const ln = view.state.doc.line(Math.min(line + 1, view.state.doc.lines));
      view.dispatch({
        effects: EditorView.scrollIntoView(ln.from, { y: 'start', yMargin: 16 }),
      });
      view.focus();
    } catch {
      // line out of range (e.g. after a delete) — silently no-op
    }
  };

  const persist = async (opts?: { force?: boolean }) => {
    if (!userId || !id || !note) return;
    if (!opts?.force && !dirtyRef.current) return;
    if (debounceHandleRef.current !== null) {
      window.clearTimeout(debounceHandleRef.current);
      debounceHandleRef.current = null;
    }
    const title = draftTitle.trim() || '（无标题）';
    const bodySnapshot = draftBody;
    const noteLinks = resolveNoteLinksFromBody(
      bodySnapshot,
      noteTitles,
      extractWikilinks,
      id,
    );
    const linksSnapshot = [...draftLinks, ...noteLinks];
    dirtyRef.current = false;
    saveTokenRef.current += 1;
    const myToken = saveTokenRef.current;
    setSaveStatus('saving');
    try {
      const updated = await adapter.notes.update(userId, id, {
        id,
        title,
        body: bodySnapshot,
        entity_links: linksSnapshot,
      });
      if (myToken !== saveTokenRef.current) return;
      setNote(updated);
      setLastSavedAt(Date.now());
      setSaveStatus('saved');
    } catch (err) {
      if (myToken !== saveTokenRef.current) return;
      dirtyRef.current = true;
      setSaveStatus('error');
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  // Skip the next debounce cycle — set true when the load effect populates
  // drafts, consumed by the debounce effect when it next fires for those
  // state changes. Without this, opening a note triggers a 3 s timer that
  // persist()s identical content (bug #2: opening rewrites the row).
  const skipNextDebounceRef = useRef(true);

  useEffect(() => {
    if (!userId || !id) return;
    let cancelled = false;
    setMode('preview');
    dirtyRef.current = false;
    Promise.all([
      adapter.notes.get(userId, id),
      adapter.notes.listEntityLinks(userId, id),
      adapter.notes.listSuccessors(userId, id),
    ]).then(([n, ls, succ]) => {
      if (cancelled) return;
      setNote(n);
      setSuccessors(succ);
      if (n) {
        setDraftTitle(n.title);
        setDraftBody(n.body);
        setDraftLinks(ls);
        // The setState calls above batch into a single render → debounce
        // effect runs once with the loaded drafts. Tell it to skip that
        // single run since the change came from the server, not the user.
        skipNextDebounceRef.current = true;
      }
    });
    return () => {
      cancelled = true;
    };
  }, [adapter, userId, id]);

  useEffect(() => {
    if (skipNextDebounceRef.current) {
      skipNextDebounceRef.current = false;
      return;
    }
    dirtyRef.current = true;
    const handle = window.setTimeout(() => {
      debounceHandleRef.current = null;
      void persist();
    }, 3000);
    debounceHandleRef.current = handle;
    return () => {
      window.clearTimeout(handle);
      // Flush on unmount / SPA navigation: if we still own the timer and
      // there are pending edits, persist immediately rather than dropping
      // them (bug #3: beforeunload doesn't catch react-router nav, so
      // without an explicit flush the 3 s window would lose the edits).
      if (handle === debounceHandleRef.current && dirtyRef.current) {
        debounceHandleRef.current = null;
        void persist();
      }
    };
  }, [draftTitle, draftBody, draftLinks]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === 's') {
        e.preventDefault();
        void persist({ force: true });
      }
if ((e.metaKey || e.ctrlKey) && e.key === 'e' && !e.shiftKey && !e.altKey) {
        e.preventDefault();
        setMode((m) => (m === 'edit' ? 'split' : m === 'split' ? 'preview' : 'edit'));
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [persist]);

  // Warn before browser navigation if there are unsaved changes.
  useEffect(() => {
    const handler = (e: BeforeUnloadEvent) => {
      if (!dirtyRef.current) return;
      e.preventDefault();
      e.returnValue = '';
    };
    window.addEventListener('beforeunload', handler);
    return () => window.removeEventListener('beforeunload', handler);
  }, []);

  const onDelete = async () => {
    if (!userId || !id) return;
    if (!window.confirm('确定删除这条笔记？此操作不可恢复。')) return;
    await persist({ force: true });
    await adapter.notes.delete(userId, id);
    navigate(fromParam || '/notes');
  };

  // 「更正」：复制当前内容新建一条笔记，并把旧条目标记为过时（supersede 链）。
  // 旧笔记不会被删除——它仍是历史，只是检索时会带上「已过时」并指向新版本。
  const [correcting, setCorrecting] = useState(false);
  const onCorrect = async () => {
    if (!userId || !id || !note || correcting) return;
    setCorrecting(true);
    try {
      await persist({ force: true });
      const created = await adapter.notes.create(userId, {
        title: draftTitle.trim() || note.title || '（无标题）',
        body: draftBody,
        entity_links: draftLinks,
        supersedes_id: id,
      });
      navigate(`/notes/${created.id}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setCorrecting(false);
    }
  };


  const onExportMd = async () => {
    if (!note || !userId) return;
    const safeTitle = (draftTitle.trim() || 'note').replace(/[\\/:*?"<>|]/g, '_');
    if (isTauri) {
      // Desktop: native save dialog + mtime round-trip (re-import fast path).
      try {
        await persist({ force: true });
        const defaultName = `${safeTitle}.md`;
        const target = await adapter.md.saveDialog(defaultName);
        if (!target) return;
        await adapter.md.exportNoteAsMd(userId, note.id, target);
        window.alert(`已导出到:\n${target}\n\n文件 mtime 已设为笔记 imported_at，下次导入库走快速路径。`);
      } catch (e) {
        window.alert(`导出失败: ${String(e)}`);
      }
      return;
    }
    // Web: no filesystem access — download the markdown as a file.
    try {
      await persist({ force: true });
      const md = `# ${draftTitle.trim() || '（无标题）'}\n\n${draftBody}`;
      const blob = new Blob([md], { type: 'text/markdown;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `${safeTitle}.md`;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);
    } catch (e) {
      window.alert(`导出失败: ${String(e)}`);
    }
  };

  const saveLabel = (() => {
    if (saveStatus === 'saving') return '保存中…';
    if (saveStatus === 'error') return '保存失败';
    if (!lastSavedAt) return '未修改';
    const ago = Math.max(0, Math.round((Date.now() - lastSavedAt) / 1000));
    if (ago < 5) return '已保存';
    if (ago < 60) return `已保存 ${ago} 秒前`;
    return `已保存 ${Math.round(ago / 60)} 分钟前`;
  })();

  if (note === undefined) return <div className="page page--wide">加载中…</div>;
  if (note === null) {
    return (
      <div className="page page--wide">
        <p>笔记不存在或已被删除。</p>
        <button type="button" className="btn" onClick={() => navigate('/notes')}>
          返回列表
        </button>
      </div>
    );
  }

  return (
    <div className="page note-detail">
      <DetailHeaderCard
        icon={<EntityIconBadge>📝</EntityIconBadge>}
        title={
          <input
            type="text"
            value={draftTitle}
            onChange={(e) => setDraftTitle(e.target.value)}
            placeholder="标题（无标题）"
            aria-label="笔记标题"
            style={{
              display: 'block',
              width: 'min(560px, 55vw)',
              fontSize: 'inherit',
              fontWeight: 'inherit',
              fontFamily: 'inherit',
              color: 'inherit',
              border: 'none',
              borderBottom: '1px dashed var(--border, #e5e7eb)',
              background: 'transparent',
              outline: 'none',
              padding: 0,
            }}
          />
        }
        meta={
          <span
            className={`note-detail__save-status note-detail__save-status--${saveStatus}`}
            style={{ fontSize: 'var(--text-sm)' }}
          >
            {saveLabel}
          </span>
        }
        actions={
          <>
            <Link to={back.href} className="btn btn-ghost">
              {back.label}
            </Link>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={onExportMd}
              title={isTauri ? '导出为本地 .md 文件' : '下载为 .md 文件'}
            >
              导出文件
            </button>
            <button
              type="button"
              className="btn btn-secondary"
              onClick={() => void onCorrect()}
              disabled={correcting}
              title="基于当前内容新建一条更正版本，这条会被标记为「已过时」"
            >
              {correcting ? '创建中…' : '创建更正'}
            </button>
            <ShareButton entityType="note" entityId={id as string} />
            <button type="button" className="btn btn-danger" onClick={onDelete}>
              删除
            </button>
          </>
        }
      />

      <GraphTab
        center={{ type: 'note', id: id as string }}
        creatable={[]}
        detailLabel="详情"
        graphLabel="🕸️ 关系图"
      />

      {(successors.length > 0 || note.superseded_at) && (
        <div
          className="card"
          style={{
            marginTop: 12,
            padding: '10px 14px',
            fontSize: 13,
            color: 'var(--text, #1f2937)',
            borderLeft: '3px solid #f59e0b',
          }}
        >
          {successors.length > 0 ? (
            <>
              <strong>这条已被更新：</strong>
              {successors.map((s) => (
                <span key={s.note_id} style={{ marginLeft: 8 }}>
                  <Link to={`/notes/${s.note_id}`} style={{ color: 'var(--accent, #059669)' }}>
                    {s.note_title || '（无标题）'}
                  </Link>
                </span>
              ))}
            </>
          ) : (
            <span>这条已被标记为过时（更正链上的旧版本），检索时会带上「已过时」标记。</span>
          )}
        </div>
      )}

      {tab === 'detail' && (
      <div className="note-detail__edit">
        <div className="note-edit__tabs" role="tablist">
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'edit'}
              className={`note-edit__tab ${mode === 'edit' ? 'is-active' : ''}`}
              onClick={() => setMode('edit')}
              title="编辑 (Ctrl+E)"
            >
              编辑
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'split'}
              className={`note-edit__tab ${mode === 'split' ? 'is-active' : ''}`}
              onClick={() => setMode('split')}
              title="分屏 (Ctrl+E)"
            >
              分屏
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mode === 'preview'}
              className={`note-edit__tab ${mode === 'preview' ? 'is-active' : ''}`}
              onClick={() => setMode('preview')}
              title="预览 (Ctrl+E)"
          >
            预览
          </button>
          <span
            style={{
              marginLeft: 'auto',
              alignSelf: 'center',
              fontSize: 12,
              color: 'var(--text-muted)',
              paddingRight: 4,
            }}
          >
            Ctrl+E 切换 · 自动保存
          </span>
        </div>
        <div style={{ display: 'flex', flex: 1, minHeight: 0 }}>
          {tocOpen && (
            <TocPanel
              headings={editTocHeadings}
              onSelect={scrollEditToLine}
              onToggle={() => setTocOpen(false)}
            />
          )}
          {!tocOpen && (
            <button
              type="button"
              onClick={() => setTocOpen(true)}
              title="展开目录"
              aria-label="展开目录"
              style={{
                alignSelf: 'flex-start',
                marginTop: 4,
                padding: '4px 6px',
                border: '1px solid var(--border, #e5e7eb)',
                background: 'var(--surface-alt, #f9fafb)',
                cursor: 'pointer',
                fontSize: 12,
                borderRadius: 4,
                color: 'var(--text-muted)',
                writingMode: 'vertical-rl',
                letterSpacing: 0.4,
              }}
            >
              ▶ 目录
            </button>
          )}
          <div style={{ flex: 1, display: 'flex', flexDirection: 'column', minWidth: 0, minHeight: 0 }}>
            {mode === 'split' && (
              <EditorToolbar
                onAction={(action) => editEditorRef.current?.runAction(action)}
              />
            )}
            <div style={{ flex: 1, display: 'flex', minWidth: 0, alignItems: 'stretch' }}>
            {(mode === 'edit' || mode === 'split') && (
              <div className="note-edit__editor" style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column" }}>
                <MarkdownEditor ref={editEditorRef} value={draftBody} wikilinkTitles={() => wikiTargets} hideToolbar={mode === 'split'} onChange={setDraftBody} />
              </div>
            )}
            {(mode === 'preview' || mode === 'split') && (
              <div
                className="note-edit__preview"
                style={{
                  flex: 1,

                  borderLeft: mode === 'split' ? '1px solid var(--border, #e5e7eb)' : 'none',
                  minWidth: 0,
                }}
              >
                <MarkdownView body={draftBody} />
                <NoteBacklinks userId={userId} noteId={id ?? ''} />
              </div>
            )}
            </div>
          </div>
        </div>
        <div className="note-edit__section">
          <label className="note-edit__label">关联实体</label>
          <EntityPicker rosters={rosters} value={draftLinks} onChange={setDraftLinks} />
        </div>
      </div>
      )}
      {tab === 'detail' && error && <p className="danger">{error}</p>}
    </div>
  );
}
interface TocPanelProps {
  headings: { level: 1 | 2 | 3; text: string; line: number }[];
  onSelect: (line: number) => void;
  onToggle: () => void;
}

function TocPanel({ headings, onSelect, onToggle }: TocPanelProps) {
  return (
    <nav
      className="md-toc"
      aria-label="笔记目录"
      style={{
        width: 220,
        minWidth: 220,
        maxWidth: 220,
        display: 'flex',
        flexDirection: 'column',
        borderRight: '1px solid var(--border, #e5e7eb)',
        background: 'var(--surface-alt, #f9fafb)',
        fontSize: 13,
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '8px 8px 6px 12px',
          flexShrink: 0,
          borderBottom: '1px solid var(--border, #e5e7eb)',
          background: 'var(--surface-alt, #f9fafb)',
        }}
      >
        <span
          style={{
            fontWeight: 600,
            color: 'var(--text-muted)',
            fontSize: 11,
            letterSpacing: 0.4,
            textTransform: 'uppercase',
          }}
        >
          目录 ({headings.length})
        </span>
        <button
          type="button"
          onClick={onToggle}
          title="收起目录"
          aria-label="收起目录"
          style={{
            border: 'none',
            background: 'transparent',
            cursor: 'pointer',
            color: 'var(--text-muted)',
            fontSize: 12,
            padding: '0 4px',
          }}
        >
          ◀
        </button>
      </div>
      <div style={{ overflowY: 'auto', flex: 1, padding: '6px 8px 8px 12px' }}>
        {headings.length === 0 && (
          <div style={{ color: 'var(--text-muted)', fontStyle: 'italic' }}>暂无标题</div>
        )}
        {headings.map((h, idx) => (
          <button
            key={idx}
            type="button"
            onClick={() => onSelect(h.line)}
            title={`跳到第 ${h.line + 1} 行`}
            style={{
              display: 'block',
              width: '100%',
              textAlign: 'left',
              border: 'none',
              background: 'transparent',
              padding: '3px 6px',
              paddingLeft: 6 + (h.level - 1) * 12,
            borderRadius: 3,
            cursor: 'pointer',
            color: 'var(--text, #111)',
            fontSize: h.level === 1 ? 13 : 12,
            fontWeight: h.level === 1 ? 600 : 400,
            lineHeight: 1.5,
            whiteSpace: 'nowrap',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
          }}
          onMouseEnter={(e) => {
            (e.currentTarget as HTMLButtonElement).style.background = 'var(--hover, #e5e7eb)';
          }}
          onMouseLeave={(e) => {
            (e.currentTarget as HTMLButtonElement).style.background = 'transparent';
          }}
        >
          {h.text}
        </button>
      ))}
      </div>
    </nav>
  );
}
