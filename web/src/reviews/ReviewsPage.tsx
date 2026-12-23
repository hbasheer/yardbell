import { useCallback, useEffect, useId, useState } from 'react'
import { ChevronRight, Eye, SquareTerminal, Trash2 } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { pill, PullBadge, RiskChip, TONE } from '@/dashboard/PullMarks'
import { cn } from '@/lib/class-names'
import { confirmAction } from '@/lib/confirm'
import { ago, api, clock } from '@/pipelines/model'
import { useQuery } from '@/pipelines/PipelinesPage'
import { EmptyState } from '@/settings/ui'
import { arranged, counted, firstPicks, keyOf, nameOf, open, standing, verdict, type Finding, type Report, type Review, type Reviews, type Row } from './model'

const REFRESH = 4000
const TEXT: Record<string, string> = { bad: 'text-destructive', warn: 'text-amber-700 dark:text-amber-300', ok: 'text-emerald-700 dark:text-emerald-300' }
const LEVEL_TONE: Record<string, string> = { high: 'bad', medium: 'warn', low: '' }

function ChangeRows({ report }: { report: Report }) {
  const rows = (
    [
      ['Problem', report.change?.problem],
      ['Now', report.change?.now],
      ['How', report.change?.how]
    ] as [string, string | undefined][]
  ).filter(([, text]) => text)
  if (!rows.length) return null
  return (
    <dl className="grid gap-1 text-[13px] leading-relaxed">
      {rows.map(([word, text]) => (
        <div key={word} className="grid grid-cols-[3.75rem_minmax(0,1fr)] gap-2">
          <dt className="text-xs leading-[1.7] font-semibold text-muted-foreground">{word}</dt>
          <dd className="break-words">{text}</dd>
        </div>
      ))}
    </dl>
  )
}

function FindingRow({ f, picked, onPick }: { f: Finding; picked: boolean; onPick?: () => void }) {
  const id = useId()
  return (
    <li className="flex gap-2.5 py-2">
      {onPick && <input id={id} type="checkbox" checked={picked} onChange={onPick} className="mt-1 size-3.5 shrink-0 accent-foreground" />}
      <label htmlFor={onPick ? id : undefined} className="grid min-w-0 flex-1 gap-0.5 text-[13px] leading-relaxed">
        <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span className={cn(pill, TONE[LEVEL_TONE[f.severity]])}>{f.severity}</span>
          {f.title && <span className="min-w-0 font-semibold break-words">{f.title}</span>}
        </span>
        <span className="break-words">{f.problem || (f.title ? '' : f.text)}</span>
        {f.fix && (
          <span className="break-words">
            <span className="font-semibold text-muted-foreground">Fix:</span> {f.fix}
          </span>
        )}
        {f.place && <span className="font-mono text-[11.5px] break-all text-muted-foreground">{f.place}</span>}
      </label>
    </li>
  )
}

