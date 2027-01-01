import { createPortal } from 'react-dom'
import { useState } from 'react'
import { ArrowLeft, ArrowRight, Plus, X } from 'lucide-react'
import { api, useJournal } from './api'
import {
  matchesPerson,
  personLabel,
  heading,
  displayDate,
  contribution,
  reportEligible,
  split,
  type Person,
  type Identity,
  type Versioned,
  type Collaborator,
} from './model'
import { Modal, Empty, Mark, useFormGuard } from './ui'
import { Pixel } from './Pixel'

type Profile = Versioned<Person>
const providers = { email: 'Email', github: 'GitHub', slack: 'Slack' }
const blank = (provider: Identity['provider']): Identity => ({
  provider,
  value: '',
  workspace: '',
  handle: '',
})
function describe(i: Identity) {
  return [providers[i.provider], i.handle && '@' + i.handle, i.workspace, i.value]
    .filter(Boolean)
    .join(' · ')
}
export function PersonForm({
  initial,
  row,
  close,
  saved,
}: {
  initial?: { name: string; accounts: Identity[] }
  row?: Profile
  close: () => void
  saved: (id: string) => void
}) {
  const { state, busy, run } = useJournal()
  const p = row?.value
  const original = [...(p?.identities || []), ...(initial?.accounts || [])]
  const [accounts, setAccounts] = useState<Identity[]>(original)
  const guard = useFormGuard(
    JSON.stringify(accounts) !== JSON.stringify(original),
    close,
    'Discard unsaved profile changes?',
  )
  function change(index: number, fields: Partial<Identity>) {
    setAccounts(accounts.map((a, i) => (i === index ? { ...a, ...fields } : a)))
  }
  return (
    <Modal title={p ? 'Edit person' : 'Add person'} close={guard.requestClose} wide>
      <form
        onChange={guard.onChange}
        className="fields"
        onSubmit={(event) => {
          event.preventDefault()
          event.stopPropagation()
          const data = new FormData(event.currentTarget)
          const identities = accounts.map((i) => ({
            ...i,
            value: i.value.trim(),
            workspace: i.workspace.trim(),
            handle: i.handle.trim().replace(/^@/, ''),
          }))
          void run(async () => {
            const result = await api<{ id: string }>(
              state.workspace,
              'people',
              {
                ...p,
                name: String(data.get('name')).trim(),
                aliases: split(String(data.get('aliases'))),
                identities,
              },
              row ? { expected: row.revision } : {},
            )
            saved(result.id)
            close()
          }, 'Person saved')
        }}
      >
        {initial && (
          <p className="warn">
            Saving updates your People directory immediately. Undoing an activity import keeps this
            profile.
          </p>
        )}
        <div className="pair">
          <label>
            Name
            <input required data-autofocus name="name" defaultValue={p?.name || initial?.name} />
          </label>
          <label>
            Aliases
            <input
              name="aliases"
              defaultValue={p?.aliases.join(', ')}
              placeholder="Maya, M. Chen"
            />
          </label>
        </div>
        <div className="actions">
          <h3>Identities</h3>
          <button
            type="button"
            className="outline push"
            onClick={() => setAccounts([...accounts, blank('email')])}
          >
            <Plus />
            Add identity
          </button>
        </div>
        <p className="muted">
          Enter an email, or a handle or ID for GitHub and Slack. Slack also needs a workspace ID.
        </p>
        {accounts.map((a, i) => (
          <div className="account-line" key={i}>
            <select
              aria-label="Provider"
              value={a.provider}
              onChange={(e) => change(i, blank(e.target.value as Identity['provider']))}
            >
              {Object.entries(providers).map(([k, v]) => (
                <option key={k} value={k}>
                  {v}
                </option>
              ))}
            </select>
            {a.provider === 'slack' && (
              <input
                aria-label="Slack workspace"
                placeholder="Workspace ID"
                required
                value={a.workspace}
                onChange={(e) => change(i, { workspace: e.target.value })}
              />
            )}
            {a.provider !== 'email' && (
              <input
                aria-label="Handle"
                placeholder="@handle"
                required={!a.value}
                value={a.handle}
                onChange={(e) => change(i, { handle: e.target.value })}
              />
            )}
            <input
              type={a.provider === 'email' ? 'email' : 'text'}
              pattern={a.provider === 'github' ? '[0-9]+' : undefined}
              required={a.provider === 'email' || !a.handle}
              aria-label={providers[a.provider] + ' account'}
              placeholder={
                a.provider === 'email'
                  ? 'Email address'
                  : a.provider === 'github'
                    ? 'Numeric ID'
                    : 'Member ID'
              }
              value={a.value}
              onChange={(e) => change(i, { value: e.target.value })}
            />
            <button
              type="button"
              aria-label="Remove identity"
              className="icon"
              onClick={() => setAccounts(accounts.filter((_, j) => j !== i))}
            >
              <X />
            </button>
          </div>
        ))}
        <div className="actions">
          <button disabled={busy} className="primary push">
            Save person
          </button>
        </div>
      </form>
    </Modal>
  )
}

