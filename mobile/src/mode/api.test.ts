import { describe, expect, it, vi } from 'vitest'
import type { PairedServer } from '../servers/store'
import { aiConversationOf, handToAi, pauseAi, resumeAi, takeOver } from './api'

const server: PairedServer = { id: 'http://h:1', address: 'http://h:1', token: 'ybd_t', machine: 'hp', deviceId: '1' }
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status })

function answering(...replies: Response[]) {
  const calls: { method: string; path: string; body: unknown }[] = []
  const impl = vi.fn(async (url: string, init: RequestInit) => {
    calls.push({ method: init.method ?? 'GET', path: new URL(url).pathname, body: init.body ? JSON.parse(String(init.body)) : undefined })
    const reply = replies.shift()
    if (!reply) throw new Error('no reply left')
    return reply
  })
  return { calls, fetchImpl: impl as unknown as typeof fetch }
}

describe('the mode calls', () => {
  it('each_call_posts_to_its_route', async () => {
    const fake = answering(json({ driver: 'you' }), json({ driver: 'ai' }), json({ since: 'x' }), json({ resumed: true }))
    await takeOver(server, 'hp', 'hp app', fake.fetchImpl)
    await handToAi(server, 'hp', 'hp app', 'keep it green', fake.fetchImpl)
    await pauseAi(server, fake.fetchImpl)
    await resumeAi(server, fake.fetchImpl)
    expect(fake.calls).toEqual([
      { method: 'POST', path: '/sessions/hp/hp%20app/take-over', body: {} },
      { method: 'POST', path: '/sessions/hp/hp%20app/hand-to-ai', body: { line: 'keep it green' } },
      { method: 'POST', path: '/api/ai-pause', body: {} },
      { method: 'DELETE', path: '/api/ai-pause', body: undefined }
    ])
  })

  it('finds_the_ais_conversation_of_a_session', async () => {
    const fake = answering(json({ id: 'c1' }), json({ error: 'The AI has no conversation for this work yet.' }, 404))
    await expect(aiConversationOf(server, 'hp', 'hp app', fake.fetchImpl)).resolves.toBe('c1')
    await expect(aiConversationOf(server, 'hp', 'hp app', fake.fetchImpl)).rejects.toThrow('The AI has no conversation for this work yet.')
    expect(fake.calls.map((c) => [c.method, c.path])).toEqual([
      ['GET', '/api/ai/sessions/hp/hp%20app/conversation'],
      ['GET', '/api/ai/sessions/hp/hp%20app/conversation']
    ])
  })

  it('a_long_line_shows_the_servers_words', async () => {
    const fake = answering(json({ error: 'Keep the line under 500 characters.' }, 400))
    await expect(handToAi(server, 'hp', 'hp-app', 'x'.repeat(501), fake.fetchImpl)).rejects.toThrow('Keep the line under 500 characters.')
  })
})
