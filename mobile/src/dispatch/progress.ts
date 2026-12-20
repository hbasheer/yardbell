import { sessionKey } from './blocks'
import { optionLabel, readable } from './cards/model'
import { timeAgo } from './listModel'
import type { ActionEvent, DispatchEvent, Progress, SessionEvent, Stage } from './types'

const STRIP_LINES = 3

const PAST: Record<string, string> = { blocked: 'Asked you something', idle: 'Stopped', ended: 'Closed' }

export const lineKey = (line: Progress) => (line.run ? `run:${line.run}` : sessionKey(line))

// A step that waits for approval sits in the same place, so only one of the two shows.
export function overTheBox(lines: readonly Progress[], { waiting, typing }: { waiting: boolean; typing: boolean }): Progress[] {
  return waiting || typing ? [] : lines.filter((line) => line.open)
}

export function strip(lines: Progress[], all: boolean): { lines: Progress[]; toggle: string | null } {
  const more = lines.length - STRIP_LINES
  if (more <= 0) return { lines, toggle: null }
  return all ? { lines, toggle: 'Show fewer' } : { lines: lines.slice(0, STRIP_LINES), toggle: `and ${more} more` }
}

export const lineTitle = (line: Progress) => line.title || line.name

export const lineWhere = (line: Progress) => [line.title ? line.name : '', line.machine && `on ${line.machine}`].filter(Boolean).join(' ')

export function apart(lines: readonly Progress[], line: Progress): string {
  const twins = lines.filter((l) => l !== line && lineTitle(l) === lineTitle(line))
  if (!twins.length) return ''
  return line.machine && twins.some((l) => l.name === line.name) ? `on ${line.machine}` : line.name
}

export const stageLabel = (stage: Stage) => `${stage.name}: ${stage.state}`

export const lineLabel = (line: Progress) =>
  `${[lineTitle(line), lineWhere(line), line.now].filter(Boolean).join(', ')}. ${line.stages.map(stageLabel).join(', ')}`

export const sessionLine = (lines: readonly Progress[], event: { machine: string; name: string }) => lines.find((line) => lineKey(line) === sessionKey(event))

export const asksNow = (event: SessionEvent, line: Progress | undefined) =>
  event.state === 'blocked' && !event.answer && (!line || line.state === 'blocked' || line.state === 'offline')

export const lastSaid = (event: SessionEvent, earlier: readonly SessionEvent[]) => [...earlier, event].findLast((e) => e.said)?.said ?? ''

export function earlierLine(event: SessionEvent, now = Date.now()): { when: string; text: string } {
  const when = [PAST[event.state] ?? event.state, event.at && timeAgo(event.at, now)].filter(Boolean).join(' · ')
  const text = event.answer ? `You answered ${optionLabel(event.answer.label)}` : event.said || (readable(event.screen ?? '').split('\n').at(-1) ?? '').trim()
  return { when, text }
}

// What a step started: its runs always, its session only once that is over and left no card.
export function startedBy(step: ActionEvent, lines: readonly Progress[], events: readonly DispatchEvent[]): Progress[] {
  if (!step.result?.ok) return []
  const { text, session } = step.result
  if (step.tool === 'run_pipeline') return lines.filter((line) => line.run && text.includes(`"${line.run}"`))
  if (step.tool !== 'start_session' || !session) return []
  const key = sessionKey(session)
  if (events.some((e) => (e.role === 'session' || e.role === 'review') && sessionKey(e) === key)) return []
  return lines.filter((line) => !line.open && lineKey(line) === key)
}

// The same list is kept while nothing moved, so that the cards are not drawn again on every poll.
export const keptProgress = (shown: Progress[], next: Progress[] = []) => (JSON.stringify(shown) === JSON.stringify(next) ? shown : next)
