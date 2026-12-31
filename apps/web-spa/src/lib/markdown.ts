import MarkdownIt from 'markdown-it';
import markdownItMark from 'markdown-it-mark';
// Multimd-table supports GFM | col | col | syntax as well as MultiMarkdown
// =-row alignment. It's the most maintained markdown-it table plugin and
// matches what GitHub / Obsidian / Typora / VS Code render.
import markdownItMultimdTable from 'markdown-it-multimd-table';
// GFM task lists: `- [ ]` and `- [x]` render as <input type=checkbox>.
// markdown-it-task-lists is the maintained fork that supports enabled:false
// (read-only checkbox in rendered HTML).
// GFM task lists: `- [ ]` and `- [x]` → <input type=checkbox disabled>.
// enabled:false is required so the rendered preview is read-only (notes
// are only edited from the CodeMirror side).
import markdownItTaskLists from 'markdown-it-task-lists';

export type WikilinkTarget =
  | 'contact'
  | 'project'
  | 'action'
  | 'event'
  | 'interaction'
  | 'note'
  /** 挂载文件（桌面专属）：[[file:标题]] 或 [[路径/带斜杠的裸链接]] */
  | 'file';

// Lowercase + replace whitespace with `-`, strip chars markdown-it can't render
// in an id attribute. Used both by markdown-it's heading renderer (to set
// `id` attrs on <h1>/<h2>/<h3>) and by the TOC parser (to look up the right
// element when clicking a heading in the outline pane).
export function slugifyHeading(text: string): string {
  return text
    .toLowerCase()
    .replace(/\s+/g, '-')
    .replace(/[^a-z0-9一-鿿\u3400-\u4dbf_-]/g, '');
}

const md = new MarkdownIt({
  html: false,
  linkify: true,
  breaks: false,
  typographer: false,
})
  .use(markdownItMark)
  .use(markdownItMultimdTable, {
    // multiline: true is GFM (pipe-table allows line breaks inside cells)
    multiline: false,
    rowspan: false,
    headerless: false,
  })
  .use(markdownItTaskLists, { enabled: false });

// Add id="<slug>" to heading tokens so the TOC outline can scrollIntoView
// the matching element in the preview pane. markdown-it's built-in
// slugify option only fires when there's a render override that reads it;
// this is the supported way to add anchor ids.
const origHeadingOpen = md.renderer.rules.heading_open ?? null;
md.renderer.rules.heading_open = function (tokens, idx, options, env, slf) {
  const token = tokens[idx];
  const text = tokens[idx + 1]?.content ?? '';
  const id = slugifyHeading(text);
  if (id) token.attrSet('id', id);
  return origHeadingOpen
    ? origHeadingOpen(tokens, idx, options, env, slf)
    : slf.renderToken(tokens, idx, options);
};

md.inline.ruler.after('emphasis', 'wikilink', (state, silent) => {
  const start = state.pos;
  const src = state.src;
  if (src.charCodeAt(start) !== 0x5b /* [ */ || src.charCodeAt(start + 1) !== 0x5b) {
    return false;
  }
  const end = src.indexOf(']]', start + 2);
  if (end < 0) return false;
  const inner = src.slice(start + 2, end);
  // 裸 [[标题]] = 笔记链接（Obsidian 习惯）；[[kind:标题]] 保持typed列表页跳转。
  // 带路径分隔符的裸链接按挂载文件处理（[[技术/AI/某文章]]），显式写法是
  // [[file:某文章]]。
  const colon = inner.indexOf(':');
  let kind: string;
  let title: string;
  if (colon >= 1) {
    kind = inner.slice(0, colon).toLowerCase();
    if (!['contact', 'project', 'action', 'event', 'interaction', 'note', 'file'].includes(kind)) return false;
    title = inner.slice(colon + 1).trim();
  } else {
    title = inner.trim();
    kind = title.includes('/') || title.includes('\\') ? 'file' : 'note';
  }
  if (!title || silent) return false;
  const href = kind === 'contact' ? 'contacts'
    : kind === 'project' ? 'projects'
    : kind === 'action' ? 'actions'
    : kind === 'event' ? 'events'
    : kind === 'note' ? `notes?wiki=${encodeURIComponent(title)}`
    : kind === 'file' ? `knowledge?wiki=${encodeURIComponent(title)}`
    : 'interactions';
  const token = state.push('wikilink_open', 'a', 1);
  token.attrs = [
    ['class', kind === 'file' ? 'wikilink wikilink--file' : 'wikilink'],
    ['data-wikilink-kind', kind],
    ['data-wikilink-title', title],
    ['href', `#/${href}`],
  ];
  const text = state.push('text', '', 0);
  text.content = kind === 'note' || kind === 'file' ? title : `${kind}:${title}`;
  state.push('wikilink_close', 'a', -1);
  state.pos = end + 2;
  return true;
});

export function renderMarkdown(body: string): string {
  return md.render(body ?? '');
}

export function extractWikilinks(body: string): Array<{ kind: WikilinkTarget; title: string }> {
  const out: Array<{ kind: WikilinkTarget; title: string }> = [];
  const re = /\[\[(?:(contact|project|action|event|interaction|note|file):)?([^\]]+?)\]\]/gi;
  let m: RegExpExecArray | null;
  while ((m = re.exec(body))) {
    const kind = (m[1] ? m[1].toLowerCase() : 'note') as WikilinkTarget;
    const title = m[2].trim();
    if (title) out.push({ kind, title });
  }
  return out;
}
