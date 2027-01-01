import { Pixel } from './Pixel'
import { useEffect, useState } from 'react'
import {
  ArrowLeft,
  ArrowRight,
  BookOpenCheck,
  Check,
  Download,
  Plus,
  Save,
  ShieldCheck,
} from 'lucide-react'
import { api, useJournal } from './api'
import {
  contribution,
  reportEligible,
  personLabel,
  day,
  displayDate,
  editorText,
  heading,
  overlaps,
  projectList,
  rawText,
  toggle,
  type Report,
  type Versioned,
} from './model'
import { EvidenceView } from './entry'
import { Empty, Mark, Modal, useUnsavedChanges } from './ui'

type Draft = { report: Report; revision?: string }
export function Reports({ initialPeer = '' }: { initialPeer?: string }) {
  const { state } = useJournal()
  const [creating, setCreating] = useState(!!initialPeer)
  const [initial, setInitial] = useState(initialPeer)
  const [draft, setDraft] = useState<Draft>()
  if (draft) return <Compose draft={draft} close={() => setDraft(undefined)} />
  if (creating)
    return (
      <Picker
        initialPeer={initial}
        close={() => setCreating(false)}
        start={(report) => {
          setDraft({ report })
          setCreating(false)
        }}
      />
    )
  const create = (
    <button
      className="primary"
      onClick={() => {
        setInitial('')
        setCreating(true)
      }}
    >
      <Plus />
      New report
    </button>
  )
  return (
    <div className="canvas">
      <div className="actions section-heading">
        <h1>
          <Pixel name="report" size={32} />
          Reports
        </h1>
        {state.reports.length > 0 && <div className="push">{create}</div>}
      </div>
      {state.reports.length === 0 ? (
        <Empty title="Turn your entries into a review">
          <p>Choose a date range, check your sources and export a Markdown draft.</p>
          {create}
        </Empty>
      ) : (
        state.reports.map(({ value: r, revision }: Versioned<Report>) => (
          <button
            className="report-row"
            key={r.id}
            onClick={() => setDraft({ report: r, revision })}
          >
            <Pixel name="report" />
            <span>
              <strong>{r.title}</strong>
              <small>
                {displayDate(r.from)} – {displayDate(r.to)} · {r.citations.length} citations · v
                {r.version}
              </small>
            </span>
            <ArrowRight className="push" />
          </button>
        ))
      )}
    </div>
  )
}

