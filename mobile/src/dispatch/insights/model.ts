import type { ImproveMark, InsightMark, InsightRequest, Insights, InsightTimeline } from '../types'
import { clock } from '../../pipelines/model'

export const REQUESTS_SHOWN = 10

const NOW: Record<string, string> = { active: 'working now', blocked: 'waiting for you now', idle: 'idle now' }

export const SUGGEST_HELP = 'Asks Dispatch to read this session and propose a clearer prompt for next time.'

export const times = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`

export function duration(secs: number): string {
  const mins = Math.floor(secs / 60)
  if (mins < 1) return 'under a minute'
  if (mins < 60) return `${mins} min`
  const hours = Math.floor(mins / 60)
  return mins % 60 ? `${hours} h ${mins % 60} min` : `${hours} h`
}

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1)

export function hour(stamp: string): string {
  const at = new Date(stamp)
  return Number.isNaN(at.getTime()) ? '' : at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
}

export function dayOf(stamp: string, now = new Date()): string {
  const at = new Date(stamp)
  if (Number.isNaN(at.getTime())) return ''
  if (at.toDateString() === now.toDateString()) return 'Today'
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1)
  if (at.toDateString() === yesterday.toDateString()) return 'Yesterday'
  const year = at.getFullYear() === now.getFullYear() ? undefined : 'numeric'
  return at.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'long', year })
}

export function statusOf(data: Insights): string {
  if (data.timeline?.ended) return 'Ended'
  if (!data.live) return 'No longer running'
  const now = data.activity ? NOW[data.activity] : undefined
  return now ? `Running, ${now}` : 'Running'
}

export function factsOf(data: Insights, now = new Date()): { name: string; value: string }[] {
  const t = data.timeline
  const rows: (readonly [string, string | undefined | false] | null)[] = [
    ['Title', data.work?.title],
    t ? [t.started ? 'Started' : 'Watched since', clock(t.since, now)] : null,
    t?.ended ? ['Ended', clock(t.ended, now)] : null,
    ['Machine', data.machine],
    t?.folder ? ['Folder', t.folder] : null,
    t?.branch ? ['Branch', t.branch] : null,
    t?.agent ? ['Agent', t.agent] : null
  ]
  return rows.flatMap((row) => (row && row[1] ? [{ name: row[0], value: row[1] }] : []))
}

export function pullWord(pull: NonNullable<Insights['pull']>): string {
  if (pull.state === 'merged') return 'Merged'
  if (pull.state === 'closed') return 'Closed'
  return pull.draft ? 'Draft' : 'Open'
}

export function whereLine(data: Insights, now = new Date()): string {
  const t = data.timeline
  if (!t) return data.machine
  const start = `${t.started ? 'started' : 'watched since'} ${clock(t.since, now)}`
  return [data.machine, t.folder, t.branch, t.agent, start].filter(Boolean).join(' · ')
}

const testResults = (t: InsightTimeline) => t.runs.filter((r) => r.kind === 'test' && typeof r.ok === 'boolean')

export function totalsLine(t: InsightTimeline): string {
  const spent = [t.totals.working > 0 && `worked ${duration(t.totals.working)}`, t.totals.waiting >= 60 && `waited for you ${duration(t.totals.waiting)}`]
  const tests = testResults(t)
  const failed = tests.filter((r) => !r.ok).length
  const result = failed === 0 ? ' passed' : failed === tests.length ? ' failed' : `, ${failed} failed`
  return [spent.filter(Boolean).join(', '), tests.length && `${times(tests.length, 'test run')}${result}`]
    .filter(Boolean)
    .map((part) => `${capital(String(part))}.`)
    .join(' ')
}

export const requestLine = (r: Pick<InsightRequest, 'seconds' | 'summary'>) => capital([r.seconds > 0 && duration(r.seconds), r.summary].filter(Boolean).join(', '))

const MARKS = /`([^`]+)`|\*\*([^*]+)\*\*|\[([^\]]+)\]\([^)\s]+\)/g
const plain = (text: string): string => text.replace(MARKS, (_, code, bold, label) => code ?? plain(bold ?? label))

