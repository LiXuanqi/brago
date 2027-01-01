import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, ArrowRight, Copy, Pencil, Undo2, ExternalLink, Plus, Check } from 'lucide-react'
import { api, useJournal } from './api'
import { day, displayDate, heading, safeURL, split, toggle } from './model'
import {
  type Candidate,
  type Session,
  type Scope,
  visibleCandidates,
  canImport,
  extraEvidence,
  label,
  outcome,
} from './backfillModel'
import { IdentityReview, NoteReview } from './BackfillPeople'
import { approvedNotes, approvals } from './backfillModel'
import { Pixel } from './Pixel'
import { Landscape } from './Landscape'
import { Modal } from './ui'
import './backfill.css'

const providerNames = {
  github: 'GitHub',
  slack: 'Slack',
  linear: 'Linear',
  jira: 'Jira',
  documents: 'Documents',
  calendar: 'Calendar',
}
const providers = Object.entries(providerNames)
const statuses = {
  draft: 'Waiting for Codex',
  scanning: 'Scanning',
  paused: 'Paused',
  ready: 'Ready to review',
  importing: 'Importing',
  completed: 'Completed',
  cancelled: 'Cancelled',
}
const actions = ['create', 'enrich', 'review', 'skip'] as const
const months = (s: Session) =>
  [...new Set(s.candidates.map((c) => c.draft.date?.slice(0, 7)).filter(Boolean))].sort()
const period = (s: Session) => displayDate(s.scope.from) + ' – ' + displayDate(s.scope.to)
export type Command = (action: string, args?: object, success?: () => void) => void

export function Backfill({ timeline }: { timeline: () => void }) {
  const {
    state: { workspace },
    run,
    busy,
  } = useJournal()
  const [id, setId] = useState(() => location.pathname.split('/')[2] || '')
  const [creating, setCreating] = useState(false)
  const [sessions, setSessions] = useState<Session[]>()
  const [session, setSession] = useState<Session>()
  const [error, setError] = useState('')
  const [refresh, setRefresh] = useState(0)
  const version = useRef(0)
  function navigate(next: string) {
    ++version.current
    setId(next)
    setCreating(false)
    setError('')
    setSession(undefined)
    setSessions(undefined)
    history.replaceState(
      null,
      '',
      '/backfill' + (next ? '/' + next : '') + '?' + new URLSearchParams({ workspace }),
    )
  }
  useEffect(() => {
    if (busy || creating) return
    let timer = 0
    const request = ++version.current
    async function read() {
      try {
        if (id) {
          const data = await api<Session>(workspace, 'backfill/get_backfill', { id })
          if (request === version.current) setSession(data)
        } else {
          const data = await api<{ sessions: Session[] }>(workspace, 'backfill/list_backfills', {})
          if (request === version.current) setSessions(data.sessions)
        }
        if (request === version.current) setError('')
      } catch (err) {
        if (request === version.current) setError((err as Error).message)
      }
      if (request === version.current) timer = window.setTimeout(read, id ? 2500 : 10000)
    }
    void read()
    return () => {
      ++version.current
      clearTimeout(timer)
    }
  }, [workspace, id, busy, creating, refresh])
  const command: Command = (action, args = {}, success) => {
    if (busy) return
    ++version.current
    void run(async () => {
      const next = await api<Session>(workspace, 'backfill/' + action, {
        ...(id ? { id } : {}),
        ...args,
      })
      if (next.id !== id) navigate(next.id)
      setSession(next)
      success?.()
    })
  }
  return (
    <div className="canvas bf">
      <div className="actions section-heading">
        <h1>
          <Pixel name="hourglass" size={32} />
          Backfill
        </h1>
        {id || creating ? (
          <button disabled={busy} className="outline push" onClick={() => navigate('')}>
            <ArrowLeft />
            All sessions
          </button>
        ) : (
          !!sessions?.length && (
            <button className="primary push" onClick={() => setCreating(true)}>
              <Plus />
              New scan
            </button>
          )
        )}
      </div>
      {error && (
        <div className="warning" role="alert">
          {error} <button onClick={() => setRefresh(refresh + 1)}>Retry</button>
        </div>
      )}
      {session ? (
        <Review key={session.id} session={session} command={command} timeline={timeline} />
      ) : !id && (creating || sessions?.length === 0) ? (
        <Setup create={(scope) => command('create_backfill', scope)} />
      ) : !id && sessions ? (
        <>
          <p className="muted">Resume a scan or revisit an import.</p>
          {sessions.map((s) => (
            <button className="report-row" key={s.id} onClick={() => navigate(s.id)}>
              <Pixel name={s.status === 'completed' ? 'star' : 'hourglass'} size={28} />
              <div>
                <strong>{period(s)}</strong>
                <small>
                  {s.scope.providers.join(' · ')} · {s.id.slice(-6)}
                </small>
              </div>
              <span className="meta push">{statuses[s.status]}</span>
              <ArrowRight />
            </button>
          ))}
        </>
      ) : (
        !error && <p>Opening backfill…</p>
      )}
    </div>
  )
}

