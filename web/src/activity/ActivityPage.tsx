import { useMemo, useState } from 'react'
import { cn } from '@/lib/class-names'
import type { Session } from '@/lib/state'
import { useQuery } from '@/pipelines/PipelinesPage'
import { MoreMenu } from './DeleteLog'
import { DeployStepsTab } from './DeployStepsTab'
import { ExportMenu } from './ExportMenu'
import { LogTab } from './LogTab'
import { NumbersTab } from './NumbersTab'
import { OpenTab } from './OpenTab'
import { ShippedTab } from './ShippedTab'

const TABS: [string, string][] = [
  ['open', 'Open'],
  ['shipped', 'Shipped'],
  ['deploy-steps', 'Deploy steps'],
  ['log', 'Log'],
  ['numbers', 'Numbers']
]

type Props = { sessions: Session[]; collapsed: boolean; onOpenSession: (machine: string, name: string) => void }

export function ActivityPage({ sessions, collapsed, onOpenSession }: Props) {
  const [query, setQuery] = useQuery()
  const [reloads, setReloads] = useState(0)
  const asked = query.get('tab') || ''
  const tab = TABS.some(([id]) => id === asked) ? asked : TABS[0][0]
  const live = useMemo(() => new Set(sessions.filter((s) => s.tmux).map((s) => `${s.machine}/${s.tmux}`)), [sessions])
  return (
    <div className="flex h-full min-h-0 flex-col bg-background">
      <header className="@container/activity shrink-0 border-b border-border/60">
        <div className={cn('flex min-h-12 w-full items-center gap-3 px-3 md:px-5', collapsed && 'pl-8 md:pl-8')}>
          <nav aria-label="Activity" className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto overflow-y-hidden [scrollbar-width:none]">
            {TABS.map(([id, name]) => (
              <button
                key={id}
                type="button"
                aria-current={tab === id ? 'page' : undefined}
                onClick={() => setQuery({ tab: id === TABS[0][0] ? null : id })}
                className={cn(
                  '-mb-px flex h-12 shrink-0 items-center gap-1.5 border-b-2 px-2 text-sm transition-colors focus-visible:ring-[3px] focus-visible:ring-ring/50 focus-visible:outline-none',
                  tab === id ? 'border-foreground font-semibold text-foreground' : 'border-transparent text-muted-foreground hover:text-foreground'
                )}
              >
                {name}
              </button>
            ))}
          </nav>
          {tab !== 'open' && tab !== 'deploy-steps' && (
            <>
              <ExportMenu params={query} />
              <MoreMenu onDeleted={() => setReloads((n) => n + 1)} />
            </>
          )}
        </div>
      </header>
      {tab === 'open' && <OpenTab onOpenSession={onOpenSession} />}
      {tab === 'shipped' && <ShippedTab key={reloads} query={query} setQuery={setQuery} />}
      {tab === 'deploy-steps' && <DeployStepsTab />}
      {tab === 'log' && <LogTab key={reloads} query={query} setQuery={setQuery} live={live} onOpenSession={onOpenSession} />}
      {tab === 'numbers' && (
        <NumbersTab key={reloads} days={query.get('days') === '7' ? '7' : '30'} onDays={(days) => setQuery({ days: days === '30' ? null : days })} />
      )}
    </div>
  )
}
