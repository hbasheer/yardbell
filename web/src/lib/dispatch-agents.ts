import { confirmAction } from '@/lib/confirm'
import { api } from '@/pipelines/model'

export type DispatchAgent = {
  name: string
  label: string
  installed: boolean
  ready: boolean
  problem: string | null
  confirmed: boolean
  on: boolean
  command?: string | null
  limits?: string | null
}
export type DispatchAgents = { agents: DispatchAgent[]; others: { name: string; label: string; reason: string; custom: boolean }[] }

// Each confirmed agent keeps a model of its own. Any other uses the model chosen in the agent itself.
const MODEL_FIELD: Record<string, string> = { claude: 'model', codex: 'codex_model', gemini: 'gemini_model', opencode: 'opencode_model' }

export const modelField = (agent: string): string | undefined => MODEL_FIELD[agent]

export const MODEL_FIELDS = Object.values(MODEL_FIELD)

// Yardbell knows no list of models for these, so any name can be typed.
export const typesModel = (agent: string) => agent === 'gemini' || agent === 'opencode'

export const agentStatus = (a: DispatchAgent) => {
  if (!a.installed) return 'Not installed where Dispatch runs'
  if (!a.on) return 'Limits not confirmed, turn it on first'
  if (!a.ready) return 'Not available'
  return a.confirmed ? 'Installed where Dispatch runs' : 'Limits not confirmed, turned on by you'
}

export const unavailable = (a: DispatchAgent) => !a.installed || (a.on && !a.ready)

export async function turnOnAgent(a: DispatchAgent): Promise<boolean> {
  const ok = await confirmAction({
    title: `Let Dispatch run on ${a.label}?`,
    body: `Yardbell has not confirmed that ${a.label} keeps to Yardbell's tools. It could run commands, change files or use the internet on this machine outside your approval rules. An agent whose shell or file tools may stay on runs as you. It could read your saved secrets and change Yardbell's settings, including turning agents on and switching approval off.\n\n${a.limits || 'Yardbell knows nothing about its limits.'} It answers only messages you send, never triggers, pipelines or AI mode.\n\nIt starts with:\n${a.command}`,
    confirm: 'Turn on',
    danger: true
  })
  if (ok) await api('POST', '/api/settings/dispatch/agent', { name: a.name, command: a.command, on: true })
  return ok
}

export const turnOffAgent = (name: string) => api('POST', '/api/settings/dispatch/agent', { name, on: false })
