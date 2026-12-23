import type { NewSessionOpen } from '../new-session/request'
import { ago } from '../pipelines/model'

export type By = 'you' | 'dispatch'
export type Mode = 'human' | 'ai'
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
export type Action = 'start' | 'again' | 'session' | 'done' | 'move' | 'back'
export type TodoEdit = { id: number; title: string; notes: string; project: string | null }
export type ProjectChoice = { id: string | null; label: string; machine?: string }

export const NO_PROJECT = 'none'
export const GONE = 'gone'
const TITLE_MAX = 200
const NOTES_MAX = 8000

export const todoHref = (serverId: string) => `/todo/${encodeURIComponent(serverId)}`

const keyOf = (t: Todo) => (t.gone ? GONE : (t.project ?? NO_PROJECT))
const NAMES: Record<string, string> = { [NO_PROJECT]: 'No project yet', [GONE]: 'No longer a project' }

// The server sends the items in the screen's order: No project yet, the projects, then removed ones.
export function grouped(list: TodoList): Group[] {
  const groups = new Map<string, Group>()
  for (const t of list.items) {
    const key = keyOf(t)
    let group = groups.get(key)
    if (!group) {
      const heading = list.projects.find((h) => h.id === key)
      group = { key, heading, gone: key === GONE, name: heading?.name ?? NAMES[key] ?? key, open: [], done: [] }
      groups.set(key, group)
    }
    if (t.state === 'done') group.done.push(t)
    else group.open.push(t)
  }
  return [...groups.values()]
}

export const markWord = (mode: Mode) => (mode === 'ai' ? 'AI' : 'Human')

export function split(text: string): { title: string; notes: string } {
  const [first, ...rest] = text.split('\n')
  return { title: first.trim(), notes: rest.join('\n').trim() }
}

const characters = (text: string) => [...text].length

export function draftProblem(text: string): string | null {
  if (!text.trim()) return 'Write what to do first.'
  const { title, notes } = split(text)
  if (!title) return 'The first line is the title. Write it first.'
  if (characters(title) > TITLE_MAX) return `The title is the first line, up to ${TITLE_MAX} characters.`
  if (characters(notes) > NOTES_MAX) return `Notes are up to ${NOTES_MAX} characters.`
  return null
}

export const joined = (t: Todo) => (t.notes ? `${t.title}\n${t.notes}` : t.title)

export const editable = (t: Todo) => t.state !== 'done'

export function projectChoices(projects: Heading[], kept?: string): ProjectChoice[] {
  const choices: ProjectChoice[] = [{ id: null, label: NAMES[NO_PROJECT] }, ...projects.map((h) => ({ id: h.id, label: h.name, machine: h.machine }))]
  return kept && !projects.some((h) => h.id === kept) ? [...choices, { id: kept, label: `${kept} (no longer a project)` }] : choices
}

export type Opened = { text: string; project: string | null }

export function editRequest(t: Todo, text: string, project: string | null, opened?: Opened): TodoEdit {
  const words = opened && text === opened.text ? { title: t.title, notes: t.notes ?? '' } : split(text)
  const place = opened && project === opened.project ? (t.project ?? null) : project
  return { id: t.id, ...words, project: place }
}

export const task = (t: Todo) => (t.notes ? `${t.title}\n\n${t.notes}` : t.title)

export function placeOf(project?: string): { machine: string; path: string } | null {
  const at = project?.indexOf(':') ?? -1
  return project && at > 0 ? { machine: project.slice(0, at), path: project.slice(at + 1) } : null
}

const STARTED_BY: Record<Starter, string> = { you: 'Started by you', dispatch: 'Started by Dispatch', ai: 'Started by the AI' }

export function lineOf(t: Todo, now = Date.now()): string {
  if (t.state === 'done') {
    const when = ago(t.done_at, now)
    return when === 'just now' || !when ? `Done ${when}`.trim() : `Done ${when} ago`
  }
  if (t.session_ended) return 'The session ended'
  const s = t.started
  if (t.state === 'started' && s) {
    const parts = [STARTED_BY[s.by] ?? STARTED_BY.you]
    if (s.session && s.machine) parts.push(`session ${s.machine}/${s.session}`)
    if (s.run) parts.push(`run ${s.run}`)
    parts.push(ago(s.at, now))
    return parts.filter(Boolean).join(' · ')
  }
  if (t.note) return t.note
  return t.by === 'dispatch' ? 'Added by Dispatch' : ''
}

export function actionsOf(t: Todo): Action[] {
  if (t.state === 'done') return ['back']
  if (t.session_ended) return t.gone ? ['done', 'move'] : ['done', 'again']
  if (t.state === 'started') {
    const actions: Action[] = t.started?.session && t.started.machine ? ['session', 'done'] : ['done']
    return t.gone ? [...actions, 'move'] : actions
  }
  return t.gone ? ['done', 'move'] : ['start', 'done']
}

export function startPreset(serverId: string, t: Todo, project = t.project): NewSessionOpen | null {
  const place = placeOf(project)
  if (!place) return null
  return { serverId, machine: place.machine, folder: place.path, task: task(t), todo: t.id }
}

export type FeedTodoRow = { serverId: string; machine: string; open: number }

// A server that keeps a list always sends the count, so an empty list can still be opened to add the first item.
export function todoFeedRows(servers: { server: { id: string; machine: string }; state?: { todos?: number } }[]): FeedTodoRow[] {
  return servers.flatMap(({ server, state }) => (typeof state?.todos === 'number' ? [{ serverId: server.id, machine: server.machine, open: state.todos }] : []))
}

export function todoFeedSubtitle(row: FeedTodoRow, serverCount: number): string {
  const text = row.open === 0 ? 'Nothing to do yet' : row.open === 1 ? '1 open item' : `${row.open} open items`
  return serverCount > 1 ? `${text} · ${row.machine}` : text
}
