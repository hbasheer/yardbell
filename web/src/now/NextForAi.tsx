import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { nextLine, type NextItem } from './model'

type Props = { items: NextItem[]; problem?: string | null; start: (keys: string[]) => Promise<void>; skip: (key: string) => Promise<void> }

export function NextForAi({ items, problem, start, skip }: Props) {
  const [ticked, setTicked] = useState<string[]>([])
  const [busy, setBusy] = useState(false)
  const chosen = ticked.filter((key) => items.some((n) => n.key === key && n.why === 'waiting'))
  if (!items.length && !problem) return null

  const doing = async (work: () => Promise<void>) => {
    setBusy(true)
    try {
      await work()
    } finally {
      setBusy(false)
    }
  }
  const tick = (key: string, on: boolean) => setTicked((before) => (on ? [...before, key] : before.filter((k) => k !== key)))

  return (
    <section data-next-for-ai aria-label="Next for the AI" className="mt-4 grid gap-2">
      <div className="flex items-center gap-3 px-1">
        <h2 className="flex flex-1 items-baseline gap-1.5 text-[13px] font-semibold">
          Next for the AI <span className="text-xs font-normal text-muted-foreground tabular-nums">{items.length}</span>
        </h2>
        {items.some((n) => n.why === 'waiting') && (
          <Button
            size="sm"
            variant="outline"
            disabled={busy || !chosen.length}
            onClick={() =>
              void doing(async () => {
                await start(chosen)
                setTicked([])
              })
            }
          >
            Start with these
          </Button>
        )}
      </div>
      {problem && (
        <p role="status" className="rounded-lg border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-xs wrap-anywhere">
          {problem}
        </p>
      )}
      {items.length > 0 && (
        <ul className="grid divide-y divide-border/60 rounded-xl border border-border bg-card">
          {items.map((n) => (
            <li key={n.key} data-next={n.key} className="flex items-center gap-3 px-4 py-2.5">
              {n.why === 'waiting' ? (
                <input
                  type="checkbox"
                  aria-label={`Start ${n.id}`}
                  checked={chosen.includes(n.key)}
                  onChange={(e) => tick(n.key, e.target.checked)}
                  className="size-3.5 shrink-0 accent-foreground"
                />
              ) : (
                <span aria-hidden className="size-3.5 shrink-0" />
              )}
              <span className="grid min-w-0 flex-1 gap-0.5">
                <span className="text-[13px] font-medium wrap-anywhere">
                  {n.id} {n.title}
                </span>
                <span className="text-xs text-muted-foreground">{nextLine(n)}</span>
              </span>
              <Button size="sm" variant="outline" disabled={busy} onClick={() => void doing(() => start([n.key]))}>
                Start now
              </Button>
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => void doing(() => skip(n.key))}>
                Not this one
              </Button>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}
