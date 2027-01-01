import { useState } from 'react'
import { ArrowRight, Check, ExternalLink } from 'lucide-react'
import { useJournal } from './api'
import { personLabel, safeURL } from './model'
import { PersonForm } from './People'
import type { Command } from './Backfill'
import {
  canReview,
  approvals,
  pendingApprovalsForAccount,
  label,
  type Session,
  type Candidate,
  type AccountMatch,
} from './backfillModel'

type Props = { s: Session; command: Command }
type Browse = Props & { inspect: (key: string) => void }

function accountName(a: AccountMatch) {
  return [
    a.account.provider === 'github' ? 'GitHub' : 'Slack',
    a.account.handle && '@' + a.account.handle,
    a.account.workspace,
    a.account.value,
  ]
    .filter(Boolean)
    .join(' · ')
}
export function IdentityReview({ s, command, inspect }: Browse) {
  const accounts = Object.entries(s.accounts || {})
  const matched = accounts.filter(([, a]) => !a.ignored && a.matched).length
  const unresolved = accounts.filter(([, a]) => !a.ignored && !a.matched)
  const [filter, setFilter] = useState(false)
  return (
    <section className="panel bf-people" id="bf-people">
      <div className="actions">
        <h2>People · {accounts.length} accounts</h2>
        <button
          className={filter ? 'selected push' : 'outline push'}
          aria-pressed={filter}
          onClick={() => setFilter(!filter)}
        >
          {filter
            ? 'Show all (' + accounts.length + ')'
            : 'Needs review (' + unresolved.length + ')'}
        </button>
      </div>
      <p className="muted">
        {matched} matched · {unresolved.filter(([, a]) => a.suggestions.length).length} suggested ·{' '}
        {unresolved.filter(([, a]) => !a.suggestions.length).length} unknown ·{' '}
        {accounts.filter(([, a]) => a.ignored).length} ignored
      </p>
      <small>
        <strong>Link account</strong> saves the identity to a profile.{' '}
        <strong>Use for this scan</strong> applies only here. Open an activity to approve individual
        notes before import.
      </small>
      {(filter ? unresolved : accounts)
        .sort(
          ([, a], [, b]) =>
            Number(!!a.matched || a.ignored) - Number(!!b.matched || b.ignored) ||
            a.name.localeCompare(b.name),
        )
        .map(([key, a]) => (
          <AccountRow key={key} accountKey={key} a={a} s={s} command={command} inspect={inspect} />
        ))}
    </section>
  )
}

function AccountRow({
  s,
  command,
  a,
  accountKey,
  inspect,
}: Browse & { a: AccountMatch; accountKey: string }) {
  const { state, busy } = useJournal()
  const [choice, setChoice] = useState<string>()
  const [edit, setEdit] = useState<{ id: string }>()
  const [expanded, setExpanded] = useState(false)
  const people = state.people
  const find = (id?: string) => people.find((p) => p.value.id === id)
  const person = find(a.matched)?.value
  const selected = choice ?? (a.suggestions.length === 1 ? a.suggestions[0] : '')
  const candidates = s.candidates.filter(
    (c) => c.action !== 'skip' && c.account_keys?.includes(accountKey),
  )
  const decide = (args: object) => {
    const count = pendingApprovalsForAccount(s, accountKey)
    if (
      count &&
      !confirm(
        `This change will remove ${count} approved contribution ${count === 1 ? 'note' : 'notes'} for this account from the pending import. Continue?`,
      )
    )
      return
    command('review_participant', { revision: s.revision, account: accountKey, ...args })
  }
  return (
    <div className="bf-account">
      <div className="actions">
        <span className="grow">
          <strong>{a.name || a.account.handle || a.account.value}</strong>
          <small>
            {accountName(a)} {a.email && ' · ' + a.email}
          </small>
        </span>
        <span className="bf-status">
          {a.ignored
            ? 'Ignored'
            : person
              ? person.name + ' · ' + a.reason
              : a.reason === 'Conflicting IDs'
                ? 'Conflicting IDs'
                : a.suggestions.length
                  ? 'Suggested'
                  : 'Unknown'}
        </span>
        <button className="outline" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
          {candidates.length === 1 ? '1 activity' : candidates.length + ' activities'}
        </button>
      </div>
      {expanded &&
        candidates.map((c) => (
          <button className="subtle" key={c.key} onClick={() => inspect(c.key)}>
            {label(c)}
            <ArrowRight />
          </button>
        ))}
      {s.status === 'ready' && (
        <div className="actions">
          {!a.ignored && !person && (
            <>
              <select
                aria-label={'Match ' + accountName(a)}
                value={selected}
                onChange={(e) => setChoice(e.target.value)}
              >
                <option value="">Choose a teammate…</option>
                {people.map(({ value: p }) => (
                  <option key={p.id} value={p.id}>
                    {personLabel(p)}
                    {a.suggestions.includes(p.id) ? ' (suggested)' : ''}
                  </option>
                ))}
              </select>
              {a.reason !== 'Conflicting IDs' && a.account.value && (
                <button
                  className="outline"
                  disabled={busy || !selected}
                  onClick={() => setEdit({ id: selected })}
                >
                  Link account
                </button>
              )}
              <button disabled={!selected || busy} onClick={() => decide({ assign: selected })}>
                Use for this scan
              </button>
              {a.reason !== 'Conflicting IDs' && (
                <button disabled={busy} onClick={() => setEdit({ id: '' })}>
                  Create person
                </button>
              )}
            </>
          )}
          {person && !a.ignored && a.reason === 'This scan' && (
            <button disabled={busy} onClick={() => decide({ assign: null })}>
              Reset match
            </button>
          )}
          {person && !a.ignored && a.reason === 'Email' && a.account.value && (
            <button disabled={busy} onClick={() => setEdit({ id: person.id })}>
              Link account
            </button>
          )}
          <button
            className="subtle push"
            disabled={busy}
            onClick={() => decide({ ignore: !a.ignored })}
          >
            {a.ignored ? 'Restore' : 'Ignore for scan'}
          </button>
        </div>
      )}
      {edit && (
        <PersonForm
          row={find(edit.id)}
          initial={{ name: a.name || a.account.handle, accounts: [a.account] }}
          close={() => setEdit(undefined)}
          saved={(id) => {
            setChoice(id)
          }}
        />
      )}
    </div>
  )
}

