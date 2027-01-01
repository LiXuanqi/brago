import { useEffect, useRef, useState } from 'react'
import { createRoot } from 'react-dom/client'
import {
  Star,
  Search,
  Plus,
  Menu,
  ChevronDown,
  ArrowUp,
  SlidersHorizontal,
  RefreshCw,
  X,
  Edit3,
  Calendar,
  Maximize2,
  SquarePen,
} from 'lucide-react'
import { Context, api, type Journal } from './api'
import {
  clearFilters,
  day,
  displayDate,
  filterRows,
  pending,
  projectList,
  type Project,
  type Row,
  type State,
} from './model'
import { Detail, EntryForm, ProjectForm } from './entry'
import { Backfill } from './Backfill'
import { People } from './People'
import { Reports } from './reports'
import { Almanac, MonthNav, JournalDays } from './Journal'
import { Landscape } from './Landscape'
import { Pixel } from './Pixel'
import { Brand, Empty, useUnsavedChanges } from './ui'
import './style.css'

const views = {
  Timeline: 'calendar',
  Inbox: 'mail',
  Highlights: 'star',
  People: 'avatar',
  Reports: 'report',
  Backfill: 'hourglass',
} as const
type Page = keyof typeof views
function Root() {
  const [space, setSpace] = useState(
    () => new URLSearchParams(location.search).get('workspace') || '',
  )
  return <Workspace key={space} alias={space} switchTo={setSpace} />
}

