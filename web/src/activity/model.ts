import { pullStatus, ready, type PullInfo } from '@/dashboard/model'
import type { ShippedSteps } from '@/deploysteps/model'

export type Who = 'you' | 'dispatch' | 'ai' | 'pipeline' | 'trigger' | 'yardbell' | 'outside tool'
export type PullNote = { forge: string; number: number; url: string; title?: string; repo?: string }
export type Entry = {
  id: string
  at: string
  who: Who
  what: string
  text: string
  outside?: string
  from?: string
  tool?: string
  area?: string
  machine?: string
  session?: string
  folder?: string
  branch?: string
  run?: string
  pipeline?: string
  conversation?: string
  answer?: string
  ticket?: string
  pull?: PullNote
  commit?: string
  risk?: 'low' | 'medium' | 'high'
  how?: 'one_tap' | 'card' | 'forge' | 'automatic'
  read?: number
  why?: string
  count: number
  since: string
}
export type Problem = { since: string; why: string; waiting: number; lost: number }
export type Page = { entries: Entry[]; cursor?: string | null; unread?: string[]; problem?: Problem | null; hidden?: string[]; delete_number: number }
export type Group = {
  id: string
  sort: 'ticket' | 'branch' | 'folder' | 'other'
  name: string
  at: string
  stands?: string
  pull?: PullNote
  machine: string
  session: string
  folder: string
  branch: string
  steps: Entry[]
  left_out: number
}
export type Tickets = { groups: Group[]; older: boolean; unread?: string[]; problem?: Problem | null; hidden?: string[]; delete_number: number }
export type Places = { machines: string[]; repositories: string[] }
export type Opened = { pull: PullInfo; machine: string; branch: string; ticket: string; session: string; review?: unknown }
export type LeftPull = { pull: PullNote; machine: string; branch: string; ticket: string; seen: string }
export type Without = { machine: string; branch: string; ticket: string; session: string; why?: string }
export type OpenPulls = { pulls: Opened[]; left: LeftPull[]; without: Without[]; enabled: boolean }
export type Merged = PullNote & { merged: string; says?: string; release?: string; release_url?: string; deploy_steps?: ShippedSteps }
export type Shipped = { pulls: Merged[]; older?: string | null; repos?: string[]; delete_number: number }
export type Share = { label: string; count: number }
export type Numbers = {
  numbers: { id: string; value: string; label: string; detail: string }[]
  approvals: Share[]
  followups: Share[]
  begins?: string | null
  suggestions: { id: string; text: string; setting: string; href: string }[]
  delete_number: number
}
export type Month = { month: string; bytes: number; unread: boolean }
export type Months = { months: Month[]; before: string[] }
export type Deleted = { ok: boolean; entries: number; months: number; unread: string[]; delete_number: number }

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
export const FORGES: Record<string, string> = { github: 'GitHub', gitlab: 'GitLab' }
export const refOf = (p: PullNote) => `${p.forge === 'gitlab' ? '!' : '#'}${p.number}`

type Tone = 'good' | 'bad' | 'busy' | 'quiet'
const STANDS: Record<string, [string, Tone]> = {
  live: ['Live', 'good'],
  merged: ['Merged', 'good'],
  closed: ['Closed', 'quiet'],
  merge_failed: ['Merge failed', 'bad'],
  approved: ['Approved', 'good'],
  ready: ['Ready for you', 'good'],
  sent_back: ['Changes asked for', 'bad'],
  checks_failed: ['Checks failed', 'bad'],
  checks_passed: ['Checks passed', 'good'],
  open: ['Open', 'quiet'],
  reviewing: ['Reviewing', 'busy'],
  reviewed: ['Reviewed', 'quiet'],
  review_failed: ['Review failed', 'bad'],
  fixing: ['Fixing', 'busy'],
  needs_you: ['Needs you', 'bad'],
  stuck: ['Stuck', 'bad'],
  running: ['Running', 'busy'],
  run_finished: ['Run finished', 'quiet'],
  working: ['Started', 'quiet'],
  ended: ['Session ended', 'quiet']
}
export const standsOf = (g: Group) => (g.stands ? STANDS[g.stands] : undefined)
export const titleOf = (g: Group) => (g.sort === 'other' ? 'Yardbell' : g.name)
export function aboutOf(g: Group): string {
  if (g.pull?.title) return g.pull.title
  if (g.sort === 'ticket') return g.branch
  if (g.sort === 'other') return 'Settings and other things that belong to no branch'
  return g.machine
}

