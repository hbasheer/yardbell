/* eslint-disable @typescript-eslint/no-explicit-any */
import { Fragment, useEffect, useState, useSyncExternalStore } from 'react'
import { ChevronRight, FlaskConical, GitPullRequest, SquareTerminal } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog'
import { cn } from '@/lib/class-names'
import { Markdown } from '@/lib/markdown'
import { describe as pullDetails, noun, pullStatus, ref } from '@/dashboard/model'
import { readReply } from '@/lib/reply'

type Request = { machine: string; name: string; onSuggest?: (data: any) => void }
type Mark = { at?: string; kind: string; text: string; ok?: boolean; url?: string }
type Entry = {
  at: string
  asked: string[]
  answer: string
  question: string
  summary: string
  did: { what: string }[]
  more: number
  files: string[]
  seconds: number
  news: Mark[]
  open: boolean
}

let current: Request | null = null
const listeners = new Set<() => void>()
export function openInsights(r: Request) {
  current = r
  listeners.forEach((l) => l())
}
const close = () => openInsights(null as never)

const SHOWN = 10
const NOW: Record<string, string> = { active: 'working now', blocked: 'waiting for you now', idle: 'idle now' }
const TONE: Record<string, string> = {
  ok: 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300',
  bad: 'border-destructive/30 bg-destructive/10 text-destructive',
  warn: 'border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300',
  pending: 'border-sky-500/30 bg-sky-500/10 text-sky-700 dark:text-sky-300',
  done: 'border-violet-500/30 bg-violet-500/10 text-violet-700 dark:text-violet-300',
  '': 'border-border bg-muted/60 text-muted-foreground'
}
const pill = 'inline-flex h-5 shrink-0 items-center gap-1 rounded-full border px-2 text-[11px] whitespace-nowrap'

function duration(secs: number) {
  const mins = Math.floor(secs / 60)
  if (mins < 1) return 'under a minute'
  if (mins < 60) return `${mins} min`
  const h = Math.floor(mins / 60)
  return mins % 60 ? `${h} h ${mins % 60} min` : `${h} h`
}
function hour(stamp: string) {
  const d = new Date(stamp)
  return Number.isNaN(d.getTime()) ? '' : d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
}
function clock(stamp: string) {
  const d = new Date(stamp)
  if (Number.isNaN(d.getTime())) return ''
  return d.toDateString() === new Date().toDateString() ? hour(stamp) : `${d.toLocaleDateString([], { day: 'numeric', month: 'short' })}, ${hour(stamp)}`
}
function day(stamp: string) {
  const d = new Date(stamp)
  if (Number.isNaN(d.getTime())) return ''
  const today = new Date()
  if (d.toDateString() === today.toDateString()) return 'Today'
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1)
  if (d.toDateString() === yesterday.toDateString()) return 'Yesterday'
  return d.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'long', year: d.getFullYear() === today.getFullYear() ? undefined : 'numeric' })
}
const times = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`
const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1)
const testResults = (t: any): Mark[] => t.runs.filter((r: Mark) => r.kind === 'test' && r.ok !== undefined)

function where(data: any) {
  const t = data.timeline
  if (!t) return data.machine
  return [data.machine, t.folder, t.branch, t.agent, `${t.started ? 'started' : 'watched since'} ${clock(t.since)}`].filter(Boolean).join(' · ')
}

function totals(t: any) {
  const { working, waiting } = t.totals
  const spent = [working > 0 && `worked ${duration(working)}`, waiting >= 60 && `waited for you ${duration(waiting)}`].filter(Boolean).join(', ')
  const tests = testResults(t)
  const failed = tests.filter((r) => !r.ok).length
  const result = !failed ? ' passed' : failed === tests.length ? ' failed' : `, ${failed} failed`
  return [spent, tests.length && `${times(tests.length, 'test run')}${result}`]
    .filter(Boolean)
    .map((part) => `${capital(String(part))}.`)
    .join(' ')
}

const MARKS = /`([^`]+)`|\*\*([^*]+)\*\*|\[([^\]]+)\]\([^)\s]+\)/g
const plain = (text: string): string => text.replace(MARKS, (_, code, bold, label) => code ?? plain(bold ?? label))

