import type { StepCounts } from '../deploy-steps/model'
import type { FollowUpGroup } from '../followups/model'
import type { PullView } from '../state/types'

export type Outcome = 'pass' | 'fail' | 'needs_you'

export const WORDS: Record<string, string> = { pass: 'passed', fail: 'failed', needs_you: 'needs you' }

export type Step = {
  id: string
  name: string
  kind: string
  next: Partial<Record<Outcome, string>>
  [key: string]: unknown
}

export type PipelineTrigger = { kind: string; [key: string]: unknown }

export type Definition = {
  id: string
  name: string
  version: number
  enabled: boolean
  start: string
  steps: Step[]
  trigger: PipelineTrigger
  token_limit?: number | null
  [key: string]: unknown
}

export type RunCounts = { running?: number; waiting?: number; paused?: number; held?: number; done?: number }

export type ConnectorInfo = {
  id: string
  name: string
  params?: { name: string; label?: string; filter?: boolean }[]
  calls?: { name: string; kind?: string }[]
}

export type Sections = { changes?: string; check?: string[]; tested?: string; left?: string[]; followups?: string[] }

export type CardItem = { step: string; text: string }

export type Card = {
  open: boolean
  says_check: boolean
  check: CardItem[]
  changes: CardItem[]
  tested: CardItem[]
  left: CardItem[]
  // What a run's person decides about, or what one step of it listed.
  followups?: FollowUpGroup
  noticed?: CardItem[]
  pull?: PullView
  deploy_steps?: StepCounts
}

export type Pause = { refs?: string[]; done?: string[]; until?: string; then?: string; steps?: string[]; problem?: string }

export type StepState = {
  outcome?: Outcome
  started?: string
  ended?: string
  runs?: number
  machine?: string
  path?: string
  session?: string
  made?: string
  report?: string
  details?: string[]
  sections?: Sections
  answer?: string
  pause?: Pause
  overridden?: boolean
  ran?: { command: string; passed: boolean }
  pin?: { head?: string; changes?: boolean }
  watch?: { status?: string }
}

export type RunState = 'queued' | 'running' | 'waiting' | 'done' | 'dropped'

export type RunSubject = {
  ticket?: { id: string; title?: string; url?: string }
  pr?: { number: number; url: string; forge?: string }
}

export type RunWaiting = { kind: string; step: string; reason?: string; screen?: string }

export type RunHeld = { kind: string; machine?: string; reason?: string; since?: string; told?: boolean; place?: number }

export type BriefRun = {
  id: string
  pipeline: string
  pipeline_name?: string
  state: RunState
  step: string
  step_since?: string
  subject?: RunSubject
  waiting?: RunWaiting | null
  held?: RunHeld | null
  conversation?: string
}

export type Run = BriefRun & {
  version?: number
  definition?: Definition
  card?: Card
  started: string
  started_by?: string
  driver?: 'ai' | 'you' | null
  steps?: Record<string, StepState>
  history?: { at: string; step?: string; outcome?: Outcome; note?: string; paused?: boolean }[]
  questions?: { asked: string; answer?: string }[]
  tokens?: { limit?: number; unknown?: Record<string, string> }
  tokens_used?: number
  tokens_from_cache?: number
  report?: string
  pull?: { number: number; url: string }
  place?: { machine?: string; branch?: string }
  terminals?: { name: string; machine: string; label: string; step?: string; current?: boolean }[]
  sessions_left?: { name: string; machine: string }[]
  teardown_problem?: string
  runs_on?: string
}

export const ENDED = ['done', 'dropped']
export const ANSWERABLE = ['needs_you', 'asking', 'questions', 'no_result']
export const SUBJECTLESS = ['manual', 'schedule']

export function ago(stamp?: string, now = Date.now()): string {
  if (!stamp) return ''
  const mins = Math.max(0, Math.floor((now - Date.parse(stamp)) / 60000))
  if (Number.isNaN(mins)) return ''
  if (mins < 1) return 'just now'
  if (mins < 60) return `${mins} min`
  if (mins < 1440) return `${Math.floor(mins / 60)} h`
  return `${Math.floor(mins / 1440)} d`
}