// The day is in the line only when it is not today.
export function whenOf(at: string, now = new Date()): string {
  const day = dayOf(at)
  return day === dayOf(now.toISOString()) ? timeOf(at) : `${new Date(at).toLocaleDateString([], { day: 'numeric', month: 'short' })}, ${timeOf(at)}`
}

const ACTED: Record<Who, string> = { you: 'You', dispatch: 'Dispatch', ai: 'The AI', pipeline: 'Pipeline', trigger: 'Trigger', yardbell: 'Yardbell', 'outside tool': 'Outside tool' }
export const actor = (e: Entry) => (e.who === 'outside tool' && e.from ? e.from : ACTED[e.who] || e.who)

const readFor = (seconds: number) => (seconds < 60 ? `read for ${seconds} s` : `read for ${Math.round(seconds / 60)} min`)

export function howWords(e: Entry): string {
  if (e.how === 'one_tap') return 'one tap'
  if (e.how === 'forge') return `approved on ${FORGES[e.pull?.forge || ''] || 'the forge'}`
  if (e.how === 'automatic') return 'automatic'
  if (e.how === 'card') return e.read === undefined ? 'after the card' : `after the card, ${readFor(e.read)}`
  return ''
}

// Settings sections that have another name than the part of the settings that changed.
const SECTIONS: Record<string, string> = {
  dispatch: 'dispatch',
  triggers: 'triggers',
  worktree_setup: 'worktree-setup',
  agents: 'agents',
  session_mcp_servers: 'integrations',
  phone: 'phone',
  health_checks: 'health',
  activity_log: 'activity',
  machines: 'machines',
  pull_requests: 'integrations',
  connectors: 'integrations',
  linear: 'integrations',
  secrets: 'integrations',
  voice: 'voice',
  mesh: 'mesh',
  security: 'security',
  mcp: 'mcp',
  devices: 'pair',
  memory: 'dispatch'
}

export const answerHref = (id: string) => `/settings?${new URLSearchParams({ answer: id })}#ai-answers`

export function linkOf(e: Entry): string {
  if (e.run) return `/pipeline?${new URLSearchParams({ p: e.pipeline || '', run: e.run })}`
  if (e.conversation) return `/dispatch?c=${encodeURIComponent(e.conversation)}`
  if (e.answer) return answerHref(e.answer)
  if (e.what.startsWith('review.')) return '/ui/reviews'
  if (e.area === 'pipelines') return e.pipeline ? `/pipeline?p=${encodeURIComponent(e.pipeline)}` : '/pipeline'
  if (e.area && SECTIONS[e.area]) return `/settings#${SECTIONS[e.area]}`
  return ''
}

