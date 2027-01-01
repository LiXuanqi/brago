export type Status = 'confirmed' | 'unreviewed' | 'dismissed'
export type Evidence = {
  id: string
  source_ref?: string
  kind: 'link' | 'text' | 'image' | 'file'
  title?: string
  note?: string
  excerpt?: string
  provider?: string
  path?: string
  url?: string
  date?: string
  status: Status
  access: 'agent_allowed' | 'private'
  export: 'reference_only' | 'link' | 'excerpt' | 'image' | 'embed'
  supports: string[]
}
// Legacy image grants with captions came from the excerpt option.
export function exportPolicy(ev: Evidence) {
  if (ev.export !== 'embed') return ev.export
  return ev.kind === 'image' && ev.excerpt == null ? 'image' : 'excerpt'
}

export type Entry = {
  collaborators?: Collaborator[]
  id: string
  date: string
  end_date?: string
  created_at: string
  title?: string
  content: string
  created_by: { type: 'human' | 'agent'; name?: string }
  status: Status
  highlight: boolean
  projects: string[]
  tags: string[]
  evidence: Evidence[]
  sources: string[]
  source_refs?: string[]
}
export type Versioned<T> = { revision: string; value: T }
export type Row = Versioned<Entry>
export type Report = {
  id: string
  version: number
  title: string
  purpose: 'self_review' | 'promotion_packet' | 'peer_review'
  peer_id?: string
  from: string
  to: string
  content: string
  citations: { id: string; entry_id: string; evidence_id?: string }[]
}
export type Project = {
  id: string
  name?: string
  content: string
  repositories: string[]
  tags: string[]
  status?: string
}
export type State = {
  demo?: boolean
  collaborator_sources?: { id: string; title?: string; url?: string; provider: string }[]
  people: Versioned<Person>[]
  workspace: string
  workspaces: string[]
  entries: Row[]
  projects: Project[]
  project_revisions: Record<string, string>
  reports: Versioned<Report>[]
  warnings: string[]
}

export function day(d = new Date()) {
  return [
    d.getFullYear(),
    String(d.getMonth() + 1).padStart(2, '0'),
    String(d.getDate()).padStart(2, '0'),
  ].join('-')
}
export const displayDate = (d: string) =>
  new Date(d + 'T12:00:00').toLocaleDateString('en-US', {
    month: 'short',
    day: 'numeric',
    year: 'numeric',
  })
export const heading = (entry: Entry) =>
  entry.title || entry.content.trim().split('\n')[0] || 'Untitled'
export const split = (s: string) =>
  Array.from(
    new Set(
      s
        .split(',')
        .map((i) => i.trim())
        .filter(Boolean),
    ),
  )
export const overlaps = (e: Entry, from: string, to: string) =>
  (!from || (e.end_date || e.date) >= from) && (!to || e.date <= to)
export const pending = (e: Entry) =>
  e.status !== 'dismissed' &&
  (e.status === 'unreviewed' || e.evidence.some((v) => v.status === 'unreviewed'))
export const safeURL = (url?: string) => (url && /^https?:\/\//i.test(url) ? url : undefined)
export const toggle = (ids: string[], id: string) =>
  ids.includes(id) ? ids.filter((v) => v !== id) : [...ids, id]
export function projectList(state: State) {
  const projects = new Map(state.projects.map((p) => [p.id, p]))
  for (const { value: e } of state.entries)
    for (const id of e.projects) {
      if (!projects.has(id)) projects.set(id, { id, content: '', repositories: [], tags: [] })
    }
  return [...projects.values()].sort((a, b) => a.id.localeCompare(b.id))
}

export type Filters = {
  query: string
  project: string
  tag: string
  from: string
  to: string
  status: string
}
export const clearFilters: Filters = {
  query: '',
  project: '',
  tag: '',
  from: '',
  to: '',
  status: '',
}
export function filterRows(rows: Row[], page: string, f: Filters) {
  const q = f.query.trim().toLowerCase()
  return rows
    .filter(({ value: e }) => {
      if (page === 'Inbox' && !pending(e)) return false
      if (page === 'Highlights' && !(e.highlight && e.status === 'confirmed')) return false
      if (f.status ? e.status !== f.status : e.status === 'dismissed') return false
      if (f.tag && !e.tags.includes(f.tag)) return false
      if (f.project && !e.projects.includes(f.project)) return false
      if (!overlaps(e, f.from, f.to)) return false
      return (
        !q ||
        [
          e.title,
          e.content,
          ...e.projects,
          ...e.tags,
          e.created_by.name,
          ...e.evidence.map((v) => v.title),
        ]
          .join(' ')
          .toLowerCase()
          .includes(q)
      )
    })
    .sort(
      (a, b) =>
        b.value.date.localeCompare(a.value.date) ||
        b.value.created_at.localeCompare(a.value.created_at),
    )
}

// Keep raw IDs in the stored report. The editor uses short, stable markers.
export function editorText(report: Report) {
  const markers = new Map(report.citations.map((c, i) => [c.id, i + 1]))
  return report.content.replace(/\[\^([a-f\d-]{36})\]/gi, (match, id) =>
    markers.has(id) ? '[^' + markers.get(id) + ']' : match,
  )
}
export function rawText(report: Report, text: string) {
  return text.replace(/\[\^(\d+)\]/g, (match, n) => {
    const c = report.citations[Number(n) - 1]
    return c ? '[^' + c.id + ']' : match
  })
}

/** Work in local calendar days. Always move from the first to avoid month-end overflow. */
export function monthAt(date: string, offset = 0) {
  const start = new Date(date.slice(0, 7) + '-01T12:00:00')
  start.setMonth(start.getMonth() + offset)
  const end = new Date(start)
  end.setMonth(end.getMonth() + 1, 0)
  return {
    from: day(start),
    to: day(end),
    name: start.toLocaleDateString('en-US', { month: 'long', year: 'numeric' }),
    leading: (start.getDay() + 6) % 7,
    days: Array.from(
      { length: end.getDate() },
      (_, i) => day(start).slice(0, 8) + String(i + 1).padStart(2, '0'),
    ),
  }
}

export type Identity = {
  provider: 'email' | 'github' | 'slack'
  value: string
  handle: string
  workspace: string
}
export type Person = {
  id: string
  name: string
  aliases: string[]
  identities: Identity[]
  content: string
}
export type Collaborator = {
  person: string
  contribution: string
  roles?: string[]
  source_refs?: string[]
}

export function matchesPerson(p: Person, query: string) {
  const q = query.trim().toLowerCase().replace(/^@/, '')
  return [
    p.name,
    ...p.aliases,
    ...p.identities.flatMap((i) => [i.value, i.handle, i.workspace]),
  ].some((s) => s.toLowerCase().includes(q))
}
export function personLabel(p: Person) {
  const account = p.identities.find((i) => i.provider === 'email') || p.identities[0]
  return p.name + ' · ' + (account?.value || account?.handle || p.id.slice(-8))
}
export function reportEligible(entry: Entry, peer?: string) {
  return entry.status === 'confirmed' && (peer === undefined || !!contribution(entry, peer))
}
export function contribution(e: Entry, id: string) {
  return e.collaborators?.find((c) => c.person === id)?.contribution.trim()
}
