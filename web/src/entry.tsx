import { useState, type FormEvent } from 'react'
import {
  Check,
  Star,
  Plus,
  FileText,
  Edit3,
  Paperclip,
  ArrowUpRight,
  Link2,
  ExternalLink,
  MessageCircle,
  Lock,
  Image,
  X,
  ChevronRight,
} from 'lucide-react'
import { useJournal, api, endpoint } from './api'
import {
  heading,
  displayDate,
  day,
  split,
  safeURL,
  exportPolicy,
  projectList,
  type Evidence,
  type Row,
  type Project,
  type Entry,
} from './model'
import { Collaborators } from './People'
import { Modal, Dot, useFormGuard } from './ui'

type Closeable = { close: () => void }
export function EntryForm({
  row,
  seed = '',
  project = '',
  close,
  onCreated,
}: { onCreated?: () => void; row?: Row; seed?: string; project?: string } & Closeable) {
  const { state, busy, run, update, open } = useJournal()
  const e = row?.value
  const [links, setLinks] = useState(e?.collaborators || [])
  const [sources, setSources] = useState<string[]>(e?.sources || [])
  const [body, setBody] = useState(e?.content ?? seed)
  const [star, setStar] = useState(false)
  const changed =
    star ||
    body !== (e?.content ?? seed) ||
    JSON.stringify(links) !== JSON.stringify(e?.collaborators || []) ||
    JSON.stringify(sources) !== JSON.stringify(e?.sources || [])
  const guard = useFormGuard(changed, close, 'Discard unsaved entry changes?')
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const data = new FormData(event.currentTarget)
    const get = (field: string) => String(data.get(field) || '').trim()
    const input = {
      title: get('title') || null,
      content: body,
      date: get('date'),
      end_date: get('end_date') || null,
      projects: split(get('projects')),
      tags: split(get('tags')),
      collaborators: links,
      sources,
    }
    void run(
      async () => {
        if (row) await update(row, 'edit', { input })
        else {
          const receipt = await api<{ id: string }>(state.workspace, 'entries', {
            ...input,
            highlight: star,
          })
          onCreated?.()
          open(receipt.id)
        }
        close()
      },
      row ? 'Changes saved' : 'Entry added',
    )
  }
  const entries = state.entries.map((r) => r.value)
  return (
    <Modal close={guard.requestClose} title={e ? 'Edit entry' : 'New entry'} wide>
      <form onSubmit={submit} className="fields" onChange={guard.onChange}>
        <input
          name="title"
          placeholder="Title (optional)"
          aria-label="Title"
          defaultValue={e?.title || ''}
        />
        <textarea
          data-autofocus
          required
          placeholder="What did you accomplish?"
          aria-label="Entry details"
          rows={6}
          value={body}
          onChange={(event) => setBody(event.target.value)}
        />
        <div className="pair">
          <label>
            Work date
            <input type="date" required name="date" defaultValue={e?.date || day()} />
          </label>
          <label>
            End date (optional)
            <input type="date" name="end_date" defaultValue={e?.end_date || ''} />
          </label>
        </div>
        <div className="pair">
          <label>
            Projects
            <input
              name="projects"
              list="project-list"
              defaultValue={e?.projects.join(', ') || project}
              placeholder="payments, platform"
            />
          </label>
          <label>
            Tags
            <input name="tags" defaultValue={e?.tags.join(', ')} placeholder="leadership, design" />
          </label>
        </div>
        <Collaborators links={links} setLinks={setLinks} />
        <datalist id="project-list">
          {projectList(state).map((p) => (
            <option key={p.id} value={p.id} />
          ))}
        </datalist>
        <label>
          Source entries
          <select value="" onChange={(event) => setSources([...sources, event.target.value])}>
            <option value="" disabled>
              Link a related entry…
            </option>
            {entries
              .filter((x) => x.id !== e?.id && !sources.includes(x.id) && x.status !== 'dismissed')
              .map((x) => (
                <option key={x.id} value={x.id}>
                  {x.date} · {heading(x)}
                </option>
              ))}
          </select>
        </label>
        {sources.map((id) => (
          <button
            type="button"
            key={id}
            onClick={() => setSources(sources.filter((s) => s !== id))}
          >
            <X />
            {entries.find((x) => x.id === id)?.title || id}
          </button>
        ))}
        <div className="actions">
          {!row && (
            <button type="button" onClick={() => setStar(!star)} aria-pressed={star}>
              <Star className={star ? 'star' : ''} fill={star ? 'currentColor' : 'none'} />
              Highlight
            </button>
          )}
          <button className="primary push" disabled={busy || !body.trim()}>
            {row ? 'Save changes' : 'Save entry'}
          </button>
        </div>
      </form>
    </Modal>
  )
}