function Workspace({ alias, switchTo }: { alias: string; switchTo: (ws: string) => void }) {
  const [state, setState] = useState<State>()
  const [error, setError] = useState('')
  const [toast, setToast] = useState('')
  const [peer, setPeer] = useState('')
  const [page, setPage] = useState<Page>(() =>
    location.pathname.startsWith('/backfill')
      ? 'Backfill'
      : location.hash === '#people'
        ? 'People'
        : 'Timeline',
  )
  const [filters, setFilters] = useState(clearFilters)
  const [filtering, setFiltering] = useState(false)
  const [busy, setBusy] = useState(false)
  const [narrow, setNarrow] = useState(() => window.matchMedia('(max-width:800px)').matches)
  const [menuToggled, setMenuToggled] = useState(false)
  useEffect(() => {
    const screen = window.matchMedia('(max-width:800px)')
    function resize() {
      setNarrow(screen.matches)
      setMenuToggled(false)
    }
    screen.addEventListener('change', resize)
    return () => screen.removeEventListener('change', resize)
  }, [])
  const [detail, setDetail] = useState('')
  const [editing, setEditing] = useState(false)
  const [projectEdit, setProjectEdit] = useState<{ project?: Project }>()
  const [draft, setDraft] = useState('')
  useUnsavedChanges(!!draft.trim())
  const [reportsKey, setReportsKey] = useState(0)
  const [limit, setLimit] = useState(40)
  const [project, setProject] = useState('')
  const lock = useRef(false)
  const search = useRef<HTMLInputElement>(null)
  const capture = useRef<HTMLTextAreaElement>(null)
  const request = useRef(0)
  const message = useRef<HTMLDivElement>(null)
  const active = useRef(alias)

  async function refresh() {
    const num = ++request.current
    try {
      const result = await api<State>(active.current, 'state')
      if (request.current === num) {
        active.current = result.workspace
        setState(result)
      }
    } catch (err) {
      if (request.current === num) setError((err as Error).message)
    }
  }
  useEffect(() => {
    void refresh()
    function poll() {
      if (!lock.current && !document.hidden) void refresh()
    }
    const timer = setInterval(poll, 15000)
    window.addEventListener('focus', poll)
    return () => {
      clearInterval(timer)
      window.removeEventListener('focus', poll)
      request.current++
    }
  }, [])
  useEffect(() => {
    if (!error && !toast) return
    message.current?.showPopover?.()
    const timeout = setTimeout(
      () => {
        setToast('')
        setError('')
      },
      error ? 8500 : 2400,
    )
    return () => clearTimeout(timeout)
  }, [error, toast])
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (document.querySelector('dialog[open]')) return
      if (e.key === 'Escape') {
        setMenuToggled(false)
        setFilters(clearFilters)
      }
      if (
        e.target instanceof HTMLElement &&
        ['INPUT', 'TEXTAREA', 'SELECT'].includes(e.target.tagName)
      )
        return
      if (e.key === '/' || ((e.metaKey || e.ctrlKey) && e.key === 'k')) {
        const field =
          search.current ?? document.querySelector<HTMLInputElement>('[aria-label="Find people"]')
        if (field) {
          e.preventDefault()
          field.focus()
        }
      }
      if (e.key === 'c' && !e.metaKey && !e.ctrlKey) {
        e.preventDefault()
        setEditing(true)
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  if (!state)
    return (
      <div className="starting">
        <Brand />
        <p>{error || 'Opening workspace…'}</p>
        {error && (
          <button className="outline" onClick={refresh}>
            Try again
          </button>
        )}
      </div>
    )
  const { workspace, entries } = state
  const projects = projectList(state)
  const current = projects.find((p) => p.id === project)
  const rows = filterRows(entries, page, { ...filters, project })
  const detailRow = entries.find((r) => r.value.id === detail)
  const tags = Array.from(new Set(entries.flatMap((r) => r.value.tags))).sort()
  const inbox = entries.filter((r) => pending(r.value)).length
  const title = current?.name || current?.id || page
  const filtered = Object.values(filters).some(Boolean)
  function go(view: Page, id = '') {
    if (
      page === 'Reports' &&
      document.querySelector('.compose[data-dirty="true"]') &&
      !confirm('Leave this draft? Unsaved changes will be lost.')
    )
      return false
    if (project !== id && draft) {
      if (!confirm('Change project and discard your quick entry?')) return false
      setDraft('')
    }
    if (view !== 'Backfill' && page === 'Backfill')
      history.replaceState(null, '', '/' + location.search)
    if (view === 'People' || location.hash === '#people')
      history.replaceState(
        null,
        '',
        location.pathname + location.search + (view === 'People' ? '#people' : ''),
      )
    if (page === 'Reports' && view === 'Reports') setReportsKey((k) => k + 1)
    setPeer('')
    setPage(view)
    setProject(id)
    setFilters(clearFilters)
    setFiltering(false)
    setMenuToggled(false)
    setLimit(40)
    window.scrollTo(0, 0)
    return true
  }
  const run: Journal['run'] = async (work, notice) => {
    if (lock.current) return
    setBusy(true)
    lock.current = true
    setError('')
    setToast('')
    try {
      await work()
      if (notice) setToast(notice)
    } catch (err) {
      setError((err as Error).message)
    } finally {
      await refresh()
      lock.current = false
      setBusy(false)
    }
  }
  const update: Journal['update'] = async (row, action, params = {}) => {
    await api(workspace, 'entries/' + encodeURIComponent(row.value.id), {
      revision: row.revision,
      action,
      ...params,
    })
  }
  function add() {
    if (!draft.trim()) return
    void run(async () => {
      await api(workspace, 'entries', { content: draft, projects: project ? [project] : [] })
      setDraft('')
      setFilters(clearFilters)
    }, 'Entry saved')
  }
  const calendarDate =
    filters.from ||
    filters.to ||
    (page === 'Timeline' && !project && !filtered && rows.length && rows[0].value.date < day()
      ? rows[0].value.date
      : day())
  const journal = page === 'Timeline' && !project
  function choose(from: string, to: string) {
    if (!journal && !go('Timeline')) return
    setFilters({ ...(journal ? filters : clearFilters), from, to })
    setLimit(40)
    setMenuToggled(false)
    window.scrollTo(0, 0)
  }
  return (
    <Context.Provider value={{ state, run, update, busy, open: setDetail }}>
      {menuToggled && (
        <button
          aria-label="Close sidebar"
          className="shade"
          onClick={() => setMenuToggled(false)}
        />
      )}
      <aside className={menuToggled ? 'toggled' : ''}>
        <Brand />
        <label className="workspace">
          {workspace}
          <ChevronDown className="push" />
          <select
            aria-label="Switch workspace"
            value={workspace}
            onChange={(e) => {
              if (
                (draft || document.querySelector('.compose[data-dirty="true"]')) &&
                !confirm('Switch workspace and discard unsaved changes?')
              )
                return
              history.replaceState(null, '', '/')
              switchTo(e.target.value)
            }}
          >
            {Array.from(new Set([workspace, ...state.workspaces])).map((w) => (
              <option key={w}>{w}</option>
            ))}
          </select>
        </label>
        <nav>
          {(Object.keys(views) as Page[]).map((v) => {
            return (
              <button
                className={page === v && !project ? 'selected' : ''}
                key={v}
                onClick={() => go(v)}
              >
                <Pixel name={views[v]} size={23} />
                {v}
                {v === 'Inbox' && inbox > 0 && <span className="badge push">{inbox}</span>}
              </button>
            )
          })}
        </nav>
        <div className="side-title">
          Projects
          <button className="icon push" title="New project" onClick={() => setProjectEdit({})}>
            <Plus />
          </button>
        </div>
        <nav className="projects">
          {projects.map((p, i) => (
            <button
              key={p.id}
              title={p.name || p.id}
              className={project === p.id ? 'selected' : ''}
              onClick={() => go('Timeline', p.id)}
            >
              <Pixel name={(['folder', 'folderBlue', 'folderPurple'] as const)[i % 3]} />
              <span>{p.name || p.id}</span>
            </button>
          ))}
          {!projects.length && (
            <button className="muted" onClick={() => setProjectEdit({})}>
              <Pixel name="folder" />
              Add a project
            </button>
          )}
        </nav>
        <Almanac
          date={calendarDate}
          choose={choose}
          selected={filters.from === filters.to ? filters.from : ''}
        />
        <div className="disk">
          <Pixel name="avatar" size={34} />
          {state.demo ? 'Temporary demo' : 'Local workspace'}
          <button title="Refresh workspace" className="icon push" onClick={refresh}>
            <RefreshCw size={14} />
          </button>
        </div>
      </aside>
      <main>
        <header>
          <button
            className="icon menu"
            aria-label={menuToggled === narrow ? 'Close menu' : 'Open menu'}
            aria-expanded={menuToggled === narrow}
            onClick={() => setMenuToggled(!menuToggled)}
          >
            <Menu />
          </button>
          {page !== 'Reports' && page !== 'People' && page !== 'Backfill' && (
            <>
              <div className="search">
                <Search />
                <input
                  ref={search}
                  placeholder="Search entries"
                  value={filters.query}
                  onChange={(e) => {
                    setFilters({ ...filters, query: e.target.value })
                  }}
                />
                {filters.query ? (
                  <button
                    className="icon"
                    aria-label="Clear search"
                    onClick={() => setFilters({ ...filters, query: '' })}
                  >
                    <X />
                  </button>
                ) : (
                  <kbd>/</kbd>
                )}
              </div>
              <button
                className={'icon filter ' + (filtering || filtered ? 'selected' : '')}
                title="Filters"
                aria-label="Filters"
                aria-expanded={filtering}
                onClick={() => setFiltering(!filtering)}
              >
                <SlidersHorizontal />
              </button>
            </>
          )}
          <button className="primary push" onClick={() => setEditing(true)}>
            <Pixel name="quill" size={21} />
            New entry
          </button>
        </header>
        {state.demo && (
          <div className="demo-notice">
            <strong>Sample journal</strong> · Changes disappear when you stop the demo.
          </div>
        )}
        {state.warnings?.length > 0 && (
          <details className="warning">
            <summary>Workspace warnings · {state.warnings.length}</summary>
            {state.warnings.map((w, i) => (
              <p key={i}>{w}</p>
            ))}
          </details>
        )}
        {page === 'Backfill' ? (
          <Backfill timeline={() => go('Timeline')} />
        ) : page === 'Reports' ? (
          <Reports key={reportsKey} initialPeer={peer} />
        ) : page === 'People' ? (
          <People
            review={(id) => {
              if (go('Reports')) setPeer(id)
            }}
          />
        ) : (
          <div className="canvas">
            <div className={'actions section-heading ' + (journal ? 'masthead' : '')}>
              {journal ? (
                <>
                  <MonthNav date={calendarDate} choose={choose} />
                  <button
                    className="landscape"
                    title={'Open inbox · ' + inbox + ' pending'}
                    onClick={() => go('Inbox')}
                  >
                    <Landscape pending={inbox > 0} />
                  </button>
                </>
              ) : (
                <h1>
                  {page !== 'Timeline' && <Pixel name={views[page]} size={32} />}
                  {title}
                </h1>
              )}
              {current && (
                <button
                  className="icon"
                  title="Edit project"
                  onClick={() => setProjectEdit({ project: current })}
                >
                  <Edit3 />
                </button>
              )}
            </div>
            {current?.content && <p className="description">{current.content}</p>}
            {page === 'Inbox' && (
              <p className="description">
                Review suggestions and new evidence when you’re ready. Your other entries can wait.
              </p>
            )}
            {page === 'Highlights' && (
              <p className="description">Your selected accomplishments, ready for a review.</p>
            )}
            {filtered && (
              <div className="actions criteria">
                <span>
                  {rows.length} matches {filters.from && 'from ' + displayDate(filters.from)}{' '}
                  {filters.to && 'through ' + displayDate(filters.to)}
                </span>
                <button className="outline push" onClick={() => setFilters(clearFilters)}>
                  Reset
                </button>
              </div>
            )}
            {filtering && (
              <div className="filters panel">
                <label>
                  From
                  <input
                    type="date"
                    value={filters.from}
                    onChange={(e) => setFilters({ ...filters, from: e.target.value })}
                  />
                </label>
                <label>
                  Through
                  <input
                    type="date"
                    value={filters.to}
                    onChange={(e) => setFilters({ ...filters, to: e.target.value })}
                  />
                </label>
                <label>
                  Tag
                  <select
                    value={filters.tag}
                    onChange={(e) => setFilters({ ...filters, tag: e.target.value })}
                  >
                    <option value="">All tags</option>
                    {tags.map((t) => (
                      <option key={t}>{t}</option>
                    ))}
                  </select>
                </label>
                {page === 'Timeline' && (
                  <label>
                    Status
                    <select
                      value={filters.status}
                      onChange={(e) => setFilters({ ...filters, status: e.target.value })}
                    >
                      <option value="">Active</option>
                      <option value="confirmed">Confirmed</option>
                      <option value="unreviewed">Unreviewed</option>
                      <option value="dismissed">Dismissed</option>
                    </select>
                  </label>
                )}
              </div>
            )}
            {page === 'Timeline' && !filtered && (
              <div className={'capture ' + (draft ? 'writing' : '')}>
                <Pixel name="quill" size={30} />
                <textarea
                  disabled={busy}
                  rows={1}
                  value={draft}
                  ref={capture}
                  onChange={(e) => setDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
                      e.preventDefault()
                      add()
                    }
                  }}
                  placeholder="What did you work on today?"
                />
                <div className="actions">
                  <span className="meta">
                    <Calendar />
                    Today
                  </span>
                  <button onClick={() => setEditing(true)}>
                    <Maximize2 size={14} />
                    Details
                  </button>
                  <button
                    disabled={busy || !draft.trim()}
                    className="primary push"
                    title="Save entry (⌘ or Ctrl + Enter)"
                    onClick={add}
                  >
                    Save
                    <ArrowUp />
                  </button>
                </div>
              </div>
            )}
            {page === 'Timeline' && filtering && (
              <Overview
                rows={filterRows(entries, page, { ...clearFilters, project })}
                filter={(date) => setFilters({ ...filters, from: date, to: date })}
              />
            )}
            <JournalDays rows={rows.slice(0, limit)} projects={projects} />
            {rows.length > limit && (
              <button className="outline" onClick={() => setLimit(limit + 40)}>
                Load more
              </button>
            )}
            {!rows.length && (
              <Empty
                title={
                  filtered
                    ? 'No matching entries'
                    : page === 'Inbox'
                      ? 'Nothing waiting for review'
                      : page === 'Highlights'
                        ? 'No highlights yet'
                        : project
                          ? 'No entries in this project yet'
                          : 'Start with one thing you did today'
                }
              >
                <p>
                  {filtered
                    ? 'Change your search or filters.'
                    : page === 'Highlights'
                      ? 'Star a confirmed entry to collect it here.'
                      : page === 'Inbox'
                        ? 'When an agent suggests work, it will appear here.'
                        : 'Try “Cut the build from 12 minutes to 7 by caching dependencies.” Use Details to add a teammate or change the date.'}
                </p>
                {page === 'Timeline' && !filtered && (
                  <div className="actions welcome-actions">
                    <button className="primary" onClick={() => capture.current?.focus()}>
                      <SquarePen />
                      Write an entry
                    </button>
                    {journal && !entries.length && (
                      <button className="outline" onClick={() => go('Backfill')}>
                        <Pixel name="hourglass" size={19} />
                        Discover past work with Codex
                      </button>
                    )}
                  </div>
                )}
              </Empty>
            )}
          </div>
        )}
      </main>
      {editing && (
        <EntryForm
          seed={draft}
          onCreated={() => setDraft('')}
          project={project}
          close={() => setEditing(false)}
        />
      )}
      {projectEdit && (
        <ProjectForm project={projectEdit.project} close={() => setProjectEdit(undefined)} />
      )}
      {detailRow && <Detail key={detailRow.value.id} row={detailRow} close={() => setDetail('')} />}
      {(error || toast) && (
        <div
          role="status"
          popover="manual"
          ref={message}
          className={'toast ' + (error ? 'failure' : '')}
        >
          {error || toast}
        </div>
      )}
    </Context.Provider>
  )
}

