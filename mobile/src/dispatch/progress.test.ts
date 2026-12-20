import { describe, expect, it } from 'vitest'
import { apart, asksNow, earlierLine, keptProgress, lastSaid, lineKey, lineLabel, lineWhere, overTheBox, sessionLine, stageLabel, startedBy, strip } from './progress'
import type { ActionEvent, DispatchEvent, Progress, SessionEvent } from './types'

const line = (name: string, fields: Partial<Progress> = {}): Progress => ({
  kind: 'session',
  machine: 'hp',
  name,
  title: `Task of ${name}`,
  state: 'working',
  now: 'Working',
  stages: [
    { name: 'Started', state: 'done' },
    { name: 'Working', state: 'now' },
    { name: 'CI', state: 'next' }
  ],
  open: true,
  since: '2026-12-19T10:00:00Z',
  ...fields
})
const run = line('Implement my tickets', { kind: 'run', machine: '', run: 'run-a', pipeline: 'implement' })
const update = (name: string, fields: Partial<SessionEvent> = {}): SessionEvent => ({ role: 'session', machine: 'hp', name, state: 'idle', ...fields })
const step = (tool: string, result: ActionEvent['result']): ActionEvent => ({ role: 'action', id: 's1', tool, input: {}, status: 'approved', result })

describe('the lines over the message box', () => {
  const lines = ['a', 'b', 'c', 'd', 'e'].map((name) => line(name))

  it('shows three and says how many more there are', () => {
    const closed = strip(lines, false)
    expect(closed.lines.map((l) => l.name)).toEqual(['a', 'b', 'c'])
    expect(closed.toggle).toBe('and 2 more')
    const all = strip(lines, true)
    expect(all.lines).toHaveLength(5)
    expect(all.toggle).toBe('Show fewer')
    expect(strip(lines.slice(0, 3), false).toggle).toBeNull()
  })

  it('leaves out what is over', () => {
    expect(overTheBox([line('a'), line('b', { state: 'done', open: false })], { waiting: false, typing: false }).map((l) => l.name)).toEqual(['a'])
  })

  it('makes room for a step that waits for approval, and for typing', () => {
    expect(overTheBox(lines, { waiting: true, typing: false })).toEqual([])
    expect(overTheBox(lines, { waiting: false, typing: true })).toEqual([])
  })

  it('keeps two sessions of one name on two machines apart', () => {
    expect(lineKey(line('a'))).not.toBe(lineKey(line('a', { machine: 'mini' })))
    expect(lineKey(run)).toBe('run:run-a')
  })
})

describe('what a line says', () => {
  it('names the session under its title, and only where it has none', () => {
    expect(lineWhere(line('a'))).toBe('a on hp')
    expect(lineWhere(line('a', { title: '' }))).toBe('on hp')
    expect(lineWhere(run)).toBe('Implement my tickets')
  })

  it('says what tells two lines with one title apart, and nothing for the others', () => {
    const specs = { title: 'Run the specs' }
    const lines = [line('a', specs), line('a', { ...specs, machine: 'mini' }), line('c', specs), line('b')]
    expect(lines.map((l) => apart(lines, l))).toEqual(['on hp', 'on mini', 'c', ''])
  })

  it('reads out each stage with its state', () => {
    expect(stageLabel({ name: 'CI', state: 'failed' })).toBe('CI: failed')
    expect(lineLabel(line('a', { state: 'failed', now: 'CI failed: lint' }))).toBe('Task of a, a on hp, CI failed: lint. Started: done, Working: now, CI: next')
    expect(lineLabel(line('a', { title: '' }))).toBe('a, on hp, Working. Started: done, Working: now, CI: next')
  })
})

describe('a session card', () => {
  it('finds the line of its own session, never of one with its name elsewhere', () => {
    const lines = [line('a', { machine: 'mini' }), run, line('a')]
    expect(sessionLine(lines, update('a'))).toBe(lines[2])
    expect(sessionLine(lines, update('b'))).toBeUndefined()
    expect(sessionLine([], update('a'))).toBeUndefined()
  })

  it('asks until the question is answered, here or in the terminal', () => {
    const blocked = update('a', { state: 'blocked' })
    expect(asksNow(blocked, undefined)).toBe(true)
    expect(asksNow(blocked, line('a', { state: 'blocked' }))).toBe(true)
    expect(asksNow(blocked, line('a', { state: 'offline' }))).toBe(true)
    expect(asksNow(blocked, line('a', { state: 'working' }))).toBe(false)
    expect(asksNow({ ...blocked, answer: { key: '1', label: 'Yes' } }, line('a', { state: 'blocked' }))).toBe(false)
    expect(asksNow(update('a'), line('a', { state: 'blocked' }))).toBe(false)
  })

  it('shows the last words the agent said, also when its newest update has none', () => {
    const earlier = [update('a', { said: 'First.' }), update('a', { said: 'Second.' })]
    expect(lastSaid(update('a', { said: 'Third.' }), earlier)).toBe('Third.')
    expect(lastSaid(update('a', { state: 'ended' }), earlier)).toBe('Second.')
    expect(lastSaid(update('a'), [])).toBe('')
  })

  it('puts an earlier update in one line, also one saved without words or a time', () => {
    const now = Date.parse('2026-12-19T10:30:00Z')
    expect(earlierLine(update('a', { said: 'The fix is in.', at: '2026-12-19T10:10:00Z' }), now)).toEqual({ when: 'Stopped · 20 min ago', text: 'The fix is in.' })
    expect(earlierLine(update('a', { state: 'blocked', screen: 'Delete it?\n 1. Yes' }), now)).toEqual({ when: 'Asked you something', text: '1. Yes' })
    expect(earlierLine(update('a', { state: 'blocked', answer: { key: '1', label: 'Yes' } }), now).text).toBe('You answered Yes')
    expect(earlierLine(update('a', { state: 'ended' }), now)).toEqual({ when: 'Closed', text: '' })
  })
})

describe('what a step started', () => {
  const over = line('a', { state: 'done', open: false })

  it('has the run it names, whatever its state', () => {
    const lines = [run, line('x', { run: 'run-b' }), over]
    expect(startedBy(step('run_pipeline', { ok: true, text: '{"runs":[{"id":"run-a"}]}' }), lines, [])).toEqual([run])
    expect(startedBy(step('run_pipeline', { ok: false, text: '"run-a"' }), lines, [])).toEqual([])
  })

  it('has a session once it is over, unless that session has a card', () => {
    const started = step('start_session', { ok: true, text: '', session: { machine: 'hp', name: 'a' } })
    expect(startedBy(started, [over], [started])).toEqual([over])
    expect(startedBy(started, [line('a')], [started])).toEqual([])
    expect(startedBy(started, [over], [started, update('a')] as DispatchEvent[])).toEqual([])
    expect(startedBy(started, [{ ...over, machine: 'mini' }], [started])).toEqual([])
  })
})

describe('keptProgress', () => {
  it('keeps the list that is shown when the same lines come again, and takes new ones', () => {
    const shown = [line('a')]
    const moved = [line('a', { now: 'CI running' })]
    expect(keptProgress(shown, [line('a')])).toBe(shown)
    expect(keptProgress(shown, moved)).toBe(moved)
  })

  it('has no lines from a server that sends none', () => {
    expect(keptProgress([line('a')], undefined)).toEqual([])
  })
})
