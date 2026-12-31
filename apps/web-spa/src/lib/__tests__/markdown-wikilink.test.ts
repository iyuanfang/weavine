import { describe, expect, it } from 'vitest';

import { extractWikilinks, renderMarkdown } from '../markdown';

/**
 * The wikilink rule decides, without any data access, whether `[[...]]` points
 * at a note or at a file in a mounted folder. The rules are:
 *
 *   - `[[标题]]`                  → note (unchanged behaviour)
 *   - `[[note:标题]]`             → note
 *   - `[[file:标题]]`             → file (desktop-only target)
 *   - `[[路径/带斜杠]]`            → file (Obsidian-style path link)
 *
 * The note/file split matters because a bare `[[标题]]` must keep resolving to
 * notes: a file title and a note title collide easily, and silently sending a
 * note link to the file library would be worse than asking for `file:`.
 */
describe('wikilink rendering', () => {
  it('keeps a bare title as a note link', () => {
    const html = renderMarkdown('see [[某笔记]]');
    expect(html).toContain('data-wikilink-kind="note"');
    expect(html).toContain('notes?wiki=');
  });

  it('renders an explicit file link as a file link', () => {
    const html = renderMarkdown('see [[file:某文章]]');
    expect(html).toContain('data-wikilink-kind="file"');
    expect(html).toContain('knowledge?wiki=');
    expect(html).toContain('wikilink--file');
  });

  it('treats a bare link containing a path separator as a file link', () => {
    const html = renderMarkdown('see [[技术/AI/某文章]]');
    expect(html).toContain('data-wikilink-kind="file"');
    expect(html).toContain('knowledge?wiki=');
  });

  it('does not swallow ordinary markdown links', () => {
    const html = renderMarkdown('[普通链接](https://example.com)');
    expect(html).not.toContain('data-wikilink-kind');
  });
});

describe('extractWikilinks', () => {
  it('reads the file kind', () => {
    const links = extractWikilinks('[[file:某文章]] 与 [[某笔记]]');
    expect(links).toContainEqual({ kind: 'file', title: '某文章' });
    expect(links).toContainEqual({ kind: 'note', title: '某笔记' });
  });
});
