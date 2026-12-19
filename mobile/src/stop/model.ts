import { ApiClient, ServerError, SignedOutError, UnreachableError } from '../api/client'
import type { PairedServer } from '../servers/store'
import type { StateView, StopView } from '../state/types'

const PATH = '/api/stop'
// The server gives each machine 20 seconds before it names it as one it could not stop.
const STOP_TIMEOUT_MS = 30_000

type Agent = { machine: string; name: string }
export type Pressed = { since: string; agents: Agent[]; failed: (Agent & { error: string })[]; runs: number; dispatch: number }
export type Note = { since: string; text: string; failed: string[] }
export type Doing = 'stopping' | 'resuming'

const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`

const listed = (names: readonly string[]) => (names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`)

export const stopTarget = (servers: readonly PairedServer[], onScreen?: PairedServer) => onScreen ?? (servers.length === 1 ? servers[0] : undefined)

const machinesOf = (state: StateView | undefined) => listed((state?.machines ?? []).map((m) => m.name))

export function reachOf(server: PairedServer, state: StateView | undefined): string | undefined {
  const machines = machinesOf(state)
  return machines && machines !== server.machine ? machines : undefined
}

export const stopTitle = (server: PairedServer) => `Stop everything on ${server.machine}?`

export function stopBody(server: PairedServer, state: StateView | undefined): string {
  const machines = machinesOf(state) || `every machine of ${server.machine}`
  return `Ends every agent working in a Yardbell session on ${machines}, and pauses triggers, pipelines and Dispatch's actions until you resume. Agents in your own terminals keep running, and you can still start sessions yourself.`
}

export function pressedNote(p: Pressed): Note {
  const parts = [`Ended ${count(p.agents.length, 'agent', 'agents')}.`]
  if (p.runs) parts.push(`Held ${count(p.runs, 'pipeline step', 'pipeline steps')}.`)
  if (p.dispatch) parts.push(`Stopped ${count(p.dispatch, 'Dispatch reply', 'Dispatch replies')}.`)
  const missed = new Map<string, string[]>()
  for (const { machine, name, error } of p.failed) {
    const why = `on ${machine}: ${error}.`
    missed.set(why, [...(missed.get(why) ?? []), name])
  }
  return { since: p.since, text: parts.join(' '), failed: [...missed].map(([why, names]) => `Could not stop ${listed(names)} ${why}`) }
}

function since(stamp: string, now: Date): string {
  const at = new Date(stamp)
  if (Number.isNaN(at.getTime())) return ''
  const today = at.toDateString() === now.toDateString()
  return ` since ${at.toLocaleString([], { ...(today ? {} : { weekday: 'short' }), hour: '2-digit', minute: '2-digit' })}`
}

export type Banner = { title: string; lines: string[]; failed: string[]; resume: boolean }

export function bannerOf(
  server: PairedServer,
  { stop, doing, note }: { stop?: StopView | null; doing?: Doing; note?: Note },
  now = new Date()
): Banner | null {
  const stopping = doing === 'stopping'
  if (!stop) return stopping ? { title: `Stopping everything on ${server.machine}…`, lines: [], failed: [], resume: false } : null
  const did = !stopping && note?.since === stop.since ? note : undefined
  const paused = ["Triggers, pipelines and Dispatch's actions are paused.", stop.why].filter(Boolean).join(' ')
  return {
    title: `Emergency stop on ${server.machine}${since(stop.since, now)}.`,
    lines: [paused, stopping ? 'Ending its agents…' : (did?.text ?? '')].filter(Boolean),
    failed: did?.failed ?? [],
    resume: !stopping
  }
}

export async function stopServer(server: PairedServer, fetchImpl?: typeof fetch): Promise<Note> {
  const client = new ApiClient(server, fetchImpl)
  try {
    return pressedNote(await client.post<Pressed>(PATH, {}, STOP_TIMEOUT_MS))
  } catch (error) {
    if (error instanceof ServerError && error.status === 404)
      throw new Error(`Yardbell on ${server.machine} has no emergency stop yet. Update it there, and until then stop its sessions one by one.`)
    if (!(error instanceof UnreachableError)) throw error
  }
  const stop = await client.get<StateView>('/state').then(
    (state) => state.stop,
    (error) => {
      if (error instanceof SignedOutError) throw error
      return null
    }
  )
  if (stop) return { since: stop.since, text: '', failed: ['The stop is on, but the reply was lost. Check which agents still work.'] }
  throw new Error(`No reply from ${server.machine}, so the stop may not be on. Check the connection and press it again. Pressing it twice does no harm.`)
}

export const resumeServer = (server: PairedServer, fetchImpl?: typeof fetch) => new ApiClient(server, fetchImpl).delete(PATH)
