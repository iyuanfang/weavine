import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';

import { MobileMenuButton } from '../components/MobileMenuButton';
import { useAdapter } from '../lib/adapter';
import { useUserId } from '../lib/auth';
import { mdEditorUrl } from '../lib/md-path';
import type { NotesGraphNode, NotesGraphResponse } from '../lib/adapter/types';

/**
 * 笔记全局图谱（Obsidian 式 graph view）。
 *
 * 节点 = 全部笔记 + 挂载文件夹里的文件（桌面专属），边 = 正文里的 `[[...]]`
 * 链接。数据由后端按需从正文解析，所以这里不需要维护任何边表。
 *
 * 布局是本地实现的确定性力导向布局（引力：有链接的节点互相拉近；斥力：
 * 节点互相推开；弱向心力防止飘走）。初始位置用黄金角螺旋，同样的输入
 * 每次渲染出的图都一样，不会「刷新一下图变了」。
 */

interface Point {
  x: number;
  y: number;
}

const NODE_META: Record<NotesGraphNode['entity_type'], { color: string; icon: string; label: string }> = {
  note: { color: '#ec4899', icon: '📝', label: '笔记' },
  file: { color: '#0ea5e9', icon: '📄', label: '文件' },
};

interface LaidOut {
  positions: Map<string, Point>;
  degrees: Map<string, number>;
  bounds: { minX: number; maxX: number; minY: number; maxY: number };
}

