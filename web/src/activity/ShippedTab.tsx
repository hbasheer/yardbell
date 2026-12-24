import { Fragment, useCallback, useEffect, useRef, useState } from 'react'
import { Copy } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { pill, TONE } from '@/dashboard/PullMarks'
import { DeployLine } from '@/deploysteps/DeploySteps'
import { shippedSteps } from '@/deploysteps/model'
import { copy } from '@/lib/actions'
import { cn } from '@/lib/class-names'
import { api } from '@/pipelines/model'
import { Choose, pillClass, SearchBox } from './FilterParts'
import { byDay, byRepo, dayName, refOf, shippedAgain, shippedText, timeOf, type Merged, type Shipped } from './model'

const REFRESH = 60000

function Pull({ p }: { p: Merged }) {
  return (
    <li data-pull={refOf(p)} className="grid grid-cols-[3.5rem_minmax(0,1fr)] gap-x-2 px-3 py-2">
      <time dateTime={p.merged} title={new Date(p.merged).toLocaleString()} className="pt-px text-xs whitespace-nowrap text-muted-foreground tabular-nums">
        {timeOf(p.merged)}
      </time>
      <div className="grid min-w-0 gap-0.5">
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[13px] leading-5">
          <a
            href={p.url}
            target="_blank"
            rel="noopener"
            className="min-w-0 rounded-sm break-words underline-offset-2 outline-none hover:underline focus-visible:ring-[3px] focus-visible:ring-ring/50"
          >
            <span className="text-muted-foreground tabular-nums">{refOf(p)}</span> {p.title}
          </a>
          {p.release && (
            <a href={p.release_url || p.url} target="_blank" rel="noopener" title={`${p.release} is the first release with this change`} className={cn(pill, TONE.ok, 'hover:underline')}>
              Live in {p.release}
            </a>
          )}
        </p>
        {p.says && <p className="text-xs leading-relaxed break-words text-foreground/75">{p.says}</p>}
        {p.deploy_steps && <DeployLine list={p.deploy_steps.list} text={shippedSteps(p.deploy_steps)} />}
      </div>
    </li>
  )
}

function CopyButton({ pulls, what, name }: { pulls: Merged[]; what: string; name: string }) {
  return (
    <Button size="xs" variant="ghost" title={`Copy ${what} as plain text`} aria-label={`Copy ${what}`} onClick={() => copy(shippedText(pulls), what)} className="text-muted-foreground">
      <Copy className="size-3" /> {name}
    </Button>
  )
}

function Day({ day, pulls }: { day: string; pulls: Merged[] }) {
  return (
    <section aria-label={dayName(day)} className="grid gap-2">
      <div className="flex items-center justify-between gap-2 px-1">
        <h2 className="text-[13px] font-semibold">{dayName(day)}</h2>
        <CopyButton pulls={pulls} what={dayName(day)} name="Copy" />
      </div>
      <div className="rounded-xl border border-border bg-card py-1 [&>section+section]:border-t [&>section+section]:border-border/60">
        {byRepo(pulls).map(([repo, of]) => (
          <section key={repo} aria-label={repo}>
            <h3 className="px-3 pt-2 text-xs font-medium text-muted-foreground">{repo}</h3>
            <ol>
              {of.map((p) => (
                <Pull key={p.url} p={p} />
              ))}
            </ol>
          </section>
        ))}
      </div>
    </section>
  )
}

type Query = URLSearchParams
type SetQuery = (change: Record<string, string | null>) => void

const ASKS: [string, string][] = [
  ['search', 'q'],
  ['repo', 'repo'],
  ['steps', 'steps'],
  ['unreleased', 'unreleased']
]

function Filters({ query, setQuery, repos }: { query: Query; setQuery: SetQuery; repos: string[] }) {
  const toggle = (name: string, label: string) => {
    const on = query.get(name) === '1'
    return (
      <button type="button" aria-pressed={on} onClick={() => setQuery({ [name]: on ? null : '1' })} className={pillClass(on)}>
        {label}
      </button>
    )
  }
  return (
    <div className="flex flex-wrap items-center gap-2 border-t border-border/60 px-3 py-2 md:px-5">
      <SearchBox value={query.get('search') || ''} label="Search what shipped" placeholder="Search what shipped…" onSearch={(search) => setQuery({ search })} />
      <Choose label="Repository" any="All repositories" value={query.get('repo') || ''} choices={repos.map((r) => [r, r])} onPick={(v) => setQuery({ repo: v || null })} />
      {toggle('steps', 'With deploy steps')}
      {toggle('unreleased', 'Not live yet')}
    </div>
  )
}

