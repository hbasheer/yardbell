import { afterEach, describe, expect, it, vi } from 'vitest'
import { answerAsk, dismissAsk, listNow, sendBack, skipNext, startNext } from './api'

const server = { id: 's', address: 'http://hp:4000', token: 't', machine: 'hp', deviceId: '1' }
const m1 = { id: 'http://m1:4000', address: 'http://m1:4000', token: 'ybd_t', machine: 'm1', deviceId: '1' }
const answer = (status: number, body: string) => {
  const called = vi.fn(async (_url: string, _init: RequestInit) => new Response(body, { status }))
  return { called, fetched: called as unknown as typeof fetch }
}

afterEach(() => vi.unstubAllGlobals())

describe('the AI asks', () => {
  it('answers an ask with a choice', async () => {
    const { called, fetched } = answer(200, '{"ok":true}')
    await answerAsk(server, 'c1', 'a1', { key: 'yes' }, fetched)
    const [url, init] = called.mock.calls[0]
    expect(url).toBe('http://hp:4000/api/ai/asks/c1/a1')
    expect(init.method).toBe('POST')
    expect(JSON.parse(String(init.body))).toEqual({ key: 'yes' })
  })

  it('answers in words, with the names in the address encoded', async () => {
    const { called, fetched } = answer(200, '{"ok":true}')
    await answerAsk(server, 'c 1', 'a/1', { text: 'Use slot 2' }, fetched)
    const [url, init] = called.mock.calls[0]
    expect(url).toBe('http://hp:4000/api/ai/asks/c%201/a%2F1')
    expect(JSON.parse(String(init.body))).toEqual({ text: 'Use slot 2' })
  })

  it('keeps what the server says when it refuses the answer', async () => {
    await expect(answerAsk(server, 'c1', 'a1', { key: 'yes' }, answer(409, '{"error":"it was already answered"}').fetched)).rejects.toThrow('it was already answered')
  })

  it('stops the AI asking about a subject', async () => {
    const { called, fetched } = answer(200, '{"ok":true}')
    await dismissAsk(server, 'c1', 'k1', fetched)
    const [url, init] = called.mock.calls[0]
    expect(url).toBe('http://hp:4000/api/ai/asks/c1/k1/dismiss')
    expect(JSON.parse(String(init.body))).toEqual({})
  })
})

describe('the AI hands work back', () => {
  it('sends the work back with a line', async () => {
    const { called, fetched } = answer(200, '{"ok":true}')
    await sendBack(server, 'c1', 'Add a test', fetched)
    const [url, init] = called.mock.calls[0]
    expect(url).toBe('http://hp:4000/api/ai/work/c1/send-back')
    expect(init.method).toBe('POST')
    expect(JSON.parse(String(init.body))).toEqual({ line: 'Add a test' })
  })
})

describe('next for the AI', () => {
  it('gives the AI what you ticked', async () => {
    const { called, fetched } = answer(200, '{"started":["ticket:COM-1"]}')
    await startNext(server, ['ticket:COM-1'], fetched)
    const [url, init] = called.mock.calls[0]
    expect(url).toBe('http://hp:4000/api/ai/next/start')
    expect(init.method).toBe('POST')
    expect(JSON.parse(String(init.body))).toEqual({ keys: ['ticket:COM-1'] })
  })

  it('tells the AI not to take one', async () => {
    const { called, fetched } = answer(200, '{"ok":true}')
    await skipNext(server, 'ticket:todo:3', fetched)
    const [url, init] = called.mock.calls[0]
    expect(url).toBe('http://hp:4000/api/ai/next/skip')
    expect(JSON.parse(String(init.body))).toEqual({ key: 'ticket:todo:3' })
  })
})

describe('reading what waits', () => {
  it('says it knows deploy step cards and draws the AI asks', async () => {
    const fetchMock = vi.fn(async () => new Response(JSON.stringify({ cards: [], hidden: [], steps: {}, runs: {}, proposals: {}, followups: {} })))
    vi.stubGlobal('fetch', fetchMock)
    await listNow(m1)
    const [url] = fetchMock.mock.calls[0] as unknown as [string]
    expect(url).toBe('http://m1:4000/api/now?asks=true&knows=deploy')
  })
})