function Picker({
  close,
  start,
  initialPeer,
}: {
  initialPeer: string
  close: () => void
  start: (r: Report) => void
}) {
  const { state, busy, run, update, open } = useJournal()
  const [from, setFrom] = useState(new Date().getFullYear() + '-01-01')
  const [to, setTo] = useState(day())
  const [project, setProject] = useState('')
  const [purpose, setPurpose] = useState(initialPeer ? 'peer_review' : 'self_review')
  const [person, setPerson] = useState(initialPeer)
  const peer = purpose === 'peer_review'
  const [title, setTitle] = useState('')
  const [ids, setIds] = useState<string[] | null>(initialPeer ? null : [])
  const rows = state.entries.filter(
    ({ value: e }) =>
      e.status !== 'dismissed' &&
      (!peer || e.collaborators?.some((c) => c.person === person)) &&
      (!project || e.projects.includes(project)) &&
      overlaps(e, from, to),
  )
  const available = rows
    .filter((r) => reportEligible(r.value, peer ? person : undefined))
    .map((r) => r.value.id)
  const entry_ids = ids === null ? available : available.filter((id) => ids.includes(id))
  function generate() {
    void run(async () =>
      start(
        await api<Report>(state.workspace, 'reports/generate', {
          from,
          to,
          purpose,
          peer_id: peer ? person : undefined,
          entry_ids,
          title: title.trim() || null,
        }),
      ),
    )
  }
  return (
    <div className="canvas">
      <button className="subtle" onClick={close}>
        <ArrowLeft />
        Reports
      </button>
      <h1>
        <Pixel name="report" size={32} />
        Prepare a report
      </h1>
      <div className="fields panel">
        <div className="pair">
          <label>
            Report type
            <select
              value={purpose}
              onChange={(e) => {
                setPurpose(e.target.value)
                setIds([])
                setTitle('')
              }}
            >
              <option value="self_review">Self review</option>
              <option value="peer_review">Peer review</option>
              <option value="promotion_packet">Promotion packet</option>
            </select>
          </label>
          <label>
            Project
            <select value={project} onChange={(e) => setProject(e.target.value)}>
              <option value="">All projects</option>
              {projectList(state).map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name || p.id}
                </option>
              ))}
            </select>
          </label>
        </div>
        {peer && (
          <label>
            Teammate
            <select
              value={person}
              onChange={(e) => {
                setPerson(e.target.value)
                setIds(null)
                setTitle('')
              }}
            >
              <option value="">Choose a person…</option>
              {state.people.map(({ value: p }) => (
                <option key={p.id} value={p.id}>
                  {personLabel(p)}
                </option>
              ))}
            </select>
          </label>
        )}
        <div className="pair">
          <label>
            From
            <input type="date" value={from} onChange={(e) => setFrom(e.target.value)} />
          </label>
          <label>
            Through
            <input type="date" value={to} onChange={(e) => setTo(e.target.value)} />
          </label>
        </div>
        <input
          aria-label="Report title"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          placeholder="Custom title (optional)"
        />
      </div>
      <div className="actions picks">
        <h2>
          {entry_ids.length} selected · {available.length} eligible
        </h2>
        <button disabled={available.length === entry_ids.length} onClick={() => setIds(available)}>
          Select all eligible
        </button>
        <button disabled={!entry_ids.length} onClick={() => setIds([])}>
          Clear
        </button>
        <button
          disabled={busy || !entry_ids.length || !from || !to || from > to}
          className="primary push"
          onClick={generate}
        >
          Create draft
          <ArrowRight />
        </button>
      </div>
      <p className="muted">
        {!from || !to || from > to
          ? 'Choose a valid date range to create a draft.'
          : peer
            ? 'Only contribution notes from confirmed entries go into this review. Open an entry to add a note.'
            : 'Only confirmed entries can be selected. Pending evidence stays out of the draft.'}
      </p>
      {!rows.length && (
        <Empty title={peer && !person ? 'Choose a teammate' : 'No entries for this period'}>
          <p>
            {peer
              ? !state.people.length
                ? 'Add a person in People, then link them under Collaborators in an entry.'
                : !person
                  ? 'Choose a teammate above to see shared activities.'
                  : 'Try a different date range or project, or link this teammate under Collaborators in an entry.'
              : 'Try another date range or project.'}
          </p>
        </Empty>
      )}
      {rows.map((row) => {
        const e = row.value
        return (
          <div className="pick" key={e.id}>
            <input
              type="checkbox"
              disabled={!available.includes(e.id)}
              checked={entry_ids.includes(e.id)}
              aria-label={heading(e)}
              onChange={() => setIds(toggle(ids ?? available, e.id))}
            />
            <button className="grow" onClick={() => open(e.id)}>
              <Mark e={e} />
              <span>
                {heading(e)}
                <small>
                  {displayDate(e.date)} ·{' '}
                  {peer
                    ? contribution(e, person) || 'Open entry → Edit to add a contribution note'
                    : e.evidence.length + ' sources'}
                </small>
              </span>
            </button>
            {e.status === 'unreviewed' && (
              <button
                disabled={busy}
                onClick={() => run(() => update(row, 'confirm'), 'Entry confirmed')}
              >
                <Check />
                Confirm
              </button>
            )}
          </div>
        )
      })}
    </div>
  )
}

type ReviewCheck = {
  issues: { citation_id: string; reason: string }[]
  entry_revisions: Record<string, string>
  attachment_digests: Record<string, string>
  review_token: string | null
}

