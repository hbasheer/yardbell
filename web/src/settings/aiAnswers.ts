export type Scope = { level: 'everywhere' } | { level: 'machine'; machine: string } | { level: 'project'; machine: string; path: string }

export type Remembered = {
  id: string
  about: string
  scope: Scope
  question: string
  answer: string
  choice?: string
  dismissed?: boolean
  conversation: string
  ask: string
  at: string
  edited?: string
  where: string
  day: string
}

export type Listed = { answers: Remembered[]; scopes: { scope: Scope; words: string }[]; problem: string | null }

export const scopeKey = (s: Scope) => JSON.stringify(s)