function ReportCard({ r, canFix, onFix }: { r: Review; canFix: boolean; onFix: (findings: number[]) => Promise<void> }) {
  const report = r.report!
  const [picks, setPicks] = useState(() => new Set(firstPicks(report.findings)))
  const [busy, setBusy] = useState(false)
  const v = verdict(report)
  const choosing = canFix && !r.sent && report.findings.length > 0
  const toggle = (i: number) =>
    setPicks((old) => {
      const next = new Set(old)
      if (!next.delete(i)) next.add(i)
      return next
    })
  const fix = async () => {
    setBusy(true)
    await onFix([...picks])
    setBusy(false)
  }
  return (
    <div className="grid gap-3">
      <ChangeRows report={report} />
      <div data-verdict={v.tone} className={cn('grid gap-0.5 rounded-lg border px-3 py-2 text-[13px] leading-relaxed', TONE[v.tone], 'text-foreground dark:text-foreground')}>
        <p className="flex flex-wrap items-baseline gap-x-2.5 text-xs text-muted-foreground">
          <strong className={cn('text-[13.5px] font-semibold', TEXT[v.tone])}>{v.head}</strong>
          {v.notes}
        </p>
        {report.summary && <p className="break-words">{report.summary}</p>}
      </div>
      {report.findings.length > 0 && (
        <ul className="divide-y divide-border/60">
          {report.findings.map((f, i) => (
            <FindingRow key={i} f={f} picked={picks.has(i)} onPick={choosing ? () => toggle(i) : undefined} />
          ))}
        </ul>
      )}
      {choosing && (
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" disabled={busy || !picks.size} onClick={fix}>
            {busy ? 'Sending…' : `Fix ${picks.size} ${picks.size === 1 ? 'finding' : 'findings'}`}
          </Button>
        </div>
      )}
      {r.sent && (
        <p className="text-xs text-muted-foreground">
          {counted(r.sent.findings.map((i) => report.findings[i]).filter(Boolean))} sent to {r.sent.to || 'the session'}, {clock(r.sent.at)}
        </p>
      )}
    </div>
  )
}

function ReadBy({ r }: { r: Review }) {
  const commit = r.pin?.head?.slice(0, 7)
  const parts = [r.fresh ? `Read by a separate session, ${r.name || 'starting'}` : `Read in ${r.name}`]
  if (commit) parts.push(`commit ${commit}${r.pin?.changes ? ' with uncommitted changes' : ''}`)
  if (r.stage === 'done' && ['moved', 'uncommitted'].includes(r.standing)) parts.push('the code changed while it read')
  return <p className="text-xs text-muted-foreground">{parts.join(' · ')}</p>
}

function Earlier({ reviews }: { reviews: Review[] }) {
  const [shown, setShown] = useState('')
  if (!reviews.length) return null
  return (
    <section aria-label="Earlier reviews" className="grid gap-1 border-t border-border/60 pt-3">
      <h3 className="text-xs font-semibold text-muted-foreground">Earlier reviews</h3>
      <ul>
        {reviews.map((r) => {
          const word = r.report ? verdict(r.report).head : `No report: ${r.note}`
          return (
            <li key={r.id}>
              <button
                type="button"
                aria-expanded={shown === r.id}
                onClick={() => setShown(shown === r.id ? '' : r.id)}
                className="flex w-full items-center gap-2 rounded-md py-1 text-left text-xs outline-none hover:bg-accent/50 focus-visible:ring-[3px] focus-visible:ring-ring/50"
              >
                <ChevronRight aria-hidden className={cn('size-3 shrink-0 text-muted-foreground transition-transform', shown === r.id && 'rotate-90')} />
                <span className="w-24 shrink-0 text-muted-foreground tabular-nums">{clock(r.done || r.asked)}</span>
                <span className="min-w-0 truncate">{word}</span>
              </button>
              {shown === r.id && r.report && (
                <div className="py-2 pl-5">
                  <ReportCard r={r} canFix={false} onFix={async () => {}} />
                </div>
              )}
            </li>
          )
        })}
      </ul>
    </section>
  )
}

type Act = (work: () => Promise<unknown>) => Promise<void>

