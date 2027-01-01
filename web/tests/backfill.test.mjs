import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import {
  pendingApprovalsForAccount,
  approvedNotes,
  canImport,
  extraEvidence,
  visibleCandidates,
} from '../src/backfillModel.ts'

const fixture = JSON.parse(readFileSync(new URL('../../crates/brago-core/fixtures/backfill.json', import.meta.url)))
const sources = fixture.sources.map((s, i) => ({ ...s, id: String(i) }))
const payment = {
  ...fixture.candidate,
  action: 'enrich',
  target_entry: 'entry-1',
  draft: {
    ...fixture.candidate.draft,
    source_refs: sources.map((s) => s.id),
    evidence: sources
      .filter((s) => s.provider !== 'linear')
      .map((s) => ({ url: s.url, source_ref: s.id })),
  },
}
const session = { sources, candidates: [payment], results: [] }

test('source filtering includes references that are not selected as evidence', () => {
  assert.deepEqual(visibleCandidates(session, 'enrich', '2025-03', 'payments', 'linear'), [payment])
  assert.deepEqual(visibleCandidates(session, 'create', '', '', ''), [])
  assert.deepEqual(visibleCandidates(session, '', '2025-12', '', ''), [])
  assert.deepEqual(visibleCandidates(session, '', '', 'platform', ''), [])
  assert.deepEqual(visibleCandidates(session, '', '', '', 'calendar'), [])
})

test('proposal summary counts only new evidence and recognizes legacy link matches', () => {
  const rows = [
    {
      value: { id: 'entry-1', evidence: [{ url: sources[0].url }, { source_ref: sources[1].id }] },
    },
  ]
  assert.deepEqual(extraEvidence(payment, rows), payment.draft.evidence.slice(2))
  assert.equal(extraEvidence(payment, []).length, 4)
})

test('bulk selection excludes unresolved, skipped and terminal candidates', () => {
  assert.ok(canImport(session, payment))
  for (const action of ['review', 'skip', 'enrich']) {
    assert.equal(canImport(session, { ...payment, action, target_entry: null }), false)
  }
  for (const status of ['created', 'enriched', 'undone', 'protected', 'failed', 'conflict']) {
    const s = { ...session, results: [{ key: payment.key, status }] }
    assert.equal(canImport(s, payment), status === 'failed' || status === 'conflict')
  }
})

test('only count approved notes for the same active person in the current scan', () => {
  const activity = { key: 'a', account_keys: ['github', 'slack', 'other'] }
  const approved = {
    a: [
      { index: 0, person: 'maya' },
      { index: 1, person: 'alex' },
      { index: 2, person: 'jules' },
    ],
  }
  const accounts = {
    github: { matched: 'maya' },
    slack: { matched: 'alex', ignored: true },
    other: { matched: 'sam' },
  }
  assert.deepEqual(approvedNotes({ accounts, approved }, activity), [approved.a[0]])
  assert.deepEqual(approvedNotes({}, activity), [])
})

test('enriching an existing source needs an approved contribution', () => {
  const activity = { ...payment, notes_only: true, account_keys: ['github'] }
  const scan = { ...session, accounts: { github: { matched: 'maya' } } }
  assert.equal(canImport(scan, activity), false)
  assert.equal(
    canImport({ ...scan, approved: { [activity.key]: [{ index: 0, person: 'maya' }] } }, activity),
    true,
  )
})

test('account change warning counts only affected pending approvals', () => {
  const activity = { ...payment, key: 'open', account_keys: ['github', 'slack'] }
  const scan = {
    candidates: [activity, { ...activity, key: 'done' }],
    approved: { open: [{ index: 0 }, { index: 1 }], done: [{ index: 0 }] },
    results: [{ key: 'done', status: 'imported' }],
  }
  assert.equal(pendingApprovalsForAccount(scan, 'github'), 1)
  assert.equal(pendingApprovalsForAccount(scan, 'unknown'), 0)
})
