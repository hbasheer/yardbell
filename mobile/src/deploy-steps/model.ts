import { ServerError } from '../api/client'
import type { DispatchEvent } from '../dispatch/types'

export type When = 'before' | 'after'
export type Status = 'suggested' | 'open' | 'done' | 'dropped'
export type Origin =
  | { kind: 'session'; machine: string; name: string }
  | { kind: 'run'; id: string; step: string }
  | { kind: 'commit'; sha: string }
  | { kind: 'change'; file: string; line: number }
  | { kind: 'dispatch' }
  | { kind: 'you' }
  | { kind: 'client' }
export type Step = {
  id: string
  text: string
  command: string
  when: When
  acts_on: string
  from: Origin
  status: Status
  was?: Status | null
  kept: boolean
  unlisted: boolean
  masked: boolean
  head: string
  added: string
  changed: string
  ticked: string
}
export type Work = { ticket: string; title: string; repo: string; branch: string; on_default: boolean }
export type Stage = 'working' | 'waiting' | 'due' | 'set_aside'
export type DeployList = {
  id: string
  key: { kind: 'pull'; url: string } | { kind: 'session'; machine: string; path: string; branch: string } | { kind: 'run'; id: string } | { kind: 'ticket'; id: string }
  work: Work
  session_ended: string
  merged: string
  closed: string
  changed: string
  steps: Step[]
  stage: Stage
  stage_label: string
  open: number
  before: number
  suggested: number
  done: number
  all: number
}
export type StepCounts = { list: string; open: number; before: number; suggested: number; done: number }
export type SessionCounts = StepCounts & { machine: string; name: string }
export type ShippedSteps = { list: string; done: number; all: number; suggested: number; open: { text: string; when: When }[] }
export type DeletedStep = { id: string; text: string; when: When; deleted: string; list: string; work: Work }
export type DeployTab = { tickets: { ticket: string; lists: DeployList[] }[]; done: DeployList[]; deleted?: DeletedStep[]; trouble: string | null }
export type Target = { list: string } | { machine: string; name: string } | { ticket: string }

export function stepsLine(c?: StepCounts | null): string | null {
  if (!c) return null
  const suggested = c.suggested ? `${c.suggested} suggested` : ''
  if (!c.open) return suggested ? `Deploy steps: ${suggested}` : null
  const before = c.before ? ` (${c.before} before the deploy)` : ''
  return `Deploy steps: ${c.open}${before}${suggested && `, ${suggested}`}`
}

export const shippedSteps = (s?: ShippedSteps | null) => (s ? `Deploy steps: ${s.done} of ${s.all} done` : null)

const RANK: Record<string, number> = { 'open:before': 0, 'open:after': 1, 'suggested:before': 2, 'suggested:after': 3 }

export function ordered(steps: Step[]): { todo: Step[]; done: Step[] } {
  const todo = steps.filter((s) => `${s.status}:${s.when}` in RANK)
  todo.sort((a, b) => RANK[`${a.status}:${a.when}`] - RANK[`${b.status}:${b.when}`])
  return { todo, done: steps.filter((s) => s.status === 'done' || s.status === 'dropped') }
}

export function cut(steps: Step[], limit?: number): { shown: Step[]; more: string | null } {
  if (!limit || steps.length <= limit) return { shown: steps, more: null }
  return { shown: steps.slice(0, limit), more: `and ${steps.length - limit} more` }
}

export function fromWords(from: Origin): string {
  switch (from.kind) {
    case 'session':
      return `from ${from.name} on ${from.machine}`
    case 'run':
      return 'from a pipeline run'
    case 'commit':
      return `from commit ${from.sha}`
    case 'change':
      return `from ${from.file}:${from.line}`
    case 'dispatch':
      return 'from Dispatch'
    case 'you':
      return 'added by you'
    default:
      return 'from an outside tool'
  }
}

export function workTitle(work: Work): string {
  const named = [work.ticket, work.title].filter(Boolean).join(' ')
  return named || work.branch || 'Deploy steps'
}

export const listTitle = (list: DeployList) => workTitle(list.work)

export const pullOf = (list: DeployList) => (list.key.kind === 'pull' ? list.key.url : '')

type Session = { machine?: string; name?: string }

// A session can have several cards, and its list shows on the newest of them.
export function stepsOnCard(events: DispatchEvent[], all: SessionCounts[], index: number, { machine, name }: Session): SessionCounts | undefined {
  const is = (x: Session) => x.machine === machine && x.name === name
  const counts = all.find(is)
  if (!counts) return undefined
  const newest = events.reduce((at, event, i) => (event.role === 'session' && is(event) ? i : at), -1)
  return newest === index ? counts : undefined
}

export const failureText = (error: unknown) => (error instanceof ServerError && !error.unexplained ? error.message : 'That could not be saved. Try again.')

export const readFailureText = (error: unknown) => (error instanceof Error && error.message ? error.message : 'The deploy steps could not be read. Try again.')
