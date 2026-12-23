import { ago } from '@/pipelines/model'
import type { Mode } from '@/lib/state'

export type By = 'you' | 'dispatch'
export type Starter = By | 'ai'
export type Started = { by: Starter; session?: string; machine?: string; run?: string; at: string }
export type Todo = {
  id: number
  label: string
  project?: string
  title: string
  notes?: string
  by: By
  at: string
  order: number
  state: 'open' | 'started' | 'done'
  started?: Started
  note?: string
  note_run?: string
  done_at?: string
  gone: boolean
  session_ended: boolean
  pipeline?: string
}
export type Heading = { id: string; name: string; machine: string; path: string; mode: Mode }
export type TodoList = { items: Todo[]; projects: Heading[]; stopped: boolean }
export type Group = { key: string; name: string; heading?: Heading; gone: boolean; open: Todo[]; done: Todo[] }

export const NO_PROJECT = 'none'
export const GONE = 'gone'

const keyOf = (t: Todo) => (t.gone ? GONE : (t.project ?? NO_PROJECT))
const NAMES: Record<string, string> = { [NO_PROJECT]: 'No project yet', [GONE]: 'No longer a project' }

// The server sends the items in the page's order: No project yet, the projects, then removed ones.
export function grouped(list: TodoList, also?: string | null): Group[] {
  const groups = new Map<string, Group>()
  const make = (key: string): Group => {
    const heading = list.projects.find((h) => h.id === key)
    return { key, heading, gone: key === GONE, name: heading?.name ?? NAMES[key] ?? key, open: [], done: [] }
  }
  const at = (key: string) => groups.get(key) ?? groups.set(key, make(key)).get(key)!
  for (const t of list.items) {
    const g = at(keyOf(t))
    if (t.state === 'done') g.done.push(t)
    else g.open.push(t)
  }
  if (also && !groups.has(also) && list.projects.some((h) => h.id === also)) groups.set(also, make(also))
  const rank = (g: Group) => (g.key === NO_PROJECT ? -1 : g.heading ? list.projects.indexOf(g.heading) : list.projects.length)
  return [...groups.values()].sort((a, b) => rank(a) - rank(b))
}

export function split(text: string): { title: string; notes: string } {
  const [first, ...rest] = text.split('\n')
  return { title: first.trim(), notes: rest.join('\n').trim() }
}

export const joined = (t: Todo) => (t.notes ? `${t.title}\n${t.notes}` : t.title)

export const task = (t: Todo) => (t.notes ? `${t.title}\n\n${t.notes}` : t.title)

export function placeOf(project?: string): { machine: string; path: string } | null {
  const at = project?.indexOf(':') ?? -1
  return project && at > 0 ? { machine: project.slice(0, at), path: project.slice(at + 1) } : null
}

export function doneAgo(stamp?: string) {
  const when = ago(stamp)
  return when === 'just now' || !when ? `Done ${when}`.trim() : `Done ${when} ago`
}

export const runHref = (pipeline: string, run: string) => `/pipeline?p=${encodeURIComponent(pipeline)}&run=${encodeURIComponent(run)}&tab=runs`

const STARTED_BY: Record<Starter, string> = { you: 'Started by you', dispatch: 'Started by Dispatch', ai: 'Started by the AI' }

export const startedBy = (s: Started) => STARTED_BY[s.by] ?? STARTED_BY.you
