import { createContext, useContext } from 'react'
import type { Row, State } from './model'

export function endpoint(workspace: string, path: string, params: Record<string, string> = {}) {
  return (
    '/api/v1/' +
    path +
    '?' +
    new URLSearchParams({ ...params, ...(workspace ? { workspace } : {}) })
  )
}
export async function api<T>(
  workspace: string,
  path: string,
  body?: unknown,
  params?: Record<string, string>,
): Promise<T> {
  const response = await fetch(endpoint(workspace, path, params), {
    cache: 'no-store',
    ...(body !== undefined
      ? {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', 'X-Brago': '1' },
          body: JSON.stringify(body),
        }
      : {}),
  })
  const payload = await response.text()
  let value
  try {
    value = payload ? JSON.parse(payload) : {}
  } catch {
    throw new Error('Unexpected server response. Check that Brago is running.')
  }
  if (!response.ok) {
    if (path === 'people' && response.status === 400)
      throw new Error(
        'Check the name and accounts. Each email, GitHub ID or Slack member ID can only be linked once per workspace.',
      )
    if (response.status === 412 || value?.error?.code === 'CONFLICT')
      throw new Error('The file changed. Reopen it and check the latest version before saving.')
    throw new Error(
      value?.error?.message || value?.error?.code || 'Request failed (' + response.status + ')',
    )
  }
  return value
}

export interface Journal {
  state: State
  busy: boolean
  run: (work: () => Promise<void>, notice?: string) => Promise<void>
  update: (row: Row, action: string, params?: Record<string, unknown>) => Promise<void>
  open: (id: string) => void
}
export const Context = createContext<Journal | null>(null)
export function useJournal() {
  const context = useContext(Context)
  if (!context) throw new Error('Missing workspace')
  return context
}
