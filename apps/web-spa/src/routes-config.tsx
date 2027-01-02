// Centralized route registry. Each page exports a `RouteConfig`
// entry; main.tsx iterates this list to build the router. This
// lets parallel page-migration subagents add their route without
// each editing main.tsx (which would cause merge conflicts).

import type { ComponentType, LazyExoticComponent } from 'react';
import { Link, type RouteObject } from 'react-router-dom';

import { AppShell } from './components/AppShell';
import { RequireAuth } from './lib/auth/RequireAuth';
import { LoginPage } from './routes/Login';
import { ForgotPasswordPage } from './routes/ForgotPassword';
import { ResetPasswordPage } from './routes/ResetPassword';
import { TodayPage } from './routes/Today';
import { ContactsList } from './routes/ContactsList';
import { ContactNew } from './routes/ContactNew';
import { ContactEdit } from './routes/ContactEdit';
import { ContactDetail } from './routes/ContactDetail';
import { GraphView } from './routes/GraphView';
import { MobileGraphPage } from './routes/MobileGraphPage';
import { Calendar } from './routes/Calendar';
import { EventNew } from './routes/EventNew';
import { EventEdit } from './routes/EventEdit';
import { EventDetail } from './routes/EventDetail';
import { ProjectsList } from './routes/ProjectsList';
import { ProjectNew } from './routes/ProjectNew';
import { ProjectDetail } from './routes/ProjectDetail';
import { ProjectEdit } from './routes/ProjectEdit';
import { ActionsList } from './routes/ActionsList';
import { ActionNew } from './routes/ActionNew';
import { ActionEdit } from './routes/ActionEdit';
import { ActionDetail } from './routes/ActionDetail';
import { Tags } from './routes/Tags';
import { TagDetail } from './routes/TagDetail';
import { InteractionDetail } from './routes/InteractionDetail';
import { SearchPage } from './routes/Search';
import { SettingsPage } from './routes/Settings';
import { ApiKeysPage } from './routes/ApiKeys';
import ArchivePage from './routes/Archive';
import { NotesList } from './routes/NotesList';
import { NotesGraphPage } from './routes/NotesGraph';
import { Knowledge } from './routes/Knowledge';
import { KnowledgeFilePage } from './routes/KnowledgeFile';
import { NoteNew, NoteDetail } from './routes/NoteDetail';
import { MdEditor } from './routes/MdEditor';

export interface AppRoute {
  /** React Router path pattern, e.g. `/contacts/:id`. */
  path: string;
  /** Component to render inside <App> (shell + query provider). */
  Component: ComponentType | LazyExoticComponent<ComponentType>;
  /**
   * Short label shown in dev-only breadcrumbs / error pages.
   * Not user-facing.
   */
  label: string;
  /** Render outside the AppShell (e.g. login). Default false. */
  bare?: boolean;
}

/**
 * The single source of truth for all web-spa routes. Add a
 * page by appending an entry here and importing the component
 * above. Do NOT edit main.tsx directly — it iterates this list.
 */
export const routes: AppRoute[] = [
  { path: '/login', Component: LoginPage, label: 'Login', bare: true },
  { path: '/forgot-password', Component: ForgotPasswordPage, label: 'ForgotPassword', bare: true },
  { path: '/reset-password', Component: ResetPasswordPage, label: 'ResetPassword', bare: true },
  { path: '/today', Component: TodayPage, label: 'Today' },

  // Placeholder entries below — replaced as Phase 4 lands.
  // Each migration subagent removes its placeholder and
  // imports the real component instead.
  { path: '/contacts', Component: ContactsList, label: 'Contacts' },
  { path: '/contacts/:id', Component: ContactDetail, label: 'ContactDetail' },
  { path: '/contacts/:id/edit', Component: ContactEdit, label: 'ContactEdit' },
  { path: '/contacts/new', Component: ContactNew, label: 'ContactNew' },
  { path: '/calendar', Component: Calendar, label: 'Calendar' },
  { path: '/events/:id', Component: EventDetail, label: 'EventDetail' },
  { path: '/events/:id/edit', Component: EventEdit, label: 'EventEdit' },
  { path: '/events/new', Component: EventNew, label: 'EventNew' },
  { path: '/actions', Component: ActionsList, label: 'Actions' },
  { path: '/actions/:id', Component: ActionDetail, label: 'ActionDetail' },
  { path: '/actions/:id/edit', Component: ActionEdit, label: 'ActionEdit' },
  { path: '/actions/new', Component: ActionNew, label: 'ActionNew' },
  { path: '/projects', Component: ProjectsList, label: 'ProjectsList' },
  { path: '/projects/new', Component: ProjectNew, label: 'ProjectNew' },
  { path: '/projects/:id', Component: ProjectDetail, label: 'ProjectDetail' },
  { path: '/projects/:id/edit', Component: ProjectEdit, label: 'ProjectEdit' },
  { path: '/interactions/:id', Component: InteractionDetail, label: 'InteractionDetail' },
  { path: '/tags', Component: Tags, label: 'Tags' },
  { path: '/tags/:tagId', Component: TagDetail, label: 'TagDetail' },
  { path: '/search', Component: SearchPage, label: 'Search' },
  { path: '/settings', Component: SettingsPage, label: 'Settings' },
  { path: '/settings/api-keys', Component: ApiKeysPage, label: 'API 密钥' },
  { path: '/archive', Component: ArchivePage, label: 'Archive' },
  { path: '/notes', Component: NotesList, label: 'Notes' },
  { path: '/notes/new', Component: NoteNew, label: 'NoteNew' },
  { path: '/notes/graph', Component: NotesGraphPage, label: 'NotesGraph' },
  { path: '/notes/:id', Component: NoteDetail, label: 'NoteDetail' },
  { path: '/knowledge', Component: Knowledge, label: 'Knowledge' },
  { path: '/knowledge/file', Component: KnowledgeFilePage, label: 'KnowledgeFile' },
  { path: '/md-editor', Component: MdEditor, label: 'MdEditor' },
  { path: '/graph/:entityType/:entityId', Component: GraphView, label: 'GraphView' },
  { path: '/graph-mobile', Component: MobileGraphPage, label: 'MobileGraph' },
  // Catch-all 404. Without it an unknown path matches no route and React
  // Router renders nothing — a blank window with no way out. `/` is one such
  // path (it was removed so the marketing site can own it on web), which is
  // why main.tsx rewrites `/` → `/today` only at boot.
  { path: '*', Component: NotFound, label: 'NotFound' },
];

/** Shown for any path that matches no route. Declared with `function` so it is
 *  hoisted above the `routes` array that references it. */
function NotFound() {
  return (
    <div className="page">
      <h1 style={{ fontSize: 18, margin: '0 0 8px' }}>页面不存在</h1>
      <p style={{ color: 'var(--text-muted)', margin: '0 0 16px', fontSize: 13 }}>
        这个地址没有对应的页面，可能链接已失效。
      </p>
      <Link className="btn" to="/today">
        返回今日
      </Link>
    </div>
  );
}

/**
 * Build the React Router v6 data object array. Adapter + QueryClient
 * providers live once at the app root (see App.tsx), so routes render
 * bare: just the component. RequireAuth gates JWT on web (pass-through
 * on Tauri).
 */
export function buildRouterObjects(): RouteObject[] {
  const out = routes.map(({ path, Component, bare }) => ({
    path,
    element: bare ? (
      <Component />
    ) : (
      <RequireAuth>
        <AppShell>
          <Component />
        </AppShell>
      </RequireAuth>
    ),
  }));
  return out;
}