import type { ShippedSteps } from '../deploy-steps/model'
import { dispatchHref } from '../dispatch/listModel'
import { pipelineHref, pipelinesHref, runHref } from '../pipelines/screenModel'

export type Who = 'you' | 'dispatch' | 'ai' | 'pipeline' | 'trigger' | 'yardbell' | 'outside tool'
export type Risk = 'low' | 'medium' | 'high'
export type How = 'one_tap' | 'card' | 'forge' | 'automatic'
export type PullNote = { forge: string; number: number; url: string; title?: string; repo?: string }
export type Entry = {
  id: string
  at: string
  who: Who
  what: string
  text: string
  outside?: string
  from?: string
  area?: string
  machine?: string
  session?: string
  run?: string
  pipeline?: string
  conversation?: string
  answer?: string
  pull?: PullNote
  commit?: string
  risk?: Risk
  how?: How
  read?: number
  count: number
  since: string
}
export type Problem = { since: string; why: string; waiting: number; lost: number }
export type LogPage = { entries: Entry[]; cursor?: string | null; unread?: string[]; problem?: Problem | null; delete_number: number }
export type Places = { machines: string[]; repositories: string[] }
export type Merged = PullNote & { merged: string; says?: string; release?: string; deploy_steps?: ShippedSteps }
export type Shipped = { pulls: Merged[]; older?: string | null; delete_number: number; repos?: string[] }
export type Month = { month: string; bytes: number; unread: boolean }
export type Months = { months: Month[]; before: string[] }
export type Deleted = { ok: boolean; entries: number; months: number; unread: string[]; delete_number: number }
export type Days = '7' | '30'
export type Share = { label: string; count: number }
export type Numbers = {
  numbers: { id: string; value: string; label: string; detail: string }[]
  approvals: Share[]
  followups: Share[]
  begins?: string | null
  suggestions: { id: string; text: string; setting: string; href: string }[]
}
export type Filter = { who: string; kind: string; place: string; text: string; all: boolean }
export type ShippedFilter = { text: string; repo: string; steps: boolean; unreleased: boolean }

export const NO_FILTER: Filter = { who: '', kind: '', place: '', text: '', all: false }
export const NO_SHIPPED_FILTER: ShippedFilter = { text: '', repo: '', steps: false, unreleased: false }

export const WHO: [Who, string][] = [
  ['you', 'You'],
  ['dispatch', 'Dispatch'],
  ['ai', 'The AI'],
  ['pipeline', 'Pipelines'],
  ['trigger', 'Triggers'],
  ['yardbell', 'Yardbell'],
  ['outside tool', 'Outside tools']
]
export const KINDS: [string, string][] = [
  ['pulls', 'Pull requests'],
  ['runs', 'Runs'],
  ['sessions', 'Sessions'],
  ['decisions', 'Decisions'],
  ['settings', 'Settings']
]

export const activityHref = (serverId: string) => `/activity/${encodeURIComponent(serverId)}`

const queryOf = (asked: [string, string][]) =>
  asked
    .filter(([, value]) => value)
    .map(([name, value]) => `${name}=${encodeURIComponent(value)}`)
    .join('&')

export function logQuery(filter: Filter, cursor?: string | null): string {
  return queryOf([
    ['who', filter.who],
    ['kind', filter.kind],
    ['place', filter.place],
    ['q', filter.text.trim()],
    ['all', filter.all ? '1' : ''],
    ['cursor', cursor ?? '']
  ])
}

export const filtersOn = (filter: Filter) => [filter.who, filter.kind, filter.place].filter(Boolean).length

export function shippedQuery(filter: ShippedFilter, before?: string | null): string {
  return queryOf([
    ['q', filter.text.trim()],
    ['repo', filter.repo],
    ['steps', filter.steps ? '1' : ''],
    ['unreleased', filter.unreleased ? '1' : ''],
    ['before', before ?? '']
  ])
}

export const shippedFiltersOn = (filter: ShippedFilter) => [filter.repo, filter.steps, filter.unreleased].filter(Boolean).length

// A week with nothing in it says so in its place, so Show older still reads on past it.
export function emptyWeek(filtering: boolean, first: boolean): string {
  const week = first ? 'the last 7 days' : 'this week'
  return filtering ? `Nothing shipped matches in ${week}` : `Nothing merged in ${week}`
}

const FORGES: Record<string, string> = { github: 'GitHub', gitlab: 'GitLab' }
const ACTED: Record<Who, string> = {
  you: 'You',
  dispatch: 'Dispatch',
  ai: 'The AI',
  pipeline: 'Pipeline',
  trigger: 'Trigger',
  yardbell: 'Yardbell',
  'outside tool': 'Outside tool'
}