function Setup({ create }: { create: (s: Scope) => void }) {
  const { busy } = useJournal()
  const year = new Date().getFullYear() - 1
  const [from, setFrom] = useState(year + '-01-01')
  const [to, setTo] = useState(year + '-12-31')
  const [selected, setSelected] = useState(['github'])
  const [projects, setProjects] = useState('')
  const [context, setContext] = useState('')
  const [timezone, setTimezone] = useState(Intl.DateTimeFormat().resolvedOptions().timeZone)
  return (
    <div className="bf-start">
      <div className="bf-land">
        <div>
          <h2>Rediscover past work</h2>
          <p>
            Set up a search, then run it in Codex with your connected sources. You review the
            results before anything enters your journal.
          </p>
        </div>
        <div>
          <Landscape pending={false} />
        </div>
      </div>
      <form
        className="fields panel"
        onSubmit={(e) => {
          e.preventDefault()
          create({ from, to, timezone, projects: split(projects), providers: selected, context })
        }}
      >
        <div className="actions">
          <h2>When did you do the work?</h2>
          <button
            type="button"
            className="push outline"
            onClick={() => {
              setFrom(year + '-01-01')
              setTo(year + '-12-31')
            }}
          >
            Last year
          </button>
          <button
            type="button"
            className="outline"
            onClick={() => {
              setFrom(year + 1 + '-01-01')
              setTo(day())
            }}
          >
            This year
          </button>
        </div>
        <div className="bf-period">
          <label>
            From
            <input
              type="date"
              required
              max={to}
              value={from}
              onChange={(e) => setFrom(e.target.value)}
            />
          </label>
          <label>
            Through
            <input
              type="date"
              required
              min={from}
              value={to}
              onChange={(e) => setTo(e.target.value)}
            />
          </label>
          <label>
            Time zone
            <input required value={timezone} onChange={(e) => setTimezone(e.target.value)} />
          </label>
        </div>
        <h2>Where should Codex look?</h2>
        <div className="actions">
          {providers.map(([id, name]) => (
            <label key={id} className="check bf-provider">
              <input
                type="checkbox"
                checked={selected.includes(id)}
                onChange={() => setSelected(toggle(selected, id))}
              />
              {name}
            </label>
          ))}
        </div>
        <label>
          Project IDs (optional)
          <input
            value={projects}
            placeholder="payments, platform"
            onChange={(e) => setProjects(e.target.value)}
          />
        </label>
        <label>
          Accounts, repositories, channels & context
          <textarea
            rows={3}
            placeholder="I’m @alex. Search team/payments and #payments only. Focus on mentoring and review work."
            value={context}
            onChange={(e) => setContext(e.target.value)}
          />
        </label>
        <div className="actions">
          <span className="meta">
            Only authorized connectors are used. Private messages are excluded by default.
          </span>
          <button className="primary push" disabled={busy || !selected.length}>
            Create Codex prompt <ArrowRight />
          </button>
        </div>
      </form>
    </div>
  )
}

