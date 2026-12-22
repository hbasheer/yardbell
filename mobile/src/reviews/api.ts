import { ApiClient, ServerError } from '../api/client'
import type { PairedServer } from '../servers/store'
import type { Review, ReviewList } from './model'

const ROOT = '/api/reviews'

// A server without reviews answers 404 with no words of its own. One that has them says what is gone.
const NO_WORDS = 'The server refused the request'

async function reviews<T>(server: PairedServer, asked: Promise<T>): Promise<T> {
  try {
    return await asked
  } catch (error) {
    if (error instanceof ServerError && error.status === 404 && error.message.startsWith(NO_WORDS)) {
      throw new Error(`Update Yardbell on ${server.machine} to review branches from the phone.`)
    }
    throw error
  }
}

export type Where = { machine: string; name: string } | { machine: string; path: string }

export const readReviews = (server: PairedServer, fetchImpl?: typeof fetch) => reviews(server, new ApiClient(server, fetchImpl).get<ReviewList>(ROOT))

export const askReview = (server: PairedServer, where: Where, fetchImpl?: typeof fetch) => reviews(server, new ApiClient(server, fetchImpl).post<Review>(ROOT, where))

export type OfBranch = { machine: string; path: string; branch: string }

export const deleteReviews = (server: PairedServer, of: OfBranch, fetchImpl?: typeof fetch) =>
  reviews(server, new ApiClient(server, fetchImpl).post<{ deleted: number }>(`${ROOT}/delete`, of))

export const cancelReview = (server: PairedServer, id: string) => new ApiClient(server).post<unknown>(`${ROOT}/${encodeURIComponent(id)}/cancel`)

export const fixFindings = (server: PairedServer, id: string, findings: number[]) =>
  new ApiClient(server).post<Review>(`${ROOT}/${encodeURIComponent(id)}/fix`, { findings })
