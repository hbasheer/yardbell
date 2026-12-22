import { describe, expect, it, vi } from 'vitest'
import { askReview, deleteReviews, readReviews } from './api'

const server = { id: 's', address: 'http://hp:4000', token: 't', machine: 'hp', deviceId: '1' }
const answer = (status: number, body: string) => {
  const called = vi.fn(async (_url: string, _init: RequestInit) => new Response(body, { status }))
  return { called, fetched: called as unknown as typeof fetch }
}

describe('reviews', () => {
  it('asks for a review of the branch a session works on', async () => {
    const { called, fetched } = answer(200, '{"id":"r1"}')
    expect(await askReview(server, { machine: 'hp', name: 'yb-1' }, fetched)).toEqual({ id: 'r1' })
    const [url, init] = called.mock.calls[0]
    expect(url).toBe('http://hp:4000/api/reviews')
    expect(init).toMatchObject({ method: 'POST', body: '{"machine":"hp","name":"yb-1"}' })
  })

  it('asks for an update when the server does not know reviews', async () => {
    await expect(readReviews(server, answer(404, '').fetched)).rejects.toThrow('Update Yardbell on hp')
    await expect(askReview(server, { machine: 'hp', name: 'x' }, answer(404, '').fetched)).rejects.toThrow('Update Yardbell on hp')
  })

  it('deletes the reviews of one branch', async () => {
    const { called, fetched } = answer(200, '{"deleted":2}')
    expect(await deleteReviews(server, { machine: 'hp', path: '/r/app', branch: 'eng-9' }, fetched)).toEqual({ deleted: 2 })
    const [url, init] = called.mock.calls[0]
    expect(url).toBe('http://hp:4000/api/reviews/delete')
    expect(init).toMatchObject({ method: 'POST', body: '{"machine":"hp","path":"/r/app","branch":"eng-9"}' })
  })

  it('asks for an update when the server cannot delete reviews', async () => {
    await expect(deleteReviews(server, { machine: 'hp', path: '/r/app', branch: 'eng-9' }, answer(404, '').fetched)).rejects.toThrow('Update Yardbell on hp')
  })

  it('keeps what a server with reviews says is gone', async () => {
    const gone = answer(404, '{"error":"no session named x on hp"}').fetched
    await expect(askReview(server, { machine: 'hp', name: 'x' }, gone)).rejects.toThrow('no session named x on hp')
  })
})