function Handoff({ s }: { s: Session }) {
  const {
    state: { workspace },
  } = useJournal()
  const text = '$brago backfill session ' + s.id
  const [copy, setCopy] = useState('')
  const alias = /^[\w-]+$/.test(workspace) ? workspace : '<workspace>'
  return (
    <div className="panel bf-handoff">
      <h2>Continue in Codex</h2>
      <p>Enable backfill access for this workspace, then restart Codex.</p>
      <code>brago -w {alias} setup codex --mode backfill</code>
      <p>Paste this prompt in Codex. You can close Brago and return later.</p>
      <div className="actions">
        <code>{text}</code>
        <button
          className="outline"
          onClick={async () => {
            try {
              await navigator.clipboard.writeText(text)
              setCopy('Copied')
            } catch {
              setCopy('Select and copy the prompt above.')
            }
          }}
        >
          <Copy />
          Copy prompt
        </button>
        <span role="status">{copy}</span>
      </div>
      <small>
        After the scan, run setup again with your usual mode (manual, suggest or smart) and restart
        Codex.
      </small>
    </div>
  )
}
function Review({
  session: s,
  command,
  timeline,
}: {
  session: Session
  command: Command
  timeline: () => void
}) {
  const {
    state: { entries },
    busy,
    open,
  } = useJournal()
  const [focus, setFocus] = useState('')
  const [action, setAction] = useState('')
  const [project, setProject] = useState('')
  const [month, setMonth] = useState('')
  const [provider, setProvider] = useState('')
  // Keep the exact viewed version across edits and confirmation, even as polling continues.
  const [editing, setEditing] = useState<{ candidate: Candidate; revision: string }>()
  const [confirming, setConfirming] = useState<{
    keys: string[]
    revision: string
    undo: boolean
  }>()
  const visible = visibleCandidates(s, action, month, project, provider)
  const current = visible.find((c) => c.key === focus) || visible[0]
  const target = entries.find((r) => r.value.id === current?.target_entry)?.value
  const active = ['draft', 'scanning', 'paused'].includes(s.status)
  const writable = !busy && (active || s.status === 'ready')
  const selected = s.candidates.filter((c) => c.selected && canImport(s, c))
  const approvedCount = selected.reduce((n, c) => n + approvedNotes(s, c).length, 0)
  const proposedCount = selected.reduce((n, c) => n + (c.participants?.length || 0), 0)
  const staleNotes = selected.some((c) => approvedNotes(s, c).length !== approvals(s, c).length)
  const newCount = selected.filter((c) => c.action === 'create').length
  const evidenceCount = selected.reduce((n, c) => n + extraEvidence(c, entries).length, 0)
  const undo = s.results.filter((r) => ['created', 'enriched'].includes(r.status)).map((r) => r.key)
  const filtered = visible.filter((c) => canImport(s, c))
  const failed = s.results.filter((r) => ['conflict', 'failed', 'protected'].includes(r.status))
  const save = (candidates: Candidate[], revision = s.revision) =>
    command('upsert_candidates', { revision, candidates })
  const ready = s.status === 'ready' || s.status === 'importing'
  const preview = (revert: boolean) =>
    setConfirming({
      keys: revert ? undo : selected.map((c) => c.key),
      revision: s.revision,
      undo: revert,
    })
  return (
    <div className="fields">
      <div className="actions">
        <h2>{period(s)}</h2>
        <span className="bf-status">{statuses[s.status]}</span>
        {active && (
          <button
            disabled={busy}
            className="outline push"
            onClick={() => command(s.status === 'paused' ? 'resume_backfill' : 'pause_backfill')}
          >
            {s.status === 'paused' ? 'Resume' : 'Pause'}
          </button>
        )}
        {active && (
          <button
            disabled={busy}
            onClick={() =>
              confirm('Cancel this scan? You cannot resume it afterward.') &&
              command('cancel_backfill')
            }
          >
            Cancel
          </button>
        )}
      </div>
      <details className="bf-scope">
        <summary>
          {s.scope.providers.join(' · ')} · {s.scope.timezone} · Scope & coverage
        </summary>
        <p>
          {s.scope.projects.join(', ')} {s.scope.context}
        </p>
        {s.scope.providers.map((p) => (
          <div key={p}>
            <strong>{p}</strong>
            {!s.progress.some((x) => x.provider === p) && <small>No coverage reported</small>}
            {s.progress
              .filter((x) => x.provider === p)
              .map((r) => (
                <small key={r.month}>
                  {r.month} · {r.status} {r.detail}
                </small>
              ))}
          </div>
        ))}
      </details>
      {s.progress.some((p) =>
        /partial|unavailable|failed|denied|limit|error|gap/i.test(p.status),
      ) && <p className="warn">Some history is missing. Check scope & coverage for gaps.</p>}
      {active && (
        <div className="actions">
          {s.scope.providers.map((p) => (
            <span className="bf-provider" key={p}>
              {p} ·{' '}
              {
                s.progress.filter(
                  (r) => r.provider === p && /^(complete|completed|done)$/i.test(r.status),
                ).length
              }{' '}
              months complete
            </span>
          ))}
        </div>
      )}
      {active &&
        (s.status === 'draft' || !s.candidates.length ? (
          <Handoff s={s} />
        ) : (
          <details>
            <summary>Continue in Codex</summary>
            <Handoff s={s} />
          </details>
        ))}
      {active && s.candidates.length > 0 && (
        <div className="actions">
          <p className="meta">Review while Codex scans. Import after it finishes.</p>
          {s.status === 'scanning' && (
            <button
              disabled={busy}
              className="outline push"
              onClick={() =>
                confirm('Stop accepting results and review only the work collected so far?') &&
                command('finish_backfill')
              }
            >
              Finish scan now
            </button>
          )}
        </div>
      )}
      {s.results.length > 0 && (
        <div className="panel fields">
          <div className="actions">
            <Pixel name="star" />
            <h2>{undo.length} imported</h2>
            <button
              className="outline"
              disabled={!undo.length || busy}
              onClick={() => preview(true)}
            >
              <Undo2 />
              Undo import
            </button>
            <button className="primary push" onClick={timeline}>
              Open timeline <ArrowRight />
            </button>
          </div>
          {failed.length > 0 && (
            <p className="warn">
              Check {failed.length} {failed.length === 1 ? 'item' : 'items'} below. Changed entries
              are protected. Review conflicts before retrying.
            </p>
          )}
          <details>
            <summary>Import log</summary>
            {s.results.map((r) => (
              <div key={r.key} className="actions">
                <strong>{r.status}</strong>
                <span>{r.key}</span>
                {r.entry_id && entries.some((e) => e.value.id === r.entry_id) && (
                  <button onClick={() => open(r.entry_id!)}>
                    Open entry <ArrowRight />
                  </button>
                )}
              </div>
            ))}
          </details>
        </div>
      )}
      {s.accounts && Object.keys(s.accounts).length > 0 && (
        <IdentityReview
          s={s}
          command={command}
          inspect={(key) => {
            setAction('')
            setMonth('')
            setProvider('')
            setProject('')
            setFocus(key)
            requestAnimationFrame(() =>
              document.getElementById('bf-notes')?.scrollIntoView({ block: 'center' }),
            )
          }}
        />
      )}
      {staleNotes && (
        <p className="warn">
          A previously approved identity changed. Recheck its contribution before importing.
        </p>
      )}
      {!s.candidates.length && !active && <p>No contributions to review.</p>}
      {!!s.candidates.length && (
        <>
          <div className="actions">
            <button className={!action ? 'selected' : ''} onClick={() => setAction('')}>
              All {s.candidates.length}
            </button>
            {actions.map((a) => (
              <button
                key={a}
                className={'bf-name ' + (a === action ? 'selected' : '')}
                onClick={() => setAction(a)}
              >
                {a} {s.candidates.filter((c) => c.action === a).length}
              </button>
            ))}
            {ready && (
              <button
                className="primary push"
                disabled={!selected.length || busy || staleNotes}
                onClick={() => preview(false)}
              >
                {s.status === 'importing' ? 'Resume import' : 'Review import'} ({selected.length})
              </button>
            )}
          </div>
          <div className="bf-period">
            <select aria-label="Month" value={month} onChange={(e) => setMonth(e.target.value)}>
              <option value="">Every month</option>
              {months(s).map((m) => (
                <option key={m}>{m}</option>
              ))}
            </select>
            <select
              aria-label="Project"
              value={project}
              onChange={(e) => setProject(e.target.value)}
            >
              <option value="">All projects</option>
              {[...new Set(s.candidates.flatMap((c) => c.draft.projects))].map((p) => (
                <option key={p}>{p}</option>
              ))}
            </select>
            <select
              aria-label="Source"
              value={provider}
              onChange={(e) => setProvider(e.target.value)}
            >
              <option value="">All sources</option>
              {s.scope.providers.map((p) => (
                <option key={p}>{p}</option>
              ))}
            </select>
          </div>
          {!current ? (
            <p>No matches. Change a filter to see other discoveries.</p>
          ) : (
            <div className="bf-review">
              <div className="bf-choices">
                {writable && filtered.length > 0 && (
                  <label className="check bf-pick">
                    <input
                      type="checkbox"
                      checked={filtered.every((c) => c.selected)}
                      onChange={(e) =>
                        save(filtered.map((c) => ({ ...c, selected: e.target.checked })))
                      }
                    />
                    Select eligible matches ({filtered.length})
                  </label>
                )}
                {visible.map((c) => (
                  <div className={'bf-row ' + (c === current ? 'chosen' : '')} key={c.key}>
                    <input
                      aria-label={'Select ' + label(c)}
                      type="checkbox"
                      checked={c.selected && canImport(s, c)}
                      disabled={!writable || !canImport(s, c)}
                      onChange={(e) => save([{ ...c, selected: e.target.checked }])}
                    />
                    <button aria-pressed={c === current} onClick={() => setFocus(c.key)}>
                      <strong>{label(c)}</strong>
                      <span className="meta">
                        {c.draft.date} · {outcome(s, c.key)?.status || c.action}
                        {!!c.participants?.length &&
                          ` · ${approvedNotes(s, c).length}/${c.participants.length} notes`}
                      </span>
                    </button>
                  </div>
                ))}
              </div>
              <div className="bf-detail fields" key={current.key}>
                <div className="actions">
                  <span className="bf-status">{current.action}</span>
                  {writable &&
                    (!outcome(s, current.key) ||
                      ['conflict', 'failed'].includes(outcome(s, current.key)!.status)) && (
                      <>
                        <button
                          className="outline push"
                          onClick={() => setEditing({ candidate: current, revision: s.revision })}
                        >
                          <Pencil />
                          Edit & resolve
                        </button>
                        {current.action !== 'skip' && (
                          <button
                            onClick={() => save([{ ...current, action: 'skip', selected: false }])}
                          >
                            Skip
                          </button>
                        )}
                      </>
                    )}
                </div>
                <h2>{label(current)}</h2>
                <div className="meta">
                  {current.draft.date}
                  {current.draft.end_date && ' – ' + current.draft.end_date} ·{' '}
                  {current.draft.projects.join(', ') || 'No project'}
                </div>
                <p className="bf-copy">{current.draft.content}</p>
                {!!current.participants?.length && (
                  <NoteReview s={s} c={current} command={command} />
                )}
                {target && (
                  <div className="bf-target">
                    <span className="meta">Existing entry · {target.status}</span>
                    <h3>{heading(target)}</h3>
                    <p>{target.content}</p>
                    <button className="outline" onClick={() => open(target.id)}>
                      View {target.evidence.length} existing evidence <ArrowRight />
                    </button>
                  </div>
                )}
                {!!current.match_reasons?.length && (
                  <p className="meta">{current.match_reasons.join(' · ')}</p>
                )}
                {current.action === 'enrich' && (
                  <p className="meta">
                    Only new sources, evidence and approved contributions will be added. The
                    existing entry text and status stay unchanged.
                  </p>
                )}
                <h3>Proposed evidence · {extraEvidence(current, entries).length} new</h3>
                {current.draft.evidence.map((ev, i) => (
                  <div key={i}>
                    <strong>{ev.title || ev.provider || ev.kind}</strong> {ev.supports?.join(', ')}
                    {safeURL(ev.url) && (
                      <p>
                        <a href={ev.url} target="_blank" rel="noreferrer">
                          {ev.url} <ExternalLink size={12} />
                        </a>
                      </p>
                    )}
                    <p>{ev.excerpt}</p>
                    <p className="muted">{ev.note}</p>
                  </div>
                ))}
                {!!current.draft.source_refs?.length && <Sources c={current} s={s} />}
              </div>
            </div>
          )}
        </>
      )}
      {editing && (
        <Editor
          candidate={editing.candidate}
          close={() => setEditing(undefined)}
          submit={(c) => {
            // Only rebase if polling changed other rows or scan progress.
            const same =
              JSON.stringify(s.candidates.find((r) => r.key === c.key)) ===
              JSON.stringify(editing.candidate)
            command(
              'upsert_candidates',
              { revision: same ? s.revision : editing.revision, candidates: [c] },
              () => setEditing(undefined),
            )
          }}
        />
      )}
      {confirming && (
        <Modal
          title={confirming.undo ? 'Undo import?' : 'Review import'}
          close={() => setConfirming(undefined)}
        >
          <div className="fields">
            {confirming.undo ? (
              <p>
                Undo {confirming.keys.length} imported changes. Shared sources and entries edited
                since import are protected. Imported collaborator changes will be reversed. Saved
                People profiles remain.
              </p>
            ) : (
              <>
                <h2>
                  {newCount} new entries · {selected.length - newCount} enriched
                </h2>
                <p>
                  Up to {evidenceCount} new evidence items. New entries and evidence remain
                  unreviewed. Existing text stays unchanged.
                </p>
                {!!proposedCount && (
                  <p className="warn">
                    {approvedCount} of {proposedCount} contribution notes approved. Unapproved notes
                    and unresolved accounts will be left out.
                  </p>
                )}
                <details>
                  <summary>All {selected.length} selected, including hidden rows</summary>
                  {selected.map((c) => (
                    <p key={c.key}>
                      {c.action} · {label(c)}
                    </p>
                  ))}
                </details>
              </>
            )}
            {confirming.revision !== s.revision && (
              <p className="warn">The scan changed. Close this preview and review again.</p>
            )}
            <button
              disabled={busy || confirming.revision !== s.revision}
              className="primary"
              onClick={() => {
                command(confirming.undo ? 'undo_backfill' : 'import_backfill', {
                  revision: confirming.revision,
                  keys: confirming.keys,
                })
                setConfirming(undefined)
              }}
            >
              <Check />
              {confirming.undo ? 'Undo changes' : 'Import selected'}
            </button>
          </div>
        </Modal>
      )}
    </div>
  )
}
function Sources({ c, s }: { c: Candidate; s: Session }) {
  const {
    state: { workspace, entries },
    busy,
    run,
  } = useJournal()
  const existing = entries.find((r) => r.value.id === c.target_entry)?.value.source_refs
  return (
    <details className="bf-sources">
      <summary>{c.draft.source_refs?.length} linked sources</summary>
      <small>
        Ignore hides a source from future recommendations. To exclude this proposal, choose Skip.
      </small>
      {c.draft.source_refs?.map((id) => {
        const row = s.sources?.find((r) => r.id === id)
        if (!row) return <p key={id}>Source unavailable · {id.slice(-6)}</p>
        const ignored = row.preference === 'ignored'
        return (
          <div className="actions" key={id}>
            <span>
              {existing?.includes(id) ? 'Existing' : 'New'} · {row.provider}
            </span>
            {safeURL(row.url) ? (
              <a href={row.url} target="_blank" rel="noreferrer">
                {row.title || row.url}
              </a>
            ) : (
              row.title
            )}
            <button
              disabled={busy}
              className="outline push"
              onClick={() =>
                run(
                  async () => {
                    await api(workspace, 'backfill/set_source_preference', {
                      id,
                      preference: ignored ? 'default' : 'ignored',
                    })
                  },
                  ignored ? 'Source restored' : 'Ignored for future scans',
                )
              }
            >
              {ignored ? 'Restore' : 'Ignore'}
            </button>
          </div>
        )
      })}
    </details>
  )
}