export function ProjectForm({ project, close }: { project?: Project } & Closeable) {
  const { state, busy, run } = useJournal()
  const [expected] = useState(project && state.project_revisions?.[project.id])
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const data = new FormData(event.currentTarget)
    const id = String(data.get('id')).trim()
    void run(async () => {
      await api(
        state.workspace,
        'projects',
        {
          ...project,
          id,
          name: String(data.get('name')).trim() || null,
          content: String(data.get('content')),
          repositories: split(String(data.get('repositories'))),
          tags: project?.tags || [],
        },
        expected ? { expected } : undefined,
      )
      close()
    }, 'Project saved')
  }
  return (
    <Modal close={close} title={project ? 'Project details' : 'New project'}>
      <form className="fields" onSubmit={submit}>
        <label>
          Project ID
          <input
            required
            name="id"
            defaultValue={project?.id}
            readOnly={!!project}
            placeholder="payment-platform"
          />
        </label>
        <label>
          Display name
          <input name="name" defaultValue={project?.name || ''} placeholder="Payment platform" />
        </label>
        <label>
          Background, role and goals
          <textarea name="content" defaultValue={project?.content} rows={5} />
        </label>
        <label>
          Repositories (comma separated)
          <input name="repositories" defaultValue={project?.repositories.join(', ')} />
        </label>
        <button className="primary push" disabled={busy}>
          Save project
        </button>
      </form>
    </Modal>
  )
}

function readBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result).split(',')[1])
    reader.onerror = () => reject(new Error('Unable to read file.'))
    reader.readAsDataURL(file)
  })
}

const kinds = { link: Link2, image: Image, text: MessageCircle, file: FileText }
function AddEvidence({ row, close }: { row: Row } & Closeable) {
  const { state, busy, run, update } = useJournal()
  const [kind, setKind] = useState<Evidence['kind']>('link')
  const [file, setFile] = useState<File>()
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const data = new FormData(event.currentTarget)
    const get = (field: string) => String(data.get(field) || '').trim() || undefined
    void run(async () => {
      let path
      if (kind === 'image' || kind === 'file') {
        if (!file) throw new Error('Select a file first.')
        if (file.size > 10 * 1024 * 1024) throw new Error('Select a file smaller than 10 MB.')
        path = (
          await api<{ path: string }>(state.workspace, 'attachments', {
            filename: file.name,
            base64: await readBase64(file),
          })
        ).path
      }
      const url = get('url')
      const provider = url?.includes('slack.com/')
        ? 'slack'
        : url?.includes('github.com/')
          ? 'github'
          : undefined
      await update(row, 'evidence', {
        evidence: {
          kind,
          url,
          path,
          provider,
          title: get('title'),
          note: get('note'),
          excerpt: get('excerpt'),
          supports: data.getAll('supports'),
        },
      })
      close()
    }, 'Evidence added')
  }
  function pick(next: Evidence['kind']) {
    setKind(next)
    setFile(undefined)
  }
  return (
    <Modal title="Add evidence" close={close}>
      <form
        className="fields"
        onSubmit={submit}
        onPaste={(e) => {
          const image = e.clipboardData.files[0]
          if (image?.type.startsWith('image/')) {
            e.preventDefault()
            setKind('image')
            setFile(image)
          }
        }}
      >
        <div className="actions">
          {(Object.keys(kinds) as Evidence['kind'][]).map((k) => {
            const Icon = kinds[k]
            return (
              <button
                type="button"
                key={k}
                className={kind === k ? 'selected' : ''}
                onClick={() => pick(k)}
              >
                <Icon />
                {k}
              </button>
            )
          })}
        </div>
        {kind === 'link' && (
          <label>
            URL
            <input
              name="url"
              type="url"
              required
              pattern="https?://.+"
              placeholder="Paste a PR, Slack message or document URL"
            />
          </label>
        )}
        {(kind === 'file' || kind === 'image') && (
          <label>
            {file?.name || 'Choose a file or paste an image'}
            <input
              key={kind}
              type="file"
              accept={kind === 'image' ? 'image/*' : undefined}
              onChange={(e) => setFile(e.target.files?.[0])}
            />
          </label>
        )}
        {['text', 'link'].includes(kind) && (
          <label>
            {kind === 'text' ? 'Text' : 'Excerpt (optional)'}
            <textarea rows={3} name="excerpt" required={kind === 'text'} />
          </label>
        )}
        <label>
          Title
          <input name="title" placeholder="For example, payment API latency" />
        </label>
        <label>
          Why does this matter?
          <textarea name="note" rows={2} />
        </label>
        <fieldset>
          <legend>Supports</legend>
          <div className="actions">
            {['context', 'contribution', 'impact', 'feedback', 'collaboration', 'decision'].map(
              (s) => (
                <label key={s} className="check">
                  <input type="checkbox" name="supports" value={s} />
                  {s}
                </label>
              ),
            )}
          </div>
        </fieldset>
        <div className="actions">
          <span className="meta">
            <Lock /> Private by default
          </span>
          <button disabled={busy} className="primary push">
            Add evidence
          </button>
        </div>
      </form>
    </Modal>
  )
}

