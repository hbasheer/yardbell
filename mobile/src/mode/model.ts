import type { AiView, SessionView } from '../state/types'

export type Mark = { word: 'AI' | 'You'; hint: string }
export type ModeAction = 'take-over' | 'hand'

export function markOf(session: Pick<SessionView, 'driver' | 'line'>): Mark | null {
  if (session.driver === 'you') return { word: 'You', hint: 'Yours. The AI does not decide here.' }
  if (session.driver !== 'ai') return null
  const hint = 'The AI follows this. Typing in it makes it yours.'
  return { word: 'AI', hint: session.line ? `${hint} Your line: ${session.line}` : hint }
}

export function modeActions(session: Pick<SessionView, 'driver' | 'stale' | 'tmux'>): ModeAction[] {
  if (!session.tmux || session.stale) return []
  if (session.driver === 'ai') return ['take-over']
  if (session.driver === 'you') return ['hand']
  return []
}

function since(stamp: string, now: Date): string {
  const at = new Date(stamp)
  if (Number.isNaN(at.getTime())) return ''
  const today = at.toDateString() === now.toDateString()
  return ` since ${at.toLocaleString([], { ...(today ? {} : { weekday: 'short' }), hour: '2-digit', minute: '2-digit' })}`
}

export function pauseBannerOf(ai: AiView | null | undefined, now = new Date()): { title: string } | null {
  if (!ai?.paused) return null
  return { title: `The AI is paused${since(ai.paused.since, now)}. It decides nothing until you resume, and the sessions go on.` }
}

export const HAND_TITLE = (name: string) => `Hand ${name} to the AI?`
export const HAND_BODY = 'A line for the AI, if you want.'

// Pause the AI on the home tabs holds every paired server that has an AI project and is not held.
export function toPause<T extends { state?: { ai?: AiView | null } | undefined }>(servers: readonly T[]): T[] {
  return servers.filter((s) => (s.state?.ai?.projects ?? 0) > 0 && !s.state?.ai?.paused)
}