function Compose({ draft, close }: { draft: Draft; close: () => void }) {
  const { state, busy, run, open } = useJournal()
  const [report, setReport] = useState(draft.report)
  const [preview, setPreview] = useState<string>()
  const [include, setInclude] = useState(false)
  const [check, setCheck] = useState<ReviewCheck>()
  const [retry, setRetry] = useState(0)
  const [seen, setSeen] = useState<string[]>([])
  const [imageError, setImageError] = useState(false)
  const issues = check?.issues ?? []
  const [invalid, setInvalid] = useState('')
  const [saved, setSaved] = useState(draft)
  const dirty = !saved.revision || JSON.stringify(report) !== JSON.stringify(saved.report)
  useUnsavedChanges(dirty)
  const [selected, setSelected] = useState(0)
  const entries = new Map(state.entries.map((r) => [r.value.id, r]))
  // The source panel comes from /state, which can lag behind /reports/check.
  const revisions = report.citations.map((c) => entries.get(c.entry_id)?.revision).join(',')
  const stale =
    check &&
    Object.entries(check.entry_revisions).some(
      ([id, revision]) => entries.get(id)?.revision !== revision,
    )
  useEffect(() => {
    let live = true
    setCheck(undefined)
    setSeen([])
    setImageError(false)
    const timer = setTimeout(() => {
      api<ReviewCheck>(state.workspace, 'reports/check', { report })
        .then((result) => {
          if (live) {
            setCheck(result)
            setInvalid('')
          }
        })
        .catch(() => {
          if (live) setInvalid('Keep each [^number] citation once, directly after its statement.')
        })
    }, 350)
    return () => {
      live = false
      clearTimeout(timer)
    }
  }, [state.workspace, report, revisions, retry])
  const citation = report.citations[selected]
  const source = entries.get(citation?.entry_id)
  const evidence = source?.value.evidence.find((v) => v.id === citation.evidence_id)
  const issue = issues.find((i) => i.citation_id === citation?.id)
  const token = !stale && check?.review_token
  const attachment = check?.attachment_digests[citation?.id]
  const image = evidence?.kind === 'image'
  function markSeen(id: string) {
    setSeen((prev) => (prev.includes(id) ? prev : [...prev, id]))
  }
  useEffect(() => {
    if (token && issue && !image) markSeen(issue.citation_id)
  }, [token, issue, image])
  const pending = issues.filter((i) => !seen.includes(i.citation_id))
  async function approve() {
    if (!token || pending.length) return
    try {
      change(await api<Report>(state.workspace, 'reports/review', { report, review_token: token }))
    } catch {
      setRetry((n) => n + 1)
      throw new Error(
        'Could not confirm the checked versions. Review the latest sources and try again.',
      )
    }
  }
  async function render() {
    try {
      return (
        await api<{ markdown: string }>(state.workspace, 'reports/preview', {
          report,
          include_evidence: include,
        })
      ).markdown
    } catch (error) {
      // Replacing a file in place does not change the entry revision.
      setPreview(undefined)
      setRetry((n) => n + 1)
      throw error
    }
  }
  function download() {
    void run(async () => {
      const markdown = await render()
      if (preview !== markdown) {
        setPreview(markdown)
        throw new Error('The export changed. Please review the new preview.')
      }
      const url = URL.createObjectURL(new Blob([markdown], { type: 'text/markdown;charset=utf-8' }))
      const link = document.createElement('a')
      link.href = url
      link.download = report.title.replace(/[^\p{L}\p{N}_-]+/gu, '-') + '.md'
      link.click()
      setTimeout(() => URL.revokeObjectURL(url), 30000)
    })
  }
  function change(next: Report) {
    setReport(next)
    setCheck(undefined)
  }
  return (
    <div className="canvas">
      <button
        className="subtle"
        onClick={() => {
          if (!dirty || confirm('Discard unsaved report changes?')) close()
        }}
      >
        <ArrowLeft />
        Reports
      </button>
      <div className="actions section-heading">
        <h1>
          <Pixel name="report" size={32} />
          {report.title}
        </h1>
        <button
          className="outline push"
          disabled={busy || !check || !dirty}
          onClick={() =>
            run(async () => {
              const result = await api<Versioned<Report>>(state.workspace, 'reports/save', {
                report,
                revision: saved.revision,
              })
              setSaved({ report, revision: result.revision })
            }, 'Draft saved')
          }
        >
          <Save />
          {dirty ? 'Save draft' : 'Saved'}
        </button>
        <button
          className="primary"
          disabled={busy || !check || stale || imageError || !!issues.length}
          onClick={() => run(async () => setPreview(await render()))}
        >
          <Download />
          Preview export
        </button>
      </div>
      <div className="compose" data-dirty={dirty}>
        <div className="fields">
          <label>
            Markdown draft
            <textarea
              disabled={busy}
              rows={17}
              value={editorText(report)}
              onChange={(e) => change({ ...report, content: rawText(report, e.target.value) })}
            />
          </label>
          {invalid ? (
            <p className="warn">{invalid}</p>
          ) : (
            <p className="muted">
              Keep each [^number] next to its statement. Select a number in Sources to check the
              original material.
            </p>
          )}
          {check && (stale || imageError || !token) ? (
            <div className="panel">
              <p>
                {!check.review_token
                  ? 'Restore or confirm the missing sources before reviewing.'
                  : 'A source changed or could not be displayed. Reload the sources to check them again.'}
              </p>
              <button
                className="outline"
                disabled={busy}
                onClick={() => run(async () => setRetry((n) => n + 1))}
              >
                Reload sources
              </button>
            </div>
          ) : (
            check &&
            issues.length > 0 && (
              <div className="panel">
                <p>
                  {pending.length
                    ? 'Open each changed source to verify the draft. Remaining: ' +
                      pending
                        .map((i) => report.citations.findIndex((c) => c.id === i.citation_id) + 1)
                        .join(', ')
                    : 'Confirm that the current sources support the edited statements.'}
                </p>
                <button
                  disabled={busy || pending.length > 0}
                  className="outline"
                  onClick={() => run(approve, 'Reviewed current sources')}
                >
                  <BookOpenCheck />I checked all sources
                </button>
              </div>
            )
          )}
          {!report.peer_id && (
            <label className="check">
              <input
                type="checkbox"
                checked={include}
                onChange={(e) => setInclude(e.target.checked)}
              />
              Include evidence explicitly allowed for export
            </label>
          )}
        </div>
        <div className="panel citations">
          <h3>
            <Pixel name="bookmark" size={18} />
            Sources · {report.citations.length}
          </h3>
          <div className="actions">
            {report.citations.map((c, i) => (
              <button
                className={i === selected ? 'selected' : 'outline'}
                key={c.id}
                onClick={() => setSelected(i)}
              >
                {i + 1}
                {issues.some((v) => v.citation_id === c.id) && ' !'}
              </button>
            ))}
          </div>
          {issue && <p className="warn">{issue.reason}</p>}
          {source ? (
            <>
              <button className="source" onClick={() => open(source.value.id)}>
                {heading(source.value)} <ArrowRight />
              </button>
              <p className="prose">
                {report.peer_id ? contribution(source.value, report.peer_id) : source.value.content}
              </p>
              {evidence ? (
                <div
                  key={citation.id + attachment}
                  onLoadCapture={() => {
                    if (image && attachment) markSeen(citation.id)
                  }}
                  onErrorCapture={() => {
                    if (image && attachment) setImageError(true)
                  }}
                >
                  {(!evidence.path || attachment) && (
                    <EvidenceView readonly ev={evidence} row={source} digest={attachment} />
                  )}
                </div>
              ) : (
                <p className="muted">
                  {citation.evidence_id
                    ? 'Missing evidence'
                    : report.peer_id
                      ? 'Contribution note'
                      : 'Personal statement'}
                </p>
              )}
            </>
          ) : (
            <p className="warn">Source unavailable</p>
          )}
        </div>
      </div>
      {preview !== undefined && (
        <Modal title="Markdown export preview" close={() => setPreview(undefined)} wide>
          <div className="detail">
            <span className="meta">
              <ShieldCheck />
              Check your wording and any included sources before sharing.
            </span>
            <pre className="export">{preview}</pre>
            <button className="primary push" disabled={busy} onClick={download}>
              <Download />
              Download Markdown
            </button>
          </div>
        </Modal>
      )}
    </div>
  )
}