export function EvidenceView({
  ev,
  row,
  readonly = false,
  digest,
}: {
  ev: Evidence
  row: Row
  readonly?: boolean
  digest?: string
}) {
  const { state, busy, run, update } = useJournal()
  const Icon = kinds[ev.kind]
  const url = safeURL(ev.url)
  const path =
    ev.path &&
    endpoint(state.workspace, 'attachments', { path: ev.path, ...(digest && { digest }) })
  const share = (access: string, policy: string) =>
    run(
      () => update(row, 'share_evidence', { evidence_id: ev.id, access, export: policy }),
      'Visibility saved',
    )
  return (
    <div className="evidence">
      <strong className="meta">
        <Icon />
        {ev.title || ev.provider || ev.path?.split('/').pop() || ev.kind}
      </strong>
      {url && (
        <a rel="noopener noreferrer" target="_blank" href={url}>
          {url} <ExternalLink size={12} />
        </a>
      )}
      {path && (
        <a href={path} download={ev.path?.split('/').pop()}>
          {ev.kind === 'image' ? (
            <img src={path} alt={ev.title || 'Evidence screenshot'} />
          ) : (
            <>
              <Paperclip /> Download source
            </>
          )}
        </a>
      )}
      {ev.excerpt && <blockquote>{ev.excerpt}</blockquote>}
      {ev.note && <p>{ev.note}</p>}
      <div className="meta">
        {ev.status}
        {ev.supports.length > 0 ? ' · ' + ev.supports.join(', ') : ''}
      </div>
      {!readonly && (
        <>
          <div className="actions">
            {ev.status !== 'confirmed' && (
              <button
                className="outline"
                disabled={busy}
                onClick={() =>
                  run(
                    () =>
                      update(row, 'review_evidence', { evidence_id: ev.id, status: 'confirmed' }),
                    'Evidence confirmed',
                  )
                }
              >
                <Check />
                Confirm evidence
              </button>
            )}
            {ev.status !== 'dismissed' && (
              <button
                disabled={busy}
                onClick={() =>
                  run(
                    () =>
                      update(row, 'review_evidence', { evidence_id: ev.id, status: 'dismissed' }),
                    'Evidence dismissed',
                  )
                }
              >
                Dismiss evidence
              </button>
            )}
          </div>
          <details>
            <summary>
              Sharing · {ev.access === 'private' ? 'Private' : 'Agents allowed'} ·{' '}
              {exportPolicy(ev).replace('_', ' ')}
            </summary>
            <label className="check">
              <input
                type="checkbox"
                disabled={busy}
                checked={ev.access === 'agent_allowed'}
                onChange={(e) =>
                  share(e.target.checked ? 'agent_allowed' : 'private', exportPolicy(ev))
                }
              />
              Allow authorized agents to read
            </label>
            <label>
              Report export
              <select
                value={exportPolicy(ev)}
                disabled={busy}
                onChange={(e) => share(ev.access, e.target.value)}
              >
                <option value="reference_only">Keep source private</option>
                {url && <option value="link">Allow source link</option>}
                {ev.excerpt && <option value="excerpt">Allow excerpt</option>}
                {ev.kind === 'image' && /\.(png|jpe?g)$/i.test(ev.path || '') && (
                  <option value="image">Allow full image</option>
                )}
              </select>
            </label>
          </details>
        </>
      )}
    </div>
  )
}

