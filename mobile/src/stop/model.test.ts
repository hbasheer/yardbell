import { describe, expect, it, vi } from 'vitest'
import { SignedOutError } from '../api/client'
import type { PairedServer } from '../servers/store'
import type { StateView } from '../state/types'
import { bannerOf, pressedNote, reachOf, resumeServer, stopBody, stopServer, stopTarget, stopTitle } from './model'

const server: PairedServer = { id: 'http://h:1', address: 'http://h:1', token: 'ybd_t', machine: 'hp', deviceId: '1' }
const machines = (...names: string[]) => ({ machines: names.map((name) => ({ name })), sessions: [] }) as unknown as StateView
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status })

function answering(...replies: (Response | Error)[]) {
  const calls: { method: string; path: string; init: RequestInit }[] = []
  const impl = vi.fn(async (url: string, init: RequestInit) => {
    calls.push({ method: init.method ?? 'GET', path: new URL(url).pathname, init })
    const reply = replies.shift()
    if (!reply || reply instanceof Error) throw reply ?? new Error('no reply left')
    return reply
  })
  return { calls, fetchImpl: impl as unknown as typeof fetch }
}

const lost = new TypeError('Network request failed')

describe('asking for the stop', () => {
  it('stops the server on the screen, and asks which one only when no screen says it', () => {
    const other = { ...server, id: 'http://m:1', machine: 'mac-mini' }
    expect(stopTarget([server, other], other)).toBe(other)
    expect(stopTarget([server])).toBe(server)
    expect(stopTarget([server, other])).toBeUndefined()
  })

  it('says which server stops, and every machine it reaches', () => {
    expect(stopTitle(server)).toBe('Stop everything on hp?')
    expect(stopBody(server, machines('hp', 'mac-mini', 'mac-pro'))).toBe(
      "Ends every agent working in a Yardbell session on hp, mac-mini and mac-pro, and pauses triggers, pipelines and Dispatch's actions until you resume. Agents in your own terminals keep running, and you can still start sessions yourself."
    )
    expect(stopBody(server, machines('hp'))).toContain('a Yardbell session on hp, and pauses')
  })

  it('tells two servers apart by the machines they reach', () => {
    expect(reachOf(server, machines('hp', 'mac-mini', 'mac-pro'))).toBe('hp, mac-mini and mac-pro')
    expect(reachOf(server, machines('hp'))).toBeUndefined()
    expect(reachOf(server, undefined)).toBeUndefined()
  })

  it('does not guess the machines of a server it has not heard from', () => {
    expect(stopBody(server, undefined)).toContain('a Yardbell session on every machine of hp, and pauses')
  })
})

describe('what the stop did', () => {
  const since = '2026-12-19T22:41:00+03:00'

  it('counts what it ended, as on the web', () => {
    const one = pressedNote({ since, agents: [{ machine: 'hp', name: 'a' }], failed: [], runs: 1, dispatch: 1 })
    expect(one).toEqual({ since, text: 'Ended 1 agent. Held 1 pipeline step. Stopped 1 Dispatch reply.', failed: [] })
    const none = pressedNote({ since, agents: [], failed: [], runs: 0, dispatch: 0 })
    expect(none.text).toBe('Ended 0 agents.')
  })

  it('names each machine that it could not reach, once, with its sessions', () => {
    const slow = 'mac-mini did not answer in time'
    const note = pressedNote({
      since,
      agents: [],
      failed: [
        { machine: 'mac-mini', name: 'feedgest-2', error: slow },
        { machine: 'mac-pro', name: 'docs-1', error: 'ssh failed' },
        { machine: 'mac-mini', name: 'eitjar-1', error: slow }
      ],
      runs: 0,
      dispatch: 0
    })
    expect(note.failed).toEqual([
      'Could not stop feedgest-2 and eitjar-1 on mac-mini: mac-mini did not answer in time.',
      'Could not stop docs-1 on mac-pro: ssh failed.'
    ])
  })

})