export function NoteReview({ s, c, command }: Props & { c: Candidate }) {
  const { state, busy } = useJournal()
  const writable = s.status === 'ready' && canReview(s, c)
  return (
    <section className="bf-notes" id="bf-notes">
      <h3>Collaborator contributions</h3>
      {c.notes_only && (
        <small>
          All sources are already recorded. Approve a new contribution to include this activity.
        </small>
      )}
      {c.participants?.map((p, index) => {
        const match = s.accounts?.[c.account_keys?.[index] || '']
        const approved = approvals(s, c).find((n) => n.index === index)
        const source = s.sources?.find((src) => src.id === p.source_ref)
        const person = state.people.find(
          (row) => row.value.id === (approved?.person || match?.matched),
        )?.value
        const save = (text?: string) =>
          command('review_participant', {
            revision: s.revision,
            key: c.key,
            index,
            person: text ? person?.id : null,
            text,
          })
        return (
          <div className="bf-note" key={index}>
            <strong>{person?.name || p.name || p.account.handle}</strong> · {p.role}
            <small>{match && accountName(match)}</small>
            {source && (
              <small>
                {safeURL(source.url) ? (
                  <a href={source.url} target="_blank" rel="noreferrer">
                    {source.title || source.url} <ExternalLink size={12} />
                  </a>
                ) : (
                  source.title || source.provider
                )}
              </small>
            )}
            {approved ? (
              <>
                <p>{approved.text}</p>
                <div className="actions">
                  <Check size={16} />
                  {approved.person !== match?.matched
                    ? 'Match changed. Recheck this note.'
                    : 'Approved'}
                  {writable && (
                    <button disabled={busy} className="outline push" onClick={() => save()}>
                      Undo approval
                    </button>
                  )}
                </div>
              </>
            ) : writable && person && !match?.ignored ? (
              <form
                key={p.contribution + person.id}
                onSubmit={(e) => {
                  e.preventDefault()
                  const text = String(new FormData(e.currentTarget).get('note')).trim()
                  if (text) save(text)
                }}
              >
                <textarea
                  name="note"
                  required
                  rows={3}
                  maxLength={4096}
                  aria-label={'Contribution by ' + person.name}
                  defaultValue={p.contribution}
                />
                <button className="outline" disabled={busy}>
                  <Check />
                  Approve note
                </button>
              </form>
            ) : (
              <>
                <p>{p.contribution}</p>
                {writable ? (
                  <button
                    className="subtle"
                    onClick={() =>
                      document.getElementById('bf-people')?.scrollIntoView({ block: 'start' })
                    }
                  >
                    {match?.ignored ? 'Ignored for this scan' : 'Resolve in People'}
                    <ArrowRight />
                  </button>
                ) : (
                  <small>Not approved</small>
                )}
              </>
            )}
          </div>
        )
      })}
    </section>
  )
}
