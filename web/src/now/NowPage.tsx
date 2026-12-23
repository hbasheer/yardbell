import { useCallback, useEffect, useLayoutEffect, useReducer, useRef, useState } from 'react'
import { Check } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { follow } from '@/dashboard/DashboardPage'
import { api, enc } from '@/dashboard/model'
import { loadLegacy, type Legacy } from '@/dispatch/legacy'
import { folderOf, short, termUrl, type Event } from '@/dispatch/model'
import { cn } from '@/lib/class-names'
import { confirmAction } from '@/lib/confirm'
import type { YardbellState } from '@/lib/state'
import { ago } from '@/pipelines/model'
import { EmptyState } from '@/settings/ui'
import { pageOfLegacy } from '@/shell/pages'
import { NowCard, type Acts } from './cards'
import { arrange, giveAll, GROUP, itemsOf, pairOf, settled, visible, withAsks, type Acted, type Card, type Given, type Item, type NextItem, type Now } from './model'
import { NextForAi } from './NextForAi'

const EVERY = 15_000
// Long enough for the second half of a double click, and for a hand that was already on its way.
const STILL = 400

// Where someone types, or is with the keyboard. A button that was only clicked holds nothing.
const IN_USE = ':focus-visible, textarea, select, input:not([type=checkbox]):not([type=radio]), [contenteditable=true]'

function cardInUse() {
  const el = document.activeElement
  return (el?.matches(IN_USE) && el.closest<HTMLElement>('[data-now]')?.dataset.now) || ''
}

// The card it was about may be gone, so there is time to read it.
const complain = (message: string) => toast.error(message, { duration: 8000 })

