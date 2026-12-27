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
import { Empty, Mark, Modal } from './ui'

type Draft = { report: Report; revision?: string }
export function Reports() {
  const { state } = useJournal()
  const [creating, setCreating] = useState(false)
  const [draft, setDraft] = useState<Draft>()
  if (draft) return <Compose draft={draft} close={() => setDraft(undefined)} />
  if (creating)
    return (
      <Picker
        close={() => setCreating(false)}
        start={(report) => {
          setDraft({ report })
          setCreating(false)
        }}
      />
    )
  const create = (
    <button className="primary" onClick={() => setCreating(true)}>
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

function Picker({ close, start }: { close: () => void; start: (r: Report) => void }) {
  const { state, busy, run, update, open } = useJournal()
  const [from, setFrom] = useState(new Date().getFullYear() + '-01-01')
  const [to, setTo] = useState(day())
  const [project, setProject] = useState('')
  const [purpose, setPurpose] = useState('self_review')
  const [title, setTitle] = useState('')
  const [ids, setIds] = useState<string[]>([])
  const rows = state.entries.filter(
    ({ value: e }) =>
      e.status !== 'dismissed' &&
      (!project || e.projects.includes(project)) &&
      overlaps(e, from, to),
  )
  const available = rows.filter((r) => r.value.status === 'confirmed').map((r) => r.value.id)
  const entry_ids = available.filter((id) => ids.includes(id))
  function generate() {
    void run(async () =>
      start(
        await api<Report>(state.workspace, 'reports/generate', {
          from,
          to,
          purpose,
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
            <select value={purpose} onChange={(e) => setPurpose(e.target.value)}>
              <option value="self_review">Self review</option>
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
        <h2>{entry_ids.length} selected</h2>
        <button onClick={() => setIds(available)}>Select confirmed</button>
        <button onClick={() => setIds([])}>Clear</button>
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
        Only confirmed entries can be selected. Pending evidence stays out of the draft.
      </p>
      {!rows.length && (
        <Empty title="No entries for this period">
          <p>Try another date range or project.</p>
        </Empty>
      )}
      {rows.map((row) => {
        const e = row.value
        return (
          <div className="pick" key={e.id}>
            <input
              type="checkbox"
              disabled={e.status !== 'confirmed'}
              checked={entry_ids.includes(e.id)}
              aria-label={heading(e)}
              onChange={() => setIds(toggle(ids, e.id))}
            />
            <button className="grow" onClick={() => open(e.id)}>
              <Mark e={e} />
              <span>
                {heading(e)}
                <small>
                  {displayDate(e.date)} · {e.evidence.length} sources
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

function Compose({ draft, close }: { draft: Draft; close: () => void }) {
  const { state, busy, run, open } = useJournal()
  const [report, setReport] = useState(draft.report)
  const [preview, setPreview] = useState<string>()
  const [include, setInclude] = useState(false)
  const [issues, setIssues] = useState<{ citation_id: string; reason: string }[]>([])
  const [invalid, setInvalid] = useState('')
  const [dirty, setDirty] = useState(!draft.revision)
  const [checks, setChecks] = useState(false)
  const [selected, setSelected] = useState(0)
  const revisions = state.entries.map((r) => r.revision).join(',')
  useEffect(() => {
    let live = true
    setChecks(false)
    const timer = setTimeout(() => {
      api<{ issues: typeof issues }>(state.workspace, 'reports/check', { report })
        .then((result) => {
          if (live) {
            setIssues(result.issues)
            setInvalid('')
            setChecks(true)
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
  }, [state.workspace, report, revisions])
  const citation = report.citations[selected]
  const source = state.entries.find((r) => r.value.id === citation?.entry_id)
  const evidence = source?.value.evidence.find((v) => v.id === citation.evidence_id)
  const issue = issues.find((i) => i.citation_id === citation?.id)
  async function render() {
    return (
      await api<{ markdown: string }>(state.workspace, 'reports/preview', {
        report,
        include_evidence: include,
      })
    ).markdown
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
    setDirty(true)
    setChecks(false)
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
          disabled={busy || !checks}
          onClick={() =>
            run(async () => {
              await api(state.workspace, 'reports/save', { report, revision: draft.revision })
              close()
            }, 'Draft saved')
          }
        >
          <Save />
          Save draft
        </button>
        <button
          className="primary"
          disabled={busy || !checks || !!issues.length}
          onClick={() => run(async () => setPreview(await render()))}
        >
          <Download />
          Preview export
        </button>
      </div>
      <div className="compose">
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
          {checks && issues.length > 0 && (
            <div className="panel">
              <p>
                {issues.length} citations need review. Verify each statement before accepting all
                current sources.
              </p>
              <button
                disabled={busy}
                className="outline"
                onClick={() =>
                  run(
                    async () =>
                      change(await api<Report>(state.workspace, 'reports/review', { report })),
                    'Reviewed current sources',
                  )
                }
              >
                <BookOpenCheck />I checked all sources
              </button>
            </div>
          )}
          <label className="check">
            <input
              type="checkbox"
              checked={include}
              onChange={(e) => setInclude(e.target.checked)}
            />
            Include evidence explicitly allowed for export
          </label>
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
              <p className="prose">{source.value.content}</p>
              {evidence ? (
                <EvidenceView readonly ev={evidence} row={source} />
              ) : (
                <p className="muted">
                  {citation.evidence_id ? 'Missing evidence' : 'Personal statement'}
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
