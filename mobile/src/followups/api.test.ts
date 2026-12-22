import { afterEach, describe, expect, it, vi } from 'vitest'
import { clearFollowUps, decideFollowUps, deleteFollowUps, NEEDS_NEWER_SERVER, NEEDS_TODO_SERVER } from './api'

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

describe('moving follow-ups to To do', () => {
  it('sends the chosen ones and answers the items made', async () => {
    const f = reply({ ok: true, added: ['TODO-14'] })
    expect(await decideFollowUps(server, ['f1'], 'todo')).toEqual({ ok: true, added: ['TODO-14'] })
    expect(call(f)).toEqual({ url: 'http://h:1/api/follow-ups/decide', method: 'POST', body: { ids: ['f1'], choice: 'todo' } })
  })

  it('says to update Yardbell when the server does not know the To do list', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('Failed to deserialize the JSON body: unknown variant `todo`', { status: 422 })))
    await expect(decideFollowUps(server, ['f1'], 'todo')).rejects.toThrow(NEEDS_TODO_SERVER)
  })

  it('passes on why the server refused', async () => {
    reply({ error: '"x" is not kept for later' }, 409)
    await expect(decideFollowUps(server, ['f1'], 'todo')).rejects.toThrow('"x" is not kept for later')
  })
})
