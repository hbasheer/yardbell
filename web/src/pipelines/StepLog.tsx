import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { ChevronRight } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import { Markdown } from '@/lib/markdown'
import { api, clock, logEntries, passed, type LogItem, type Run, type Step } from './model'

type Transcript = {
  available?: boolean
  why?: string
  loading?: boolean
  error?: string
  path?: string
  machine?: string
  transcript?: {
    summary?: string
    dropped?: number
    skipped?: number
    cut?: boolean
    files: string[]
    items: LogItem[]
  }
}

const help = 'text-xs leading-relaxed text-muted-foreground'
const transcripts = new Map<string, Transcript>()

function Fold({ open, summary, children }: { open?: boolean; summary: React.ReactNode; children: React.ReactNode }) {
  return (
    <details open={open} className="group/fold rounded-md border border-border text-xs">
      <summary className="flex cursor-pointer list-none items-center gap-1.5 px-2 py-1 [&::-webkit-details-marker]:hidden">
        <ChevronRight className="size-3 shrink-0 text-muted-foreground transition-transform group-open/fold:rotate-90 motion-reduce:transition-none" />
        {summary}
      </summary>
      {children}
    </details>
  )
}

function Call({ call, open }: { call: LogItem; open?: boolean }) {
  return (
    <Fold
      open={open}
      summary={
        <>
          <span className={cn('size-1.5 shrink-0 rounded-full', call.failed ? 'bg-destructive' : call.result ? 'bg-status-success' : 'bg-muted-foreground/40')} />
          <span className="font-medium">{call.name}</span>
          {call.input && <code className="min-w-0 truncate font-mono text-[11px] text-muted-foreground">{call.input}</code>}
          {call.failed && <span className="ml-auto shrink-0 text-destructive">failed</span>}
        </>
      }
    >
      {call.result ? <pre className="max-h-64 overflow-auto border-t border-border p-2 font-mono text-[11px] whitespace-pre-wrap">{call.result}</pre> : <p className={cn(help, 'border-t border-border p-2')}>No result was saved.</p>}
    </Fold>
  )
}

function Conversation({ got }: { got: Transcript }) {
  const t = got.transcript!
  return (
    <div id="pl-transcript" className="grid grid-cols-[minmax(0,1fr)] gap-2">
      {Boolean(t.dropped) && <p className={help}>The {t.dropped} oldest entries are left out.</p>}
      {logEntries(t.items).map((x, i) => {
        if (x.kind === 'agent') return <Markdown key={i} text={x.text || ''} />
        if (x.kind === 'prompt')
          return (
            <Fold key={i} summary={<span className="text-muted-foreground">Prompt from Yardbell{x.at ? ` · ${clock(x.at)}` : ''}</span>}>
              <p className="border-t border-border p-2 whitespace-pre-wrap">{x.text}</p>
            </Fold>
          )
        if (x.kind === 'call') return <Call key={i} call={x.call} open />
        if (x.list.length === 1) return <Call key={i} call={x.list[0]} />
        return (
          <Fold key={i} summary={<span className="text-muted-foreground">{x.list.length} actions</span>}>
            <div className="grid gap-1 border-t border-border p-2">
              {x.list.map((c, j) => (
                <Call key={j} call={c} />
              ))}
            </div>
          </Fold>
        )
      })}
      {Boolean(t.skipped) && (
        <p className={help}>
          {t.skipped} {t.skipped === 1 ? 'line was' : 'lines were'} too long to read, such as large tool output.
        </p>
      )}
      {t.cut && <p className={help}>The transcript is over 16 MB, so its end is missing here.</p>}
      <p className={help}>
        Read only, from {t.files.join(', ')} in <code className="font-mono">{got.path}</code> on {got.machine}.
      </p>
    </div>
  )
}

export function StepLog({ run, step, open, onToggle }: { run: Run; step: Step; open: boolean; onToggle: () => void }) {
  const st = run.steps?.[step.id]
  const key = `${run.id}:${step.id}:${st?.runs}:${st?.ended}`
  const [, redraw] = useState(0)
  const box = useRef<HTMLDivElement>(null)
  const read = () => {
    transcripts.set(key, { loading: true })
    redraw((n) => n + 1)
    api<Transcript>('GET', `/api/runs/${encodeURIComponent(run.id)}/steps/${encodeURIComponent(step.id)}/transcript`)
      .then(
        (out) => transcripts.set(key, out),
        (err) => transcripts.set(key, { error: err.message })
      )
      .finally(() => redraw((n) => n + 1))
  }
  useEffect(() => {
    if (st && !transcripts.has(key)) read()
  }, [key])
  const got: Transcript | undefined = st ? transcripts.get(key) : { available: false, why: 'The run has not reached this step.' }
  const ready = Boolean(got?.available)
  const none = got && !ready && !got.loading && !got.error
  // What went wrong is at the end.
  useLayoutEffect(() => {
    if (ready && open && !passed(st) && box.current) box.current.scrollTop = box.current.scrollHeight
  }, [key, ready, open])
  let body: React.ReactNode
  if (!got || got.loading) body = <p className={help} role="status">Reading the transcript{st?.machine ? ` from ${st.machine}` : ''}…</p>
  else if (got.error)
    body = (
      <p className="text-xs text-destructive" role="alert">
        {got.error}
      </p>
    )
  else if (ready) body = <Conversation got={got} />
  if (none)
    return (
      <section className="flex min-h-12 shrink-0 items-center border-t border-border px-4 py-2">
        <p id="pl-no-transcript" className={help}>
          {got.why}
          {run.conversation && ['plan', 'report'].includes(step.kind) && (
            <>
              {' '}
              <a href={`/dispatch?c=${encodeURIComponent(run.conversation)}`} className="underline">
                Open the conversation
              </a>
            </>
          )}
        </p>
      </section>
    )
  return (
    <section className="flex min-h-0 flex-col border-t border-border">
      <header className="flex h-9 shrink-0 items-center gap-2 px-3 text-xs">
        <Button id="pl-terminal-toggle" size="xs" variant="ghost" aria-expanded={open} onClick={onToggle}>
          {open ? 'Hide transcript' : 'Show transcript'}
        </Button>
        <strong className="font-semibold">{step.name}</strong>
        {got?.transcript?.summary && (
          <span id="pl-log-summary" className="min-w-0 truncate text-muted-foreground">
            {got.transcript.summary}
          </span>
        )}
        <span className="flex-1" />
        {(ready || got?.error) && (
          <Button size="xs" variant="ghost" onClick={read}>
            Read again
          </Button>
        )}
      </header>
      {open && (
        <div id="pl-log-body" ref={box} className="scrollbar-sleek min-h-0 flex-1 overflow-y-auto px-4 pb-4">
          {body}
        </div>
      )}
    </section>
  )
}
