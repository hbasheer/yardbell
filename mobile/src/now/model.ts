import { pullNoun, pullRef } from '../dispatch/cards/model'
import type { ActionEvent } from '../dispatch/types'
import type { FollowUpGroup } from '../followups/model'
import type { Run } from '../pipelines/model'
import type { PullView } from '../state/types'
import type { ServerState } from '../state/views'

export type Kind = 'question' | 'run' | 'step' | 'approval' | 'stopped' | 'stuck' | 'pull' | 'review' | 'ready' | 'proposal' | 'followup'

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
}

export type NowList = {
  cards: Card[]
  hidden: Card[]
  steps: Record<string, ActionEvent>
  runs: Record<string, Run>
  proposals: Record<string, ActionEvent>
  followups: Record<string, FollowUpGroup>
}

const GROUP: Record<Kind, string> = {
  question: 'An agent stands still',
  run: 'An agent stands still',
  step: 'To approve',
  approval: 'To approve',
  stopped: 'Something went wrong',
  stuck: 'Something went wrong',
  pull: 'Something went wrong',
  review: 'Something went wrong',
  ready: 'Ready to merge',
  proposal: 'Proposals',
  followup: 'Urgent follow-ups'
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

export type NowRow = { serverId: string; machine: string; waiting: number }

export function nowRows(servers: ServerState[]): NowRow[] {
  return servers.flatMap(({ server, state }) => (state?.now ? [{ serverId: server.id, machine: server.machine, waiting: state.now }] : []))
}

export function nowRowSubtitle(row: NowRow, serverCount: number): string {
  const text = row.waiting === 1 ? '1 waits for you' : `${row.waiting} wait for you`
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

export function mergeConfirm(p: PullView): { title: string; message: string } {
  const tap = tapText(p)
  return {
    title: `Merge ${pullRef(p)}?`,
    message: `${p.title ? `${p.title}. ` : ''}It merges into ${p.base || 'its base branch'} on ${forgeOf(p)}, the way Settings says, and only if nothing was pushed to the ${pullNoun(p).toLowerCase()} since this page showed it. The branch is kept.${tap}`
  }
}
