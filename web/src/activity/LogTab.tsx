import { Fragment, useCallback, useEffect, useRef, useState } from 'react'
import {
  Bot,
  Check,
  ChevronDown,
  Eye,
  GitBranch,
  GitMerge,
  GitPullRequest,
  MessageSquare,
  OctagonX,
  Play,
  Search,
  Settings,
  SquareTerminal,
  Ticket,
  TriangleAlert,
  Workflow,
  Wrench,
  X,
  Zap,
  type LucideIcon
} from 'lucide-react'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Switch } from '@/components/ui/switch'
import { follow } from '@/dashboard/DashboardPage'
import { copy } from '@/lib/actions'
import { cn } from '@/lib/class-names'
import { api } from '@/pipelines/model'
import { actor, byDay, dayName, howWords, KINDS, linkOf, refreshed, timeOf, WHO, type Entry, type Page, type Places } from './model'

const REFRESH = 15000

const ICONS: [string, LucideIcon][] = [
  ['pull.merged', GitMerge],
  ['pull.auto_merged', GitMerge],
  ['pull.', GitPullRequest],
  ['run.', Workflow],
  ['trigger.', Zap],
  ['step.approved', Check],
  ['step.rejected', X],
  ['step.', Bot],
  ['tool.', Check],
  ['message.', MessageSquare],
  ['review.', Eye],
  ['repair.', Wrench],
  ['session.', SquareTerminal],
  ['linear.', Ticket],
  ['followup.', Ticket],
  ['branch.', GitBranch],
  ['worktree.', GitBranch],
  ['settings.', Settings],
  ['stop.on', OctagonX],
  ['stop.off', Play]
]
const iconOf = (what: string) => ICONS.find(([start]) => what.startsWith(start))?.[1] || TriangleAlert
const failed = (what: string) => /\.(failed|merge_failed|gave_up|gap|stuck|red)$/.test(what)

type Query = URLSearchParams
type SetQuery = (change: Record<string, string | null>) => void

const pillClass = (on: boolean) =>
  cn(
    'inline-flex h-7 items-center gap-1 rounded-full border px-2.5 text-xs transition-colors outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50',
    on ? 'border-foreground/25 bg-accent text-foreground' : 'border-border text-muted-foreground hover:text-foreground'
  )

