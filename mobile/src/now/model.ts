import type { DeployList } from '../deploy-steps/model'
import { pullNoun, pullRef } from '../dispatch/cards/model'
import type { ActionEvent } from '../dispatch/types'
import type { FollowUpGroup } from '../followups/model'
import type { Run } from '../pipelines/model'
import type { PullView } from '../state/types'
import type { ServerState } from '../state/views'

export type Kind = 'ask' | 'question' | 'run' | 'step' | 'approval' | 'deploy' | 'stopped' | 'stuck' | 'pull' | 'review' | 'merge' | 'ready' | 'proposal' | 'followup' | 'ended'

export type Card = {
  id: string
  kind: Kind
  state: string
  title: string
  text: string
  machine: string
  name: string
  since: string
  can_hide: boolean
  choices: { key: string; label: string }[]
  pull?: PullView
  conversation: string
  event?: number
  about: string
  ended?: Ended
}

export type Ended = { pipeline: string; run: string; outcome: 'done' | 'failed' | 'dropped'; step?: string; tokens: number; pull_url?: string }

export type AskDetail = { about: string; found: string; advice: string; why: string; remember_for?: string; earlier?: { answer: string; dismissed: boolean; day: string }; again?: string }

export const askNotes = (detail: AskDetail): string[] => [
  ...(detail.earlier ? [`You answered this on ${detail.earlier.day}: ${detail.earlier.answer}`] : []),
  ...(detail.again ? [`The AI asks again because: ${detail.again}`] : []),
  detail.remember_for ? `Your answer is remembered for ${detail.remember_for}.` : 'Your answer is used once.'
]

export type Handed = { changes: string; tested: string; check: string; risk: string; decided: string }

export type Summary = Handed & { conversation: string; at?: string }

export type NextItem = { key: string; source: 'linear' | 'todo'; id: string; title: string; place: string; why: 'waiting' | 'limit' }

const SOURCE: Record<NextItem['source'], string> = { linear: 'Linear', todo: 'To do' }
const WHY: Record<NextItem['why'], string> = { waiting: 'Waiting from before AI mode', limit: 'Waits for room' }

export const nextLine = (n: NextItem): string => [SOURCE[n.source], n.place || 'No project yet', WHY[n.why]].join(' · ')

export type NowList = {
  cards: Card[]
  next?: NextItem[]
  next_problem?: string | null
  asks?: Card[]
  ask?: Record<string, AskDetail>
  summaries?: Record<string, Summary>
  ended?: Card[]
  hidden: Card[]
  steps: Record<string, ActionEvent>
  runs: Record<string, Run>
  proposals: Record<string, ActionEvent>
  followups: Record<string, FollowUpGroup>
  deploy_steps?: Record<string, DeployList>
}

const GROUP: Record<Kind, string> = {
  ask: 'The AI asks',
  question: 'An agent stands still',
  run: 'An agent stands still',
  step: 'To approve',
  approval: 'To approve',
  deploy: 'Deploy steps to do',
  stopped: 'Something went wrong',
  stuck: 'Something went wrong',
  pull: 'Something went wrong',
  review: 'Something went wrong',
  merge: 'Ready to merge',
  ready: 'Ready to merge',
  proposal: 'Proposals',
  followup: 'Urgent follow-ups',
  ended: 'Runs that ended'
}

export type Section = { title: string; cards: Card[] }

export function sectionsOf(cards: Card[]): Section[] {
  const sections: Section[] = []
  for (const card of cards) {
    const title = GROUP[card.kind]
    const last = sections[sections.length - 1]
    if (last?.title === title) last.cards.push(card)
    else sections.push({ title, cards: [card] })
  }
  return sections
}

export const withAsks = (list: NowList): NowList => ({ ...list, cards: [...(list.asks ?? []), ...list.cards] })

export const askLines = (detail: AskDetail | undefined): [string, string][] =>
  detail ? ([['', detail.found], ['Advice', detail.advice], ['Why', detail.why]] as [string, string][]).filter(([, text]) => text) : []

const SUMMARY: [keyof Handed, string][] = [
  ['changes', 'What changed'],
  ['tested', 'Tested'],
  ['check', 'What to check'],
  ['risk', 'Risk'],
  ['decided', 'Decided on the way']
]

export const summaryLines = (said: Handed | undefined): [string, string][] =>
  said ? SUMMARY.map(([field, label]): [string, string] => [label, said[field] ?? '']).filter(([, text]) => text) : []

export const summaryOf = (list: NowList, card: Card): Summary | undefined => list.summaries?.[card.id]

export const withEnded = (list: NowList): NowList => ({ ...list, cards: [...list.cards, ...(list.ended ?? [])] })