describe('the banner', () => {
  const at = new Date(2026, 11, 19, 22, 41)
  const stop = { since: at.toISOString() }
  const hour: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' }
  const paused = "Triggers, pipelines and Dispatch's actions are paused."
  const note = { since: stop.since, text: 'Ended 2 agents.', failed: ['Could not stop docs-1 on mac-pro: ssh failed.'] }

  it('is not there while nothing is stopped', () => {
    expect(bannerOf(server, {}, at)).toBeNull()
    expect(bannerOf(server, { stop: null, note }, at)).toBeNull()
  })

  it('says which server is stopped, since when, and what that means, with Resume', () => {
    const later = new Date(2026, 11, 19, 23, 5)
    expect(bannerOf(server, { stop }, later)).toEqual({
      title: `Emergency stop on hp since ${at.toLocaleTimeString([], hour)}.`,
      lines: [paused],
      failed: [],
      resume: true
    })
  })

  it('names the day when the stop is from an earlier one', () => {
    const next = new Date(2026, 11, 20, 8, 0)
    expect(bannerOf(server, { stop }, next)?.title).toBe(`Emergency stop on hp since ${at.toLocaleString([], { weekday: 'short', ...hour })}.`)
  })

  it('leaves out a time that nobody can read, and says why it is on', () => {
    const why = 'The stop file could not be read.'
    expect(bannerOf(server, { stop: { since: '', why } }, at)).toMatchObject({ title: 'Emergency stop on hp.', lines: [`${paused} ${why}`] })
  })

  it('adds what the stop ended and could not reach, but not to a later stop', () => {
    expect(bannerOf(server, { stop, note }, at)).toMatchObject({ lines: [paused, 'Ended 2 agents.'], failed: note.failed })
    expect(bannerOf(server, { stop: { since: '2026-12-20T08:00:00+03:00' }, note }, at)).toMatchObject({ lines: [paused], failed: [] })
  })

  it('says that it is stopping until the reply is there, and has no Resume yet', () => {
    expect(bannerOf(server, { doing: 'stopping' }, at)).toEqual({ title: 'Stopping everything on hp…', lines: [], failed: [], resume: false })
    expect(bannerOf(server, { stop, note, doing: 'stopping' }, at)).toMatchObject({ lines: [paused, 'Ending its agents…'], failed: [], resume: false })
    expect(bannerOf(server, { stop, doing: 'resuming' }, at)?.resume).toBe(true)
  })
})

describe('the calls', () => {
  const since = '2026-12-19T22:41:00+03:00'

  it('presses the stop of that server, as this phone', async () => {
    const { calls, fetchImpl } = answering(json({ since, agents: [{ machine: 'hp', name: 'a' }], failed: [], runs: 0, dispatch: 0 }))
    expect(await stopServer(server, fetchImpl)).toEqual({ since, text: 'Ended 1 agent.', failed: [] })
    expect(calls.map((c) => `${c.method} ${c.path}`)).toEqual(['POST /api/stop'])
    expect((calls[0].init.headers as Record<string, string>).Authorization).toBe('Bearer ybd_t')
  })

  it('asks again when the reply is lost, and says that the stop is on', async () => {
    const { calls, fetchImpl } = answering(lost, json({ ...machines('hp'), stop: { since } }))
    const note = await stopServer(server, fetchImpl)
    expect(calls.map((c) => `${c.method} ${c.path}`)).toEqual(['POST /api/stop', 'GET /state'])
    expect(note).toEqual({ since, text: '', failed: ['The stop is on, but the reply was lost. Check which agents still work.'] })
  })

  it('never says that all is well when the stop may not be on', async () => {
    const unsure = 'No reply from hp, so the stop may not be on. Check the connection and press it again. Pressing it twice does no harm.'
    const off = answering(lost, json({ ...machines('hp'), stop: null }))
    await expect(stopServer(server, off.fetchImpl)).rejects.toThrow(unsure)
    const dead = answering(lost, lost)
    await expect(stopServer(server, dead.fetchImpl)).rejects.toThrow(unsure)
  })

  it('says what to do when the server is too old to stop', async () => {
    const { fetchImpl } = answering(new Response('', { status: 404 }))
    await expect(stopServer(server, fetchImpl)).rejects.toThrow(
      'Yardbell on hp has no emergency stop yet. Update it there, and until then stop its sessions one by one.'
    )
  })

  it('passes on what the server says, and that the phone was signed out', async () => {
    const broken = answering(json({ error: 'cannot save the emergency stop: disk full' }, 500))
    await expect(stopServer(server, broken.fetchImpl)).rejects.toThrow('cannot save the emergency stop: disk full')
    const out = answering(json({ error: 'sign in again' }, 401))
    await expect(stopServer(server, out.fetchImpl)).rejects.toBeInstanceOf(SignedOutError)
  })

  it('resumes that server', async () => {
    const { calls, fetchImpl } = answering(json({ ok: true }))
    await resumeServer(server, fetchImpl)
    expect(calls.map((c) => `${c.method} ${c.path}`)).toEqual(['DELETE /api/stop'])
  })
})
