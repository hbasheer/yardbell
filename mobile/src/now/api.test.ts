import { describe, expect, it, vi } from 'vitest'
import { answerAsk } from './api'

const server = { id: 's', address: 'http://hp:4000', token: 't', machine: 'hp', deviceId: '1' }
const answer = (status: number, body: string) => {
  const called = vi.fn(async (_url: string, _init: RequestInit) => new Response(body, { status }))
  return { called, fetched: called as unknown as typeof fetch }
}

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
})