export type NowRow = { serverId: string; machine: string; waiting: number; ended: number }

export function nowRows(servers: ServerState[]): NowRow[] {
  return servers.flatMap(({ server, state }) =>
    state?.now || state?.now_ended ? [{ serverId: server.id, machine: server.machine, waiting: state.now ?? 0, ended: state.now_ended ?? 0 }] : []
  )
}

export function nowRowSubtitle(row: NowRow, serverCount: number): string {
  const ended = row.ended === 1 ? '1 run ended' : `${row.ended} runs ended`
  const text = !row.waiting ? ended : row.waiting === 1 ? '1 waits for you' : `${row.waiting} wait for you`
  return serverCount > 1 ? `${text} · ${row.machine}` : text
}

export const nowHref = (serverId: string) => `/now/${encodeURIComponent(serverId)}`

export type Acted = { id: string; state: string; at: number; done?: boolean }

const GIVE_UP_MS = 30_000
const FORGET_MS = 600_000

const same = (card: Card, acted: Acted) => acted.id === card.id && acted.state === card.state

// A card someone acted on stays away while the server's list still has it, but not for ever.
export const visible = (cards: Card[], acted: Acted[], at: number) =>
  cards.filter((card) => !acted.some((a) => same(card, a) && (a.done || at - a.at < GIVE_UP_MS)))

// A list without the card makes the act done, so the card stays away even where the screen still shows an older list.
export const settled = (cards: Card[], acted: Acted[], at: number): Acted[] =>
  acted.filter((a) => at - a.at < FORGET_MS).map((a) => ({ ...a, done: !cards.some((card) => same(card, a)) }))

// A card that went while a tap on it failed is not there to say why.
export const sayWhere = (listed: Card[] | null, card: Card): 'card' | 'notice' => (listed && !listed.some((c) => c.id === card.id) ? 'notice' : 'card')

const forgeOf = (p: PullView) => (p.forge === 'gitlab' ? 'GitLab' : 'GitHub')
// A server older than this app does not say whether a tap approves, so the low-risk rule stands for it.
const tapApproves = (p: PullView) =>
  p.review !== 'approved' && (typeof p.tap_approves === 'boolean' ? p.tap_approves : p.review !== 'changes_requested' && p.risk?.level === 'low')

function tapText(p: PullView) {
  if (!tapApproves(p)) return ''
  const level = p.risk?.level
  if (!level) return ` Nobody approved it on ${forgeOf(p)}. Its risk is not known, so your tap approves it.`
  const why = level !== 'low' && p.risk?.reasons?.length ? ` (${p.risk.reasons.join('; ')})` : ''
  return ` Nobody approved it on ${forgeOf(p)}. It is ${level} risk${why}, so your tap approves it.`
}

function deployText(p: PullView) {
  const before = (p.deploy_before ?? []).map((step) => step.replace(/\.$/, ''))
  const said = before.length ? ` Before the deploy: ${before.join('; ')}.` : ''
  if (!p.deploy_after) return said
  return `${said} After the deploy: ${p.deploy_after === 1 ? '1 step' : `${p.deploy_after} steps`}.`
}

export function mergeConfirm(p: PullView): { title: string; message: string } {
  const tap = tapText(p)
  return {
    title: `Merge ${pullRef(p)}?`,
    message: `${p.title ? `${p.title}. ` : ''}It merges into ${p.base || 'its base branch'} on ${forgeOf(p)}, the way Settings says, and only if nothing was pushed to the ${pullNoun(p).toLowerCase()} since this page showed it. The branch is kept.${tap}${deployText(p)}`
  }
}

export type Risky = { level: string; reasons: string[] }

// The server answers a merge that nobody approved and that is not low risk with its risk, so the
// person can be asked once more.
export function riskOf(error: unknown): Risky | null {
  const reply = (error as { reply?: { risk?: Risky } } | null)?.reply
  return reply?.risk ?? null
}

export function sureConfirm(risk: Risky): { title: string; message: string } {
  const named = [...new Set(risk.reasons.map((r) => r.split(': ')[0]))].join(', ')
  const what = risk.level === 'unknown' ? 'Its risk is not known' : `This is ${risk.level} risk`
  return { title: `${what}${named ? `: ${named}` : ''}. Merge it anyway?`, message: '' }
}

export function mergeBody(card: Card, sure: boolean): { head?: string; number?: number; sure?: true } {
  return {
    head: card.pull?.head,
    ...(card.kind === 'merge' && card.pull ? { number: card.pull.number } : {}),
    ...(sure ? { sure: true as const } : {})
  }
}