export function Collaborators({
  links,
  setLinks,
}: {
  links: Collaborator[]
  setLinks: (v: Collaborator[]) => void
}) {
  const { state } = useJournal()
  const [query, setQuery] = useState('')
  const [adding, setAdding] = useState(false)
  const matches = state.people.filter(
    ({ value: p }) => matchesPerson(p, query) && !links.some((link) => link.person === p.id),
  )
  const add = (person: string) => {
    setLinks([...links, { person, contribution: '' }])
    setQuery('')
  }
  return (
    <section className="collab">
      <div className="actions">
        <h3>Collaborators</h3>
        <button type="button" className="subtle push" onClick={() => setAdding(true)}>
          <Plus />
          New person
        </button>
      </div>
      {links.map((link) => (
        <div key={link.person}>
          <div className="actions">
            <strong>
              {state.people.find((p) => p.value.id === link.person)?.value.name || link.person}
            </strong>
            <button
              type="button"
              className="icon push"
              aria-label="Remove collaborator"
              onClick={() => setLinks(links.filter((x) => x !== link))}
            >
              <X />
            </button>
          </div>
          <textarea
            aria-label="Contribution"
            rows={2}
            placeholder="What did they contribute? This note can go into their peer review."
            value={link.contribution}
            onChange={(e) =>
              setLinks(links.map((x) => (x === link ? { ...x, contribution: e.target.value } : x)))
            }
          />
        </div>
      ))}
      {state.people.length > links.length ? (
        <div className="person-search">
          <input
            type="search"
            aria-label="Find collaborator"
            placeholder="Find a teammate by name, email or handle"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key !== 'Enter' || e.nativeEvent.isComposing) return
              e.preventDefault()
              if (matches.length === 1 && query.trim()) add(matches[0].value.id)
            }}
          />
          <div className="person-results" onMouseDown={(event) => event.preventDefault()}>
            {matches.slice(0, 5).map(({ value: p }) => (
              <button key={p.id} type="button" onClick={() => add(p.id)}>
                <Plus />
                {personLabel(p)}
              </button>
            ))}
            {!matches.length && (
              <small role="status">
                No other teammates match. Try another name or choose New person.
              </small>
            )}
            {matches.length > 5 && (
              <small>Showing 5 of {matches.length}. Type more to narrow the list.</small>
            )}
          </div>
        </div>
      ) : (
        !state.people.length && (
          <small>Choose New person to record a teammate’s contribution for a peer review.</small>
        )
      )}
      {adding &&
        createPortal(<PersonForm close={() => setAdding(false)} saved={add} />, document.body)}
    </section>
  )
}

