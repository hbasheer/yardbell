import { ApiClient, ServerError } from '../api/client'
import type { PairedServer } from '../servers/store'
import type { DeployList, DeployTab, Target, When } from './model'

// Says which card kinds this app draws, so an older phone is never sent a card it cannot show.
export const KNOWS = 'knows=deploy'

type Changed = { list: DeployList }

const client = (server: PairedServer) => new ApiClient(server)

export function readList(server: PairedServer, id: string): Promise<DeployList | null> {
  return client(server)
    .get<DeployList>(`/api/deploy-steps/${encodeURIComponent(id)}`)
    .catch((error) => {
      if (error instanceof ServerError && error.status === 404) return null
      throw error
    })
}

export function readTab(server: PairedServer): Promise<DeployTab> {
  return client(server)
    .get<DeployTab>('/api/deploy-steps')
    .catch((error) => {
      if (error instanceof ServerError && error.status === 404) throw new Error(`Update Yardbell on ${server.machine} to see deploy steps.`)
      throw error
    })
}

export function addStep(server: PairedServer, to: Target, text: string, when?: When): Promise<Changed> {
  return client(server).post<Changed>('/api/deploy-steps/add', { ...to, text, ...(when ? { when } : {}) })
}

export function tickStep(server: PairedServer, id: string, done: boolean): Promise<Changed> {
  return client(server).post<Changed>('/api/deploy-steps/tick', { id, done })
}

export function editStep(server: PairedServer, id: string, text: string, when?: When): Promise<Changed> {
  return client(server).post<Changed>('/api/deploy-steps/edit', { id, text, ...(when ? { when } : {}) })
}

const change = (path: string) => (server: PairedServer, id: string) => client(server).post<Changed>(`/api/deploy-steps/${path}`, { id })

export const keepStep = change('keep')
export const dropStep = change('drop')
export const undoDrop = change('undo')
export const deleteStep = change('delete')
export const restoreStep = change('restore')
