import { plural } from '@/dashboard/model'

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
export type DeployTab = { tickets: { ticket: string; lists: DeployList[] }[]; done: DeployList[]; deleted: DeletedStep[]; trouble: string | null }
export type Target = { list: string } | { machine: string; name: string } | { ticket: string }

export function deployLine(c?: StepCounts | null): string {
  if (!c) return ''
  const suggested = c.suggested ? `${c.suggested} suggested` : ''
  if (!c.open) return suggested && `Deploy steps: ${suggested}`
  const before = c.before ? ` (${c.before} before the deploy)` : ''
  return `Deploy steps: ${c.open}${before}${suggested && `, ${suggested}`}`
}

export function deployMark(c?: StepCounts | null): { word: string; tone: string; title: string } | null {
  const waiting = c ? c.open + c.suggested : 0
  if (!c || !waiting) return null
  return { word: plural(waiting, 'deploy step'), tone: c.before ? 'warn' : '', title: deployLine(c) }
}

export const shippedSteps = (s?: ShippedSteps | null) => (s ? `Deploy steps: ${s.done} of ${s.all} done` : null)

const RANK: Record<string, number> = { 'open:before': 0, 'open:after': 1, 'suggested:before': 2, 'suggested:after': 3 }

export function ordered(steps: Step[]): { todo: Step[]; done: Step[] } {
  const todo = steps.filter((s) => `${s.status}:${s.when}` in RANK)
  todo.sort((a, b) => RANK[`${a.status}:${a.when}`] - RANK[`${b.status}:${b.when}`])
  return { todo, done: steps.filter((s) => s.status === 'done' || s.status === 'dropped') }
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
