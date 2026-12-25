import type { PullInfo } from '@/dashboard/model'
import type { DeployList } from '@/deploysteps/model'
import type { Event } from '@/dispatch/model'
import type { FollowUpGroup } from '@/followups/model'
import type { Run } from '@/pipelines/model'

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
  pull?: PullInfo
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

const SUMMARY: [keyof Handed, string][] = [
  ['changes', 'What changed'],
  ['tested', 'Tested'],
  ['check', 'What to check'],
  ['risk', 'Risk'],
  ['decided', 'Decided on the way']
]

export const summaryLines = (said?: Handed): [string, string][] =>
  said ? SUMMARY.map(([field, label]): [string, string] => [label, said[field] ?? '']).filter(([, text]) => text) : []

export type NextItem = { key: string; source: 'linear' | 'todo'; id: string; title: string; place: string; why: 'waiting' | 'limit' }

const SOURCE: Record<NextItem['source'], string> = { linear: 'Linear', todo: 'To do' }
const WHY: Record<NextItem['why'], string> = { waiting: 'Waiting from before AI mode', limit: 'Waits for room' }

export const nextLine = (n: NextItem): string => [SOURCE[n.source], n.place || 'No project yet', WHY[n.why]].join(' · ')

export type Given = { started: string[]; left: { why: string }[] }

export function startedWords(started: string[], items: NextItem[]): string {
  const unplaced = items.filter((n) => !n.place && started.includes(n.key))
  const taken = started.length - unplaced.length
  const them = unplaced.length ? (taken === 1 ? 'one of them' : `${taken} of them`) : taken === 1 ? 'it' : `these ${taken}`
  return [
    ...(taken ? [`The AI takes ${them} now.`] : []),
    ...unplaced.map((n) => `${n.id} has no project yet, so the AI first proposes one.`)
  ].join(' ')
}

const MOST_GIVEN = 20

// The server takes at most MOST_GIVEN keys a request, and a list may hold many more.
export async function giveAll(keys: string[], give: (keys: string[]) => Promise<Partial<Given>>): Promise<Given> {
  const all: Given = { started: [], left: [] }
  for (let at = 0; at < keys.length; at += MOST_GIVEN) {
    let r: Partial<Given>
    try {
      r = await give(keys.slice(at, at + MOST_GIVEN))
    } catch (e) {
      if (!all.started.length) throw e
      throw new Error(`The AI takes ${all.started.length} now, but the other ${keys.length - at} were not given: ${(e as Error).message}`)
    }
    all.started.push(...(r.started ?? []))
    all.left.push(...(r.left ?? []))
  }
  return all
}

export type Now = {
  cards: Card[]
  next?: NextItem[]
  next_problem?: string | null
  asks?: Card[]
  ask?: Record<string, AskDetail>
  summaries?: Record<string, Summary>
  ended?: Card[]
  hidden: Card[]
  steps: Record<string, Event>
  runs: Record<string, Run>
  proposals: Record<string, Event>
  followups: Record<string, FollowUpGroup>
  deploy_steps?: Record<string, DeployList>
}

export type Item = { card: Card; step?: Event; run?: Run; group?: FollowUpGroup; ask?: AskDetail; summary?: Summary; list?: DeployList }

export const GROUP: Record<Kind, string> = {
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

function withData(now: Now, card: Card): Item {
  if (card.kind === 'ask') return { card, ask: now.ask?.[card.id] }
  if (card.kind === 'step') return { card, step: now.steps[`${card.conversation}:${card.about}`] }
  if (card.kind === 'proposal') return { card, step: now.proposals[card.about] }
  if (card.kind === 'run' || card.kind === 'approval') return { card, run: now.runs[card.about] }
  if (card.kind === 'followup') return { card, group: now.followups[card.id] }
  if (card.kind === 'deploy') return { card, list: now.deploy_steps?.[card.id] }
  return { card, summary: now.summaries?.[card.id] }
}

export const withAsks = (now: Now): Now => ({ ...now, cards: [...(now.asks ?? []), ...now.cards] })

export const itemsOf = (now: Now): Item[] => now.cards.map((card) => withData(now, card))

export function arrange(shown: Item[], fresh: Item[], inUse: string): Item[] {
  const at = shown.findIndex((i) => i.card.id === inUse)
  if (at < 0) return fresh
  const mine = fresh.find((i) => i.card.id === inUse) ?? shown[at]
  const kept = [...shown.slice(0, at), mine]
  const ids = new Set(kept.map((i) => i.card.id))
  return [...kept, ...fresh.filter((i) => !ids.has(i.card.id))]
}

export type Acted = Map<string, { at: number; done: boolean }>

const GIVE_UP = 30_000
const FORGET = 600_000

export const pairOf = (card: Card) => `${card.id}\n${card.state}`

// A card someone acted on stays away while the server's list still has it, but not for ever.
export const visible = (items: Item[], acted: Acted, at: number) =>
  items.filter(({ card }) => {
    const act = acted.get(pairOf(card))
    return !act || (!act.done && at - act.at >= GIVE_UP)
  })

// A list without the card makes the act done, so the card stays away even where the page still holds it above a card in use.
export function settled(cards: Card[], acted: Acted, at: number): Acted {
  const there = new Set(cards.map(pairOf))
  return new Map([...acted].filter(([, act]) => at - act.at < FORGET).map(([pair, act]) => [pair, { at: act.at, done: !there.has(pair) }]))
}
