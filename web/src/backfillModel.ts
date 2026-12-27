import type { Evidence, Row } from './model'
export type Scope = {
  from: string
  to: string
  timezone: string
  projects: string[]
  providers: string[]
  context: string
}
export type Candidate = {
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
  status: 'created' | 'enriched' | 'conflict' | 'failed' | 'undone' | 'protected'
  entry_id?: string
  evidence_ids: string[]
}
export type Session = {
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
