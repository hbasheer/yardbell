import { afterEach, describe, expect, it, vi } from 'vitest'
import { listNow } from './api'

const server = { id: 'http://m1:4000', address: 'http://m1:4000', token: 'ybd_t', machine: 'm1', deviceId: '1' }

afterEach(() => vi.unstubAllGlobals())

describe('reading what waits', () => {
  it('says it knows deploy step cards', async () => {
    const fetchMock = vi.fn(async () => new Response(JSON.stringify({ cards: [], hidden: [], steps: {}, runs: {}, proposals: {}, followups: {} })))
    vi.stubGlobal('fetch', fetchMock)
    await listNow(server)
    const [url] = fetchMock.mock.calls[0] as unknown as [string]
    expect(url).toBe('http://m1:4000/api/now?knows=deploy')
  })
})
