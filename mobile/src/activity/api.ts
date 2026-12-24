import { ApiClient, ServerError } from '../api/client'
import type { PairedServer } from '../servers/store'
import { logQuery, shippedQuery, type Days, type Deleted, type Filter, type LogPage, type Months, type Numbers, type Places, type Shipped, type ShippedFilter } from './model'

const DELETE_TIMEOUT_MS = 120_000

async function request<T>(server: PairedServer, updateTo: string, send: (client: ApiClient) => Promise<T>): Promise<T> {
  try {
    return await send(new ApiClient(server))
  } catch (error) {
    if (error instanceof ServerError && error.status === 404) throw new Error(`Update Yardbell on ${server.machine} to ${updateTo}.`)
    throw error
  }
}

const read = <T>(server: PairedServer, path: string) => request(server, 'see its activity', (client) => client.get<T>(path))

const asked = (path: string, query: string) => (query ? `${path}?${query}` : path)

export const readLog = (server: PairedServer, filter: Filter, cursor?: string | null) =>
  read<LogPage>(server, asked('/api/activity', logQuery(filter, cursor)))

export const readPlaces = (server: PairedServer) => read<Places>(server, '/api/activity/places')

export const readShipped = (server: PairedServer, filter: ShippedFilter, before?: string | null) =>
  read<Shipped>(server, asked('/api/activity/shipped', shippedQuery(filter, before)))

export const readNumbers = (server: PairedServer, days: Days) => read<Numbers>(server, `/api/activity/numbers?days=${days}`)

export const readMonths = (server: PairedServer) => request(server, 'delete its log', (client) => client.get<Months>('/api/activity/months'))

export const deleteLog = (server: PairedServer, before: string | null) =>
  request(server, 'delete its log', (client) =>
    before === null
      ? client.post<Deleted>('/api/activity/delete-all', undefined, DELETE_TIMEOUT_MS)
      : client.post<Deleted>('/api/activity/delete', { before }, DELETE_TIMEOUT_MS)
  )