function Overview({ rows, filter }: { rows: Row[]; filter: (date: string) => void }) {
  const [expanded, setExpanded] = useState(true)
  if (!rows.length) return null
  const highlights = rows.filter((r) => r.value.status === 'confirmed' && r.value.highlight).length
  const counts = new Map<string, number>()
  const today = new Date()
  rows.forEach(({ value: e }) => counts.set(e.date, 1 + (counts.get(e.date) || 0)))
  return (
    <div className="overview">
      <button
        className="overview-summary"
        aria-expanded={expanded}
        onClick={() => setExpanded(!expanded)}
      >
        <b>{rows.length}</b> {rows.length === 1 ? 'entry' : 'entries'}{' '}
        <Star size={14} className="star" fill="currentColor" />
        <b>{highlights}</b> {highlights === 1 ? 'highlight' : 'highlights'}
        <ChevronDown size={14} className="push" />
      </button>
      {expanded && (
        <div className="heat">
          <span>Last 12 weeks</span>
          <div className="cells">
            {Array.from({ length: 84 }, (_, i) => {
              const d = new Date(today)
              d.setDate(d.getDate() - 83 + i)
              const date = day(d),
                n = counts.get(date) || 0
              return (
                <button
                  key={date}
                  title={displayDate(date) + ' · ' + n + ' entries'}
                  aria-label={date}
                  disabled={!n}
                  className={'n' + Math.min(4, n)}
                  onClick={() => filter(date)}
                />
              )
            })}
          </div>
          <div className="key">
            Less
            <i />
            <i />
            <i />
            <i />
            More
          </div>
        </div>
      )}
    </div>
  )
}
createRoot(document.getElementById('root')!).render(<Root />)
