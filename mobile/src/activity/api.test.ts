import { afterEach, describe, expect, it, vi } from 'vitest'
import { deleteLog, readMonths, readShipped } from './api'
import { NO_SHIPPED_FILTER } from './model'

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

describe('reading what shipped', () => {
  const shipped = { pulls: [], older: '2026-12-12T10:00:00', delete_number: 1, repos: ['acme/app'] }

  it('reads the newest week with no filters', async () => {
    const f = reply(shipped)
    expect(await readShipped(server, NO_SHIPPED_FILTER)).toEqual(shipped)
    expect(call(f)).toEqual({ url: 'http://h:1/api/activity/shipped', method: 'GET', body: undefined })
  })

  it('keeps the filters when it reads an older week', async () => {
    const f = reply(shipped)
    await readShipped(server, { text: 'flag', repo: 'acme/app', steps: true, unreleased: false }, '2026-12-12T10:00:00')
    expect(call(f).url).toBe('http://h:1/api/activity/shipped?q=flag&repo=acme%2Fapp&steps=1&before=2026-12-12T10%3A00%3A00')
  })

  it('asks for an update when the server has no such route', async () => {
    reply({}, 404)
    await expect(readShipped(server, NO_SHIPPED_FILTER)).rejects.toThrow('Update Yardbell on M to see its activity.')
  })
})

describe('deleting the log', () => {
  const deleted = { ok: true, entries: 1234, months: 2, unread: [], delete_number: 7 }

  it('reads which months the log holds', async () => {
    const months = { months: [{ month: '2026-11', bytes: 4096, unread: false }], before: ['2026-12'] }
    const f = reply(months)
    expect(await readMonths(server)).toEqual(months)
    expect(call(f)).toEqual({ url: 'http://h:1/api/activity/months', method: 'GET', body: undefined })
  })

  it('deletes before a month, or the whole log with no body', async () => {
    const f = reply(deleted)
    expect(await deleteLog(server, '2026-11')).toEqual(deleted)
    expect(call(f)).toEqual({ url: 'http://h:1/api/activity/delete', method: 'POST', body: { before: '2026-11' } })
    const g = reply(deleted)
    expect(await deleteLog(server, null)).toEqual(deleted)
    expect(call(g)).toEqual({ url: 'http://h:1/api/activity/delete-all', method: 'POST', body: undefined })
  })

  it('waits two minutes for a delete', async () => {
    const timeout = vi.spyOn(AbortSignal, 'timeout')
    reply(deleted)
    await deleteLog(server, null)
    expect(timeout).toHaveBeenCalledWith(120_000)
    timeout.mockRestore()
  })

  it('asks for an update when the server has no such route', async () => {
    for (const ask of [() => readMonths(server), () => deleteLog(server, '2026-11'), () => deleteLog(server, null)]) {
      reply({}, 404)
      await expect(ask()).rejects.toThrow('Update Yardbell on M to delete its log.')
    }
  })

  it("keeps the server's own sentence for any other refusal", async () => {
    reply({ error: 'deleting before January 2027 would take this month too' }, 500)
    await expect(deleteLog(server, '2027-01')).rejects.toMatchObject({ message: 'deleting before January 2027 would take this month too', status: 500 })
  })
})
