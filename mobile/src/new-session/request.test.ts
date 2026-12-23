import { describe, expect, it } from 'vitest'
import type { ServerSession } from '../state/views'
import {
  awayMachine,
  buildNewSessionBody,
  folderLabel,
  isValidBranchName,
  makeGate,
  setupWarning,
  startingNote,
  joinPath,
  parentPath,
  projectFolders,
  startBlocker,
  todoFor,
  todoMachines
} from './request'

const base = { machine: 'hp', path: '/home/dev/Projects/yardbell', agent: 'claude' }

describe('buildNewSessionBody', () => {
  it('stays on the current branch with no branch fields', () => {
    expect(buildNewSessionBody({ ...base, branch: { kind: 'stay' } })).toEqual({
      machine: 'hp',
      path: '/home/dev/Projects/yardbell',
      agent: 'claude',
      resume: false,
      wait: false
    })
  })

  it('picks an existing branch', () => {
    const body = buildNewSessionBody({ ...base, branch: { kind: 'existing', name: 'feature/x' } })
    expect(body.branch).toBe('feature/x')
    expect(body.new_branch).toBeUndefined()
    expect(body.base).toBeUndefined()
  })

  it('makes a new branch from a base', () => {
    const body = buildNewSessionBody({ ...base, branch: { kind: 'new', name: 'fix-it', base: 'main' } })
    expect(body).toMatchObject({ branch: 'fix-it', new_branch: true, base: 'main', resume: false })
  })

  it('sends a task as the prompt and the To do item it starts', () => {
    const body = buildNewSessionBody({ ...base, branch: { kind: 'stay' }, task: '  Fix the login\n\nOn Safari.  ', todo: 14 })
    expect(body).toMatchObject({ prompt: 'Fix the login\n\nOn Safari.', todo: 14, resume: false })
  })

  it('leaves out a blank task and a missing item', () => {
    const body = buildNewSessionBody({ ...base, branch: { kind: 'stay' }, task: '  \n ' })
    expect('prompt' in body).toBe(false)
    expect('todo' in body).toBe(false)
  })

  it('uses the folder from a preset as the path', () => {
    const body = buildNewSessionBody({ ...base, path: '/srv/app', branch: { kind: 'stay' } })
    expect(body.path).toBe('/srv/app')
  })
})

describe('startBlocker', () => {
  it('asks for what is missing, in order', () => {
    expect(startBlocker({})).toBe('Pick a machine')
    expect(startBlocker({ machine: 'hp' })).toBe('Pick a folder')
    expect(startBlocker({ machine: 'hp', path: '/a' })).toBe('Pick an agent')
  })

  it('checks a new branch', () => {
    const choice = { ...base, branch: { kind: 'new' as const, name: '', base: 'main' } }
    expect(startBlocker(choice)).toBe('Name the new branch')
    expect(startBlocker({ ...choice, branch: { kind: 'new', name: 'a..b', base: 'main' } })).toMatch(/Branch names/)
    expect(startBlocker({ ...choice, branch: { kind: 'new', name: 'ok', base: '' } })).toBe('Pick a base branch')
    expect(startBlocker({ ...choice, branch: { kind: 'new', name: 'ok', base: 'main' } })).toBeNull()
  })

  it('lets a complete choice start', () => {
    expect(startBlocker({ ...base, branch: { kind: 'stay' } })).toBeNull()
  })
})

describe('awayMachine', () => {
  it('names the machine of a To do item that is not reached, so the start does not move to another', () => {
    expect(awayMachine({ machine: 'pro', todo: 3 }, ['hp'])).toBe('pro')
    expect(awayMachine({ machine: 'hp', todo: 3 }, ['hp'])).toBeNull()
    expect(awayMachine({ machine: 'pro' }, ['hp'])).toBeNull()
    expect(awayMachine({ todo: 3 }, ['hp'])).toBeNull()
  })
})

describe('a To do start', () => {
  const options = [
    { serverId: 'a', machine: 'hp' },
    { serverId: 'a', machine: 'pro' },
    { serverId: 'b', machine: 'hp' }
  ]

  it('offers only the machines of the server the item is on', () => {
    expect(todoMachines(options, { serverId: 'a', todo: 14 })).toEqual(options.slice(0, 2))
    expect(todoMachines(options, { serverId: 'a' })).toEqual(options)
    expect(todoMachines(options, {})).toEqual(options)
  })

  it('sends the item only to the server it is on', () => {
    expect(todoFor({ serverId: 'a', todo: 14 }, { serverId: 'a' })).toBe(14)
    expect(todoFor({ serverId: 'a', todo: 14 }, { serverId: 'b' })).toBeUndefined()
    expect(todoFor({ serverId: 'a', todo: 14 }, null)).toBeUndefined()
    expect(todoFor({ serverId: 'a' }, { serverId: 'a' })).toBeUndefined()
  })
})

describe('paths', () => {
  it('validates branch names', () => {
    expect(isValidBranchName('feature/x_1.2')).toBe(true)
    expect(isValidBranchName('-bad')).toBe(false)
    expect(isValidBranchName('a b')).toBe(false)
  })

  it('labels, joins and climbs', () => {
    expect(folderLabel('/a/b/')).toBe('b')
    expect(folderLabel('/')).toBe('/')
    expect(joinPath('/a/', 'b')).toBe('/a/b')
    expect(parentPath('/a/b')).toBe('/a')
    expect(parentPath('/a')).toBe('/')
    expect(parentPath('/')).toBeNull()
  })
})

describe('projectFolders', () => {
  const session = (machine: string, path: string): ServerSession =>
    ({ id: `${machine}${path}`, serverId: 's', machine, path, folder: folderLabel(path), agent: 'claude', branch: 'main', activity: 'idle', attachable: true, tmux: null, stale: false }) as ServerSession

  it('lists each project of the machine once, sorted', () => {
    const sessions = [
      session('hp', '/p/zeta'),
      session('hp', '/p/alpha'),
      session('hp', '/p/alpha'),
      session('hp', '/p/alpha-worktrees/x'),
      session('nas', '/p/other')
    ]
    expect(projectFolders(sessions, 'hp')).toEqual(['/p/alpha', '/p/zeta'])
  })
})

describe('start guards', () => {
  it('lets only one start through until it leaves', () => {
    const gate = makeGate()
    expect(gate.enter()).toBe(true)
    expect(gate.enter()).toBe(false)
    gate.leave()
    expect(gate.enter()).toBe(true)
  })

  it('warns only when setup reported a failure', () => {
    const started = { machine: 'hp', name: 'a-1', path: '/a', created: true, repo: '/a' }
    expect(setupWarning(started)).toBeNull()
    expect(setupWarning({ ...started, setup: { ok: true } })).toBeNull()
    expect(setupWarning({ ...started, setup: { ok: false } })).toMatch(/setup failed/)
  })

  it('says a new branch can take a minute', () => {
    expect(startingNote({ kind: 'new', name: 'x', base: 'main' })).toMatch(/take a minute/)
    expect(startingNote({ kind: 'stay' })).not.toMatch(/minute/)
  })
})
