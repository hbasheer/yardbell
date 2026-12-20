import { ApiClient, ServerError } from '../api/client'
import type { PairedServer } from '../servers/store'
import { logQuery, type Days, type Filter, type LogPage, type Numbers, type Places, type Shipped } from './model'

async function read<T>(server: PairedServer, path: string): Promise<T> {
  try {
    return await new ApiClient(server).get<T>(path)
  } catch (error) {
    if (error instanceof ServerError && error.status === 404) throw new Error(`Update Yardbell on ${server.machine} to see its activity.`)
    throw error
  }
}

const asked = (path: string, query: string) => (query ? `${path}?${query}` : path)

export const readLog = (server: PairedServer, filter: Filter, cursor?: string | null) =>
  read<LogPage>(server, asked('/api/activity', logQuery(filter, cursor)))

export const readPlaces = (server: PairedServer) => read<Places>(server, '/api/activity/places')

export const readShipped = (server: PairedServer, before?: string | null) =>
  read<Shipped>(server, asked('/api/activity/shipped', before ? `before=${encodeURIComponent(before)}` : ''))

export const readNumbers = (server: PairedServer, days: Days) => read<Numbers>(server, `/api/activity/numbers?days=${days}`)
