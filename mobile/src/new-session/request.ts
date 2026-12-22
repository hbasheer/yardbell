import type { ServerSession } from '../state/views'
import { projectOf } from '../state/views'

export type BranchChoice =
  | { kind: 'stay' }
  | { kind: 'existing'; name: string }
  | { kind: 'new'; name: string; base: string }

export type NewSessionChoice = {
  machine: string
  path: string
  agent: string
  branch: BranchChoice
  task?: string
  todo?: number
}

export type NewSessionBody = {
  machine: string
  path: string
  agent: string
  resume: false
  wait: false
  branch?: string
  new_branch?: true
  base?: string
  prompt?: string
  todo?: number
}

export type Listing = {
  path: string
  git: boolean
  branch: string
  linked: boolean
  entries: { name: string; git: boolean; branch: string }[]
  recent: string[]
}

export type Branches = {
  current: string
  default_base: string
  local: string[]
  remote: string[]
  worktrees: Record<string, string>
}

export type NewSessionOpen = { serverId?: string; machine?: string; folder?: string; task?: string; todo?: number }

export type Started = {
  machine: string
  name: string
  path: string
  created: boolean
  repo: string
  setup?: { ok?: boolean }
}

export const START_TIMEOUT_MS = 120_000

export function setupWarning(started: Started): string | null {
  return started.setup && started.setup.ok === false ? 'The worktree setup failed. The agent started anyway.' : null
}

export function startingNote(branch: BranchChoice): string {
  return branch.kind === 'new'
    ? 'Creating the branch and running setup can take a minute.'
    : 'Starting the agent. This can take a few seconds.'
}

export function makeGate() {
  let busy = false
  return {
    enter(): boolean {
      if (busy) return false
      busy = true
      return true
    },
    leave(): void {
      busy = false
    }
  }
}

export function isValidBranchName(name: string): boolean {
  return /^[A-Za-z0-9][A-Za-z0-9._/-]*$/.test(name) && !name.includes('..')
}

export function buildNewSessionBody(choice: NewSessionChoice): NewSessionBody {
  const body: NewSessionBody = {
    machine: choice.machine,
    path: choice.path,
    agent: choice.agent,
    resume: false,
    wait: false
  }
  if (choice.branch.kind === 'existing') body.branch = choice.branch.name
  if (choice.branch.kind === 'new') {
    body.branch = choice.branch.name
    body.new_branch = true
    body.base = choice.branch.base
  }
  const task = choice.task?.trim()
  if (task) body.prompt = task
  if (choice.todo !== undefined) body.todo = choice.todo
  return body
}

// A To do item belongs to its project's machine, so its start never quietly moves to another one.
export function awayMachine(request: NewSessionOpen, up: string[]): string | null {
  return request.todo !== undefined && request.machine && !up.includes(request.machine) ? request.machine : null
}

// A To do id names an item only on the server whose list it came from.
export function todoMachines<T extends { serverId: string }>(options: T[], request: NewSessionOpen): T[] {
  return request.todo !== undefined && request.serverId ? options.filter((option) => option.serverId === request.serverId) : options
}

export function todoFor(request: NewSessionOpen, target: { serverId: string } | null): number | undefined {
  return target && target.serverId === request.serverId ? request.todo : undefined
}

export function startBlocker(choice: Partial<NewSessionChoice>): string | null {
  if (!choice.machine) return 'Pick a machine'
  if (!choice.path) return 'Pick a folder'
  if (!choice.agent) return 'Pick an agent'
  if (choice.branch?.kind === 'new') {
    if (!choice.branch.name) return 'Name the new branch'
    if (!isValidBranchName(choice.branch.name)) return 'Branch names use letters, digits, dots, dashes and slashes'
    if (!choice.branch.base) return 'Pick a base branch'
  }
  return null
}

export function folderLabel(path: string): string {
  const parts = path.replace(/\/+$/, '').split('/').filter(Boolean)
  return parts.length ? parts[parts.length - 1] : path || '/'
}

export function parentPath(path: string): string | null {
  const parts = path.replace(/\/+$/, '').split('/').filter(Boolean)
  if (parts.length === 0) return null
  return `/${parts.slice(0, -1).join('/')}`
}

export function joinPath(base: string, name: string): string {
  return `${base.replace(/\/+$/, '')}/${name}`
}

export function projectFolders(sessions: ServerSession[], machine: string): string[] {
  const seen = new Set<string>()
  const paths: string[] = []
  for (const session of sessions) {
    if (session.machine !== machine) continue
    const { path } = projectOf(session)
    if (!path.startsWith('/') || seen.has(path)) continue
    seen.add(path)
    paths.push(path)
  }
  return paths.sort((a, b) => folderLabel(a).localeCompare(folderLabel(b)))
}
