import { toast } from 'sonner'
import { askText } from './confirm'
import { api } from '@/pipelines/model'

export type Driver = 'ai' | 'you'
export type Mark = { word: 'AI' | 'You'; title: string }

export function markOf(driver?: Driver | null, line?: string): Mark | null {
  if (driver === 'you') return { word: 'You', title: 'Yours. The AI does not decide here.' }
  if (driver !== 'ai') return null
  const title = 'The AI follows this. Typing in it makes it yours.'
  return { word: 'AI', title: line ? `${title}\nYour line: ${line}` : title }
}

async function post(url: string, body: unknown): Promise<boolean> {
  try {
    await api('POST', url, body)
    return true
  } catch (e) {
    toast.error((e as Error).message)
    return false
  }
}

// base is the session's or the run's own path: /sessions/<machine>/<name> or /api/runs/<id>.
export function takeOver(base: string): Promise<boolean> {
  return post(`${base}/take-over`, {})
}

export async function handToAi(base: string, name: string): Promise<boolean> {
  const line = await askText({
    title: `Hand ${name} to the AI?`,
    body: 'A line for the AI, if you want.',
    confirm: 'Hand to the AI',
    value: '',
    optional: true,
    max: 500
  })
  if (line === null) return false
  return post(`${base}/hand-to-ai`, { line })
}

// The AI's conversation for a session or a run, found by the same base as its hand.
export async function openAiConversation(base: string): Promise<void> {
  const of = base.startsWith('/sessions/') ? `/api/ai${base}` : base.replace('/api/runs/', '/api/ai/runs/')
  try {
    const { id } = await api<{ id: string }>('GET', `${of}/conversation`)
    history.pushState(null, '', `/ui/dispatch?c=${encodeURIComponent(id)}`)
    window.dispatchEvent(new PopStateEvent('popstate'))
  } catch (e) {
    toast.error((e as Error).message)
  }
}

export const sessionBase = (machine: string, name: string) => `/sessions/${encodeURIComponent(machine)}/${encodeURIComponent(name)}`
export const runBase = (id: string) => `/api/runs/${encodeURIComponent(id)}`