function layoutGraph(graph: NotesGraphResponse): LaidOut {
  const nodes = graph.nodes;
  const n = nodes.length;
  const index = new Map<string, number>();
  nodes.forEach((node, i) => index.set(node.id, i));

  const pos: Point[] = new Array(n);
  const vel: Point[] = new Array(n);
  const golden = Math.PI * (3 - Math.sqrt(5));
  for (let i = 0; i < n; i++) {
    const r = 26 * Math.sqrt(i + 0.7);
    const a = i * golden;
    pos[i] = { x: Math.cos(a) * r, y: Math.sin(a) * r };
    vel[i] = { x: 0, y: 0 };
  }

  const links: Array<[number, number]> = [];
  const degrees = new Map<string, number>();
  for (const edge of graph.edges) {
    const a = index.get(edge.from_id);
    const b = index.get(edge.to_id);
    if (a === undefined || b === undefined || a === b) continue;
    links.push([a, b]);
    degrees.set(edge.from_id, (degrees.get(edge.from_id) ?? 0) + 1);
    degrees.set(edge.to_id, (degrees.get(edge.to_id) ?? 0) + 1);
  }

  const iterations = n > 500 ? 100 : n > 200 ? 150 : 260;
  const CELL = 90;
  const REPULSION = 2400;
  const SPRING = 0.02;
  const IDEAL = 85;
  const DAMPING = 0.82;
  const MAX_STEP = 26;

  for (let iter = 0; iter < iterations; iter++) {
    const cooling = 1 - iter / iterations;

    // Grid buckets for near-range repulsion; long-range repulsion between
    // cell centroids keeps disconnected islands apart in O(n·cells).
    const buckets = new Map<string, number[]>();
    const cellKey = (cx: number, cy: number) => `${cx}:${cy}`;
    const cellCounts = new Map<string, number>();
    const cellSum = new Map<string, Point>();
    for (let i = 0; i < n; i++) {
      const cx = Math.floor(pos[i].x / CELL);
      const cy = Math.floor(pos[i].y / CELL);
      const key = cellKey(cx, cy);
      let bucket = buckets.get(key);
      if (!bucket) {
        bucket = [];
        buckets.set(key, bucket);
        cellCounts.set(key, 0);
        cellSum.set(key, { x: 0, y: 0 });
      }
      bucket.push(i);
      cellSum.get(key)!.x += pos[i].x;
      cellSum.get(key)!.y += pos[i].y;
      cellCounts.set(key, (cellCounts.get(key) ?? 0) + 1);
    }

    for (let i = 0; i < n; i++) {
      const pi = pos[i];
      const cx = Math.floor(pi.x / CELL);
      const cy = Math.floor(pi.y / CELL);
      // near-range (9 cells around)
      for (let dx = -1; dx <= 1; dx++) {
        for (let dy = -1; dy <= 1; dy++) {
          const bucket = buckets.get(cellKey(cx + dx, cy + dy));
          if (!bucket) continue;
          for (const j of bucket) {
            if (j <= i) continue;
            let ddx = pi.x - pos[j].x;
            let ddy = pi.y - pos[j].y;
            let d2 = ddx * ddx + ddy * ddy;
            if (d2 < 0.05) {
              // deterministic tiny nudge so identical positions separate
              ddx = ((i + j) % 3 - 1) * 0.4 + 0.2;
              ddy = ((i - j + 3) % 3 - 1) * 0.4 + 0.2;
              d2 = ddx * ddx + ddy * ddy;
            }
            const dist = Math.sqrt(d2);
            const f = REPULSION / d2;
            const fx = (ddx / dist) * f;
            const fy = (ddy / dist) * f;
            vel[i].x += fx;
            vel[i].y += fy;
            vel[j].x -= fx;
            vel[j].y -= fy;
          }
        }
      }
      // long-range (cell centroids beyond the 3×3 neighbourhood)
      for (const [key, count] of cellCounts) {
        const [gx, gy] = key.split(':').map(Number);
        if (Math.abs(gx - cx) <= 1 && Math.abs(gy - cy) <= 1) continue;
        const sum = cellSum.get(key)!;
        const centroidX = sum.x / count;
        const centroidY = sum.y / count;
        const ddx = pi.x - centroidX;
        const ddy = pi.y - centroidY;
        const d2 = Math.max(ddx * ddx + ddy * ddy, 1);
        const dist = Math.sqrt(d2);
        const f = (REPULSION * count * 0.5) / d2;
        vel[i].x += (ddx / dist) * f;
        vel[i].y += (ddy / dist) * f;
      }
    }

    // springs along links
    for (const [a, b] of links) {
      const dx = pos[b].x - pos[a].x;
      const dy = pos[b].y - pos[a].y;
      const dist = Math.max(Math.sqrt(dx * dx + dy * dy), 0.5);
      const f = (dist - IDEAL) * SPRING;
      const fx = (dx / dist) * f;
      const fy = (dy / dist) * f;
      vel[a].x += fx;
      vel[a].y += fy;
      vel[b].x -= fx;
      vel[b].y -= fy;
    }

    for (let i = 0; i < n; i++) {
      // weak centering force so separate islands don't drift forever
      vel[i].x -= pos[i].x * 0.003 * cooling;
      vel[i].y -= pos[i].y * 0.003 * cooling;
      vel[i].x *= DAMPING;
      vel[i].y *= DAMPING;
      const speed = Math.hypot(vel[i].x, vel[i].y);
      if (speed > MAX_STEP) {
        vel[i].x = (vel[i].x / speed) * MAX_STEP;
        vel[i].y = (vel[i].y / speed) * MAX_STEP;
      }
      pos[i].x += vel[i].x;
      pos[i].y += vel[i].y;
    }
  }

  let minX = Infinity;
  let maxX = -Infinity;
  let minY = Infinity;
  let maxY = -Infinity;
  const positions = new Map<string, Point>();
  nodes.forEach((node, i) => {
    const p = pos[i];
    positions.set(node.id, p);
    minX = Math.min(minX, p.x);
    maxX = Math.max(maxX, p.x);
    minY = Math.min(minY, p.y);
    maxY = Math.max(maxY, p.y);
  });
  if (!Number.isFinite(minX)) {
    minX = -100; maxX = 100; minY = -100; maxY = 100;
  }
  return { positions, degrees, bounds: { minX, maxX, minY, maxY } };
}

function truncate(s: string, n: number): string {
  return s.length > n ? `${s.slice(0, n)}…` : s;
}

