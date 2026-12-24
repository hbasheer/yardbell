import { afterEach, describe, expect, it, vi } from 'vitest'
import { addStep, deleteStep, dropStep, editStep, keepStep, readList, readTab, restoreStep, tickStep, undoDrop } from './api'

const server = { id: 'http://m1:4000', address: 'http://m1:4000', token: 'ybd_t', machine: 'm1', deviceId: '1' }
const list = { id: 'l1', steps: [] }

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

describe('reading deploy steps', () => {
  it('reads one list by its id', async () => {
    const f = reply(list)
    expect(await readList(server, 'l1')).toEqual(list)
    expect(call(f)).toEqual({ url: 'http://m1:4000/api/deploy-steps/l1', method: 'GET', body: undefined })
  })

  it('reads a list that is gone as none', async () => {
    reply({ error: 'That list is not there any more' }, 404)
    expect(await readList(server, 'l1')).toBeNull()
  })

  it('reads every list for the tab, and asks for an update where the server has none', async () => {
    const f = reply({ tickets: [], done: [], trouble: null })
    expect(await readTab(server)).toEqual({ tickets: [], done: [], trouble: null })
    expect(call(f).url).toBe('http://m1:4000/api/deploy-steps')
    reply({}, 404)
    await expect(readTab(server)).rejects.toThrow('Update Yardbell on m1 to see deploy steps.')
  })
})

describe('changing deploy steps', () => {
  it('adds a step to a ticket and to a list, with the when only when chosen', async () => {
    let f = reply({ list })
    expect(await addStep(server, { ticket: 'APP-7' }, 'Run the backfill')).toEqual({ list })
    expect(call(f)).toEqual({ url: 'http://m1:4000/api/deploy-steps/add', method: 'POST', body: { ticket: 'APP-7', text: 'Run the backfill' } })
    f = reply({ list })
    await addStep(server, { list: 'l1' }, 'Add MAIL_API_KEY', 'before')
    expect(call(f).body).toEqual({ list: 'l1', text: 'Add MAIL_API_KEY', when: 'before' })
    f = reply({ list })
    await addStep(server, { machine: 'm1', name: 'acme-ENG-12' }, 'Turn on the flag')
    expect(call(f).body).toEqual({ machine: 'm1', name: 'acme-ENG-12', text: 'Turn on the flag' })
  })

  it('ticks, keeps, drops, undoes, deletes and brings back a step by its id', async () => {
    let f = reply({ list })
    await tickStep(server, 's1', true)
    expect(call(f)).toEqual({ url: 'http://m1:4000/api/deploy-steps/tick', method: 'POST', body: { id: 's1', done: true } })
    for (const [act, path] of [
      [keepStep, 'keep'],
      [dropStep, 'drop'],
      [undoDrop, 'undo'],
      [deleteStep, 'delete'],
      [restoreStep, 'restore']
    ] as const) {
      f = reply({ list })
      expect(await act(server, 's1')).toEqual({ list })
      expect(call(f)).toEqual({ url: `http://m1:4000/api/deploy-steps/${path}`, method: 'POST', body: { id: 's1' } })
    }
  })

  it('changes the words of a step, with the when only when chosen', async () => {
    let f = reply({ list })
    expect(await editStep(server, 's1', 'Run the backfill twice')).toEqual({ list })
    expect(call(f)).toEqual({ url: 'http://m1:4000/api/deploy-steps/edit', method: 'POST', body: { id: 's1', text: 'Run the backfill twice' } })
    f = reply({ list })
    await editStep(server, 's1', 'Add MAIL_API_KEY', 'after')
    expect(call(f).body).toEqual({ id: 's1', text: 'Add MAIL_API_KEY', when: 'after' })
    reply({ error: 'This deploy step was dropped. Bring it back before you change it.' }, 400)
    await expect(editStep(server, 's1', 'Run it')).rejects.toThrow('This deploy step was dropped. Bring it back before you change it.')
  })

  it('passes on why the server refused', async () => {
    reply({ error: 'Name the ticket, such as ABC-123' }, 400)
    await expect(addStep(server, { ticket: '' }, 'Run it')).rejects.toThrow('Name the ticket, such as ABC-123')
  })
})