function Ticket({ row, expanded, stopped, onToggle, act, onOpenSession }: { row: Row; expanded: boolean; stopped: boolean; onToggle: () => void; act: Act; onOpenSession: (machine: string, name: string) => void }) {
  const at = standing(row)
  const newest = row.reviews[0]
  const session = row.sessions[0]
  const asked = open(newest)
  const ask = () => act(() => api('POST', '/api/reviews', session ? { machine: row.machine, name: session.name } : { machine: row.machine, path: row.path }))
  const fix = (findings: number[]) => act(() => api('POST', `/api/reviews/${newest.id}/fix`, { findings }))
  const remove = async () => {
    const many = row.reviews.length > 1
    const gone =
      newest.stage === 'waiting'
        ? `The queued review is cancelled${many ? ' and the reports of the others go too' : ''}.`
        : `${many ? 'Their reports go' : 'Its report goes'} too.`
    const sure = await confirmAction({
      title: `Delete ${many ? `the ${row.reviews.length} reviews` : 'the review'} of ${nameOf(row)}?`,
      body: `${gone} The branch and its code stay.`,
      confirm: 'Delete',
      danger: true
    })
    if (sure) await act(() => api('POST', '/api/reviews/delete', { machine: row.machine, path: row.path, branch: row.branch }))
  }
  const body = useId()
  return (
    <li data-review-row={row.branch} className="grid grid-cols-[minmax(0,1fr)]">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2 px-3 py-2.5">
        <button
          type="button"
          aria-expanded={expanded}
          aria-controls={body}
          onClick={onToggle}
          className="flex min-w-0 flex-1 basis-64 items-start gap-2 rounded-md text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
        >
          <ChevronRight aria-hidden className={cn('mt-1 size-3.5 shrink-0 text-muted-foreground transition-transform', expanded && 'rotate-90')} />
          <span className="grid min-w-0 gap-0.5">
            <span className="truncate text-[13px] font-semibold">{nameOf(row)}</span>
            <span className="truncate text-xs text-muted-foreground">
              {[row.pull?.title || (nameOf(row) !== row.branch && row.branch), row.machine, session ? '' : row.there ? 'no session' : 'folder moved on'].filter(Boolean).join(' · ')}
            </span>
          </span>
        </button>
        <div className="flex flex-wrap items-center gap-1.5 max-sm:pl-5.5">
          <PullBadge p={row.pull} />
          <span data-standing title={at.help || undefined} className={cn(pill, TONE[at.tone])}>
            {at.word}
          </span>
        </div>
        <div className="flex items-center gap-1.5 max-sm:pl-5.5">
          {newest?.stage === 'offered' && (
            <Button size="xs" variant="ghost" onClick={() => act(() => api('POST', `/api/reviews/${newest.id}/cancel`))}>
              Dismiss
            </Button>
          )}
          {asked ? (
            <Button size="xs" variant="outline" onClick={() => act(() => api('POST', `/api/reviews/${newest.id}/cancel`))}>
              {newest.stage === 'waiting' ? 'Cancel' : 'Stop waiting'}
            </Button>
          ) : (
            <Button size="xs" variant="outline" disabled={!row.there || stopped} title={row.there ? undefined : `No folder on ${row.machine} is on ${row.branch} now`} onClick={ask}>
              {newest && newest.stage !== 'offered' ? 'Review again' : 'Review'}
            </Button>
          )}
          {session && (
            <Button size="icon-xs" variant="ghost" title={`Open ${session.name}`} aria-label={`Open ${session.name}`} onClick={() => onOpenSession(row.machine, session.name)}>
              <SquareTerminal className="size-3.5" />
            </Button>
          )}
          {newest && newest.stage !== 'reading' && (
            <Button
              size="icon-xs"
              variant="ghost"
              title="Delete"
              aria-label={`Delete the reviews of ${nameOf(row)}`}
              className="text-muted-foreground hover:text-destructive focus-visible:text-destructive"
              onClick={remove}
            >
              <Trash2 className="size-3.5" />
            </Button>
          )}
        </div>
      </div>
      {expanded && (
        <div id={body} className="grid grid-cols-[minmax(0,1fr)] gap-3 px-3 pb-4 pl-8.5">
          {at.help && <p className="text-[13px] text-muted-foreground">{at.help}</p>}
          {!newest && (
            <p className="text-[13px] text-muted-foreground">
              {session ? `Review asks ${session.name} to check the branch and run its tests, once it is idle.` : 'No session works here, so Review starts a read-only one.'}
            </p>
          )}
          <div className="flex flex-wrap items-center gap-1.5 empty:hidden">
            <RiskChip p={row.pull} />
          </div>
          {newest?.report && <ReportCard key={newest.id} r={newest} canFix={row.there && !stopped} onFix={fix} />}
          {newest && !['offered', 'waiting'].includes(newest.stage) && <ReadBy r={newest} />}
          <Earlier reviews={row.reviews.slice(1)} />
        </div>
      )}
    </li>
  )
}