// The first line that says something, so no heading, table or block of code.
function firstLine(text: string) {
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

const WARN = 'text-amber-700 dark:text-amber-400'
function told(r: Entry, activity: string) {
  const asks = firstLine(r.question)
  if (asks) return r.open ? { text: `Waiting for you: ${asks}`, tone: WARN } : { text: `It asked: ${asks}`, tone: '' }
  if (r.open) return activity === 'blocked' ? { text: 'Waiting for you', tone: WARN } : { text: 'Working now', tone: 'text-emerald-700 dark:text-emerald-400' }
  return { text: firstLine(r.answer) || 'No answer.', tone: '' }
}

function Part({ title, note, children }: { title: string; note?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="grid min-w-0 gap-1.5">
      <h3 className="text-xs font-semibold">{title}</h3>
      {note && <p className="text-xs text-muted-foreground">{note}</p>}
      {children}
    </section>
  )
}

const Mono = ({ text }: { text: string }) => (
  <pre className="max-h-64 overflow-auto rounded-lg border border-border/60 bg-muted/30 p-3 font-mono text-[12px] whitespace-pre-wrap">{text}</pre>
)

function Runs({ runs }: { runs: Mark[] }) {
  return (
    <ul className="grid gap-1.5">
      {runs.map((r, i) => {
        const Icon = r.kind === 'pull' ? GitPullRequest : r.kind === 'test' ? FlaskConical : SquareTerminal
        return (
          <li key={i} className="flex items-start gap-2 text-xs">
            <span className="w-14 shrink-0 text-muted-foreground tabular-nums">{r.at ? hour(r.at) : ''}</span>
            <Icon className="mt-0.5 size-3 shrink-0 text-muted-foreground" aria-hidden />
            <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
              {r.url ? (
                <a href={r.url} target="_blank" rel="noopener" className="hover:underline">
                  {r.text}
                </a>
              ) : r.kind === 'pull' ? (
                r.text
              ) : (
                <code className="font-mono text-[11.5px]">{r.text}</code>
              )}
            </span>
            {r.ok === true && <span className={cn(pill, TONE.ok)}>Passed</span>}
            {r.ok === false && <span className={cn(pill, TONE.bad)}>Failed</span>}
          </li>
        )
      })}
    </ul>
  )
}

function Asked({ r, activity }: { r: Entry; activity: string }) {
  const says = told(r, activity)
  const took = capital([r.seconds > 0 && duration(r.seconds), r.summary].filter(Boolean).join(', '))
  return (
    <details data-request className="group/request">
      <summary className="grid cursor-pointer list-none grid-cols-[3.5rem_minmax(0,1fr)_auto] gap-x-2 px-2 py-2.5 hover:bg-accent/40 [&::-webkit-details-marker]:hidden">
        <span className="pt-px text-xs text-muted-foreground tabular-nums">{hour(r.at)}</span>
        <span className="grid min-w-0 gap-0.5 text-[13px] [overflow-wrap:anywhere]">
          <span className="line-clamp-2 font-medium group-open/request:line-clamp-none group-open/request:whitespace-pre-wrap">{r.asked.join('\n')}</span>
          <span className={cn('line-clamp-2 text-muted-foreground group-open/request:hidden', says.tone)}>{says.text}</span>
          {took && <span className="text-xs text-muted-foreground tabular-nums">{took}</span>}
        </span>
        <ChevronRight className="mt-0.5 size-3.5 text-muted-foreground transition-transform group-open/request:rotate-90 motion-reduce:transition-none" aria-hidden />
      </summary>
      <div className="grid gap-4 px-2 pt-1 pb-4 sm:pl-[4.5rem]">
        {r.answer && <Markdown text={r.answer} className="grid gap-2 text-[13px] leading-relaxed [overflow-wrap:anywhere]" />}
        {r.question ? (
          <Part title={r.open ? 'It asks you' : 'It asked'}>
            <Markdown text={r.question} />
          </Part>
        ) : (
          (r.open || !r.answer) && <p className={cn('text-[13px] text-muted-foreground', says.tone)}>{says.text}</p>
        )}
        {r.files.length > 0 && (
          <Part title="Files">
            <ul className="grid gap-0.5 font-mono text-[12px] [overflow-wrap:anywhere]">
              {r.files.map((file) => (
                <li key={file}>{file}</li>
              ))}
            </ul>
          </Part>
        )}
        {r.news.length > 0 && (
          <Part title="Tests and pull requests">
            <Runs runs={r.news} />
          </Part>
        )}
        {r.did.length > 0 && (
          <Part title="Steps" note={r.more > 0 && `${times(r.more, 'older step')} not shown.`}>
            <ol className="grid gap-0.5 text-xs text-muted-foreground [overflow-wrap:anywhere]">
              {r.did.map((a, i) => (
                <li key={i}>{a.what}</li>
              ))}
            </ol>
          </Part>
        )}
      </div>
    </details>
  )
}

function Requests({ data, requests, onAll }: { data: any; requests: Entry[]; onAll: () => Promise<void> }) {
  const [count, setCount] = useState(SHOWN)
  const [reading, setReading] = useState(false)
  const [error, setError] = useState('')
  const rows = requests.slice(-count).reverse()
  const left = requests.length + data.older - rows.length
  const earlier = async () => {
    setError('')
    setReading(true)
    try {
      if (data.older) await onAll()
      setCount(count + SHOWN)
    } catch (e) {
      setError((e as Error).message)
    }
    setReading(false)
  }
  if (!rows.length) return <p className="text-[13px] text-muted-foreground">No request yet.</p>
  let last = 'Today'
  return (
    <section className="grid gap-2">
      {data.work.shared && <p className={cn('text-xs', WARN)}>Another session runs in this folder, so this may be from that session.</p>}
      <ol className="-mx-2 divide-y divide-border/60 border-y border-border/60">
        {rows.map((r) => {
          const at = day(r.at)
          const head = at !== last && at
          last = at
          return (
            <Fragment key={r.at}>
              {head && <li className="bg-muted/30 px-2 py-1 text-[11px] font-medium text-muted-foreground">{head}</li>}
              <li>
                <Asked r={r} activity={data.activity} />
              </li>
            </Fragment>
          )
        })}
      </ol>
      {error && (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      )}
      {left > 0 ? (
        <Button variant="link" size="xs" className="h-auto justify-self-start p-0 text-xs" disabled={reading} onClick={earlier}>
          {reading ? 'Reading earlier requests…' : left > SHOWN ? `Show ${SHOWN} of ${left} earlier` : `Show ${left} earlier`}
        </Button>
      ) : (
        data.work.partial && <p className="text-xs text-muted-foreground">This is a long session, so its oldest requests are not shown.</p>
      )}
    </section>
  )
}

function Screen({ data }: { data: any }) {
  if (data.work?.screen) return <Mono text={data.work.screen} />
  return (
    <p className="text-xs text-muted-foreground">
      {data.scrollback_error ? `Could not read the terminal: ${data.scrollback_error}` : 'Yardbell cannot show the terminal of this session.'}
    </p>
  )
}

function Details({ data, seen }: { data: any; seen: Mark[] }) {
  const t = data.timeline
  const facts = [
    ['Title', data.work?.title],
    t && [t.started ? 'Started' : 'Watched since', clock(t.since)],
    t?.ended && ['Ended', clock(t.ended)],
    ['Machine', data.machine],
    ['Folder', t?.folder],
    ['Branch', t?.branch],
    ['Agent', t?.agent]
  ].filter((fact) => fact?.[1])
  return (
    <details className="group/folded">
      <summary className="flex w-fit cursor-pointer list-none items-center gap-1 text-xs font-semibold [&::-webkit-details-marker]:hidden">
        <ChevronRight className="size-3.5 text-muted-foreground transition-transform group-open/folded:rotate-90 motion-reduce:transition-none" />
        Details
      </summary>
      <div className="grid gap-5 pt-3">
        <dl className="grid grid-cols-2 gap-x-6 gap-y-2.5 sm:grid-cols-3">
          {facts.map(([k, v]) => (
            <div key={k} className={cn('min-w-0', k === 'Title' && 'col-span-full')}>
              <dt className="text-[11px] text-muted-foreground">{k}</dt>
              <dd className="text-[13px] [overflow-wrap:anywhere]">{v}</dd>
            </div>
          ))}
        </dl>
        {t && !t.started && <p className="text-xs text-muted-foreground">It was already running when Yardbell started watching it, so the times count from then.</p>}
        {(data.task || data.from) && (
          <Part title="Task" note={data.task && 'The prompt this session started with.'}>
            {data.task && <Mono text={data.task} />}
            {data.from && (
              <p className="text-xs text-muted-foreground">
                From the task <strong className="font-medium text-foreground">{data.from.name}</strong>, version {data.from.version}
                {data.from.current !== data.from.version ? `. It is at version ${data.from.current} now` : ''}.
              </p>
            )}
          </Part>
        )}
        {seen.length > 0 && (
          <Part title="What else Yardbell saw" note="Newest first. Those without a time are from before Yardbell watched it.">
            <Runs runs={seen} />
          </Part>
        )}
        {data.requests && (data.work?.screen || data.scrollback_error) && (
          <Part title="End of its terminal">
            <Screen data={data} />
          </Part>
        )}
      </div>
    </details>
  )
}

function Body({ data, onAll }: { data: any; onAll: () => Promise<void> }) {
  const t = data.timeline
  const p = data.pull
  const line = t ? totals(t) : ''
  const tests = t && !data.requests ? testResults(t).reverse() : []
  const seen = data.requests ? [] : [...data.earlier, ...(t?.runs ?? []).filter((r: Mark) => !tests.includes(r))].reverse()
  return (
    <div className="grid gap-5">
      {p && (
        <div className="flex flex-wrap items-center gap-2 rounded-lg border border-border/60 px-3 py-2 text-[13px]">
          <GitPullRequest className="size-3.5 text-muted-foreground" aria-label={noun(p)} />
          <a href={p.url} target="_blank" rel="noopener" className="min-w-0 truncate hover:underline" title={pullDetails(p)}>
            <span className="text-muted-foreground tabular-nums">{ref(p)}</span> {p.title}
          </a>
          <span className={cn(pill, TONE[pullStatus(p).tone])}>{pullStatus(p).word}</span>
        </div>
      )}
      {line && <p className="text-[13px]">{line}</p>}
      {data.requests ? (
        <Requests data={data} requests={data.requests} onAll={onAll} />
      ) : t || data.work?.screen ? (
        <>
          {tests.length > 0 && (
            <Part title="Test runs">
              <Runs runs={tests} />
            </Part>
          )}
          <Part title="End of its terminal" note="Yardbell cannot read what was asked in this session, so this is what its terminal shows.">
            <Screen data={data} />
          </Part>
        </>
      ) : (
        <div className="rounded-lg border border-dashed border-border px-4 py-6 text-center">
          <p className="text-[13px] font-medium">Nothing recorded yet</p>
          <p className="mx-auto mt-1 max-w-md text-xs text-muted-foreground">
            Yardbell checks {data.machine} regularly and has not seen this session since it appeared. Open Insights again in a moment.
          </p>
        </div>
      )}
      <Details data={data} seen={seen} />
    </div>
  )
}

async function read(r: Request, all = false) {
  const path = `/sessions/${encodeURIComponent(r.machine)}/${encodeURIComponent(r.name)}/insights${all ? '?all=1' : ''}`
  const res = await fetch(path, { headers: { Accept: 'application/json' } })
  if (res.status === 401) {
    location.href = '/login'
    throw new Error('Log in again')
  }
  const d = await readReply(res)
  if (!res.ok) throw new Error(d.error || `Request failed (${res.status})`)
  return d
}

export function InsightsHost() {
  const req = useSyncExternalStore(
    (l) => {
      listeners.add(l)
      return () => listeners.delete(l)
    },
    () => current
  )
  const [data, setData] = useState<any>(null)
  const [error, setError] = useState('')

  useEffect(() => {
    setData(null)
    setError('')
    if (!req) return
    let gone = false
    read(req).then(
      (d) => !gone && setData(d),
      (e) => !gone && setError(e.message)
    )
    return () => {
      gone = true
    }
  }, [req])

  if (!req) return null
  const t = data?.timeline
  const status = !data ? '' : t?.ended ? 'Ended' : data.live ? (NOW[data.activity] ? `Running, ${NOW[data.activity]}` : 'Running') : 'No longer running'
  const statusTone = !data ? '' : t?.ended || !data.live ? '' : data.activity === 'active' ? 'ok' : data.activity === 'blocked' ? 'warn' : ''
  const readAll = async () => {
    const every = await read(req, true)
    if (current === req) setData(every)
  }

  return (
    <Dialog open onOpenChange={(o) => !o && close()}>
      <DialogContent aria-describedby={undefined} className="flex max-h-[min(88dvh,900px)] w-[calc(100vw-2rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-3xl">
        <header className="shrink-0 border-b border-border/60 px-5 py-4">
          <div className="flex items-start gap-3">
            <div className="min-w-0 flex-1">
              <p className="text-[11px] font-medium tracking-[0.05em] text-muted-foreground uppercase">Insights</p>
              <DialogTitle className="truncate text-base">{req.name}</DialogTitle>
            </div>
            {status && <span className={cn(pill, TONE[statusTone], 'mt-1')}>{status}</span>}
          </div>
          <DialogDescription className="text-xs [overflow-wrap:anywhere]">{data ? where(data) : `Reading ${req.name} on ${req.machine}…`}</DialogDescription>
        </header>
        <div className="scrollbar-sleek min-h-0 flex-1 overflow-y-auto px-5 py-5">
          {error ? (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          ) : !data ? (
            <div className="grid gap-3">
              {[0, 1, 2].map((i) => (
                <div key={i} className="h-16 animate-pulse rounded-lg bg-muted/50" />
              ))}
            </div>
          ) : (
            <Body data={data} onAll={readAll} />
          )}
        </div>
        <footer className="flex shrink-0 flex-wrap items-center gap-2 border-t border-border/60 bg-muted/20 px-5 py-3">
          {data && <p className="mr-auto text-xs text-muted-foreground">Asks Dispatch to read this session and propose a clearer prompt for next time.</p>}
          <Button variant="ghost" size="sm" className="ml-auto" onClick={close}>
            Close
          </Button>
          {data && req.onSuggest && (
            <Button
              size="sm"
              autoFocus
              onClick={() => {
                const { machine, name, suggest, from } = data
                close()
                req.onSuggest!({ machine, name, suggest, from })
              }}
            >
              Suggest a better prompt
            </Button>
          )}
        </footer>
      </DialogContent>
    </Dialog>
  )
}
