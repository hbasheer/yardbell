import { useCallback, useEffect, useState } from 'react'
import { SquareTerminal } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { pill, PullBadge, RiskChip, TONE } from '@/dashboard/PullMarks'
import { follow } from '@/dashboard/DashboardPage'
import { pullStatus, reviewMark } from '@/dashboard/model'
import { cn } from '@/lib/class-names'
import { api } from '@/pipelines/model'
import { openGroups, refOf, repoOf, whenOf, type Opened, type OpenPulls, type Without } from './model'

const REFRESH = 10000

type Opens = { onOpenSession: (machine: string, name: string) => void }

const nameOf = (of: { ticket: string; branch: string }) => (of.ticket && of.ticket !== '-' ? of.ticket : of.branch)

function SessionButton({ machine, session, onOpenSession }: { machine: string; session: string } & Opens) {
  return (
    <Button size="icon-xs" variant="ghost" title="Open the session" aria-label={`Open the session ${session}`} onClick={() => onOpenSession(machine, session)} className="text-muted-foreground">
      <SquareTerminal className="size-3.5" />
    </Button>
  )
}

function ReviewChip({ o }: { o: Opened }) {
  const mark = reviewMark({ pull: o.pull, review: o.review } as Parameters<typeof reviewMark>[0])
  if (!mark) return null
  return (
    <a
      href={mark.href}
      title={mark.title}
      onClick={(ev) => {
        if (ev.metaKey || ev.ctrlKey || ev.shiftKey) return
        ev.preventDefault()
        follow(mark.href)
      }}
      className={cn(pill, TONE[mark.tone], 'hover:underline')}
    >
      {mark.word}
    </a>
  )
}

function Line({ name, about, href, marks, action, children }: { name: string; about?: string; href?: string; marks?: React.ReactNode; action?: React.ReactNode; children: React.ReactNode }) {
  return (
    <li data-open={name} className="flex items-start gap-2 px-3 py-2.5">
      <div className="grid min-w-0 flex-1 gap-1">
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[13px] leading-5">
          <span className="font-semibold break-all">{name}</span>
          {about && href && (
            <a
              href={href}
              target="_blank"
              rel="noopener"
              className="min-w-0 rounded-sm break-words underline-offset-2 outline-none hover:underline focus-visible:ring-[3px] focus-visible:ring-ring/50"
            >
              {about}
            </a>
          )}
        </p>
        {marks && <div className="flex flex-wrap items-center gap-1.5">{marks}</div>}
        <p className="text-xs break-words text-muted-foreground">{children}</p>
      </div>
      {action}
    </li>
  )
}

function List({ title, help, children }: { title: string; help?: string; children: React.ReactNode }) {
  return (
    <section aria-label={title} className="grid grid-cols-[minmax(0,1fr)] gap-2">
      <div className="px-1">
        <h2 className="text-[13px] font-semibold">{title}</h2>
        {help && <p className="text-xs text-muted-foreground">{help}</p>}
      </div>
      <ol className="rounded-xl border border-border bg-card [&>li+li]:border-t [&>li+li]:border-border/60">{children}</ol>
    </section>
  )
}

function WithoutLine({ w, onOpenSession }: { w: Without } & Opens) {
  return (
    <Line name={nameOf(w)} action={<SessionButton machine={w.machine} session={w.session} onOpenSession={onOpenSession} />}>
      {w.why || (nameOf(w) === w.branch ? w.machine : `${w.branch} · ${w.machine}`)}
    </Line>
  )
}

function Empty({ enabled }: { enabled: boolean }) {
  return (
    <div className="grid justify-items-center gap-2 rounded-xl border border-dashed border-border px-4 py-12 text-center">
      <p className="text-sm font-medium">{enabled ? 'No open pull requests' : 'Pull requests are not read'}</p>
      <p className="max-w-md text-xs leading-relaxed text-muted-foreground">
        {enabled ? (
          'The open pull and merge requests of your sessions are listed here, a moment after they are made.'
        ) : (
          <a href="/ui/settings#integrations" className="underline underline-offset-2">
            Turn them on in Settings
          </a>
        )}
      </p>
    </div>
  )
}

export function OpenTab({ onOpenSession }: Opens) {
  const [got, setGot] = useState<OpenPulls | null>(null)
  const [error, setError] = useState('')
  const read = useCallback(async () => {
    try {
      setGot(await api<OpenPulls>('GET', '/api/activity/open'))
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }, [])
  useEffect(() => {
    read()
    const again = setInterval(() => document.visibilityState === 'visible' && read(), REFRESH)
    return () => clearInterval(again)
  }, [read])
  return (
    <div className="scrollbar-sleek min-h-0 flex-1 overflow-auto">
      <div className="mx-auto grid w-full max-w-[1000px] grid-cols-[minmax(0,1fr)] gap-6 px-3 pt-4 pb-10 md:px-5">
        {error && (
          <p role="alert" className="text-sm text-destructive">
            Couldn't read the open pull requests: {error}
          </p>
        )}
        {!got && !error && <p className="text-sm text-muted-foreground">Reading the open pull requests…</p>}
        {got && !got.pulls.length && !got.left.length && <Empty enabled={got.enabled} />}
        {got &&
          openGroups(got.pulls).map(([title, pulls]) => (
            <List key={title} title={title}>
              {pulls.map((o) => (
                <Line
                  key={o.pull.url}
                  name={nameOf(o)}
                  about={o.pull.title}
                  href={o.pull.url}
                  marks={
                    <>
                      <PullBadge p={o.pull} />
                      {o.pull.draft && pullStatus(o.pull).word !== 'draft' && <span className={cn(pill, TONE[''])}>draft</span>}
                      <RiskChip p={o.pull} />
                      <ReviewChip o={o} />
                    </>
                  }
                  action={<SessionButton machine={o.machine} session={o.session} onOpenSession={onOpenSession} />}
                >
                  {[repoOf(o.pull.url || ''), o.machine].filter(Boolean).join(' · ')}
                </Line>
              ))}
            </List>
          ))}
        {got && got.left.length > 0 && (
          <List title="No session any more" help="Still open when Yardbell last asked. Their checks are not followed without a session.">
            {got.left.map((l) => (
              <Line key={l.pull.url} name={nameOf(l)} about={`${refOf(l.pull)} ${l.pull.title || ''}`.trim()} href={l.pull.url}>
                {[l.pull.repo, l.machine, l.seen && `last worked on ${whenOf(l.seen)}`].filter(Boolean).join(' · ')}
              </Line>
            ))}
          </List>
        )}
        {got?.enabled && got.without.length > 0 && (
          <List title="No pull request yet" help="Branches a session works on. A request shows up here once the branch is pushed and the request is made.">
            {got.without.map((w) => (
              <WithoutLine key={`${w.machine}/${w.branch}`} w={w} onOpenSession={onOpenSession} />
            ))}
          </List>
        )}
      </div>
    </div>
  )
}