type Props = { collapsed: boolean; onOpenSession: (machine: string, name: string) => void }

export function ReviewsPage({ collapsed, onOpenSession }: Props) {
  const [data, setData] = useState<Reviews | null>(null)
  const [error, setError] = useState('')
  const [resting, setResting] = useState(false)
  const [query, setQuery] = useQuery()
  const read = useCallback(async () => {
    try {
      setData(await api<Reviews>('GET', '/api/reviews'))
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
  const act: Act = async (work) => {
    try {
      await work()
    } catch (e) {
      toast.error((e as Error).message)
    }
    await read()
  }

  const asked = query.get('r') || ''
  const { here, resting: quiet } = arranged(data?.rows || [])
  const chosen = data?.rows.find((row) => keyOf(row) === query.get('b') || row.reviews.some((r) => r.id === asked))
  const isChosen = (row: Row) => Boolean(chosen) && keyOf(chosen!) === keyOf(row)
  const list = (rows: Row[]) => (
    <ul className="rounded-xl border border-border bg-card [&>li+li]:border-t [&>li+li]:border-border/60">
      {rows.map((row) => (
        <Ticket
          key={keyOf(row)}
          row={row}
          expanded={isChosen(row)}
          stopped={data!.stopped}
          onToggle={() => setQuery({ r: null, b: isChosen(row) ? null : keyOf(row) })}
          act={act}
          onOpenSession={onOpenSession}
        />
      ))}
    </ul>
  )
  const fixing = here.filter((row) => standing(row).rank === 0).length
  const showQuiet = resting || quiet.some(isChosen)
  return (
    <div className="flex h-full min-h-0 flex-col bg-background">
      <header className="shrink-0 border-b border-border/60">
        <div className={cn('flex min-h-12 w-full items-center gap-3 px-3 md:px-5', collapsed && 'pl-10 md:pl-10')}>
          <h1 className="text-sm font-semibold">Reviews</h1>
          {fixing > 0 && <span className="min-w-0 truncate text-xs text-muted-foreground">{fixing === 1 ? '1 needs you' : `${fixing} need you`}</span>}
        </div>
      </header>
      <div className="scrollbar-sleek min-h-0 flex-1 overflow-auto">
        <div className="mx-auto grid w-full max-w-[920px] grid-cols-[minmax(0,1fr)] gap-4 px-3 pt-4 pb-10 md:px-5">
          {error && (
            <p role="alert" className="text-[13px] text-destructive">
              Reviews could not be read: {error}
            </p>
          )}
          {data?.stopped && <p className="text-[13px] text-muted-foreground">Everything is stopped, so no review starts until you resume.</p>}
          {data && !data.rows.length && (
            <EmptyState icon={Eye} title="Nothing to review yet">
              A branch shows up here once a session works on it or it has an open pull or merge request.
            </EmptyState>
          )}
          {here.length > 0 && list(here)}
          {quiet.length > 0 && (
            <section aria-label="Without a session" className="grid gap-2">
              <button
                type="button"
                aria-expanded={showQuiet}
                onClick={() => setResting(!showQuiet)}
                className="flex items-center gap-1.5 justify-self-start rounded-md px-1 text-[13px] font-semibold outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
              >
                <ChevronRight aria-hidden className={cn('size-3.5 text-muted-foreground transition-transform', showQuiet && 'rotate-90')} />
                Without a session <span className="font-normal text-muted-foreground tabular-nums">{quiet.length}</span>
              </button>
              {showQuiet && list(quiet)}
            </section>
          )}
        </div>
      </div>
    </div>
  )
}