export function NotesGraphPage() {
  const adapter = useAdapter();
  const userId = useUserId() ?? '';
  const navigate = useNavigate();

  const [graph, setGraph] = useState<NotesGraphResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [hideOrphans, setHideOrphans] = useState(false);
  const [hover, setHover] = useState<string | null>(null);
  const [view, setView] = useState({ k: 1, x: 0, y: 0 });
  const [size, setSize] = useState({ w: 1000, h: 640 });

  const containerRef = useRef<HTMLDivElement | null>(null);
  const needsFit = useRef(true);
  const drag = useRef<{ pointerId: number; startX: number; startY: number; ox: number; oy: number; moved: boolean } | null>(null);

  const reload = useCallback(async () => {
    if (!userId) return;
    setLoading(true);
    setError(null);
    try {
      const data = await adapter.graph.notes(userId);
      setGraph(data);
      needsFit.current = true;
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [adapter, userId]);

  useEffect(() => {
    void reload();
  }, [reload]);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const update = () => {
      const rect = el.getBoundingClientRect();
      setSize((prev) => {
        const next = { w: Math.max(320, Math.round(rect.width)), h: Math.max(360, Math.round(rect.height)) };
        if (next.w !== prev.w || next.h !== prev.h) needsFit.current = true;
        return next;
      });
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const degrees = useMemo(() => {
    const map = new Map<string, number>();
    for (const edge of graph?.edges ?? []) {
      map.set(edge.from_id, (map.get(edge.from_id) ?? 0) + 1);
      map.set(edge.to_id, (map.get(edge.to_id) ?? 0) + 1);
    }
    return map;
  }, [graph]);

  const filtered = useMemo<NotesGraphResponse>(() => {
    if (!graph) return { nodes: [], edges: [] };
    const nodes = hideOrphans
      ? graph.nodes.filter((n) => (degrees.get(n.id) ?? 0) > 0)
      : graph.nodes;
    const ids = new Set(nodes.map((n) => n.id));
    const edges = graph.edges.filter((e) => ids.has(e.from_id) && ids.has(e.to_id));
    return { nodes, edges };
  }, [graph, hideOrphans, degrees]);

  const layout = useMemo(() => layoutGraph(filtered), [filtered]);

  const fits = useCallback(() => {
    const b = layout.bounds;
    const w = Math.max(b.maxX - b.minX, 60);
    const h = Math.max(b.maxY - b.minY, 60);
    const k = Math.min((size.w - 120) / w, (size.h - 120) / h, 1.6);
    const clamped = Math.max(0.18, k);
    setView({
      k: clamped,
      // center the bounding box: world (0,0) sits at screen center + view
      x: -((b.minX + b.maxX) / 2) * clamped,
      y: -((b.minY + b.maxY) / 2) * clamped,
    });
  }, [layout, size]);

  useEffect(() => {
    if (!needsFit.current) return;
    needsFit.current = false;
    fits();
  }, [fits]);

  const matches = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return null;
    const set = new Set<string>();
    for (const n of filtered.nodes) {
      if (n.label.toLowerCase().includes(q) || (n.subtitle ?? '').toLowerCase().includes(q)) {
        set.add(n.id);
      }
    }
    return set;
  }, [query, filtered]);

  const neighbors = useMemo(() => {
    const map = new Map<string, Set<string>>();
    for (const e of filtered.edges) {
      if (!map.has(e.from_id)) map.set(e.from_id, new Set());
      if (!map.has(e.to_id)) map.set(e.to_id, new Set());
      map.get(e.from_id)!.add(e.to_id);
      map.get(e.to_id)!.add(e.from_id);
    }
    return map;
  }, [filtered]);

  const hoveredNode = hover ? filtered.nodes.find((n) => n.id === hover) ?? null : null;

  const openNode = (node: NotesGraphNode) => {
    if (node.entity_type === 'file') {
      navigate(mdEditorUrl(node.id, { preview: true }));
    } else {
      navigate(`/notes/${node.id}`);
    }
  };

  const onWheel = (e: React.WheelEvent<SVGSVGElement>) => {
    e.preventDefault();
    const rect = e.currentTarget.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    const oldK = view.k;
    const factor = Math.exp(-e.deltaY * 0.0015);
    const newK = Math.min(4, Math.max(0.15, oldK * factor));
    // zoom around the pointer
    const wx = (mx - size.w / 2 - view.x) / oldK;
    const wy = (my - size.h / 2 - view.y) / oldK;
    setView({
      k: newK,
      x: mx - size.w / 2 - wx * newK,
      y: my - size.h / 2 - wy * newK,
    });
  };

  const onPointerDown = (e: React.PointerEvent<SVGSVGElement>) => {
    if (e.button !== 0) return;
    drag.current = {
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      ox: view.x,
      oy: view.y,
      moved: false,
    };
    e.currentTarget.setPointerCapture(e.pointerId);
  };

  const onPointerMove = (e: React.PointerEvent<SVGSVGElement>) => {
    const d = drag.current;
    if (!d || d.pointerId !== e.pointerId) return;
    const dx = e.clientX - d.startX;
    const dy = e.clientY - d.startY;
    if (Math.hypot(dx, dy) > 4) d.moved = true;
    if (d.moved) setView((v) => ({ ...v, x: d.ox + dx, y: d.oy + dy }));
  };

  const onPointerUp = (e: React.PointerEvent<SVGSVGElement>) => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    try {
      e.currentTarget.releasePointerCapture(d.pointerId);
    } catch {
      // ignore
    }
  };

  const noteCount = (graph?.nodes ?? []).filter((n) => n.entity_type === 'note').length;
  const fileCount = (graph?.nodes ?? []).filter((n) => n.entity_type === 'file').length;
  const edgeCount = (graph?.edges ?? []).length;
  const orphanCount = (graph?.nodes ?? []).filter((n) => (degrees.get(n.id) ?? 0) === 0).length;

  return (
    <div className="page page--wide">
      <header className="page-header">
        <MobileMenuButton />
        <div>
          <h1 className="page-title">笔记图谱</h1>
          <p className="page-subtitle">
            {graph
              ? `${noteCount} 篇笔记${fileCount > 0 ? ` · ${fileCount} 个挂载文件` : ''} · ${edgeCount} 条 [[链接]] · ${orphanCount} 个孤立节点`
              : '加载中…'}
          </p>
        </div>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
          <button type="button" className="btn btn-secondary" onClick={fits}>
            重置视图
          </button>
          <button type="button" className="btn btn-primary" onClick={() => navigate('/notes')}>
            返回笔记
          </button>
        </div>
      </header>

      <div style={{ display: 'flex', gap: 10, alignItems: 'center', flexWrap: 'wrap', marginBottom: 10 }}>
        <input
          type="text"
          className="input-base"
          placeholder="高亮标题匹配的节点…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          style={{ maxWidth: 280 }}
        />
        <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 13, color: 'var(--text-muted, #6b7280)' }}>
          <input type="checkbox" checked={hideOrphans} onChange={(e) => setHideOrphans(e.target.checked)} />
          隐藏孤立节点
        </label>
        <span style={{ display: 'flex', gap: 12, fontSize: 12, color: 'var(--text-muted, #6b7280)', marginLeft: 'auto' }}>
          <span><span style={{ color: NODE_META.note.color }}>●</span> 笔记</span>
          {fileCount > 0 && (
            <span><span style={{ color: NODE_META.file.color }}>●</span> 挂载文件</span>
          )}
          <span>— [[双链]]</span>
        </span>
      </div>

      {error && (
        <div className="card" style={{ color: 'var(--danger, #dc2626)', marginBottom: 12 }}>
          图谱加载失败：{error}
          <button type="button" className="btn" style={{ marginLeft: 8 }} onClick={() => void reload()}>
            重试
          </button>
        </div>
      )}

      <div
        ref={containerRef}
        style={{
          position: 'relative',
          height: 'min(76vh, 720px)',
          border: '1px solid var(--border, #e5e7eb)',
          borderRadius: 12,
          overflow: 'hidden',
          background: 'var(--surface, #fff)',
        }}
      >
        {loading && (
          <div style={{ position: 'absolute', inset: 0, display: 'grid', placeItems: 'center', color: 'var(--text-muted)' }}>
            加载图谱中…
          </div>
        )}
        {!loading && filtered.nodes.length === 0 && (
          <div style={{ position: 'absolute', inset: 0, display: 'grid', placeItems: 'center', color: 'var(--text-muted)', fontSize: 13, padding: 24, textAlign: 'center' }}>
            {hideOrphans && (graph?.nodes.length ?? 0) > 0
              ? '所有节点都是孤立的（没有 [[链接]]）——取消勾选「隐藏孤立节点」查看全部'
              : '还没有笔记。写两条笔记，用 [[另一个笔记的标题]] 互链，图谱就会长出来。'}
          </div>
        )}
        <svg
          width="100%"
          height="100%"
          viewBox={`0 0 ${size.w} ${size.h}`}
          style={{ touchAction: 'none', cursor: 'grab', display: 'block' }}
          onWheel={onWheel}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onPointerCancel={onPointerUp}
        >
          <g transform={`translate(${size.w / 2 + view.x} ${size.h / 2 + view.y}) scale(${view.k})`}>
            {filtered.edges.map((e) => {
              const a = layout.positions.get(e.from_id);
              const b = layout.positions.get(e.to_id);
              if (!a || !b) return null;
              const active =
                hover === e.from_id ||
                hover === e.to_id ||
                (matches !== null && matches.has(e.from_id) && matches.has(e.to_id));
              return (
                <line
                  key={`${e.from_id}->${e.to_id}`}
                  x1={a.x}
                  y1={a.y}
                  x2={b.x}
                  y2={b.y}
                  stroke={active ? NODE_META.note.color : 'var(--border, #cbd5e1)'}
                  strokeOpacity={active ? 0.75 : 0.45}
                  strokeWidth={active ? 1.4 : 1}
                  vectorEffect="non-scaling-stroke"
                />
              );
            })}
            {filtered.nodes.map((node) => {
              const p = layout.positions.get(node.id);
              if (!p) return null;
              const degree = layout.degrees.get(node.id) ?? 0;
              const r = 5 + Math.min(degree, 8) * 1.1;
              const isMatch = matches === null ? true : matches.has(node.id);
              const isHovered = hover === node.id;
              const isNeighbor = hover !== null && (neighbors.get(hover)?.has(node.id) ?? false);
              const dimmed = (matches !== null && !isMatch) || (hover !== null && !isHovered && !isNeighbor);
              const meta = NODE_META[node.entity_type];
              const label = truncate(node.label, 18);
              return (
                <g
                  key={`${node.entity_type}:${node.id}`}
                  transform={`translate(${p.x} ${p.y})`}
                  opacity={dimmed ? 0.18 : 1}
                  style={{ cursor: 'pointer' }}
                  onPointerEnter={() => setHover(node.id)}
                  onPointerLeave={() => setHover((h) => (h === node.id ? null : h))}
                  onClick={(ev) => {
                    ev.stopPropagation();
                    if (drag.current?.moved) return;
                    openNode(node);
                  }}
                >
                  {isMatch && matches !== null && (
                    <circle r={r + 6} fill="none" stroke={meta.color} strokeWidth={1.5} strokeDasharray="3 3" />
                  )}
                  <circle
                    r={r + (isHovered ? 2 : 0)}
                    fill={meta.color}
                    stroke="#fff"
                    strokeWidth={1.5}
                  />
                  <text
                    y={r + 12}
                    textAnchor="middle"
                    fontSize={11}
                    fill="var(--text, #1f2937)"
                    style={{ pointerEvents: 'none', paintOrder: 'stroke', stroke: '#fff', strokeWidth: 3 }}
                  >
                    {node.entity_type === 'file' ? `📄 ${label}` : label}
                  </text>
                </g>
              );
            })}
          </g>
        </svg>

        {hoveredNode && (
          <div
            style={{
              position: 'absolute', left: 12, bottom: 12, background: 'var(--surface, #fff)',
              border: '1px solid var(--border, #e5e7eb)', borderRadius: 8, padding: '8px 12px',
              fontSize: 12, maxWidth: 320, boxShadow: '0 2px 8px rgba(0,0,0,.08)', pointerEvents: 'none',
            }}
          >
            <div style={{ fontWeight: 600, marginBottom: 2 }}>
              {NODE_META[hoveredNode.entity_type].icon} {hoveredNode.label}
            </div>
            {hoveredNode.subtitle && (
              <div style={{ color: 'var(--text-muted, #6b7280)', wordBreak: 'break-all' }}>{hoveredNode.subtitle}</div>
            )}
            <div style={{ color: 'var(--text-muted, #6b7280)', marginTop: 2 }}>
              链接 {layout.degrees.get(hoveredNode.id) ?? 0} · 点击打开
            </div>
          </div>
        )}
      </div>

      <p style={{ fontSize: 12, color: 'var(--text-muted, #6b7280)', marginTop: 8 }}>
        在笔记正文里写 <code>[[另一篇笔记的标题]]</code> 就能连上线；挂载的文件可以写{' '}
        <code>[[file:文件名]]</code> 或 <code>[[文件夹/文件名]]</code>。滚轮缩放，拖动平移，点节点打开。
      </p>
    </div>
  );
}
