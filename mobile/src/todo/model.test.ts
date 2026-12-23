import { describe, expect, it } from 'vitest'
import {
  actionsOf,
  draftProblem,
  editable,
  editRequest,
  grouped,
  joined,
  lineOf,
  markWord,
  projectChoices,
  split,
  startPreset,
  task,
  todoFeedRows,
  todoFeedSubtitle,
  todoHref,
  type Heading,
  type Todo,
  type TodoList
} from './model'

const NOW = Date.parse('2026-12-22T12:00:00Z')
const heading = (more: Partial<Heading> = {}): Heading => ({ id: 'hp:/p/app', name: 'app', machine: 'hp', path: '/p/app', mode: 'human', ...more })
const todo = (more: Partial<Todo> = {}): Todo => ({
  id: 14,
  label: 'TODO-14',
  project: 'hp:/p/app',
  title: 'Fix the login',
  notes: '',
  by: 'you',
  at: '2026-12-22T10:00:00Z',
  order: 0,
  state: 'open',
  gone: false,
  session_ended: false,
  ...more
})
const list = (items: Todo[], projects: Heading[] = [heading()]): TodoList => ({ items, projects, stopped: false })

describe('the list', () => {
  it('groups items by project in the order the server sends, done ones apart', () => {
    const groups = grouped(
      list(
        [
          todo({ id: 1, project: undefined }),
          todo({ id: 2 }),
          todo({ id: 3, state: 'done' }),
          todo({ id: 4, project: 'nas:/p/api' }),
          todo({ id: 5, project: 'hp:/p/old', gone: true })
        ],
        [heading(), heading({ id: 'nas:/p/api', name: 'api', machine: 'nas', path: '/p/api', mode: 'ai' })]
      )
    )
    expect(groups.map((g) => [g.key, g.name, g.open.map((t) => t.id), g.done.map((t) => t.id)])).toEqual([
      ['none', 'No project yet', [1], []],
      ['hp:/p/app', 'app', [2], [3]],
      ['nas:/p/api', 'api', [4], []],
      ['gone', 'No longer a project', [5], []]
    ])
    expect(groups[2].heading?.mode).toBe('ai')
  })

  it('marks a project where the AI works and one that is yours', () => {
    expect(markWord('ai')).toBe('AI')
    expect(markWord('human')).toBe('Human')
  })

  it('opens the To do screen of one server', () => {
    expect(todoHref('a b')).toBe('/todo/a%20b')
  })
})

describe('adding', () => {
  it('takes the first line as the title and the rest as notes', () => {
    expect(split('  Fix the login \nIt fails on Safari.\n\nSee the log.\n')).toEqual({ title: 'Fix the login', notes: 'It fails on Safari.\n\nSee the log.' })
    expect(split('Only a title')).toEqual({ title: 'Only a title', notes: '' })
  })

  it('says what stops an item from being added', () => {
    expect(draftProblem('')).toBe('Write what to do first.')
    expect(draftProblem('\n  \nnotes only')).toBe('The first line is the title. Write it first.')
    expect(draftProblem('x'.repeat(201))).toBe('The title is the first line, up to 200 characters.')
    expect(draftProblem(`Title\n${'n'.repeat(8001)}`)).toBe('Notes are up to 8000 characters.')
    expect(draftProblem(`${'é'.repeat(200)}\n${'n'.repeat(8000)}`)).toBeNull()
  })
})