export function clock(stamp?: string, now = new Date()): string {
  if (!stamp) return ''
  const d = new Date(stamp)
  if (Number.isNaN(d.getTime())) return ''
  const time = d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  return d.toDateString() === now.toDateString()
    ? time
    : `${d.toLocaleDateString([], { month: 'short', day: 'numeric' })} ${time}`
}

export function took(from?: string, to?: string): string {
  if (!from || !to) return ''
  const secs = Math.round((Date.parse(to) - Date.parse(from)) / 1000)
  if (Number.isNaN(secs) || secs < 0) return ''
  if (secs < 60) return `${secs} s`
  const mins = Math.round(secs / 60)
  if (mins < 60) return `${mins} min`
  return `${Math.floor(mins / 60)} h ${mins % 60} min`
}

export const tokenCount = (n?: number): string => Number(n || 0).toLocaleString('en-US')

export function runLabel(run: Pick<Run, 'subject' | 'started'>): string {
  const s = run.subject || {}
  const pr = s.pr ? `${s.pr.forge === 'gitlab' ? '!' : '#'}${s.pr.number}` : ''
  const ticket = s.ticket ? `${s.ticket.id} ${s.ticket.title || ''}`.trim() : ''
  return [pr, ticket].filter(Boolean).join(' ') || `Run started ${clock(run.started)}`
}

const isStep = (d: Definition, id?: string) => Boolean(id) && d.steps.some((s) => s.id === id)

export const stepName = (d: Definition, id?: string): string => d.steps.find((s) => s.id === id)?.name || id || ''

export function flow(d: Definition): { name: string; loop: string }[] {
  const path: string[] = []
  let id: string | undefined = d.start
  while (id && isStep(d, id) && !path.includes(id)) {
    path.push(id)
    id = d.steps.find((s) => s.id === id)!.next.pass
  }
  return path.map((stepId) => {
    const step = d.steps.find((s) => s.id === stepId)!
    const fail = step.next.fail
    const back = fail && isStep(d, fail) && (!path.includes(fail) || path.indexOf(fail) <= path.indexOf(stepId))
    return { name: step.name, loop: back ? stepName(d, fail) : '' }
  })
}

export function countsWord(c: RunCounts): string {
  const parts: string[] = []
  if (c.running) parts.push(`${c.running} running`)
  if (c.waiting) parts.push(`${c.waiting} waiting`)
  if (c.paused) parts.push(`${c.paused} paused`)
  if (c.held) parts.push(`${c.held} held a long time`)
  if (c.done) parts.push(`${c.done} done`)
  return parts.join(' · ') || 'No runs yet'
}

export const goesOnAlone = (r: Pick<BriefRun, 'state' | 'waiting'>): boolean =>
  r.state === 'waiting' && ['waits_for', 'continue_on'].includes(r.waiting?.kind || '')

export const asksForYou = (r: Pick<BriefRun, 'state' | 'held' | 'waiting'>): boolean =>
  (r.state === 'waiting' && !goesOnAlone(r)) || (r.state === 'queued' && Boolean(r.held?.told))

export const lowerFirst = (text: string) => text.charAt(0).toLowerCase() + text.slice(1)

export const LOOKS = 'Yardbell looks every five minutes.'

// What happens next for a queued run whose reason says it all. Short of memory, it is only held.
export function heldHelp(h: RunHeld): string | null {
  if (h.kind === 'blocked') return `It starts by itself once that is completed or canceled. ${LOOKS}`
  if (h.kind === 'plan_limit') return 'It starts by itself once the plan has room again. Runs that have started go on.'
  if (h.kind === 'offline') return `It starts by itself once ${h.machine} is back.`
  if (h.kind === 'in_line') return 'Runs that have started go first, then new ones by their priority in Linear, then the oldest.'
  return null
}

