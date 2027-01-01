import test from 'node:test'
import assert from 'node:assert/strict'
import {
  clearFilters,
  contribution,
  reportEligible,
  matchesPerson,
  day,
  monthAt,
  editorText,
  exportPolicy,
  filterRows,
  overlaps,
  pending,
  projectList,
  rawText,
  safeURL,
  split,
} from '../src/model.ts'

const entry = {
  status: 'confirmed',
  projects: ['backend', 'app'],
  created_by: { type: 'human' },
  date: '2026-05-10',
  end_date: '2026-05-14',
  evidence: [],
  tags: ['release'],
  content: 'Shipped beta',
}

test('dates use the local day and work spans include both boundaries', () => {
  assert.equal(day(new Date(2026, 3, 4, 0, 10)), '2026-04-04')
  assert.equal(overlaps(entry, '2026-05-14', ''), true)
  assert.equal(overlaps(entry, '', '2026-05-10'), true)
  assert.equal(overlaps(entry, '2026-05-15', ''), false)
})
test('inbox includes unreviewed evidence unless the entry is dismissed', () => {
  const needsReview = { ...entry, evidence: [{ status: 'unreviewed' }] }
  assert.equal(pending(needsReview), true)
  assert.equal(pending({ ...needsReview, status: 'dismissed' }), false)
  assert.equal(pending({ ...entry, status: 'unreviewed' }), true)
  assert.equal(pending(entry), false)
})
test('implicit projects never replace authored metadata', () => {
  const backend = { id: 'backend', name: 'Backend' }
  const projects = projectList({ projects: [backend], entries: [{ value: entry }] })
  assert.deepEqual(
    projects.map((p) => p.id),
    ['app', 'backend'],
  )
  assert.equal(projects[1], backend)
  assert.deepEqual(split(' app,,backend,app'), ['app', 'backend'])
})
test('search combines case-insensitive text and exact project, tag and status filters', () => {
  const rows = [{ value: { ...entry, status: 'dismissed' } }, { value: entry }]
  const filters = { ...clearFilters, project: 'backend', tag: 'release', query: 'BETA' }
  assert.deepEqual(filterRows(rows, 'Timeline', filters), [rows[1]])
  assert.deepEqual(filterRows(rows, 'Timeline', { ...filters, status: 'dismissed' }), [rows[0]])
  assert.deepEqual(filterRows(rows, 'Highlights', filters), [])
  assert.deepEqual(filterRows(rows, 'Timeline', { ...filters, tag: 'rel' }), [])
})
test('readable citation labels preserve canonical IDs and unknown references', () => {
  const id = '6cb3cf41-1352-45ea-97ee-bdad57c63d2b'
  const report = { citations: [{ id }], content: 'One[^' + id + '] and two[^' + id + '] [^other]' }
  const text = editorText(report)
  assert.equal(text, 'One[^1] and two[^1] [^other]')
  assert.equal(rawText(report, text), report.content)
  assert.equal(rawText(report, '[^2]'), '[^2]')
})
test('untrusted Markdown evidence can only link out to HTTP(S)', () => {
  for (const bad of [
    'javascript:alert(1)',
    'data:text/html,demo',
    'file:///etc/passwd',
    '//example.org',
  ])
    assert.equal(safeURL(bad), undefined)
  assert.equal(safeURL('https://example.org'), 'https://example.org')
})

test('calendar weeks start on Monday and month navigation avoids end-of-month overflow', () => {
  const leap = monthAt('2024-01-31', 1)
  assert.equal(leap.from, '2024-02-01')
  assert.equal(leap.to, '2024-02-29')
  assert.equal(leap.days.length, 29)
  assert.equal(leap.leading, 3)
  assert.equal(monthAt('2026-01-01', -1).from, '2025-12-01')
  assert.equal(monthAt('2026-12-31', 1).to, '2027-01-31')
  assert.equal(monthAt('2026-06-14').leading, 0)
})

test('legacy image grants distinguish captions from whole images', () => {
  const image = { kind: 'image', export: 'embed' }
  assert.equal(exportPolicy(image), 'image')
  assert.equal(exportPolicy({ ...image, excerpt: 'caption' }), 'excerpt')
  assert.equal(exportPolicy({ ...image, excerpt: 'caption', export: 'image' }), 'image')
  assert.equal(exportPolicy({ kind: 'text', export: 'embed' }), 'excerpt')
})

test('one teammate is searchable by alias, secondary address, account or handle', () => {
  const p = {
    name: 'Maya Chen',
    aliases: ['MC'],
    identities: [
      { value: 'maya@example.org', handle: '', workspace: '' },
      { value: 'm@example.net', handle: '', workspace: '' },
      { value: 'U123', handle: 'm.chen', workspace: 'T123' },
    ],
  }
  for (const query of ['mc', 'M@example.net', '@M.Chen', 'u123', 'Maya']) {
    assert.equal(matchesPerson(p, query), true)
  }
  assert.equal(matchesPerson(p, 'alex'), false)
  assert.equal(contribution(entry, 'maya'), undefined)
  const shared = {
    ...entry,
    collaborators: [
      { person: 'alex', contribution: 'Alex led rollout' },
      { person: 'maya', contribution: ' Maya reviewed it. ' },
    ],
  }
  assert.equal(contribution(shared, 'maya'), 'Maya reviewed it.')
})

test('peer review requires a confirmed entry with a note for the selected teammate', () => {
  const shared = {
    ...entry,
    collaborators: [
      { person: 'maya', contribution: 'Reviewed launch plan' },
      { person: 'tom', contribution: '  ' },
    ],
  }
  assert.equal(reportEligible(entry), true)
  assert.equal(reportEligible(shared, 'maya'), true)
  assert.equal(reportEligible(shared, 'tom'), false)
  assert.equal(reportEligible(shared, 'jamie'), false)
  assert.equal(reportEligible({ ...shared, status: 'unreviewed' }, 'maya'), false)
})