export const pullRef = (pull: PullNote) => `${pull.forge === 'gitlab' ? '!' : '#'}${pull.number}`

const readFor = (seconds: number) => (seconds < 60 ? `read for ${seconds} s` : `read for ${Math.round(seconds / 60)} min`)

function howWords(entry: Entry): string {
  if (entry.how === 'one_tap') return 'one tap'
  if (entry.how === 'forge') return `approved on ${FORGES[entry.pull?.forge ?? ''] ?? 'the forge'}`
  if (entry.how === 'automatic') return 'automatic'
  if (entry.how === 'card') return entry.read === undefined ? 'after the card' : `after the card, ${readFor(entry.read)}`
  return ''
}

export function details(entry: Entry): string {
  const parts = [
    (entry.who === 'outside tool' && entry.from) || ACTED[entry.who] || entry.who,
    howWords(entry),
    entry.risk ? `${entry.risk} risk` : '',
    entry.pull?.repo ? `${entry.pull.repo} ${pullRef(entry.pull)}` : '',
    entry.commit ? entry.commit.slice(0, 8) : ''
  ]
  return parts.filter(Boolean).join(' · ')
}

export type Target = { kind: 'screen'; href: string } | { kind: 'web'; url: string }

export function targetOf(serverId: string, entry: Entry, live: ReadonlySet<string>): Target | null {
  const screen = (href: string): Target => ({ kind: 'screen', href })
  if (entry.run) return screen(runHref(serverId, entry.run, entry.pipeline))
  if (entry.conversation) return screen(dispatchHref(serverId, entry.conversation))
  if (entry.machine && entry.session && live.has(`${entry.machine}/${entry.session}`))
    return screen(`/session/${[serverId, entry.machine, entry.session].map(encodeURIComponent).join('/')}`)
  if (entry.area === 'pipelines') return screen(entry.pipeline ? pipelineHref(serverId, entry.pipeline) : pipelinesHref(serverId))
  if (entry.pull?.url) return { kind: 'web', url: entry.pull.url }
  return null
}