export function Detail({ row, close }: { row: Row } & Closeable) {
  const { state, run, update, busy, open } = useJournal()
  const [editing, setEditing] = useState<Row>()
  const [adding, setAdding] = useState<Row>()
  const e = row.value
  const sources = e.sources.map((id) => state.entries.find((r) => r.value.id === id)?.value)
  const back = state.entries.filter((r) => r.value.sources.includes(e.id)).map((r) => r.value)
  const related = (label: string, items: (Entry | undefined)[]) =>
    items.length > 0 && (
      <section>
        <h3>{label}</h3>
        {items.map((x, i) =>
          x ? (
            <button key={x.id} onClick={() => open(x.id)}>
              <ArrowUpRight />
              {heading(x)}
            </button>
          ) : (
            <p key={i}>Missing source</p>
          ),
        )}
      </section>
    )
  const act = (action: string) => run(() => update(row, action), 'Entry updated')
  return (
    <Modal title="Entry details" close={close} wide>
      <div className="detail">
        <div className="meta">
          {displayDate(e.date)}
          {e.end_date ? ' – ' + displayDate(e.end_date) : ''} · {e.created_by.name || 'You'} ·{' '}
          {e.status}
        </div>
        <h1>{heading(e)}</h1>
        {e.collaborators?.map((c) => (
          <div key={c.person}>
            <strong>
              {state.people.find((p) => p.value.id === c.person)?.value.name || c.person}
            </strong>
            {c.roles?.length ? <small>{c.roles.join(' · ')}</small> : null}
            <p className="prose">{c.contribution}</p>
            {c.source_refs?.map((id) => {
              const src = state.collaborator_sources?.find((r) => r.id === id)
              const name = src?.title || src?.provider || 'Source unavailable'
              return (
                <small key={id}>
                  {safeURL(src?.url) ? (
                    <a href={src?.url} target="_blank" rel="noreferrer">
                      {name}
                    </a>
                  ) : (
                    name
                  )}
                </small>
              )
            })}
          </div>
        ))}
        <div className="meta">
          {e.projects.map((id) => (
            <span key={id}>
              <Dot id={id} />
              {id}
            </span>
          ))}{' '}
          {e.tags.map((tag) => (
            <span key={tag}>#{tag}</span>
          ))}
        </div>
        <div className="actions">
          <button className="outline" onClick={() => setEditing(row)}>
            <Edit3 />
            Edit
          </button>
          {e.status === 'confirmed' ? (
            <button
              className="outline"
              disabled={busy}
              onClick={() => act(e.highlight ? 'unhighlight' : 'highlight')}
            >
              <Star
                className={e.highlight ? 'star' : ''}
                fill={e.highlight ? 'currentColor' : 'none'}
              />
              {e.highlight ? 'Unhighlight' : 'Highlight'}
            </button>
          ) : (
            <button className="primary" disabled={busy} onClick={() => act('confirm')}>
              <Check />
              Confirm entry
            </button>
          )}
          {e.status === 'confirmed' && (
            <button disabled={busy} onClick={() => act('unreview')}>
              Move to inbox
            </button>
          )}
          {e.status !== 'dismissed' && (
            <button disabled={busy} onClick={() => act('dismiss')}>
              Dismiss
            </button>
          )}
        </div>
        {(e.title || e.content !== heading(e)) && <p className="prose">{e.content}</p>}
        <section>
          <div className="actions">
            <h3>Evidence · {e.evidence.length}</h3>
            <button className="push" onClick={() => setAdding(row)}>
              <Plus />
              Add evidence
            </button>
          </div>
          {!e.evidence.length && (
            <button className="hint" onClick={() => setAdding(row)}>
              <Paperclip />
              Link a PR, quote feedback or attach an image
              <ChevronRight />
            </button>
          )}
          {e.evidence.map((ev) => (
            <EvidenceView key={ev.id} ev={ev} row={row} />
          ))}
        </section>
        {related('Sources', sources)}
        {related('Referenced by', back)}
      </div>
      {editing && <EntryForm row={editing} close={() => setEditing(undefined)} />}
      {adding && <AddEvidence row={adding} close={() => setAdding(undefined)} />}
    </Modal>
  )
}
