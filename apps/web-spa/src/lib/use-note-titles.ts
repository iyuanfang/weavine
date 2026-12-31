import { useEffect, useState } from 'react';

import { useAdapter } from './adapter';

export interface NoteTitleRef {
  id: string;
  title: string;
}

/**
 * 拉取当前用户的笔记标题清单（用于 [[ 双向链接补全与标题→id 解析）。
 * 最多取 5 页（150 条）——个人规模足够；解析不到的 [[链接]] 保持纯文本。
 */
export function useNoteTitles(userId: string | undefined, enabled: boolean): NoteTitleRef[] {
  const adapter = useAdapter();
  const [titles, setTitles] = useState<NoteTitleRef[]>([]);

  useEffect(() => {
    if (!enabled || !userId) return;
    let cancelled = false;
    (async () => {
      try {
        const out: NoteTitleRef[] = [];
        let cursor: string | null = null;
        for (let page = 0; page < 5; page += 1) {
          const res = await adapter.notes.list(userId, cursor);
          for (const n of res.items) {
            out.push({ id: n.id, title: n.title });
          }
          if (!res.has_more || !res.cursor) break;
          cursor = res.cursor;
        }
        if (!cancelled) setTitles(out);
      } catch {
        if (!cancelled) setTitles([]);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [adapter, userId, enabled]);

  return titles;
}

/**
 * 挂载文件的标题清单（桌面专属）——用于 [[ 补全时插入 `[[file:标题]]`，
 * 这样笔记可以指向挂载库里的文件，而不是只有笔记之间互链。
 */
export interface MountedFileTitleRef {
  id: string;
  title: string;
  insert: string;
}

export function useMountedFileTitles(
  userId: string | undefined,
  enabled: boolean,
): MountedFileTitleRef[] {
  const adapter = useAdapter();
  const [titles, setTitles] = useState<MountedFileTitleRef[]>([]);

  useEffect(() => {
    if (!enabled || !userId) return;
    let cancelled = false;
    adapter.mountedFiles
      .search(userId, '')
      .then((files) => {
        if (cancelled) return;
        setTitles(
          files.map((f) => ({ id: f.path, title: f.title, insert: `file:${f.title}` })),
        );
      })
      .catch(() => {
        if (!cancelled) setTitles([]);
      });
    return () => {
      cancelled = true;
    };
  }, [adapter, userId, enabled]);

  return titles;
}

/**
 * 从正文的 [[标题]] / [[note:标题]] 提取 note 型关联，
 * 标题→id 解析（大小写不敏感）；解析不到的保持纯文本不建链。
 * 自引用（链到自己）跳过。
 */
export function resolveNoteLinksFromBody(
  body: string,
  titles: NoteTitleRef[],
  extract: (body: string) => Array<{ kind: string; title: string }>,
  selfId?: string,
): Array<{ entity_type: 'note'; entity_id: string }> {
  const seen = new Set<string>();
  const out: Array<{ entity_type: 'note'; entity_id: string }> = [];
  for (const wl of extract(body)) {
    if (wl.kind !== 'note') continue;
    const target = titles.find(
      (t) => t.title.toLowerCase() === wl.title.toLowerCase(),
    );
    if (!target || target.id === selfId) continue;
    const key = target.id;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({ entity_type: 'note', entity_id: target.id });
  }
  return out;
}
