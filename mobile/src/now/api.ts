import { ApiClient } from '../api/client'
import { KNOWS } from '../deploy-steps/api'
import type { PairedServer } from '../servers/store'
import { mergeBody, withEnded, type Card, type NowList } from './model'

const MERGE_MS = 60_000

const client = (server: PairedServer) => new ApiClient(server)

export async function listNow(server: PairedServer): Promise<NowList> {
  return withEnded(await client(server).get<NowList>(`/api/now?${KNOWS}`))
}

export function answerQuestion(server: PairedServer, card: Card, key: string): Promise<unknown> {
  return client(server).post('/api/now/answer', { machine: card.machine, name: card.name, state: card.state, key })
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