export function People({ review }: { review: (id: string) => void }) {
  const { state, open } = useJournal()
  const [query, setQuery] = useState('')
  const [id, setId] = useState('')
  const [editing, setEditing] = useState<{ row?: Profile }>()
  const selected = state.people.find((p) => p.value.id === id)
  const p = selected?.value
  const people = state.people.filter((row) => matchesPerson(row.value, query))
  const activities = (id: string) =>
    state.entries.filter(
      ({ value: e }) => e.status !== 'dismissed' && e.collaborators?.some((c) => c.person === id),
    )
  const rows = activities(id)
  const ready = rows.filter(({ value }) => reportEligible(value, id)).length
  return (
    <div className="canvas people">
      {p ? (
        <>
          <button className="subtle" onClick={() => setId('')}>
            <ArrowLeft />
            People
          </button>
          <div className="actions section-heading">
            <h1>
              <Pixel name="avatar" size={34} />
              {p.name}
            </h1>
            <button className="outline push" onClick={() => setEditing({ row: selected })}>
              Edit person
            </button>
          </div>
          <div className="panel fields">
            {p.aliases.length > 0 && <p>Also known as {p.aliases.join(', ')}</p>}
            <div className="actions">
              {p.identities.map((a, i) => (
                <span key={i} className="identity">
                  {describe(a)}
                </span>
              ))}
              {!p.identities.length && 'No linked accounts'}
            </div>
          </div>
          <div className="actions picks">
            <h2>Activities · {rows.length}</h2>
            {rows.length > 0 && <span className="muted">{ready} ready for peer review</span>}
            <button disabled={!rows.length} className="primary push" onClick={() => review(id)}>
              Create peer review
              <ArrowRight />
            </button>
          </div>
          {!rows.length && (
            <Empty title="No shared activities yet">
              Edit an entry and link {p.name} under Collaborators.
            </Empty>
          )}
          {rows.map(({ value: e }) => (
            <button className="report-row" key={e.id} onClick={() => open(e.id)}>
              <Mark e={e} />
              <span>
                <strong>{heading(e)}</strong>
                <small>
                  {displayDate(e.date)} · {e.status} {e.projects.join(' · ')}
                </small>
                <span className="observation">
                  {contribution(e, id) ||
                    'Add a contribution note to use this activity in a review.'}
                </span>
              </span>
              <ArrowRight className="push" />
            </button>
          ))}
        </>
      ) : (
        <>
          <div className="actions section-heading">
            <h1>
              <Pixel name="avatar" size={32} />
              People
            </h1>
            <button className="primary push" onClick={() => setEditing({})}>
              <Plus />
              Add person
            </button>
          </div>
          <input
            type="search"
            placeholder="Find by name, alias, email or handle"
            aria-label="Find people"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          {!people.length && (
            <Empty title={query ? 'No matching people' : 'Who do you work with?'}>
              Add teammates here, then link them to entries to build a collaboration history.
            </Empty>
          )}
          {people.map(({ value: p }) => {
            const events = activities(p.id)
            return (
              <button key={p.id} className="report-row" onClick={() => setId(p.id)}>
                <span className="monogram">
                  {p.name
                    .split(/\s+/)
                    .slice(0, 2)
                    .map((x) => x[0])
                    .join('')
                    .toUpperCase()}
                </span>
                <span>
                  <strong>{p.name}</strong>
                  <small>
                    {p.identities[0] ? describe(p.identities[0]) : p.aliases.join(', ')}
                  </small>
                </span>
                <span className="push">
                  {events.length} {events.length === 1 ? 'activity' : 'activities'}
                  <small>
                    {events.length ? displayDate(events[0].value.date) : 'No entries yet'}
                  </small>
                </span>
                <ArrowRight />
              </button>
            )
          })}
        </>
      )}
      {editing && (
        <PersonForm row={editing.row} close={() => setEditing(undefined)} saved={setId} />
      )}
    </div>
  )
}