function Editor({
  candidate: c,
  submit,
  close,
}: {
  candidate: Candidate
  submit: (c: Candidate) => void
  close: () => void
}) {
  const {
    state: { entries },
    busy,
  } = useJournal()
  const [action, setAction] = useState(c.action)
  const [target, setTarget] = useState(c.target_entry || '')
  const [evidence, setEvidence] = useState(c.draft.evidence)
  const [options] = useState(() => entries.filter((r) => r.value.status !== 'dismissed'))
  const row = options.find((r) => r.value.id === target)
  const enrich = action === 'enrich'
  return (
    <Modal title="Edit proposal" close={close} wide>
      <form
        className="fields"
        onSubmit={(e) => {
          e.preventDefault()
          const data = new FormData(e.currentTarget)
          const field = (name: string) => String(data.get(name) || '').trim()
          submit({
            ...c,
            action,
            target_entry: enrich ? row?.value.id : undefined,
            target_revision: enrich ? row?.revision : undefined,
            selected: enrich || action === 'create',
            draft: {
              ...c.draft,
              content: field('content'),
              title: field('title') || undefined,
              date: field('date'),
              end_date: field('end') || undefined,
              tags: split(field('tags')),
              projects: split(field('projects')),
              evidence,
            },
          })
        }}
      >
        <label>
          Import as
          <select value={action} onChange={(e) => setAction(e.target.value as Candidate['action'])}>
            <option value="create">New contribution</option>
            <option value="enrich">Add to an existing entry</option>
            <option value="review">Review later</option>
            <option value="skip">Skip</option>
          </select>
        </label>
        {enrich && (
          <>
            <label>
              Existing entry
              <select required value={target} onChange={(e) => setTarget(e.target.value)}>
                <option value="">Choose an entry</option>
                {options.map((r) => (
                  <option key={r.value.id} value={r.value.id}>
                    {r.value.date} · {heading(r.value)}
                  </option>
                ))}
              </select>
            </label>
            {row && (
              <div className="bf-target">
                <p>{row.value.content}</p>
                <small>Only sources, evidence and approved contributions will be added.</small>
              </div>
            )}
          </>
        )}
        <label>
          Proposal title
          <input name="title" defaultValue={c.draft.title || ''} />
        </label>
        <label>
          Contribution
          <textarea name="content" required rows={4} defaultValue={c.draft.content} />
        </label>
        <div className="pair">
          <label>
            From
            <input type="date" name="date" required defaultValue={c.draft.date} />
          </label>
          <label>
            Through
            <input type="date" name="end" defaultValue={c.draft.end_date || ''} />
          </label>
          <label>
            Projects
            <input name="projects" defaultValue={c.draft.projects.join(', ')} />
          </label>
          <label>
            Tags
            <input name="tags" defaultValue={c.draft.tags.join(', ')} />
          </label>
        </div>
        {!!c.draft.evidence.length && (
          <div>
            <h3>Include as evidence</h3>
            <small>Unchecked items stay linked as sources.</small>
            {c.draft.evidence.map((ev, i) => (
              <label key={i} className="check bf-pick">
                <input
                  type="checkbox"
                  checked={evidence.includes(ev)}
                  onChange={(e) =>
                    setEvidence(
                      e.target.checked ? [...evidence, ev] : evidence.filter((v) => v !== ev),
                    )
                  }
                />
                {ev.title || ev.url || ev.excerpt}
              </label>
            ))}
          </div>
        )}
        <button className="primary" disabled={busy || (enrich && !row)}>
          Save proposal
        </button>
      </form>
    </Modal>
  )
}