export function heldWord(h: RunHeld): string {
  if (h.kind === 'memory') return `${h.machine} is short of memory`
  if (h.kind === 'settling') return `${h.machine} is back under its memory limit, waiting two minutes`
  return 'next start on this machine is within a minute'
}

// Each wait gets its own answer box, so a draft does not carry over to the next question.
export const waitKey = (run: Pick<Run, 'id' | 'step_since'>) => `${run.id} ${run.step_since ?? ''}`

export function stateWord(run: Pick<Run, 'state' | 'step' | 'step_since' | 'waiting' | 'held' | 'history'>, d: Definition): string {
  const step = stepName(d, run.step)
  switch (run.state) {
    case 'waiting':
      return goesOnAlone(run) ? run.waiting?.reason || 'Paused' : `Waiting for you at ${step} · ${ago(run.step_since)}`
    case 'queued':
      if (!run.held) return `${step}, queued`
      return heldHelp(run.held) ? run.held.reason || 'Queued' : `${step}, held · ${heldWord(run.held)}`
    case 'running':
      return `${step} · ${ago(run.step_since)}`
    case 'done':
      return `Done ${clock(run.history?.at(-1)?.at || run.step_since)}`
    default:
      return 'Dropped'
  }
}

export const silentPass = (step: Step, st?: StepState): boolean =>
  Boolean(st && st.outcome === 'pass' && ['agent', 'plan'].includes(step.kind) && !st.report?.trim())

const HELD_NOTE: Record<string, string> = { blocked: 'blocked', in_line: 'queued', plan_limit: 'waits for the plan', offline: 'machine offline' }

export type NodeState = { cls: '' | 'waiting' | 'paused' | 'now' | 'done' | 'failed' | 'later'; mark: string; note: string }

export function nodeState(run: Run | null, step: Step): NodeState {
  if (!run) return { cls: '', mark: '', note: '' }
  const st = run.steps?.[step.id]
  const current = run.step === step.id && ['queued', 'running', 'waiting'].includes(run.state)
  if (current && run.state === 'waiting') {
    const reason = run.waiting?.reason || 'waiting'
    if (goesOnAlone(run)) return { cls: 'paused', mark: '', note: lowerFirst(reason) }
    const note =
      run.waiting?.kind === 'needs_you'
        ? 'needs you'
        : reason.startsWith(`${step.name} `)
          ? reason.slice(step.name.length + 1)
          : reason
    return { cls: 'waiting', mark: '!', note }
  }
  if (current && step.kind === 'checks' && st?.watch?.status) {
    return { cls: 'now', mark: '', note: `${st.watch.status} · ${ago(run.step_since)}` }
  }
  if (current && run.state === 'queued') return { cls: 'paused', mark: '', note: run.held ? HELD_NOTE[run.held.kind] || 'held' : 'queued' }
  if (current) return { cls: 'now', mark: '', note: `running · ${ago(run.step_since)}` }
  if (st?.outcome) {
    const runs = (st.runs || 0) > 1 ? ` · ${st.runs} runs` : ''
    const silent = silentPass(step, st) ? ' · no report' : ''
    return {
      cls: st.outcome === 'fail' ? 'failed' : 'done',
      mark: st.outcome === 'fail' ? '✗' : '✓',
      note: `${WORDS[st.outcome]}${runs}${silent}`
    }
  }
  return { cls: 'later', mark: '', note: 'not reached' }
}

export function machineWord(step: Step): string {
  const m = (step.machine || {}) as { name?: string; same_as?: string; pick?: string[] }
  if (m.name) return m.name
  if (m.same_as) return `same machine as ${m.same_as}`
  return m.pick?.length ? m.pick.join(' or ') : 'any machine'
}

function workspaceWord(step: Step): string {
  const w = (step.workspace || {}) as { kind?: string; step?: string; from?: string }
  if (w.kind === 'same_as') return `folder of ${w.step}`
  if (w.kind === 'copy') return `copy of ${w.from}`
  return 'new worktree'
}

