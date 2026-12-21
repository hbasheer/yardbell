import { afterEach, describe, expect, it, vi } from 'vitest'
import { clearFollowUps, deleteFollowUps, NEEDS_NEWER_SERVER } from './api'

const server = { id: 'http://h:1', address: 'http://h:1', token: 'ybd_t', machine: 'M', deviceId: '1' }

function reply(body: unknown, status = 200) {
  const fetchMock = vi.fn(async () => new Response(JSON.stringify(body), { status }))
  vi.stubGlobal('fetch', fetchMock)
  return fetchMock
}

const call = (fetchMock: ReturnType<typeof reply>) => {
  const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
  return { url, method: init.method, body: init.body ? JSON.parse(init.body as string) : undefined }
}

afterEach(() => vi.unstubAllGlobals())

describe('deleting follow-ups', () => {
  it('sends the chosen ones to be deleted', async () => {
    const f = reply({ ok: true })
    await deleteFollowUps(server, ['f1'])
    expect(call(f)).toEqual({ url: 'http://h:1/api/follow-ups/delete', method: 'POST', body: { ids: ['f1'] } })
  })

  it('clears the decided ones', async () => {
    const f = reply({ ok: true, cleared: 2 })
    expect(await clearFollowUps(server)).toEqual({ ok: true, cleared: 2 })
    expect(call(f)).toEqual({ url: 'http://h:1/api/follow-ups/clear', method: 'POST', body: {} })
  })

  it('says to update Yardbell when the server does not know how', async () => {
    reply({}, 404)
    await expect(deleteFollowUps(server, ['f1'])).rejects.toThrow(NEEDS_NEWER_SERVER)
    reply({}, 404)
    await expect(clearFollowUps(server)).rejects.toThrow(NEEDS_NEWER_SERVER)
  })

  it('passes on a 404 the server explains, since its own delete answers one too', async () => {
    reply({ error: 'this follow-up is not there any more' }, 404)
    await expect(deleteFollowUps(server, ['f1'])).rejects.toThrow('this follow-up is not there any more')
  })

  it('passes on why the server refused', async () => {
    reply({ error: 'x is being sent' }, 409)
    await expect(deleteFollowUps(server, ['f1'])).rejects.toThrow('x is being sent')
  })
})