const two = (n: number) => String(n).padStart(2, '0')
export const dayOf = (at: string | Date) => {
  const d = new Date(at)
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`
}

export const timeOf = (at: string) => new Date(at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })

function dateName(day: string, now: Date, weekday?: 'long'): string {
  const d = new Date(`${day}T12:00:00`)
  const year = d.getFullYear() === now.getFullYear() ? undefined : 'numeric'
  return d.toLocaleDateString(undefined, { weekday, day: 'numeric', month: 'long', year })
}

export function dayName(day: string, now: Date): string {
  const before = new Date(now)
  before.setDate(now.getDate() - 1)
  if (day === dayOf(now)) return 'Today'
  if (day === dayOf(before)) return 'Yesterday'
  return dateName(day, now, 'long')
}

// The day inside a sentence, as in "The log began on Friday 18 December".
export function onDay(at: string, now: Date): string {
  const name = dayName(dayOf(at), now)
  return name === 'Today' || name === 'Yesterday' ? name.toLowerCase() : `on ${name}`
}

export function byDay<T>(items: readonly T[], at: (item: T) => string): [string, T[]][] {
  const days: [string, T[]][] = []
  for (const item of items) {
    const day = dayOf(at(item))
    const last = days[days.length - 1]
    if (last?.[0] === day) last[1].push(item)
    else days.push([day, [item]])
  }
  return days
}

function older(a: string, b: string): boolean {
  const [aMonth, aAt] = a.split(':')
  const [bMonth, bAt] = b.split(':')
  return aMonth === bMonth ? Number(aAt) < Number(bAt) : aMonth < bMonth
}

// The newest entries again, with the older ones that were already loaded kept below them. When
// nothing joins the two, entries between them were never read, so the list starts over. It also
// starts over after a delete, which may have taken what was loaded.
export function refreshed(old: LogPage | null, fresh: LogPage): LogPage {
  const last = fresh.entries[fresh.entries.length - 1]
  if (!old || old.delete_number !== fresh.delete_number || !last || !fresh.cursor) return fresh
  const kept = old.entries.filter((entry) => older(entry.id, last.id))
  const joined = kept.length > 0 && kept.length < old.entries.length
  return joined ? { ...fresh, entries: [...fresh.entries, ...kept], cursor: old.cursor } : fresh
}

export const withOlder = (page: LogPage, next: LogPage): LogPage => ({
  ...next,
  problem: page.problem,
  entries: [...page.entries, ...next.entries]
})

export function byRepo(pulls: readonly Merged[]): [string, Merged[]][] {
  const repos = new Map<string, Merged[]>()
  for (const pull of pulls) repos.set(pull.repo ?? '', [...(repos.get(pull.repo ?? '') ?? []), pull])
  return [...repos].sort(([a], [b]) => a.localeCompare(b))
}

function shippedLine(pull: Merged): string {
  const said = [`${pullRef(pull)} ${pull.title ?? ''}${pull.says ? `: ${pull.says}` : ''}`, pull.release ? `Live in ${pull.release}` : '']
  const sentences = said.filter(Boolean).map((part) => part.trim().replace(/\.$/, ''))
  return `- ${sentences.join('. ')} ${pull.url}`
}

function stepLines(pull: Merged): string[] {
  const open = pull.deploy_steps?.open ?? []
  const before = open.filter((s) => s.when === 'before').map((s) => `  - Before the deploy: ${s.text}`)
  return [...before, ...open.filter((s) => s.when !== 'before').map((s) => `  - After the deploy: ${s.text}`)]
}

const repoLines = (pulls: readonly Merged[]) => byRepo(pulls).flatMap(([repo, of]) => [repo, ...of.flatMap((pull) => [shippedLine(pull), ...stepLines(pull)])])

// Plain text for a standup message. It names dates, because it is read on another day.
export function shippedText(pulls: readonly Merged[], now: Date): string {
  const days = byDay(pulls, (pull) => pull.merged)
  const [last, first] = [days[0][0], days[days.length - 1][0]]
  if (first === last) return [`Shipped on ${dateName(last, now, 'long')}`, '', ...repoLines(pulls)].join('\n')
  const parts = days.map(([day, of]) => [dateName(day, now, 'long'), ...repoLines(of)].join('\n'))
  return [`Shipped from ${dateName(first, now)} to ${dateName(last, now)}`, ...parts].join('\n\n')
}

// The newest days again, above the older ones that were loaded. When the days have moved on, the
// two no longer join, so the list starts over, as it does after a delete.
export const shippedAgain = (old: Shipped[], fresh: Shipped): Shipped[] =>
  old[0]?.older === fresh.older && old[0]?.delete_number === fresh.delete_number ? [fresh, ...old.slice(1)] : [fresh]

export function shippedOlder(pages: Shipped[], older: string, next: Shipped): Shipped[] {
  const end = pages[pages.length - 1]
  return end?.older === older && end.delete_number === next.delete_number ? [...pages, next] : pages
}

// These go into English sentences, so they are English whatever the phone's language.
export function monthName(month: string): string {
  const [year, number] = month.split('-').map(Number)
  return new Date(year, number - 1, 1).toLocaleDateString('en-US', { month: 'long', year: 'numeric' })
}

export function monthNames(months: string[]): string {
  const names = months.map(monthName)
  return names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}` : names.join('')
}

export const entriesText = (n: number) => (n === 1 ? '1 entry' : `${n.toLocaleString('en-US')} entries`)
export const deletedText = (n: number) => `Deleted ${entriesText(n)}.`
export const unreadText = (months: string[]) => `The entries of ${monthNames(months)} can't be read. They are deleted unread.`

// An empty hint still holds the item back: while the months load there is nothing to say yet.
export function cannotDelete(months: Months | undefined, error?: string): { old: string | null; whole: string | null } {
  if (error) return { old: error, whole: error }
  if (!months) return { old: '', whole: '' }
  if (months.months.length === 0) return { old: 'The log is empty.', whole: 'The log is empty.' }
  return { old: months.before.length > 0 ? null : 'The log only holds this month.', whole: null }
}

const WHOLE = 'Every entry goes, and Shipped and Numbers start again from nothing. One line stays saying you deleted it.'

export function deleteConfirm(before: string | null, months: Months): { title: string; message: string; confirmLabel: string; destructive: boolean } {
  const unread = months.months.filter((m) => m.unread && (before === null || m.month < before)).map((m) => m.month)
  const said = before === null ? WHOLE : `Entries from ${monthName(before)} on are kept. Shipped and Numbers lose what goes.`
  return {
    title: before === null ? 'Delete the whole log?' : `Delete the log before ${monthName(before)}?`,
    message: unread.length > 0 ? `${said}\n\n${unreadText(unread)}` : said,
    confirmLabel: 'Delete',
    destructive: true
  }
}