const connectorOf = (connectors: ConnectorInfo[], id?: unknown) => connectors.find((c) => c.id === id)
const connectorName = (connectors: ConnectorInfo[], id?: unknown) =>
  connectorOf(connectors, id)?.name || (id as string) || 'a connected tool'

function filterWords(t: PipelineTrigger, connectors: ConnectorInfo[]): string {
  if (t.kind === 'connector') {
    const params = (t.params || {}) as Record<string, unknown>
    const chosen = (connectorOf(connectors, t.connector)?.params || []).filter((p) => p.filter && params[p.name])
    return chosen.length ? `filtered by ${chosen.map((p) => (p.label || p.name).toLowerCase()).join(' and ')}` : ''
  }
  const f = (t.filter || {}) as { labels?: string[]; teams?: string[]; projects?: string[] }
  const part = (word: string, list?: string[]) => (list?.length ? `${word} ${list.join(' or ')}` : '')
  return [part('label', f.labels), part('team', f.teams), part('project', f.projects)].filter(Boolean).join(', ')
}

export function triggerWords(t?: PipelineTrigger, connectors: ConnectorInfo[] = []): string {
  if (!t) return 'By hand, from Run now'
  const filtered = filterWords(t, connectors)
  const narrowed = filtered ? `, ${filtered}` : ''
  const states = t.states as string[] | undefined
  switch (t.kind) {
    case 'schedule': {
      const items = t.connector ? `${connectorName(connectors, t.connector)} items` : 'tickets'
      return `On the schedule ${t.schedule || '(not set)'}${t.state ? `, my open ${items} in ${t.state}` : ''}`
    }
    case 'connector':
      return `When ${connectorName(connectors, t.connector)} has a new item${states?.length ? ' in the states you picked' : ''}${narrowed}`
    case 'webhook':
      return "When another system calls this pipeline's web address"
    case 'linear':
      if (states?.length) return `When a Linear ticket${t.assigned ? ' of mine' : ''} moves to ${states.join(' or ')}${narrowed}`
      return `When a Linear ticket is assigned to me${narrowed}`
    case 'github_review':
      return 'When someone asks me to review a GitHub pull request'
    case 'gitlab_reviewer':
      return `When a GitLab merge request on ${t.host || 'a host you pick'} adds me as reviewer`
    default:
      return 'By hand, from Run now'
  }
}

export const TRIGGER_TAGS: Record<string, string> = {
  manual: 'by hand',
  schedule: 'schedule',
  linear: 'Linear',
  github_review: 'GitHub',
  gitlab_reviewer: 'GitLab',
  webhook: 'webhook',
  connector: 'connected tool'
}