export function firstLine(text: string): string {
  let fenced = false
  const lines = text.split('\n').flatMap((raw) => {
    const line = raw.trim()
    const fence = line.startsWith('```')
    if (fence) fenced = !fenced
    return line && !fence && !fenced ? [line] : []
  })
  const says = lines.find((line) => !/^(#{1,6}\s|\||[-*_]{3,}$)/.test(line)) ?? lines[0] ?? ''
  return plain(says.replace(/^(#{1,6}|[-*+>]|\d+[.)])\s+/, ''))
}

export type Told = { text: string; tone: 'plain' | 'muted' | 'ok' | 'warn' }

export function toldOf(r: InsightRequest, activity: Insights['activity']): Told {
  const asks = firstLine(r.question)
  if (asks) return r.open ? { text: `Waiting for you: ${asks}`, tone: 'warn' } : { text: `It asked: ${asks}`, tone: 'plain' }
  if (r.open) return activity === 'blocked' ? { text: 'Waiting for you', tone: 'warn' } : { text: 'Working now', tone: 'ok' }
  const answer = firstLine(r.answer)
  return answer ? { text: answer, tone: 'plain' } : { text: 'No answer.', tone: 'muted' }
}

export function listed(requests: InsightRequest[], shown: number, now = new Date()): { request: InsightRequest; day: string }[] {
  let last = 'Today'
  return requests
    .slice(-shown)
    .reverse()
    .map((request) => {
      const at = dayOf(request.at, now)
      const day = at === last ? '' : at
      last = at
      return { request, day }
    })
}

export const leftOf = (data: Pick<Insights, 'requests' | 'older'>, shown: number) => (data.requests ? Math.max(0, data.requests.length + data.older - shown) : 0)

export const earlierLabel = (left: number) => (left > REQUESTS_SHOWN ? `Show ${REQUESTS_SHOWN} of ${left} earlier` : `Show ${left} earlier`)

export const NO_REQUEST = 'No request yet.'
export const PARTIAL = 'This is a long session, so its oldest requests are not shown.'
export const SHARED = 'Another session runs in this folder, so this may be from that session.'
export const NOT_READABLE = 'Yardbell cannot read what was asked in this session, so this is what its terminal shows.'

export const testRuns = (data: Insights): InsightMark[] => (data.timeline ? testResults(data.timeline).reverse() : [])

export function seenElse(data: Insights): (Omit<InsightMark, 'at'> & { at?: string })[] {
  const tests = testRuns(data)
  const rest = (data.timeline?.runs ?? []).filter((r) => !tests.includes(r))
  return [...data.earlier, ...rest].reverse()
}

export const fromLine = (from: NonNullable<Insights['from']>) =>
  `From the task ${from.name}, version ${from.version}${from.current !== from.version ? `. It is at version ${from.current} now` : ''}.`

export function improveMark(data: Pick<Insights, 'machine' | 'name' | 'from'>): ImproveMark {
  return { machine: data.machine, name: data.name, ...(data.from ? { task: { name: data.from.name, version: data.from.version } } : {}) }
}

export type Suggestion = { text: string; improve: ImproveMark }

export const suggestionOf = (data: Insights): Suggestion => ({ text: data.suggest, improve: improveMark(data) })

export const suggestHref = (serverId: string, suggestion: Suggestion) =>
  `/dispatch/${encodeURIComponent(serverId)}/new?suggest=${encodeURIComponent(JSON.stringify(suggestion))}`

export function parseSuggestion(value: string | undefined): Suggestion | null {
  if (!value) return null
  try {
    const parsed = JSON.parse(value) as Partial<Suggestion>
    const mark = parsed.improve
    if (typeof parsed.text !== 'string' || !parsed.text.trim() || !mark || typeof mark.machine !== 'string' || typeof mark.name !== 'string') return null
    const task = mark.task && typeof mark.task.name === 'string' && typeof mark.task.version === 'number' ? { name: mark.task.name, version: mark.task.version } : undefined
    return { text: parsed.text, improve: { machine: mark.machine, name: mark.name, ...(task ? { task } : {}) } }
  } catch {
    return null
  }
}

export const EMPTY_TITLE = 'Nothing recorded yet'
export const emptyBody = (machine: string) =>
  `Yardbell checks ${machine} regularly and has not seen this session since it appeared. Open Insights again in a moment.`