describe('an item', () => {
  it('says who started it, where, and how long ago', () => {
    const started = todo({ state: 'started', started: { by: 'you', machine: 'hp', session: 'app-2', at: '2026-12-22T10:00:00Z' } })
    expect(lineOf(started, NOW)).toBe('Started by you · session hp/app-2 · 2 h')
    const run = todo({ state: 'started', started: { by: 'dispatch', run: 'r-7', at: '2026-12-22T11:55:00Z' } })
    expect(lineOf(run, NOW)).toBe('Started by Dispatch · run r-7 · 5 min')
    expect(lineOf({ ...run, started: { by: 'ai', run: 'r1', at: '2026-12-22T11:55:00Z' } }, NOW)).toMatch(/^Started by the AI · run r1/)
  })

  it('says the session ended, why a run came back, or that Dispatch added it', () => {
    expect(lineOf(todo({ state: 'started', session_ended: true, started: { by: 'you', machine: 'hp', session: 'a', at: '' } }), NOW)).toBe('The session ended')
    expect(lineOf(todo({ note: 'The run failed at Build', note_run: 'r-3' }), NOW)).toBe('The run failed at Build')
    expect(lineOf(todo({ by: 'dispatch' }), NOW)).toBe('Added by Dispatch')
    expect(lineOf(todo(), NOW)).toBe('')
    expect(lineOf(todo({ state: 'done', done_at: '2026-12-22T09:00:00Z' }), NOW)).toBe('Done 3 h ago')
  })

  it('offers what fits its state', () => {
    expect(actionsOf(todo())).toEqual(['start', 'done'])
    expect(actionsOf(todo({ project: undefined }))).toEqual(['start', 'done'])
    expect(actionsOf(todo({ gone: true }))).toEqual(['done', 'move'])
    expect(actionsOf(todo({ state: 'started', started: { by: 'you', machine: 'hp', session: 'a', at: '' } }))).toEqual(['session', 'done'])
    expect(actionsOf(todo({ state: 'started', gone: true, started: { by: 'you', machine: 'hp', session: 'a', at: '' } }))).toEqual(['session', 'done', 'move'])
    expect(actionsOf(todo({ state: 'started', started: { by: 'you', run: 'r-1', at: '' } }))).toEqual(['done'])
    expect(actionsOf(todo({ state: 'started', session_ended: true, started: { by: 'you', machine: 'hp', session: 'a', at: '' } }))).toEqual(['done', 'again'])
    expect(actionsOf(todo({ state: 'started', gone: true, session_ended: true, started: { by: 'you', machine: 'hp', session: 'a', at: '' } }))).toEqual(['done', 'move'])
    expect(actionsOf(todo({ state: 'done' }))).toEqual(['back'])
    expect(actionsOf(todo({ state: 'done', gone: true }))).toEqual(['back'])
  })

  it('starts a session in its project with its task and its id', () => {
    expect(task(todo({ notes: 'It fails on Safari.' }))).toBe('Fix the login\n\nIt fails on Safari.')
    expect(startPreset('s', todo({ notes: 'It fails on Safari.' }))).toEqual({
      serverId: 's',
      machine: 'hp',
      folder: '/p/app',
      task: 'Fix the login\n\nIt fails on Safari.',
      todo: 14
    })
  })

  it("starts again in its project on that project's machine, wherever its last session ran", () => {
    const ended = todo({ state: 'started', session_ended: true, started: { by: 'you', machine: 'pro', session: 'a', at: '' } })
    expect(startPreset('s', ended)).toMatchObject({ machine: 'hp', folder: '/p/app', todo: 14 })
    expect(startPreset('s', ended, 'nas:/p/api')).toMatchObject({ machine: 'nas', folder: '/p/api', todo: 14 })
  })

  it('starts only in a project, the one picked for an item with none yet', () => {
    expect(startPreset('s', todo({ project: undefined }))).toBeNull()
    expect(startPreset('s', todo({ project: undefined }), 'nas:/p/api')).toMatchObject({ machine: 'nas', folder: '/p/api' })
  })
})