export function describe(s: Step, connectors: ConnectorInfo[] = []): { who: string; does: string; tags: string[] } {
  switch (s.kind) {
    case 'agent':
      return {
        who: s.read_only ? 'Agent · read only' : 'Agent',
        does: (s.instructions as string) || 'No instructions yet',
        tags: [machineWord(s), workspaceWord(s)]
      }
    case 'plan':
      return {
        who: 'Agent · Dispatch',
        does: 'Picks the machine, folder and branch, or asks you',
        tags: [(s.machines as string[])?.length ? (s.machines as string[]).join(' or ') : 'any machine']
      }
    case 'push':
      return { who: 'Yardbell', does: 'Pushes the branch and opens a draft pull or merge request', tags: ['secret check', 'never forced'] }
    case 'checks':
      return {
        who: 'Yardbell',
        does: s.require_approval
          ? 'Waits for CI to pass and an approval, then follows pass or fail'
          : 'Waits for CI to pass, then follows pass or fail',
        tags: ['no agent', s.require_approval ? 'needs approval' : 'CI only']
      }
    case 'update':
      return {
        who: "Yardbell · the ticket's tool",
        does:
          s.action === 'move'
            ? `Moves the ticket to ${s.state || 'a state you pick'}`
            : 'Comments on the ticket, or drafts it for Linear',
        tags: [s.action === 'move' ? 'move' : 'comment']
      }
    case 'call': {
      const call = connectorOf(connectors, s.connector)?.calls?.find((c) => c.name === s.call)
      return {
        who: `Yardbell · ${connectorName(connectors, s.connector)}`,
        does: s.call ? `Calls ${s.call}` : 'Pick a call',
        tags: [call?.kind === 'lookup' ? 'Reads' : 'Changes']
      }
    }
    case 'tool':
      return {
        who: `Yardbell · ${s.server || 'MCP'}`,
        does: s.tool ? `Calls ${s.tool}` : 'Pick a tool',
        tags: [s.call_kind === 'lookup' ? 'Reads' : 'Changes']
      }
    case 'command':
      return {
        who: 'Yardbell · no agent',
        does: (s.command as string) || 'No command yet',
        tags: [s.command && s.approved !== s.command ? 'Not approved yet' : 'Exit code decides']
      }
    case 'report':
      return { who: 'Yardbell · Dispatch', does: 'Writes what the run found and tells you', tags: ['phone notification'] }
    case 'wait':
      return { who: 'You', does: (s.message as string) || 'Waits until you continue it', tags: ['needs you'] }
    default:
      return { who: '', does: '', tags: [] }
  }
}

export function staying(runs: Pick<Run, 'steps' | 'sessions_left'>[]): string {
  const trees = [
    ...new Set(
      runs.flatMap((r) =>
        Object.values(r.steps || {})
          .filter((st) => st.made)
          .map((st) => `${st.made} on ${st.machine}`)
      )
    )
  ]
  const open = runs.flatMap((r) => (r.sessions_left || []).map((t) => `${t.name} on ${t.machine}`))
  const lines = ['Branches, pushed commits, pull and merge requests, Dispatch conversations and the agents’ transcripts stay.']
  if (trees.length) {
    lines.push(`${trees.length === 1 ? 'This worktree stays on disk' : 'These worktrees stay on disk'}: ${trees.join(', ')}.`)
  }
  if (open.length) {
    const it = open.length === 1 ? 'it' : 'them'
    lines.push(
      `${open.length === 1 ? 'This session is still open and stays open' : 'These sessions are still open and stay open'}: ${open.join(', ')}. Stop ${it} from the dashboard when you no longer need ${it}.`
    )
  }
  return lines.join('\n')
}

export const STEP_KINDS: Record<string, string> = {
  agent: 'Agent step',
  plan: 'Plan',
  push: 'Push and draft PR',
  update: 'Update the ticket',
  checks: 'Wait for CI and reviews',
  call: 'Use a connected tool',
  tool: 'Use a connected tool',
  command: 'Run a command',
  report: 'Report to me',
  wait: 'Wait for me'
}

export function splitRunItems(triggerKind: string, text: string): { tickets: string[]; prs: string[] } {
  const items = text
    .split(/[\s,]+/)
    .map((x) => x.trim())
    .filter(Boolean)
  if (triggerKind === 'connector') return { tickets: items, prs: [] }
  return { tickets: items.filter((x) => !x.startsWith('https://')), prs: items.filter((x) => x.startsWith('https://')) }
}

export type WaitingTicket = { id: string; title: string }

// A switched-on trigger only notes what is already there, so what waits starts only if asked.
export function waitingQuestion(name: string, triggerKind: string, waiting: WaitingTicket[]): { title: string; body: string; start: string } | null {
  const n = waiting.length
  if (!n || (triggerKind !== 'linear' && triggerKind !== 'connector')) return null
  return {
    title: n === 1 ? '1 ticket is already waiting' : `${n} tickets are already waiting`,
    body: `${name} starts only new tickets by itself. Start ${n === 1 ? 'this one' : 'these'} now too?\n\n${waiting.map((t) => `${t.id} ${t.title}`).join('\n')}`,
    start: n === 1 ? 'Start it' : 'Start them',
  }
}
