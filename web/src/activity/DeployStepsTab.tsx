import { useCallback, useEffect, useState } from 'react'
import { ChevronRight, ExternalLink } from 'lucide-react'
import { api } from '@/dashboard/model'
import { pill, TONE } from '@/dashboard/PullMarks'
import { AddStep, DeletedSteps, DeploySteps } from '@/deploysteps/DeploySteps'
import { listTitle, type DeployList, type DeployTab } from '@/deploysteps/model'
import { cn } from '@/lib/class-names'
import { inputClass } from '@/settings/ui'

const REFRESH = 60000

const STAGE_TONE: Record<string, string> = { working: 'pending', waiting: '', due: 'warn', set_aside: '' }

function List({ list, reload }: { list: DeployList; reload: () => unknown }) {
  const pull = list.key.kind === 'pull' ? list.key.url : ''
  return (
    <li data-list={list.id} className="grid gap-2 px-3 py-2.5">
      <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[13px] leading-5">
        {pull ? (
          <a href={pull} target="_blank" rel="noopener" className="min-w-0 font-medium break-words underline-offset-2 hover:underline">
            {listTitle(list)} <ExternalLink aria-hidden className="inline size-3 align-[-1px] text-muted-foreground" />
          </a>
        ) : (
          <span className="min-w-0 font-medium break-words">{listTitle(list)}</span>
        )}
        <span data-stage className={cn(pill, TONE[STAGE_TONE[list.stage] ?? ''])}>
          {list.stage_label}
        </span>
      </p>
      <DeploySteps list={list} reload={reload} />
    </li>
  )
}

function Lists({ lists, reload }: { lists: DeployList[]; reload: () => unknown }) {
  return (
    <ol className="rounded-xl border border-border bg-card [&>li+li]:border-t [&>li+li]:border-border/60">
      {lists.map((l) => (
        <List key={l.id} list={l} reload={reload} />
      ))}
    </ol>
  )
}

export function DeployStepsTab() {
  const [tab, setTab] = useState<DeployTab | null>(null)
  const [error, setError] = useState('')
  const [ticket, setTicket] = useState('')
  const [doneOpen, setDoneOpen] = useState(false)

  const read = useCallback(async () => {
    try {
      setTab(await api<DeployTab>('GET', '/api/deploy-steps'))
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
            Couldn't read the deploy steps: {error}
          </p>
        )}
        {tab?.trouble && (
          <p role="status" className="rounded-lg border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-xs">
            {tab.trouble}
          </p>
        )}
        <div className="flex flex-wrap items-center gap-1.5">
          <input
            aria-label="Ticket"
            placeholder="ABC-123"
            value={ticket}
            onChange={(e) => setTicket(e.target.value)}
            className={cn(inputClass, 'w-28 shrink-0 font-mono')}
          />
          <AddStep target={{ ticket }} onAdded={read} />
        </div>
        {!tab && !error && <p className="text-sm text-muted-foreground">Reading the deploy steps…</p>}
        {tab && !tab.tickets.length && (
          <div className="grid justify-items-center gap-2 rounded-xl border border-dashed border-border px-4 py-12 text-center">
            <p className="text-sm font-medium">No deploy steps wait for you</p>
            <p className="max-w-md text-xs leading-relaxed text-muted-foreground">
              Steps production needs before or after a deploy, such as a task to run or an ENV key to add, show up here from your agents, their commits and
              changes, and you.
            </p>
          </div>
        )}
        {tab?.tickets.map((t) => (
          <section key={t.ticket} data-ticket={t.ticket} aria-label={t.ticket || 'No ticket'} className="grid gap-2">
            <h2 className="px-1 text-[13px] font-semibold">{t.ticket || 'No ticket'}</h2>
            <Lists lists={t.lists} reload={read} />
          </section>
        ))}
        {tab && tab.done.length > 0 && (
          <section aria-label="Done" className="grid gap-2">
            <button
              type="button"
              data-done-lists
              aria-expanded={doneOpen}
              onClick={() => setDoneOpen(!doneOpen)}
              className="flex items-center gap-1 justify-self-start px-1 text-[13px] font-semibold"
            >
              <ChevronRight className={cn('size-3.5 transition-transform', doneOpen && 'rotate-90')} /> Done
              <span className="text-xs font-normal text-muted-foreground tabular-nums">{tab.done.length}</span>
            </button>
            {doneOpen && (
              <div data-done>
                <Lists lists={tab.done} reload={read} />
              </div>
            )}
          </section>
        )}
        {tab && <DeletedSteps steps={tab.deleted} onRestored={read} />}
      </div>
    </div>
  )
}
