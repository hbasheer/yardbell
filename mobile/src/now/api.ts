import { ApiClient } from '../api/client'
import { KNOWS } from '../deploy-steps/api'
import type { PairedServer } from '../servers/store'
import { mergeBody, withAsks, withEnded, type Card, type NowList } from './model'

const MERGE_MS = 60_000

const client = (server: PairedServer, fetchImpl?: typeof fetch) => new ApiClient(server, fetchImpl)

export async function listNow(server: PairedServer): Promise<NowList> {
  return withEnded(withAsks(await client(server).get<NowList>(`/api/now?asks=true&${KNOWS}`)))
}

export function answerQuestion(server: PairedServer, card: Card, key: string): Promise<unknown> {
  return client(server).post('/api/now/answer', { machine: card.machine, name: card.name, state: card.state, key })
}

export type AskAnswer = { key: string } | { text: string }

export function answerAsk(server: PairedServer, conversation: string, ask: string, answer: AskAnswer, fetched?: typeof fetch): Promise<unknown> {
  return client(server, fetched).post(`/api/ai/asks/${encodeURIComponent(conversation)}/${encodeURIComponent(ask)}`, answer)
}

export function dismissAsk(server: PairedServer, conversation: string, ask: string, fetched?: typeof fetch): Promise<unknown> {
  return client(server, fetched).post(`/api/ai/asks/${encodeURIComponent(conversation)}/${encodeURIComponent(ask)}/dismiss`, {})
}

export function sendBack(server: PairedServer, conversation: string, line: string, fetched?: typeof fetch): Promise<unknown> {
  return client(server, fetched).post(`/api/ai/work/${encodeURIComponent(conversation)}/send-back`, { line })
}

export function takeOver(server: PairedServer, conversation: string, fetched?: typeof fetch): Promise<unknown> {
  return client(server, fetched).post(`/api/ai/work/${encodeURIComponent(conversation)}/take-over`, {})
}

export type Given = { started?: string[]; left?: { key: string; id: string; why: string }[] }

export function startNext(server: PairedServer, keys: string[], fetched?: typeof fetch): Promise<Given> {
  return client(server, fetched).post<Given>('/api/ai/next/start', { keys })
}

export function skipNext(server: PairedServer, key: string, fetched?: typeof fetch): Promise<unknown> {
  return client(server, fetched).post('/api/ai/next/skip', { key })
}

export function hideCard(server: PairedServer, card: Card): Promise<unknown> {
  return client(server).post('/api/now/hide', { id: card.id, state: card.state })
}

export function showCard(server: PairedServer, card: Card): Promise<unknown> {
  return client(server).post('/api/now/show', { id: card.id })
}

export function mergePull(server: PairedServer, card: Card, sure = false): Promise<unknown> {
  const path = `/sessions/${encodeURIComponent(card.machine)}/${encodeURIComponent(card.name)}/merge`
  return client(server).post(path, mergeBody(card, sure), MERGE_MS)
}
