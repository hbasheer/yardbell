export type DispatchAgent = { name: string; label: string; ready: boolean; problem: string | null }
export type DispatchAgents = { agents: DispatchAgent[]; others: { name: string; label: string }[] }

// Each agent Dispatch can run on keeps a model of its own.
const MODEL_FIELD: Record<string, string> = { claude: 'model', codex: 'codex_model', gemini: 'gemini_model', opencode: 'opencode_model' }

export const modelField = (agent: string) => MODEL_FIELD[agent] || 'model'

export const MODEL_FIELDS = Object.values(MODEL_FIELD)

// Yardbell knows no list of models for these, so any name can be typed.
export const typesModel = (agent: string) => agent === 'gemini' || agent === 'opencode'

export const cannotRunDispatch = (others: { label: string }[]) =>
  `Also installed here: ${others.map((a) => a.label).join(', ')}. Dispatch cannot run on ${others.length === 1 ? 'it' : 'them'}, since Yardbell has no checked way to hold ${others.length === 1 ? 'it' : 'them'} to its own tools. Sessions can still use ${others.length === 1 ? 'it' : 'them'}.`