function NoMatch({ week }: { week: string }) {
  return <p className="rounded-xl border border-dashed border-border px-4 py-6 text-center text-sm text-muted-foreground">Nothing shipped matches in {week}</p>
}

export function ShippedTab({ query, setQuery }: { query: Query; setQuery: SetQuery }) {
  const [pages, setPages] = useState<Shipped[]>([])
  const [repos, setRepos] = useState<string[]>([])
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const last = pages[pages.length - 1]
  const older = last?.older
  const asked = new URLSearchParams(ASKS.flatMap(([name, param]) => (query.get(name) ? [[param, query.get(name)!]] : []))).toString()
  const current = useRef(asked)
  current.current = asked

  const read = useCallback(async (before?: string, number?: number) => {
    const filter = current.current
    const q = new URLSearchParams(filter)
    if (before) q.set('before', before)
    try {
      const got = await api<Shipped>('GET', `/api/activity/shipped${q.toString() ? `?${q}` : ''}`)
      if (filter !== current.current) return
      if (before && got.delete_number !== number) {
        setPages([])
        await read()
        return
      }
      setRepos(got.repos || [])
      setPages((old) => {
        if (!before) return shippedAgain(old, got)
        return old[old.length - 1]?.older === before ? [...old, got] : old
      })
      setError('')
    } catch (e) {
      if (filter === current.current) setError((e as Error).message)
    }
  }, [])
  useEffect(() => {
    setPages([])
    read()
    const again = setInterval(() => document.visibilityState === 'visible' && read(), REFRESH)
    return () => clearInterval(again)
  }, [asked, read])

  const more = async () => {
    setBusy(true)
    await read(older || '', last?.delete_number)
    setBusy(false)
  }
  const week = pages[0]?.pulls || []
  return (
    <>
      <div className="shrink-0 border-b border-border/60">
        <Filters query={query} setQuery={setQuery} repos={repos} />
      </div>
      <div className="scrollbar-sleek min-h-0 flex-1 overflow-auto">
        <div className="mx-auto grid w-full max-w-[1000px] gap-6 px-3 pt-4 pb-10 md:px-5">
          {error && (
            <p role="alert" className="text-sm text-destructive">
              Couldn't read what shipped: {error}
            </p>
          )}
          {!pages.length && !error && <p className="text-sm text-muted-foreground">Reading what shipped…</p>}
          {week.length > 0 && (
            <div className="flex items-center justify-between gap-2 px-1">
              <p className="text-[13px] text-muted-foreground">{week.length} merged in the last 7 days</p>
              <CopyButton pulls={week} what="the last 7 days" name="Copy 7 days" />
            </div>
          )}
          {pages.length > 0 && !week.length && asked && <NoMatch week="the last 7 days" />}
          {pages.length > 0 && !week.length && !asked && (
            <div className="grid justify-items-center gap-2 rounded-xl border border-dashed border-border px-4 py-12 text-center">
              <p className="text-sm font-medium">Nothing merged in the last 7 days</p>
              <p className="max-w-md text-xs leading-relaxed text-muted-foreground">
                Pull and merge requests of your sessions and runs are listed here once they are merged, in Yardbell or on GitHub and GitLab.
              </p>
            </div>
          )}
          {pages.map((page, n) => (
            <Fragment key={n}>
              {n > 0 && !page.pulls.length && <NoMatch week="this week" />}
              {byDay(page.pulls, (p) => p.merged).map(([day, pulls]) => (
                <Day key={day} day={day} pulls={pulls} />
              ))}
            </Fragment>
          ))}
          {older && (
            <Button size="sm" variant="outline" disabled={busy} onClick={more} className="justify-self-center">
              {busy ? 'Reading…' : 'Show older'}
            </Button>
          )}
        </div>
      </div>
    </>
  )
}