function Hidden({ cards, show }: { cards: Card[]; show: (card: Card) => void }) {
  const [open, setOpen] = useState(false)
  return (
    <section data-now-hidden aria-label="Hidden" className="grid gap-2 border-t border-border/60 pt-3">
      <p className="flex items-center gap-2 text-xs text-muted-foreground">
        <span className="tabular-nums">{cards.length} hidden</span>
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="font-medium text-foreground underline underline-offset-2">
          {open ? 'Show less' : 'Show'}
        </button>
      </p>
      {open && (
        <ul className="grid divide-y divide-border/60 rounded-xl border border-border bg-card">
          {cards.map((card) => (
            <li key={card.id} className="flex items-center gap-3 px-4 py-2.5">
              <span className="grid min-w-0 flex-1 gap-0.5">
                <span className="text-[13px] font-medium wrap-anywhere">{card.title}</span>
                <span className="text-xs text-muted-foreground">
                  {[card.name ? `${card.name} on ${card.machine}` : card.machine, ago(card.since)].filter(Boolean).join(' · ')}
                </span>
              </span>
              <Button size="sm" variant="outline" onClick={() => show(card)}>
                Show again
              </Button>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

type Props = { state: YardbellState | null; updated: number; collapsed: boolean; onOpenSession: (machine: string, name: string) => void }

export function NowPage({ state, updated, collapsed, onOpenSession }: Props) {
  const [items, setItems] = useState<Item[] | null>(null)
  const [hidden, setHidden] = useState<Card[]>([])
  const [next, setNext] = useState<{ items: NextItem[]; problem?: string | null }>({ items: [] })
  const [acted, setActed] = useState<Acted>(new Map())
  const [busy, setBusy] = useState<string[]>([])
  const [problem, setProblem] = useState('')
  const [legacy, setLegacy] = useState<Legacy | null>(null)
  const [, draw] = useReducer((n: number) => n + 1, 0)
  const fresh = useRef<Item[]>([])
  const loading = useRef<Promise<void> | null>(null)
  const again = useRef(false)
  const shown = visible(items ?? [], acted, Date.now())

  const load = useCallback(() => {
    again.current = true
    loading.current ??= (async () => {
      try {
        while (again.current) {
          again.current = false
          const listed = withAsks(await api<Now>('GET', '/api/now?asks=true&knows=deploy'))
          const now = { ...listed, cards: [...listed.cards, ...(listed.ended ?? [])] }
          fresh.current = itemsOf(now)
          const inUse = cardInUse()
          setItems((before) => arrange(before ?? [], fresh.current, inUse))
          setHidden(now.hidden)
          setNext({ items: now.next ?? [], problem: now.next_problem })
          setActed((before) => settled(now.cards, before, Date.now()))
          setProblem('')
        }
      } catch (e) {
        setProblem((e as Error).message)
      } finally {
        loading.current = null
      }
    })()
    return loading.current
  }, [])

  useEffect(() => void load(), [load, updated])
  useEffect(() => {
    const look = () => void (document.hidden || load())
    const every = setInterval(look, EVERY)
    document.addEventListener('visibilitychange', look)
    return () => {
      clearInterval(every)
      document.removeEventListener('visibilitychange', look)
    }
  }, [load])

  const leave = (card: Card) => setActed((before) => new Map(before).set(pairOf(card), { at: Date.now(), done: false }))

  const acts: Acts = {
    busy: (card) => busy.includes(card.id),
    reload: load,
    openSession: onOpenSession,
    decide: async (card, work, stays = false) => {
      setBusy((before) => [...before, card.id])
      let worked = false
      try {
        worked = (await work()) !== false
        if (worked && !stays) leave(card)
      } catch (e) {
        complain((e as Error).message)
      }
      setBusy((before) => before.filter((id) => id !== card.id))
      await load()
      return worked
    }
  }

  const giveNext = async (send: () => Promise<Partial<Given>>, said: (r: Partial<Given>) => string) => {
    try {
      const r = await send()
      for (const left of r.left ?? []) complain(left.why)
      const words = said(r)
      if (words) toast(words)
    } catch (e) {
      complain((e as Error).message)
    }
    await load()
  }
  const startNext = (keys: string[]) =>
    giveNext(
      () => giveAll(keys, (some) => api<Partial<Given>>('POST', '/api/ai/next/start', { keys: some })),
      (r) => (r.started?.length ? `The AI takes ${r.started.length === 1 ? 'it' : `these ${r.started.length}`} now.` : '')
    )
  const skipNext = (key: string) =>
    giveNext(
      () => api<Partial<Given>>('POST', '/api/ai/next/skip', { key }),
      () => 'The AI leaves it.'
    )

  const showAgain = async (card: Card) => {
    try {
      await api('POST', '/api/now/show', { id: card.id })
      setActed((before) => new Map([...before].filter(([pair]) => pair !== pairOf(card))))
    } catch (e) {
      complain((e as Error).message)
    }
    await load()
  }

  // The old cards call back long after they were drawn, so they ask for what is on the page then.
  const page = useRef({ shown, state, leave })
  page.current = { shown, state, leave }
  useEffect(() => {
    let retry = 0
    let gone = false
    const cardOf = (step: Event) => page.current.shown.find((i) => i.step?.id === step.id)?.card
    const prepare = async () => {
      try {
        const loaded = await loadLegacy()
        if (gone) return
        loaded.steps.setup({
          api,
          toast: (message: string, kind = 'error') => (kind === 'ok' ? toast(message) : complain(message)),
          draw,
          termUrl,
          short,
          folderOf,
          confirm: (title: string, body: string, options: { confirm?: string; danger?: boolean }) => confirmAction({ title, body, ...options }),
          conversation: () => '',
          events: () => [],
          state: () => page.current.state,
          loadState: async () => {},
          reload: load,
          decided: load,
          replaceStep: (step: Event) => {
            const card = cardOf(step)
            if (card) page.current.leave(card)
          },
          replaceAt: () => {},
          addStep: () => {},
          stepUrl: (step: Event) => {
            const card = cardOf(step)
            return card?.kind === 'step' ? `/dispatch/conversations/${enc(card.conversation)}/actions/${enc(step.id)}` : `/api/proposals/${enc(step.id)}`
          },
          builderKey: (step: Event) => `${cardOf(step)?.conversation || 'inbox'}.${step.id}`
        })
        setLegacy(loaded)
      } catch {
        if (!gone) retry = window.setTimeout(prepare, EVERY)
      }
    }
    void prepare()
    return () => {
      gone = true
      clearTimeout(retry)
    }
  }, [load])

  const list = useRef<HTMLDivElement>(null)
  const places = useRef(new Map<string, string>())
  const moved = useRef(new Map<string, number>())
  useLayoutEffect(() => {
    legacy?.steps.afterDraw()
    const cards = list.current?.querySelectorAll<HTMLElement>('[data-now]') ?? []
    const now = new Map(shown.map(({ card }, i) => [card.id, `${pairOf(card)} ${cards[i]?.offsetTop} ${cards[i]?.offsetHeight}`]))
    const at = performance.now()
    if (places.current.size) for (const [id, place] of now) if (places.current.get(id) !== place) moved.current.set(id, at)
    places.current = now
  })
  // A click is for what was under the pointer, so one on a card that has just moved or changed is let go.
  const onlyWhenStill = (e: React.MouseEvent) => {
    const id = (e.target as HTMLElement).closest<HTMLElement>('[data-now]')?.dataset.now ?? ''
    if (performance.now() - (moved.current.get(id) ?? -Infinity) >= STILL) return
    e.preventDefault()
    e.stopPropagation()
  }

  const followLinks = (e: React.MouseEvent) => {
    const link = (e.target as HTMLElement).closest<HTMLAnchorElement>('a[href]')
    if (!link || e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey) return
    if (!pageOfLegacy(link.href)) return
    e.preventDefault()
    follow(link.href)
  }

  // Whoever leaves a field may be on the way to a button, so the cards go back to their order after that click.
  const back = useRef(0)
  const onBlur = () => {
    clearTimeout(back.current)
    back.current = window.setTimeout(() => void (cardInUse() || setItems(fresh.current)), STILL)
  }
  useEffect(() => () => clearTimeout(back.current), [])

  const waiting = shown.filter((x) => x.card.kind !== 'ended').length

  return (
    <div data-now-page className="flex h-full min-h-0 flex-col bg-background">
      <header className="shrink-0 border-b border-border/60">
        <div className={cn('flex min-h-12 w-full items-center gap-3 px-3 md:px-5', collapsed && 'pl-8 md:pl-8')}>
          <h1 className="-mb-px flex h-12 items-center gap-1.5 border-b-2 border-foreground px-2 text-sm font-semibold">
            Now {waiting > 0 && <span className="text-xs font-normal text-muted-foreground tabular-nums">{waiting}</span>}
          </h1>
        </div>
      </header>
      <div className="scrollbar-sleek relative min-h-0 flex-1 overflow-auto">
        <div ref={list} onClickCapture={onlyWhenStill} onClick={followLinks} onBlur={onBlur} className="mx-auto grid w-full max-w-[820px] grid-cols-[minmax(0,1fr)] gap-2.5 px-3 pt-4 pb-10 md:px-5">
          {problem && (
            <p role="status" title={problem} className="rounded-lg border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-xs">
              <strong className="font-semibold">Yardbell is not responding.</strong> {items && 'Showing the last list received. '}Retrying every 15 seconds.
            </p>
          )}
          {shown.map((item, i) => {
            const group = GROUP[item.card.kind]
            const first = !i || GROUP[shown[i - 1].card.kind] !== group
            return (
              <div key={item.card.id} className="grid grid-cols-[minmax(0,1fr)] gap-2.5">
                {first && (
                  <h2 className={cn('flex items-baseline gap-1.5 px-1 text-[13px] font-semibold', i > 0 && 'mt-4')}>
                    {group} <span className="text-xs font-normal text-muted-foreground tabular-nums">{shown.filter((x) => GROUP[x.card.kind] === group).length}</span>
                  </h2>
                )}
                <NowCard item={item} legacy={legacy} a={acts} />
              </div>
            )
          })}
          {items && !shown.length && (
            <div className="pt-12">
              <EmptyState icon={Check} title="Nothing waits for you">
                Questions from your agents, steps to approve and pull requests that need you show up here.
              </EmptyState>
            </div>
          )}
          <NextForAi items={next.items} problem={next.problem} start={startNext} skip={skipNext} />
          {hidden.length > 0 && <Hidden cards={hidden} show={showAgain} />}
        </div>
      </div>
    </div>
  )
}