const two = (n: number) => String(n).padStart(2, '0')
export const dayOf = (at: string) => {
  const d = new Date(at)
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`
}
export const timeOf = (at: string) => new Date(at).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })

function dateName(day: string, now: Date, weekday?: 'long'): string {
  const d = new Date(`${day}T12:00:00`)
  const year = d.getFullYear() === now.getFullYear() ? undefined : 'numeric'
  return d.toLocaleDateString([], { weekday, day: 'numeric', month: 'long', year })
}

export function dayName(day: string, now = new Date()): string {
  const before = new Date(now)
  before.setDate(now.getDate() - 1)
  if (day === dayOf(now.toISOString())) return 'Today'
  if (day === dayOf(before.toISOString())) return 'Yesterday'
  return dateName(day, now, 'long')
}

// The day inside a sentence, as in "The log began on Friday 18 December".
export function onDay(at: string): string {
  const name = dayName(dayOf(at))
  return name === 'Today' || name === 'Yesterday' ? name.toLowerCase() : `on ${name}`
}

export function byDay<T>(items: T[], at: (item: T) => string): [string, T[]][] {
  const days: [string, T[]][] = []
  for (const item of items) {
    const day = dayOf(at(item))
    const last = days[days.length - 1]
    if (last?.[0] === day) last[1].push(item)
    else days.push([day, [item]])
  }
  return days
}

const placeOf = (id: string): [string, number] => {
  const [month, at] = id.split(':')
  return [month, Number(at)]
}
const older = (a: string, b: string) => {
  const [am, aa] = placeOf(a)
  const [bm, ba] = placeOf(b)
  return am === bm ? aa < ba : am < bm
}

// The newest entries again, with the older ones that were already loaded kept below them. When
// nothing joins the two, entries between them were never read, so the list starts over. It also
// starts over after a delete, which may have taken what was loaded.
export function refreshed(old: Page | null, fresh: Page): Page {
  const last = fresh.entries[fresh.entries.length - 1]
  if (!old || old.delete_number !== fresh.delete_number || !last || !fresh.cursor) return fresh
  const kept = old.entries.filter((e) => older(e.id, last.id))
  const joined = kept.length > 0 && old.entries.some((e) => !older(e.id, last.id))
  return joined ? { ...fresh, entries: [...fresh.entries, ...kept], cursor: old.cursor } : fresh
}

export const repoOf = (url: string) => url.replace(/^https?:\/\/[^/]+\//, '').replace(/\/(-\/merge_requests|pull)\/\d+.*$/, '')

// What waits for the person first, then what is broken, then what waits for something else.
export function openGroups(pulls: Opened[]): [string, Opened[]][] {
  const broken = (p: PullInfo) => ['CI failing', 'conflicts', 'changes requested'].includes(pullStatus(p).word)
  const groupOf = ({ pull }: Opened) => (ready(pull) ? 'Ready to merge' : broken(pull) ? 'Needs a fix' : 'In progress')
  return ['Ready to merge', 'Needs a fix', 'In progress'].map((title): [string, Opened[]] => [title, pulls.filter((o) => groupOf(o) === title)]).filter(([, of]) => of.length > 0)
}

export function byRepo(pulls: Merged[]): [string, Merged[]][] {
  const repos = new Map<string, Merged[]>()
  for (const p of pulls) repos.set(p.repo || '', [...(repos.get(p.repo || '') || []), p])
  return [...repos].sort(([a], [b]) => a.localeCompare(b))
}

function shippedLine(p: Merged): string {
  const said = [`${refOf(p)} ${p.title || ''}${p.says ? `: ${p.says}` : ''}`, p.release ? `Live in ${p.release}` : '']
  const sentences = said.filter(Boolean).map((part) => part.trim().replace(/\.$/, ''))
  return `- ${sentences.join('. ')} ${p.url}`
}

function stepLines(p: Merged): string[] {
  const open = p.deploy_steps?.open || []
  const before = open.filter((s) => s.when === 'before').map((s) => `  - Before the deploy: ${s.text}`)
  return [...before, ...open.filter((s) => s.when !== 'before').map((s) => `  - After the deploy: ${s.text}`)]
}

const repoLines = (pulls: Merged[]) => byRepo(pulls).flatMap(([repo, of]) => [repo, ...of.flatMap((p) => [shippedLine(p), ...stepLines(p)])])

// Plain text for a standup message. It names dates, because it is read on another day.
export function shippedText(pulls: Merged[], now = new Date()): string {
  const days = byDay(pulls, (p) => p.merged)
  const [last, first] = [days[0][0], days[days.length - 1][0]]
  if (first === last) return [`Shipped on ${dateName(last, now, 'long')}`, '', ...repoLines(pulls)].join('\n')
  const parts = days.map(([day, of]) => [dateName(day, now, 'long'), ...repoLines(of)].join('\n'))
  return [`Shipped from ${dateName(first, now)} to ${dateName(last, now)}`, ...parts].join('\n\n')
}

// The newest days again, above the older ones that were loaded. When the days have moved on, the
// two no longer join, so the list starts over, as it does after a delete.
export const shippedAgain = (old: Shipped[], fresh: Shipped): Shipped[] =>
  old[0]?.older === fresh.older && old[0]?.delete_number === fresh.delete_number ? [fresh, ...old.slice(1)] : [fresh]

// These go into English sentences, so they are English whatever the browser's language.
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
export const unreadBefore = (months: Months, before?: string) => months.months.filter((m) => m.unread && (!before || m.month < before)).map((m) => m.month)
export const unreadText = (months: string[]) => `The entries of ${monthNames(months)} can't be read. They are deleted unread.`
export const leftOutText = (months: string[]) => `The entries of ${monthNames(months)} can't be read and are left out.`

export const RANGES: [string, string][] = [
  ['7', 'Last 7 days'],
  ['30', 'Last 30 days'],
  ['year', 'This year'],
  ['all', 'Everything']
]
const LOG_FILTERS = ['who', 'kind', 'place', 'q']

export function exportHref(range: string, params: URLSearchParams): string {
  const filters = LOG_FILTERS.flatMap((name) => (params.get(name) ? [[name, params.get(name)!]] : []))
  return `/api/activity/export?${new URLSearchParams([['range', range], ...filters])}`
}

export const logFiltered = (params: URLSearchParams) => LOG_FILTERS.some((name) => params.get(name))
