import type { Finding, ReviewedChange, ReviewEvent } from '../dispatch/types'
import type { Activity, PullView } from '../state/types'

export type Report = { verdict: string; summary?: string; change?: ReviewedChange; findings: Finding[] }
export type Review = {
  id: string
  machine: string
  name: string
  path: string
  branch: string
  stage: 'offered' | 'waiting' | 'reading' | 'done' | 'failed'
  fresh: boolean
  asked: string
  started: string
  done: string
  note: string
  standing: string
  pull?: { head?: string; number: number; url: string }
  pin?: { head?: string; changes?: string }
  report?: Report
  sent?: { at: string; to: string; findings: number[] }
  dismissed?: boolean
}
export type Worker = { name: string; agent: string; activity: Activity }
export type Row = {
  machine: string
  path: string
  folder: string
  branch: string
  ticket: string
  there: boolean
  pull: PullView | null
  sessions: Worker[]
  reviews: Review[]
}
export type ReviewList = { rows: Row[]; stopped: boolean }

const LEVELS = ['high', 'medium', 'low']
const NO_TICKET = '-'

export const reviewsHref = (serverId: string, review?: string) =>
  `/reviews/${encodeURIComponent(serverId)}${review ? `?r=${encodeURIComponent(review)}` : ''}`

export const keyOf = (r: Row) => `${r.machine}:${r.path}:${r.branch}`
export const nameOf = (r: Row) => (r.ticket && r.ticket !== NO_TICKET ? r.ticket : r.branch)
export const isOpen = (r?: Review) => r?.stage === 'waiting' || r?.stage === 'reading'
export const deletable = (r: Row) => r.reviews.length > 0 && r.reviews[0].stage !== 'reading'

export function deleteWords(r: Row): { title: string; message: string } {
  const many = r.reviews.length > 1
  const title = `Delete ${many ? `the ${r.reviews.length} reviews` : 'the review'} of ${nameOf(r)}?`
  const gone =
    r.reviews[0]?.stage === 'waiting'
      ? `The queued review is cancelled${many ? ' and the reports of the others go too' : ''}.`
      : `${many ? 'Their reports go' : 'Its report goes'} too.`
  return { title, message: `${gone} The branch and its code stay.` }
}

const sentence = (text: string) => (text ? `${text[0].toUpperCase()}${text.slice(1)}.` : '')

export function counted(findings: Finding[]): string {
  return LEVELS.map((level): [string, number] => [level, findings.filter((f) => f.severity === level).length])
    .filter(([, n]) => n)
    .map(([level, n]) => `${n} ${level}`)
    .join(', ')
}

const commitOf = (r: Review) => r.pull?.head || r.pin?.head || ''

export type Standing = { word: string; tone: 'ok' | 'warn' | 'error' | 'muted'; help: string; rank: number }

// Where a branch stands, from its newest review. What needs the person comes first.
export function standing(row: Row): Standing {
  const r = row.reviews[0]
  if (!r) return { word: 'Not reviewed', tone: 'muted', help: '', rank: 2 }
  if (r.stage === 'offered') return { word: 'Review offered', tone: 'warn', help: 'There are new commits. Review starts it, and Dismiss leaves these commits without a review.', rank: 0 }
  if (r.stage === 'waiting') return { word: 'Review queued', tone: 'muted', help: r.note ? `Not asked yet: ${r.note}.` : 'Yardbell asks the session as soon as it is idle.', rank: 1 }
  if (r.stage === 'reading') return { word: 'Reviewing', tone: 'muted', help: sentence(r.note), rank: 1 }
  if (r.stage === 'failed') return { word: 'No report', tone: 'warn', help: sentence(r.note), rank: 0 }
  const head = row.pull?.head
  const read = commitOf(r)
  if (head && read && head !== read) return { word: 'Reviewed an older commit', tone: 'muted', help: `${head.slice(0, 7)} was pushed after the review of ${read.slice(0, 7)}.`, rank: 2 }
  if (r.sent) return { word: `${r.sent.findings.length} sent to fix`, tone: 'muted', help: '', rank: 3 }
  if (r.dismissed) return { word: 'Dismissed', tone: 'muted', help: 'You dismissed its findings in Dispatch.', rank: 3 }
  const findings = r.report?.findings ?? []
  if (r.report?.verdict === 'ready') return { word: findings.length ? `Ready, ${counted(findings)}` : 'Ready', tone: 'ok', help: '', rank: 4 }
  return { word: counted(findings) || 'Changes needed', tone: findings.some((f) => f.severity === 'high') ? 'error' : 'warn', help: '', rank: 0 }
}

// High and medium ones are to fix. Small notes are chosen only when there is nothing else.
export function firstPicks(findings: Finding[]): number[] {
  const all = findings.map((_, i) => i)
  const toFix = all.filter((i) => findings[i].severity !== 'low')
  return toFix.length ? toFix : all
}

export function arranged(rows: Row[]): { here: Row[]; resting: Row[] } {
  const sorted = [...rows].sort((a, b) => standing(a).rank - standing(b).rank || nameOf(a).localeCompare(nameOf(b), undefined, { numeric: true }))
  const active = (r: Row) => r.sessions.length > 0 || Boolean(r.pull) || isOpen(r.reviews[0])
  return { here: sorted.filter(active), resting: sorted.filter((r) => !active(r)) }
}

export const needYou = (rows: Row[]) => rows.filter((row) => standing(row).rank === 0).length

export function subtitleOf(row: Row): string {
  const also = row.pull?.title || (nameOf(row) !== row.branch ? row.branch : '')
  const place = row.sessions.length ? '' : row.there ? 'no session' : 'folder moved on'
  return [also, row.machine, place].filter(Boolean).join(' · ')
}

export function readBy(r: Review): string {
  const parts = [r.fresh ? `Read by a separate session, ${r.name || 'starting'}` : `Read in ${r.name}`]
  const commit = r.pin?.head?.slice(0, 7)
  if (commit) parts.push(`commit ${commit}${r.pin?.changes ? ' with uncommitted changes' : ''}`)
  if (r.stage === 'done' && ['moved', 'uncommitted'].includes(r.standing)) parts.push('the code changed while it read')
  return parts.join(' · ')
}

export function sentWords(r: Review): string {
  if (!r.sent) return ''
  const findings = r.report?.findings ?? []
  const sent = r.sent.findings.flatMap((i) => (findings[i] ? [findings[i]] : []))
  return `${counted(sent)} sent to ${r.sent.to || 'the session'}`
}

// The report as the cards in a Dispatch chat draw it.
export const asEvent = (r: Review): ReviewEvent => ({
  role: 'review',
  machine: r.machine,
  name: r.name,
  path: r.path,
  verdict: r.report?.verdict,
  summary: r.report?.summary,
  change: r.report?.change,
  findings: r.report?.findings ?? []
})

export type FeedReviewRow = { serverId: string; machine: string; waiting: number }

export function reviewFeedRows(servers: { server: { id: string; machine: string }; state?: { reviews_waiting?: number } }[]): FeedReviewRow[] {
  return servers.flatMap(({ server, state }) => {
    const waiting = state?.reviews_waiting ?? 0
    return waiting > 0 ? [{ serverId: server.id, machine: server.machine, waiting }] : []
  })
}

export function reviewFeedSubtitle(row: FeedReviewRow, serverCount: number): string {
  const text = row.waiting === 1 ? '1 branch needs you' : `${row.waiting} branches need you`
  return serverCount > 1 ? `${text} · ${row.machine}` : text
}