function Choose({ label, any, value, choices, onPick }: { label: string; any: string; value: string; choices: [string, string][]; onPick: (value: string) => void }) {
  const current = choices.find(([v]) => v === value)?.[1] || value
  return (
    <DropdownMenu>
      <DropdownMenuTrigger aria-label={`${label}: ${value ? current : any}`} className={pillClass(Boolean(value))}>
        {value ? current : any}
        <ChevronDown aria-hidden className="size-3 opacity-70" />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="max-h-80 max-w-xs overflow-y-auto">
        {[['', any], ...choices].map(([v, name]) => (
          <DropdownMenuItem key={v} onSelect={() => onPick(v)}>
            <Check className={cn('size-3.5', v !== value && 'invisible')} />
            <span className="min-w-0 truncate">{name}</span>
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

function Filters({ query, setQuery, places }: { query: Query; setQuery: SetQuery; places: Places | null }) {
  const [text, setText] = useState(query.get('q') || '')
  const typed = useRef(0)
  const kind = query.get('kind') || ''
  const all = query.get('all') === '1'
  const search = (value: string) => {
    setText(value)
    clearTimeout(typed.current)
    typed.current = window.setTimeout(() => setQuery({ q: value.trim() || null }), 250)
  }
  const named = (names: string[] = []): [string, string][] => names.map((n) => [n, n])
  return (
    <div className="flex flex-wrap items-center gap-2 border-t border-border/60 px-3 py-2 md:px-5">
      <div className="relative w-56 max-w-full max-sm:w-full">
        <Search className="pointer-events-none absolute top-1/2 left-2 size-3.5 -translate-y-1/2 text-muted-foreground" />
        <input
          value={text}
          onChange={(e) => search(e.target.value)}
          placeholder="Search the log…"
          aria-label="Search the log"
          className="h-7 w-full rounded-md border border-input bg-muted/55 pr-2 pl-7 text-xs outline-none focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50"
        />
      </div>
      <div role="group" aria-label="Kind" className="flex flex-wrap items-center gap-1.5">
        {([['', 'All kinds'], ...KINDS] as [string, string][]).map(([v, name]) => (
          <button key={v} type="button" aria-pressed={kind === v} onClick={() => setQuery({ kind: v || null })} className={pillClass(kind === v)}>
            {name}
          </button>
        ))}
      </div>
      <Choose label="Who" any="Anyone" value={query.get('who') || ''} choices={WHO} onPick={(v) => setQuery({ who: v || null })} />
      <Choose
        label="Where"
        any="Everywhere"
        value={query.get('place') || ''}
        choices={[...named(places?.repositories), ...named(places?.machines)]}
        onPick={(v) => setQuery({ place: v || null })}
      />
      <label className="ml-auto flex items-center gap-2 text-xs text-muted-foreground" title="Also entries that say little, such as a session that went idle or a check that finished">
        Show all
        <Switch checked={all} onCheckedChange={(on) => setQuery({ all: on ? '1' : null })} aria-label="Show all entries" />
      </label>
    </div>
  )
}

const link = 'rounded-sm underline-offset-2 outline-none hover:text-foreground hover:underline focus-visible:ring-[3px] focus-visible:ring-ring/50'

function Details({ e, live, onOpenSession }: { e: Entry; live: Set<string>; onOpenSession: (machine: string, name: string) => void }) {
  const open = Boolean(e.session) && live.has(`${e.machine}/${e.session}`)
  const parts: React.ReactNode[] = [<span key="who">{actor(e)}</span>]
  if (howWords(e)) parts.push(<span key="how">{howWords(e)}</span>)
  if (e.risk) parts.push(<span key="risk">{e.risk} risk</span>)
  if (e.pull?.url)
    parts.push(
      <a key="pull" href={e.pull.url} target="_blank" rel="noopener" title={e.pull.title || e.pull.url} className={link}>
        {e.pull.repo} {e.pull.forge === 'gitlab' ? '!' : '#'}
        {e.pull.number}
      </a>
    )
  if (e.commit)
    parts.push(
      <button key="commit" type="button" title={`Copy the commit ${e.commit}`} onClick={() => copy(e.commit!, 'the commit')} className={cn(link, 'cursor-pointer font-mono text-[11px]')}>
        {e.commit.slice(0, 8)}
      </button>
    )
  if (open)
    parts.push(
      <button key="session" type="button" title="Open the session" onClick={() => onOpenSession(e.machine!, e.session!)} className={cn(link, 'cursor-pointer')}>
        {e.session}
      </button>
    )
  return (
    <p className="flex flex-wrap items-center gap-x-1.5 text-xs text-muted-foreground">
      {parts.map((part, i) => (
        <Fragment key={i}>
          {i > 0 && <span aria-hidden>·</span>}
          {part}
        </Fragment>
      ))}
    </p>
  )
}

function Row({ e, live, onOpenSession }: { e: Entry; live: Set<string>; onOpenSession: (machine: string, name: string) => void }) {
  const Icon = iconOf(e.what)
  const to = linkOf(e)
  return (
    <li data-what={e.what} className="grid grid-cols-[3.5rem_1rem_minmax(0,1fr)] gap-x-2 px-3 py-2">
      <time dateTime={e.at} title={new Date(e.at).toLocaleString()} className="pt-px text-xs whitespace-nowrap text-muted-foreground tabular-nums">
        {timeOf(e.at)}
      </time>
      <Icon aria-hidden className={cn('mt-0.5 size-3.5', failed(e.what) ? 'text-destructive' : 'text-muted-foreground')} strokeWidth={1.75} />
      <div className="grid min-w-0 gap-0.5">
        <p className="text-[13px] leading-5 break-words">
          {to ? (
            <a
              href={to}
              onClick={(ev) => {
                if (ev.metaKey || ev.ctrlKey || ev.shiftKey) return
                ev.preventDefault()
                follow(to)
              }}
              className="rounded-sm underline-offset-2 outline-none hover:underline focus-visible:ring-[3px] focus-visible:ring-ring/50"
            >
              {e.text}
            </a>
          ) : (
            e.text
          )}
          {e.count > 1 && (
            <span title={`${e.count} times, the first at ${timeOf(e.since)}`} className="ml-1.5 rounded-full bg-muted px-1.5 text-[11px] leading-4 text-muted-foreground tabular-nums">
              {e.count} times
            </span>
          )}
        </p>
        {e.outside && (
          <p title={e.outside} className="line-clamp-2 text-xs leading-relaxed break-words text-foreground/75">
            {e.outside}
          </p>
        )}
        <Details e={e} live={live} onOpenSession={onOpenSession} />
      </div>
    </li>
  )
}

const FILTERS = ['who', 'kind', 'place', 'q', 'all']

export function LogTab({ query, setQuery, live, onOpenSession }: { query: Query; setQuery: SetQuery; live: Set<string>; onOpenSession: (machine: string, name: string) => void }) {
  const [page, setPage] = useState<Page | null>(null)
  const [places, setPlaces] = useState<Places | null>(null)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const asked = new URLSearchParams(FILTERS.flatMap((k) => (query.get(k) ? [[k, query.get(k)!]] : []))).toString()
  const current = useRef(asked)
  current.current = asked

  const read = useCallback(async (cursor?: string | null) => {
    const filter = current.current
    const q = new URLSearchParams(filter)
    if (cursor) q.set('cursor', cursor)
    try {
      const got = await api<Page>('GET', `/api/activity?${q}`)
      if (filter !== current.current) return
      setPage((old) => (cursor && old ? { ...got, problem: old.problem, entries: [...old.entries, ...got.entries] } : refreshed(old, got)))
      setError('')
    } catch (e) {
      if (filter === current.current) setError((e as Error).message)
    }
  }, [])

  useEffect(() => {
    setPage(null)
    read()
    const again = setInterval(() => document.visibilityState === 'visible' && read(), REFRESH)
    return () => clearInterval(again)
  }, [asked, read])
  useEffect(() => {
    api<Places>('GET', '/api/activity/places')
      .then(setPlaces)
      .catch(() => {})
  }, [])

  const more = async () => {
    setBusy(true)
    await read(page?.cursor)
    setBusy(false)
  }
  const filtered = Boolean(asked) && asked !== 'all=1'
  return (
    <>
      <div className="shrink-0 border-b border-border/60">
        <Filters query={query} setQuery={setQuery} places={places} />
      </div>
      <div className="scrollbar-sleek min-h-0 flex-1 overflow-auto">
        <div className="mx-auto grid w-full max-w-[1000px] gap-6 px-3 pt-4 pb-10 md:px-5">
          {error && (
            <p role="alert" className="text-sm text-destructive">
              Couldn't read the log: {error}
            </p>
          )}
          {page?.problem && (
            <p role="alert" className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-[13px]">
              The log can't be written since {new Date(page.problem.since).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' })}: {page.problem.why}. What happens now is added
              when it works again.
            </p>
          )}
          {!page && !error && <p className="text-sm text-muted-foreground">Reading the log…</p>}
          {page && !page.entries.length && (
            <div className="grid justify-items-center gap-2 rounded-xl border border-dashed border-border px-4 py-12 text-center">
              <p className="text-sm font-medium">{filtered ? 'Nothing matches' : 'Nothing logged yet'}</p>
              <p className="max-w-md text-xs leading-relaxed text-muted-foreground">
                {filtered
                  ? 'Change the filters to see other entries.'
                  : 'From now on this page keeps what Yardbell does and what you decide: sessions, runs, approvals with their commit, merges and changed settings.'}
              </p>
            </div>
          )}
          {page &&
            byDay(page.entries, (e) => e.at).map(([day, entries]) => (
              <section key={day} aria-label={dayName(day)} className="grid gap-2">
                <h2 className="px-1 text-[13px] font-semibold">{dayName(day)}</h2>
                <ol className="rounded-xl border border-border bg-card py-1 [&>li+li]:border-t [&>li+li]:border-border/60">
                  {entries.map((e) => (
                    <Row key={e.id} e={e} live={live} onOpenSession={onOpenSession} />
                  ))}
                </ol>
              </section>
            ))}
          {page?.cursor && (
            <Button size="sm" variant="outline" disabled={busy} onClick={more} className="justify-self-center">
              {busy ? 'Reading…' : 'Show older'}
            </Button>
          )}
          {(page?.unread?.length || 0) > 0 && <p className="text-xs text-muted-foreground">The entries of {page!.unread!.join(', ')} can't be read.</p>}
        </div>
      </div>
    </>
  )
}
