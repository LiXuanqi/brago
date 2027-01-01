import type { Evidence, Row, Identity } from './model'
export type Scope = {
  from: string
  to: string
  timezone: string
  projects: string[]
  providers: string[]
  context: string
}
export type Candidate = {
  notes_only?: boolean
  participants?: Participant[]
  account_keys?: string[]
  key: string
  action: 'create' | 'enrich' | 'review' | 'skip'
  selected: boolean
  target_entry?: string
  target_revision?: string
  match_reasons: string[]
  draft: {
    title?: string
    content: string
    date: string
    end_date?: string
    projects: string[]
    source_refs?: string[]
    tags: string[]
    evidence: Partial<Evidence>[]
  }
}
type Outcome = {
  key: string
  status: 'created' | 'skipped' | 'enriched' | 'conflict' | 'failed' | 'undone' | 'protected'
  entry_id?: string
  evidence_ids: string[]
}
export type Session = {
  accounts?: Record<string, AccountMatch>
  approved?: Record<string, Approval[]>
  id: string
  revision: string
  status: 'draft' | 'scanning' | 'paused' | 'ready' | 'importing' | 'completed' | 'cancelled'
  scope: Scope
  progress: { provider: string; month: string; status: string; detail?: string }[]
  candidates: Candidate[]
  sources?: { id: string; provider: string; title?: string; url?: string; preference?: string }[]
  results: Outcome[]
}
export function label(c: Candidate) {
  return c.draft.title || c.draft.content.trim().split('\n')[0] || c.key
}

export function visibleCandidates(
  s: Session,
  action: string,
  month: string,
  project: string,
  provider: string,
) {
  const refs = new Set(s.sources?.filter((x) => x.provider === provider).map((x) => x.id))
  return s.candidates.filter(
    (c) =>
      (!action || c.action === action) &&
      (!month || c.draft.date?.startsWith(month)) &&
      (!project || c.draft.projects.includes(project)) &&
      (!provider ||
        c.draft.source_refs?.some((id) => refs.has(id)) ||
        c.draft.evidence.some((e) => e.provider === provider)),
  )
}
export function outcome(s: Session, key: string) {
  return [...s.results].reverse().find((r) => r.key === key)
}
export function canImport(s: Session, c: Candidate) {
  return canReview(s, c) && (!c.notes_only || approvedNotes(s, c).length > 0)
}
export function canReview(s: Session, c: Candidate) {
  const result = outcome(s, c.key)
  return (
    (!result || result.status === 'conflict' || result.status === 'failed') &&
    (c.action === 'create' || (c.action === 'enrich' && !!c.target_entry))
  )
}
export function extraEvidence(c: Candidate, entries: Row[]) {
  const old = entries.find((row) => row.value.id === c.target_entry)?.value.evidence
  return c.draft.evidence.filter(
    (ev) =>
      !old?.some(
        (e) =>
          (ev.source_ref && ev.source_ref === e.source_ref) ||
          (ev.url && ev.url === e.url) ||
          (ev.kind === 'text' && ev.excerpt && ev.excerpt === e.excerpt),
      ),
  )
}

export type Participant = {
  account: Identity
  source_ref: string
  name: string
  email: string
  role: string
  contribution: string
}
export type AccountMatch = Pick<Participant, 'account' | 'name' | 'email'> & {
  matched?: string
  suggestions: string[]
  reason: string
  ignored: boolean
  count: number
}
export type Approval = { index: number; person: string; text: string }
export function approvals(s: Session, c: Candidate): Approval[] {
  const notes = s.approved?.[c.key]
  return Array.isArray(notes) ? notes : []
}
export function pendingApprovalsForAccount(s: Session, account: string) {
  return s.candidates.reduce((count, c) => {
    if (!canReview(s, c)) return count
    return count + approvals(s, c).filter((note) => c.account_keys?.[note.index] === account).length
  }, 0)
}
export function approvedNotes(s: Session, c: Candidate) {
  return approvals(s, c).filter((note) => {
    const key = c.account_keys?.[note.index]
    const match = key && s.accounts?.[key]
    return match && !match.ignored && match.matched === note.person
  })
}
