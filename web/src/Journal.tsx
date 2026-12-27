import {
  ChevronLeft,
  ChevronRight,
  Check,
  Github,
  Image,
  Link2,
  Paperclip,
  Slack,
  Star,
  Quote,
} from 'lucide-react'
import { endpoint, useJournal } from './api'
import {
  day,
  displayDate,
  monthAt,
  pending,
  heading,
  safeURL,
  type Evidence,
  type Row,
  type Project,
} from './model'
import { Pixel } from './Pixel'
import { Dot } from './ui'

type Navigation = { date: string; choose: (from: string, to: string) => void }
export function MonthNav({ date, choose }: Navigation) {
  function move(n: number) {
    const { from, to } = monthAt(date, n)
    choose(from, to)
  }
  return (
    <div className="month-nav">
      <button className="icon" aria-label="Previous month" onClick={() => move(-1)}>
        <ChevronLeft />
      </button>
      <h1>{monthAt(date).name}</h1>
      <button className="icon" aria-label="Next month" onClick={() => move(1)}>
        <ChevronRight />
      </button>
    </div>
  )
}

export function Almanac({ date, choose, selected }: Navigation & { selected: string }) {
  const { state } = useJournal()
  const month = monthAt(date)
  const logged = new Set(
    state.entries.filter((r) => r.value.status !== 'dismissed').map((r) => r.value.date),
  )
  function turn(offset: number) {
    const { from, to } = monthAt(date, offset)
    choose(from, to)
  }
  return (
    <section className="almanac" aria-label="Journal calendar">
      <div className="actions">
        <h2>{month.name}</h2>
        <button className="icon push" aria-label="Previous calendar month" onClick={() => turn(-1)}>
          <ChevronLeft />
        </button>
        <button className="icon" aria-label="Next calendar month" onClick={() => turn(1)}>
          <ChevronRight />
        </button>
      </div>
      <div className="dates">
        {['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'].map((d) => (
          <b key={d}>{d}</b>
        ))}
        {month.days.map((d, i) => (
          <button
            key={d}
            style={i === 0 ? { gridColumn: month.leading + 1 } : undefined}
            aria-label={displayDate(d)}
            aria-pressed={selected === d}
            aria-current={d === day() ? 'date' : undefined}
            className={logged.has(d) ? 'logged' : ''}
            onClick={() => choose(d, d)}
          >
            {i + 1}
          </button>
        ))}
      </div>
    </section>
  )
}

function Source({ item }: { item: Evidence }) {
  const url = safeURL(item.url)
  let host = ''
  if (url)
    try {
      host = new URL(url).hostname
    } catch {
      /* Keep malformed links local. */
    }
  const pr = host === 'github.com' && url?.match(/\/pull\/(\d+)/)
  const Icon =
    host === 'github.com'
      ? Github
      : host.endsWith('.slack.com')
        ? Slack
        : item.kind === 'image'
          ? Image
          : item.kind === 'text'
            ? Quote
            : item.kind === 'file'
              ? Paperclip
              : Link2
  const label = item.title || (pr ? 'PR #' + pr[1] : host || item.provider || item.kind)
  const body = (
    <>
      <Icon size={15} />
      <span>{label}</span>
    </>
  )
  return host ? (
    <a href={url} target="_blank" rel="noopener noreferrer">
      {body}
    </a>
  ) : (
    <span>{body}</span>
  )
}

function JournalEntry({ row, projects }: { row: Row; projects: Project[] }) {
  const { state, busy, open, run, update } = useJournal()
  const e = row.value
  const description = e.title ? e.content : e.content.trim().split('\n').slice(1).join(' ')
  const evidence = e.evidence.filter((ev) => ev.status !== 'dismissed')
  const photo = evidence.find((ev) => ev.kind === 'image' && ev.path)
  return (
    <article className="record">
      <div className="record-copy">
        <div className="record-title">
          {e.status === 'confirmed' && (
            <button
              className={'icon stamp ' + (e.highlight ? '' : 'fade')}
              title={e.highlight ? 'Remove highlight' : 'Highlight'}
              disabled={busy}
              onClick={() =>
                run(() => update(row, e.highlight ? 'unhighlight' : 'highlight'), 'Entry updated')
              }
            >
              {e.highlight ? <Pixel name="star" size={24} /> : <Star />}
            </button>
          )}
          <h3>
            <button className="open-record" onClick={() => open(e.id)}>
              {heading(e)}
            </button>
          </h3>
        </div>
        <div className="meta">
          {pending(e) && (
            <span className="pending">
              {e.status === 'unreviewed' ? 'Needs review' : 'Evidence to review'}
            </span>
          )}
          {e.status === 'dismissed' && <span>Dismissed</span>}
          {e.projects.map((id) => (
            <span className="project-tag" key={id}>
              <Dot id={id} />
              {projects.find((p) => p.id === id)?.name || id}
            </span>
          ))}
          {e.tags.map((t) => (
            <span key={t}>#{t}</span>
          ))}
          {e.created_by.type === 'agent' && <span>{e.created_by.name || 'Agent'}</span>}
          {e.end_date && e.end_date !== e.date && <span>Through {displayDate(e.end_date)}</span>}
        </div>
        {description && <p className="excerpt">{description}</p>}
        {evidence.length > 0 && (
          <div className="references">
            {evidence.slice(0, 3).map((item) => (
              <Source key={item.id} item={item} />
            ))}
            {evidence.length > 3 && (
              <button onClick={() => open(e.id)}>+{evidence.length - 3} more</button>
            )}
          </div>
        )}
      </div>
      {photo?.path && (
        <button className="thumbnail" aria-label="View image evidence" onClick={() => open(e.id)}>
          <img
            loading="lazy"
            src={endpoint(state.workspace, 'attachments', { path: photo.path })}
            alt={photo.title || 'Image evidence'}
          />
        </button>
      )}
      {e.status !== 'confirmed' && (
        <button
          disabled={busy}
          className="outline confirm"
          onClick={() => run(() => update(row, 'confirm'), 'Entry confirmed')}
        >
          <Check />
          Confirm
        </button>
      )}
    </article>
  )
}

export function JournalDays({ rows, projects }: { rows: Row[]; projects: Project[] }) {
  const groups = new Map<string, Row[]>()
  for (const row of rows) {
    const date = row.value.date
    if (!groups.has(date)) groups.set(date, [])
    groups.get(date)!.push(row)
  }
  const yesterday = new Date()
  yesterday.setDate(yesterday.getDate() - 1)
  return Array.from(groups, ([date, group]) => {
    const d = new Date(date + 'T12:00:00')
    const prefix = date === day() ? 'Today, ' : date === day(yesterday) ? 'Yesterday, ' : ''
    return (
      <section key={date} className="journal-day">
        <h2 className="date-label">
          {prefix}
          {displayDate(date)}
          <hr />
        </h2>
        <div className="daily">
          <time dateTime={date}>
            {d.getDate()}
            <small>{d.toLocaleDateString('en-US', { weekday: 'short' })}</small>
          </time>
          <div>
            {group.map((r) => (
              <JournalEntry key={r.value.id} row={r} projects={projects} />
            ))}
          </div>
        </div>
      </section>
    )
  })
}
