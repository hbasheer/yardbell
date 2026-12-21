import { useSyncExternalStore } from 'react'
import { OctagonX } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { confirmAction } from '@/lib/confirm'
import type { Stop } from '@/lib/state'

type Ended = { machine: string; name: string }
type Failed = Ended & { error: string }
type Pressed = { agents: Ended[]; failed: Failed[]; runs: number; dispatch: number }

export const STOP_TITLE = 'Stop everything?'
export const STOP_BODY =
  "Ends every agent working in a Yardbell session, on every machine, and pauses triggers, pipelines and Dispatch's actions until you resume. Agents in your own terminals keep running, and you can still start sessions yourself."

let last: string = ''
const listeners = new Set<() => void>()
const remember = (text: string) => {
  last = text
  listeners.forEach((l) => l())
}

const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`

export function pressedText(p: Pressed): string {
  const parts = [`Ended ${count(p.agents.length, 'agent', 'agents')}.`]
  if (p.runs) parts.push(`Held ${count(p.runs, 'pipeline step', 'pipeline steps')}.`)
  if (p.dispatch) parts.push(`Stopped ${count(p.dispatch, 'Dispatch reply', 'Dispatch replies')}.`)
  for (const f of p.failed) parts.push(`Could not stop ${f.name} on ${f.machine}: ${f.error}.`)
  return parts.join(' ')
}

async function call(method: 'POST' | 'DELETE'): Promise<unknown> {
  const res = await fetch('/api/stop', {
    method,
    headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
    body: method === 'POST' ? '{}' : undefined
  })
  const data = await res.json().catch(() => ({}))
  if (!res.ok) throw new Error(data.error || `Yardbell answered ${res.status}`)
  return data
}

export async function pressStop() {
  if (!(await confirmAction({ title: STOP_TITLE, body: STOP_BODY, confirm: 'Stop everything', danger: true }))) return
  try {
    remember(pressedText((await call('POST')) as Pressed))
  } catch (err) {
    toast.error((err as Error).message)
  }
}

async function resume() {
  try {
    await call('DELETE')
    remember('')
  } catch (err) {
    toast.error((err as Error).message)
  }
}

export const since = (iso: string) => {
  const at = new Date(iso)
  if (Number.isNaN(at.getTime())) return ''
  const today = at.toDateString() === new Date().toDateString()
  return ` since ${at.toLocaleString(undefined, today ? { hour: 'numeric', minute: '2-digit' } : { weekday: 'short', hour: 'numeric', minute: '2-digit' })}`
}

export function StopBanner({ stop }: { stop: Stop | null | undefined }) {
  const pressed = useSyncExternalStore(
    (l) => {
      listeners.add(l)
      return () => listeners.delete(l)
    },
    () => last
  )
  if (!stop) return null
  return (
    <div
      role="status"
      data-stop-banner
      className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 border-b border-destructive/40 bg-destructive/10 px-3 py-2 text-sm"
    >
      <OctagonX className="size-4 shrink-0 text-destructive" />
      <p className="min-w-0 flex-1">
        <strong>Emergency stop on{since(stop.since)}.</strong> Triggers, pipelines and Dispatch's actions are paused.
        {stop.why && <span className="text-muted-foreground"> {stop.why}</span>}
        {pressed && <span className="block text-muted-foreground">{pressed}</span>}
      </p>
      <Button size="sm" variant="outline" onClick={resume}>
        Resume
      </Button>
    </div>
  )
}