describe('editing', () => {
  it('puts the title on the first line and the notes after it, and reads them back the same', () => {
    const t = todo({ notes: 'It fails on Safari.\n\nSee the log.' })
    expect(joined(t)).toBe('Fix the login\nIt fails on Safari.\n\nSee the log.')
    expect(split(joined(t))).toEqual({ title: 'Fix the login', notes: 'It fails on Safari.\n\nSee the log.' })
    expect(joined(todo({ notes: '' }))).toBe('Fix the login')
    expect(joined(todo({ notes: undefined }))).toBe('Fix the login')
  })

  it('opens on an open or started item, never a done one', () => {
    expect(editable(todo())).toBe(true)
    expect(editable(todo({ gone: true }))).toBe(true)
    expect(editable(todo({ state: 'started', started: { by: 'you', run: 'r-1', at: '' } }))).toBe(true)
    expect(editable(todo({ state: 'done' }))).toBe(false)
  })

  it('offers No project yet and the projects, and keeps a removed project until another is picked', () => {
    const projects = [heading(), heading({ id: 'nas:/p/api', name: 'api', machine: 'nas', path: '/p/api' })]
    const listed = [
      { id: null, label: 'No project yet' },
      { id: 'hp:/p/app', label: 'app', machine: 'hp' },
      { id: 'nas:/p/api', label: 'api', machine: 'nas' }
    ]
    expect(projectChoices(projects)).toEqual(listed)
    expect(projectChoices(projects, 'hp:/p/app')).toEqual(listed)
    expect(projectChoices(projects, 'hp:/p/old')).toEqual([...listed, { id: 'hp:/p/old', label: 'hp:/p/old (no longer a project)' }])
  })

  it('sends the whole title and notes with the project picked, or none', () => {
    const t = todo({ notes: 'It fails on Safari.' })
    expect(editRequest(t, '  Fix the login on Safari \nSince 17.2\n', 'nas:/p/api')).toEqual({ id: 14, title: 'Fix the login on Safari', notes: 'Since 17.2', project: 'nas:/p/api' })
    expect(editRequest(t, joined(t), null)).toEqual({ id: 14, title: 'Fix the login', notes: 'It fails on Safari.', project: null })
    expect(editRequest(t, joined(t), 'hp:/p/app')).toEqual({ id: 14, title: 'Fix the login', notes: 'It fails on Safari.', project: 'hp:/p/app' })
  })

  it('keeps what changed elsewhere while the editor was open, for anything left as it was', () => {
    const opened = todo({ notes: 'It fails on Safari.', project: 'hp:/p/app' })
    const now = todo({ title: 'Fix the login page', notes: 'Since 17.2', project: 'nas:/p/api' })
    const start = { text: joined(opened), project: opened.project ?? null }
    expect(editRequest(now, joined(opened), 'nas:/p/web', start)).toEqual({ id: 14, title: 'Fix the login page', notes: 'Since 17.2', project: 'nas:/p/web' })
    expect(editRequest(now, 'Fix it\nNow', 'hp:/p/app', start)).toEqual({ id: 14, title: 'Fix it', notes: 'Now', project: 'nas:/p/api' })
  })
})

describe('the Feed', () => {
  const servers = [
    { server: { id: 'a', machine: 'mini' }, state: { todos: 0 } },
    { server: { id: 'b', machine: 'hp' }, state: { todos: 3 } },
    { server: { id: 'c', machine: 'old' }, state: {} },
    { server: { id: 'd', machine: 'gone' } }
  ]

  it('shows a To do row for each server that keeps a list, even an empty one', () => {
    expect(todoFeedRows(servers)).toEqual([
      { serverId: 'a', machine: 'mini', open: 0 },
      { serverId: 'b', machine: 'hp', open: 3 }
    ])
  })

  it('says how many are open, and which server when there are several', () => {
    expect(todoFeedSubtitle({ serverId: 'a', machine: 'mini', open: 0 }, 1)).toBe('Nothing to do yet')
    expect(todoFeedSubtitle({ serverId: 'a', machine: 'mini', open: 1 }, 1)).toBe('1 open item')
    expect(todoFeedSubtitle({ serverId: 'b', machine: 'hp', open: 3 }, 2)).toBe('3 open items · hp')
  })
})
