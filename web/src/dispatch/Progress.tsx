import { useState } from 'react'
import { ChevronRight } from 'lucide-react'
import { cn } from '@/lib/class-names'
import { ago, lineKey, type Progress, type Stage } from './model'

const SHOWN = 3
const MARKS: Record<Stage['state'], string> = { done: 'done', now: 'now', failed: 'failed', next: 'next' }
export const STANDINGS: Record<Progress['state'], { word: string; dot: string; text: string }> = {
  blocked: { word: 'Waiting for you', dot: 'bg-status-warning', text: 'text-status-warning-text' },
  failed: { word: 'Needs a look', dot: 'bg-destructive', text: 'text-destructive' },
  working: { word: 'Working', dot: 'bg-status-success motion-safe:animate-pulse', text: 'text-foreground' },
  waiting: { word: 'Waiting', dot: 'bg-muted-foreground/60', text: 'text-muted-foreground' },
  offline: { word: 'Offline', dot: 'bg-muted-foreground/40', text: 'text-muted-foreground' },
  done: { word: 'Finished', dot: 'bg-status-success', text: 'text-muted-foreground' },
  ended: { word: 'Closed', dot: 'bg-muted-foreground/40', text: 'text-muted-foreground' }
}

const fill = (mark: Stage['state'], state: Progress['state']) =>
  mark === 'done'
    ? 'bg-status-success'
    : mark === 'failed'
      ? 'bg-destructive'
      : mark === 'next'
        ? 'bg-muted-foreground/20'
        : state === 'blocked'
          ? 'bg-status-warning'
          : cn('bg-foreground/70', state === 'working' && 'motion-safe:animate-pulse')

export function ProgressBar({ line, labels }: { line: Progress; labels?: boolean }) {
  return (
    <ol aria-label="Steps" className="flex min-w-0 gap-1">
      {line.stages.map((s, i) => (
        <li key={i} aria-current={s.state === 'now' ? 'step' : undefined} title={`${s.name}: ${MARKS[s.state]}`} className="min-w-0 flex-1">
          <span className={cn('block h-1 rounded-full', fill(s.state, line.state))} />
          <span
            className={cn(
              labels ? 'mt-1 block truncate text-[11px]' : 'sr-only',
              s.state === 'now' ? 'font-medium text-foreground' : s.state === 'failed' ? 'text-destructive' : 'text-muted-foreground'
            )}
          >
            {s.name}
            <span className="sr-only">: {MARKS[s.state]}</span>
          </span>
        </li>
      ))}
    </ol>
  )
}

type Open = (line: Progress) => void

// A narrow page has no room for the session and machine of every line, only for what tells two apart.
function apartFrom(lines: Progress[], line: Progress) {
  const twins = lines.filter((l) => l !== line && (l.title || l.name) === (line.title || line.name))
  if (!twins.length) return ''
  return line.machine && twins.some((l) => l.name === line.name) ? `on ${line.machine}` : line.name
}

export function ProgressLine({ line, labels, apart, onOpen }: { line: Progress; labels?: boolean; apart?: string; onOpen?: Open }) {
  const standing = STANDINGS[line.state]
  const where = [line.title ? line.name : '', line.machine && `on ${line.machine}`].filter(Boolean).join(' ')
  return (
    <div
      data-line={lineKey(line)}
      title={line.since ? `Started ${ago(line.since)}` : undefined}
      className={cn('group/line relative grid gap-1.5 rounded-lg px-2 py-1.5', onOpen && 'hover:bg-accent/60')}
    >
      <div className="flex min-w-0 items-center gap-2 text-xs">
        <span className={cn('size-1.5 shrink-0 rounded-full', standing.dot)} />
        {onOpen ? (
          <button
            type="button"
            onClick={() => onOpen(line)}
            className="min-w-0 shrink truncate text-left font-medium text-foreground outline-none after:absolute after:inset-0 after:rounded-lg focus-visible:after:ring-2 focus-visible:after:ring-ring/60"
          >
            {line.title || line.name}
          </button>
        ) : (
          <span className="min-w-0 shrink truncate font-medium text-foreground">{line.title || line.name}</span>
        )}
        <span className="min-w-0 shrink-[3] truncate text-muted-foreground max-sm:hidden">{where}</span>
        {apart && <span className="max-w-[40%] shrink-0 truncate text-muted-foreground sm:hidden">{apart}</span>}
        <span className={cn('ml-auto max-w-[55%] shrink-0 truncate', standing.text)}>{line.now}</span>
        {onOpen && <ChevronRight className="size-3 shrink-0 text-muted-foreground/60 group-hover/line:text-foreground" />}
      </div>
      <ProgressBar line={line} labels={labels} />
    </div>
  )
}

// What is in progress, always in the same place, however far the conversation has moved on.
export function ProgressStrip({ lines, opener }: { lines: Progress[]; opener: (line: Progress) => Open | undefined }) {
  const [all, setAll] = useState(false)
  const open = lines.filter((l) => l.open)
  if (!open.length) return null
  const shown = all ? open : open.slice(0, SHOWN)
  return (
    <section aria-label="In progress" className="shrink-0 border-t border-border/60 pt-1.5">
      <div className="mx-auto grid max-h-72 w-full max-w-3xl gap-0.5 overflow-y-auto px-2">
        {shown.map((l) => (
          <ProgressLine key={lineKey(l)} line={l} apart={apartFrom(open, l)} onOpen={opener(l)} />
        ))}
        {open.length > SHOWN && (
          <button
            type="button"
            aria-expanded={all}
            onClick={() => setAll(!all)}
            className="justify-self-start rounded px-2 py-0.5 text-[11px] text-muted-foreground hover:text-foreground"
          >
            {all ? 'Show fewer' : `and ${open.length - SHOWN} more`}
          </button>
        )}
      </div>
    </section>
  )
}
