import { ApiClient, ServerError } from '../api/client'
import type { PairedServer } from '../servers/store'
import type { Choice, FollowUpGroup, Made } from './model'

export type Team = { id: string; name: string }

export type FollowUpList = { open: FollowUpGroup[]; decided: FollowUpGroup[] }

const client = (server: PairedServer) => new ApiClient(server)

// A server from before follow-ups does not know the address, and its Inbox still opens.
export function listFollowUps(server: PairedServer): Promise<FollowUpList> {
  return client(server)
    .get<FollowUpList>('/api/follow-ups')
    .catch((error) => {
      if (error instanceof ServerError && error.status === 404) return { open: [], decided: [] }
      throw error
    })
}

export const NEEDS_TODO_SERVER = 'Update Yardbell on your computer to move follow-ups to To do.'

// Without a ticket to take the team from, the answer is the teams to choose from, and nothing is made.
// A server from before the To do list cannot read the choice, and answers 422.
export function decideFollowUps(server: PairedServer, ids: string[], choice: Choice, team?: string): Promise<{ made?: Made[]; teams?: Team[]; added?: string[] }> {
  return client(server)
    .post<{ made?: Made[]; teams?: Team[]; added?: string[] }>('/api/follow-ups/decide', { ids, choice, ...(team ? { team } : {}) })
    .catch((error) => {
      if (choice === 'todo' && error instanceof ServerError && error.status === 422) throw new ServerError(NEEDS_TODO_SERVER, 422)
      throw error
    })
}

export function undoFollowUps(server: PairedServer, ids: string[]): Promise<unknown> {
  return client(server).post('/api/follow-ups/undo', { ids })
}

export const NEEDS_NEWER_SERVER = 'Update Yardbell on your computer to delete follow-ups.'

// A server from before deleting follow-ups does not know these addresses, so its 404 says nothing
// more. A newer one answers 404 too, with a reason, when a follow-up is gone already.
const explainOlderServer = (error: unknown): never => {
  if (error instanceof ServerError && error.status === 404 && error.unexplained) throw new ServerError(NEEDS_NEWER_SERVER, 404)
  throw error
}

export function deleteFollowUps(server: PairedServer, ids: string[]): Promise<unknown> {
  return client(server).post('/api/follow-ups/delete', { ids }).catch(explainOlderServer)
}

export function clearFollowUps(server: PairedServer): Promise<{ cleared: number }> {
  return client(server).post<{ cleared: number }>('/api/follow-ups/clear', {}).catch(explainOlderServer)
}
