import type { PullInfo } from '@/dashboard/model'

export type Severity = 'high' | 'medium' | 'low'
export type Finding = { severity: Severity; place: string; text: string; title?: string; problem?: string; fix?: string }
export type Change = { problem?: string; now?: string; how?: string }
export type Report = { verdict: 'ready' | 'changes'; summary?: string; base?: string; change?: Change; findings: Finding[] }
export type Review = {
  id: string
  machine: string
  name: string
  path: string
  branch: string
  stage: 'offered' | 'waiting' | 'reading' | 'done' | 'failed'
  fresh: boolean
  separate?: boolean
  by_itself?: boolean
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
export type Worker = { name: string; agent: string; activity: 'active' | 'blocked' | 'idle' }
export type Row = {
  machine: string
  path: string
  folder: string
  branch: string
  ticket: string
  there: boolean
  pull: PullInfo | null
  sessions: Worker[]
  reviews: Review[]
}
export type Reviews = { rows: Row[]; stopped: boolean }

const LEVELS: Severity[] = ['high', 'medium', 'low']
export const open = (r?: Review) => r?.stage === 'waiting' || r?.stage === 'reading'
export const keyOf = (r: Row) => `${r.machine}:${r.path}:${r.branch}`
export const nameOf = (r: Row) => (r.ticket && r.ticket !== '-' ? r.ticket : r.branch)
const sentence = (text: string) => (text ? `${text[0].toUpperCase()}${text.slice(1)}.` : '')

export function counted(findings: Finding[]): string {
  return LEVELS.map((level): [Severity, number] => [level, findings.filter((f) => f.severity === level).length])
    .filter(([, n]) => n)
    .map(([level, n]) => `${n} ${level}`)
    .join(', ')
}

export const commitOf = (r: Review) => r.pull?.head || r.pin?.head || ''
export const outdated = (row: Row, r: Review) => Boolean(row.pull?.head && commitOf(r) && row.pull.head !== commitOf(r))

export type Standing = { word: string; tone: string; help: string; rank: number }

// Where a branch stands, from its newest review. What needs the person comes first.
export function standing(row: Row): Standing {
  const r = row.reviews[0]
  if (!r) return { word: 'Not reviewed', tone: '', help: '', rank: 2 }
  if (r.stage === 'offered') return { word: 'Review offered', tone: 'pending', help: 'There are new commits. Review starts it, and Dismiss leaves these commits without a review.', rank: 0 }
  if (r.stage === 'waiting') return { word: 'Review queued', tone: 'pending', help: r.note ? `Not asked yet: ${r.note}.` : 'Yardbell asks the session as soon as it is idle.', rank: 1 }
  if (r.stage === 'reading') return { word: 'Reviewing', tone: 'pending', help: r.note ? sentence(r.note) : '', rank: 1 }
  if (r.stage === 'failed') return { word: 'No report', tone: 'warn', help: sentence(r.note), rank: 0 }
  if (outdated(row, r)) return { word: 'Reviewed an older commit', tone: '', help: `${row.pull!.head!.slice(0, 7)} was pushed after the review of ${commitOf(r).slice(0, 7)}.`, rank: 2 }
  if (r.sent) return { word: `${r.sent.findings.length} sent to fix`, tone: 'pending', help: '', rank: 3 }
  if (r.dismissed) return { word: 'Dismissed', tone: '', help: 'You dismissed its findings in Dispatch.', rank: 3 }
  const findings = r.report?.findings || []
  if (r.report?.verdict === 'ready') return { word: findings.length ? `Ready, ${counted(findings)}` : 'Ready', tone: 'ok', help: '', rank: 4 }
  return { word: counted(findings) || 'Changes needed', tone: findings.some((f) => f.severity === 'high') ? 'bad' : 'warn', help: '', rank: 0 }
}

const s = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`

// What the findings come to: high and medium ones are to fix, low ones are small notes.
export function verdict(report: Report): { tone: string; head: string; notes: string } {
  const of = (level: Severity) => report.findings.filter((f) => f.severity === level).length
  const toFix = report.findings.length - of('low')
  const notes = of('low') ? s(of('low'), 'small note', 'small notes') : ''
  if (toFix) return { tone: of('high') ? 'bad' : 'warn', head: `${toFix} to fix: ${counted(report.findings.filter((f) => f.severity !== 'low'))}`, notes }
  if (report.verdict !== 'ready') return { tone: 'warn', head: 'The reviewer asks for changes', notes }
  return { tone: 'ok', head: of('low') ? 'Nothing to fix' : 'No problems found', notes }
}

// High and medium ones are to fix. Small notes are chosen only when there is nothing else.
export function firstPicks(findings: Finding[]): number[] {
  const all = findings.map((_, i) => i)
  const toFix = all.filter((i) => findings[i].severity !== 'low')
  return toFix.length ? toFix : all
}

export function arranged(rows: Row[]): { here: Row[]; resting: Row[] } {
  const sorted = [...rows].sort((a, b) => standing(a).rank - standing(b).rank || nameOf(a).localeCompare(nameOf(b), undefined, { numeric: true }))
  const active = (r: Row) => r.sessions.length > 0 || Boolean(r.pull) || open(r.reviews[0])
  return { here: sorted.filter(active), resting: sorted.filter((r) => !active(r)) }
}
