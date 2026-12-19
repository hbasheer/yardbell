import { useEffect, useState } from 'react'
import { Button } from '@/components/ui/button'
import { follow } from '@/dashboard/DashboardPage'
import { api } from '@/pipelines/model'
import { Segmented } from '@/settings/ui'
import { onDay, type Numbers, type Share } from './model'

const REFRESH = 60000

function Figure({ n }: { n: Numbers['numbers'][number] }) {
  return (
    <div data-number={n.id} className="grid content-start gap-0.5 rounded-xl border border-border bg-card px-4 py-3">
      <span className="text-2xl leading-8 font-semibold tabular-nums">{n.value}</span>
      <span className="text-[13px]">{n.label}</span>
      {n.detail && <span className="text-xs text-muted-foreground">{n.detail}</span>}
    </div>
  )
}

function Shares({ title, shares }: { title: string; shares: Share[] }) {
  if (!shares.length) return null
  const all = shares.reduce((sum, s) => sum + s.count, 0)
  return (
    <section aria-label={title} className="grid content-start gap-3 rounded-xl border border-border bg-card p-4">
      <h2 className="text-[13px] font-semibold">{title}</h2>
      <ul className="grid gap-2 text-[13px]">
        {shares.map((s) => (
          <li key={s.label} className="grid grid-cols-[minmax(0,1fr)_6rem_2rem] items-center gap-3">
            <span>{s.label}</span>
            <span aria-hidden className="h-1.5 overflow-hidden rounded-full bg-muted">
              <span className="block h-full rounded-full bg-foreground/70" style={{ width: `${(100 * s.count) / all}%` }} />
            </span>
            <span className="text-right tabular-nums">{s.count}</span>
          </li>
        ))}
      </ul>
    </section>
  )
}

function Suggestions({ all }: { all: Numbers['suggestions'] }) {
  return (
    <section aria-label="Suggestions" className="grid gap-2">
      <h2 className="px-1 text-[13px] font-semibold">
        Suggestions <span className="text-xs font-normal text-muted-foreground">from the last 30 days</span>
      </h2>
      {!all.length && <p className="px-1 text-[13px] text-muted-foreground">None. One appears when those days show something worth changing.</p>}
      {all.length > 0 && (
        <ul className="rounded-xl border border-border bg-card [&>li+li]:border-t [&>li+li]:border-border/60">
          {all.map((s) => (
            <li key={s.id} data-suggestion={s.id} className="flex items-center justify-between gap-x-6 gap-y-3 px-4 py-3 max-sm:flex-col max-sm:items-start">
              <div className="grid gap-1">
                <p className="max-w-[68ch] text-[13px] leading-relaxed">{s.text}</p>
                <p className="text-xs text-muted-foreground">{s.setting}</p>
              </div>
              <Button size="sm" variant="outline" onClick={() => follow(s.href)}>
                Open the setting
              </Button>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

export function NumbersTab({ days, onDays }: { days: '7' | '30'; onDays: (days: '7' | '30') => void }) {
  const [r, setR] = useState<Numbers | null>(null)
  const [error, setError] = useState('')
  useEffect(() => {
    let current = true
    const read = () =>
      api<Numbers>('GET', `/api/activity/numbers?days=${days}`)
        .then((got) => {
          if (!current) return
          setR(got)
          setError('')
        })
        .catch((e: Error) => current && setError(e.message))
    read()
    const again = setInterval(() => document.visibilityState === 'visible' && read(), REFRESH)
    return () => {
      current = false
      clearInterval(again)
    }
  }, [days])
  const nothing = r && !r.numbers.length && !r.approvals.length && !r.followups.length
  return (
    <div className="scrollbar-sleek min-h-0 flex-1 overflow-auto">
      <div className="mx-auto grid w-full max-w-[1000px] gap-6 px-3 pt-4 pb-10 md:px-5">
        <div className="flex flex-wrap items-center gap-3">
          <Segmented
            label="Period"
            value={days}
            onChange={onDays}
            options={[
              ['7', '7 days'],
              ['30', '30 days']
            ]}
          />
          {r?.begins && <p className="text-xs text-muted-foreground">The log began {onDay(r.begins)}.</p>}
        </div>
        {error && (
          <p role="alert" className="text-sm text-destructive">
            Couldn't read the numbers: {error}
          </p>
        )}
        {!r && !error && <p className="text-sm text-muted-foreground">Counting…</p>}
        {nothing && (
          <div className="grid justify-items-center gap-2 rounded-xl border border-dashed border-border px-4 py-12 text-center">
            <p className="text-sm font-medium">Not enough yet</p>
            <p className="max-w-md text-xs leading-relaxed text-muted-foreground">
              Numbers appear as work is approved, merged or sent back. They are counted from the log.
            </p>
          </div>
        )}
        {r && r.numbers.length > 0 && (
          <div className="grid grid-cols-3 gap-3 max-md:grid-cols-2 max-sm:grid-cols-1">
            {r.numbers.map((n) => (
              <Figure key={n.id} n={n} />
            ))}
          </div>
        )}
        {r && (r.approvals.length > 0 || r.followups.length > 0) && (
          <div className="grid grid-cols-2 gap-3 max-md:grid-cols-1">
            <Shares title="How you approved" shares={r.approvals} />
            <Shares title="What became of follow-ups" shares={r.followups} />
          </div>
        )}
        {r && !nothing && <Suggestions all={r.suggestions} />}
      </div>
    </div>
  )
}
