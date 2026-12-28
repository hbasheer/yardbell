import type { DispatchSettings } from '../../settings/serverApi'

export type ModelChoice = { id: string; label: string; description?: string }

export const CLAUDE_MODELS: ModelChoice[] = [
  { id: 'fable', label: 'Fable 5.2', description: 'Most capable for the hardest, longest-running tasks' },
  { id: 'opus', label: 'Opus 5.5', description: 'Best for everyday, complex tasks' },
  { id: 'sonnet', label: 'Sonnet 5.5', description: 'Efficient for routine tasks' },
  { id: 'haiku', label: 'Haiku 5.5', description: 'Fastest for quick answers' }
]

export const CODEX_MODELS: ModelChoice[] = [
  { id: 'gpt-5.6-sol', label: 'GPT-5.6 Sol' },
  { id: 'gpt-5.6-terra', label: 'GPT-5.6 Terra' },
  { id: 'gpt-5.6-luna', label: 'GPT-5.6 Luna' },
  { id: 'gpt-5.5', label: 'GPT-5.5' },
  { id: 'gpt-5.2-codex', label: 'GPT-5.2 Codex' }
]

const MODEL_FIELD: Record<string, 'model' | 'codex_model' | 'gemini_model' | 'opencode_model'> = {
  claude: 'model',
  codex: 'codex_model',
  gemini: 'gemini_model',
  opencode: 'opencode_model'
}

const fieldOf = (runsOn: string | undefined) => MODEL_FIELD[runsOn || 'claude']

// Any other agent uses the model chosen in the agent itself.
export const picksModel = (runsOn: string | undefined) => fieldOf(runsOn) !== undefined

const AGENT_NAMES: Record<string, string> = { claude: 'Claude Code', codex: 'Codex', gemini: 'Gemini CLI', opencode: 'opencode' }

export const dispatchAgentName = (name: string | undefined) => AGENT_NAMES[name || 'claude'] ?? name ?? ''

export const typesModel = (runsOn: string | undefined) => runsOn === 'gemini' || runsOn === 'opencode'

export type ApprovalMode = 'prompt' | 'allow' | 'deny'

export const APPROVALS: { id: ApprovalMode; label: string; detail: string }[] = [
  { id: 'prompt', label: 'Ask first', detail: 'Ask me to approve each step' },
  { id: 'allow', label: 'Go ahead', detail: 'Start, stop and type into sessions without asking' },
  { id: 'deny', label: 'Refuse', detail: 'Refuse each step, unless a rule allows it' }
]

export function approvalOf(settings: DispatchSettings | undefined): ApprovalMode {
  const raw = settings?.approval
  if (raw === 'allow' || raw === 'auto') return 'allow'
  if (raw === 'deny') return 'deny'
  return 'prompt'
}

export function modelsFor(backend: string | undefined): ModelChoice[] {
  if (typesModel(backend) || !picksModel(backend)) return []
  return backend === 'codex' ? CODEX_MODELS : CLAUDE_MODELS
}

export function currentModel(settings: DispatchSettings | undefined): string {
  const field = fieldOf(settings?.runs_on)
  return (field && settings?.[field]) ?? ''
}

export function modelChange(settings: DispatchSettings | undefined, id: string): Partial<DispatchSettings> {
  const field = fieldOf(settings?.runs_on)
  return field ? { [field]: id } : {}
}

export function filterModels(models: ModelChoice[], query: string): ModelChoice[] {
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean)
  return terms.length ? models.filter((m) => terms.every((t) => `${m.id} ${m.label} ${m.description ?? ''}`.toLowerCase().includes(t))) : models
}
