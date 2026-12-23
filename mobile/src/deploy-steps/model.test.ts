import { describe, expect, it } from 'vitest'
import type { DispatchEvent } from '../dispatch/types'
import { cut, failureText, fromWords, ordered, readFailureText, stepsLine, stepsOnCard, type SessionCounts, type Step } from './model'
import { ServerError, UnreachableError } from '../api/client'

const step = (id: string, over: Partial<Step> = {}): Step => ({
  id,
  text: `Step ${id}`,
  command: '',
  when: 'after',
  acts_on: '',
  from: { kind: 'you' },
  status: 'open',
  kept: false,
  unlisted: false,
  masked: false,
  head: '',
  added: '2026-12-20T10:00:00Z',
  changed: '2026-12-20T10:00:00Z',
  ticked: '',
  ...over
})

const counts = (over: Partial<SessionCounts> = {}): SessionCounts => ({ list: 'l1', open: 0, before: 0, suggested: 0, done: 0, machine: 'm1', name: 'acme-ENG-12', ...over })

describe('the line that says what waits', () => {
  it('counts what waits on the card line', () => {
    expect(stepsLine(counts({ open: 2, before: 1 }))).toBe('Deploy steps: 2 (1 before the deploy)')
    expect(stepsLine(counts({ open: 1, suggested: 2 }))).toBe('Deploy steps: 1, 2 suggested')
    expect(stepsLine(counts({ suggested: 3 }))).toBe('Deploy steps: 3 suggested')
    expect(stepsLine(counts({ done: 3 }))).toBeNull()
    expect(stepsLine(undefined)).toBeNull()
  })
})

describe('the steps in their order', () => {
  it('puts open before steps first, then open after, then suggestions, and the settled ones apart', () => {
    const steps = [
      step('a', { status: 'suggested', when: 'after' }),
      step('b', { status: 'done' }),
      step('c', { status: 'open', when: 'after' }),
      step('d', { status: 'suggested', when: 'before' }),
      step('e', { status: 'open', when: 'before' }),
      step('f', { status: 'dropped' })
    ]
    const { todo, done } = ordered(steps)
    expect(todo.map((s) => s.id)).toEqual(['e', 'c', 'd', 'a'])
    expect(done.map((s) => s.id)).toEqual(['b', 'f'])
  })

  it('never cuts a list without saying so', () => {
    const six = ['a', 'b', 'c', 'd', 'e', 'f'].map((id) => step(id))
    expect(cut(six, 5)).toEqual({ shown: six.slice(0, 5), more: 'and 1 more' })
    expect(cut(six.slice(0, 5), 5)).toEqual({ shown: six.slice(0, 5), more: null })
    expect(cut(six, undefined)).toEqual({ shown: six, more: null })
  })

  it('says where a step came from', () => {
    expect(fromWords({ kind: 'session', machine: 'm1', name: 'acme-ENG-12' })).toBe('from acme-ENG-12 on m1')
    expect(fromWords({ kind: 'run', id: 'r1', step: 'code' })).toBe('from a pipeline run')
    expect(fromWords({ kind: 'commit', sha: 'abc1234' })).toBe('from commit abc1234')
    expect(fromWords({ kind: 'change', file: 'db/migrate/1_x.rb', line: 4 })).toBe('from db/migrate/1_x.rb:4')
    expect(fromWords({ kind: 'dispatch' })).toBe('from Dispatch')
    expect(fromWords({ kind: 'you' })).toBe('added by you')
    expect(fromWords({ kind: 'client' })).toBe('from an outside tool')
  })
})

describe('the Dispatch card that shows a session list', () => {
  const events = [
    { role: 'session', machine: 'm1', name: 'acme-ENG-12', state: 'idle' },
    { role: 'user', text: 'go on' },
    { role: 'session', machine: 'm1', name: 'acme-ENG-12', state: 'idle' },
    { role: 'session', machine: 'm1', name: 'acme-ABC-9', state: 'idle' }
  ] as DispatchEvent[]
  const fix = counts({ open: 1 })
  const other = counts({ list: 'l2', name: 'acme-ABC-9', open: 2 })

  it('shows a session list on its newest card only', () => {
    expect(stepsOnCard(events, [fix, other], 0, { machine: 'm1', name: 'acme-ENG-12' })).toBeUndefined()
    expect(stepsOnCard(events, [fix, other], 2, { machine: 'm1', name: 'acme-ENG-12' })).toBe(fix)
    expect(stepsOnCard(events, [fix, other], 3, { machine: 'm1', name: 'acme-ABC-9' })).toBe(other)
    expect(stepsOnCard(events, [fix, other], 3, { machine: 'm2', name: 'acme-ABC-9' })).toBeUndefined()
    expect(stepsOnCard(events, [], 2, { machine: 'm1', name: 'acme-ENG-12' })).toBeUndefined()
  })
})

describe('a change that failed', () => {
  it('says why in the server words, and otherwise asks to try again', () => {
    expect(failureText(new ServerError('Name the ticket, such as ABC-123', 400))).toBe('Name the ticket, such as ABC-123')
    expect(failureText(new ServerError('The server refused the request (502)', 502, true))).toBe('That could not be saved. Try again.')
    expect(failureText(new UnreachableError('http://m1:4000'))).toBe('That could not be saved. Try again.')
  })
})

describe('a read that failed', () => {
  it('says why the list could not be read, never that a save failed', () => {
    expect(readFailureText(new UnreachableError('http://m1:4000'))).toBe("Can't reach http://m1:4000. Is Meshnet on?")
    expect(readFailureText(new ServerError('The server refused the request (500)', 500, true))).toBe('The server refused the request (500)')
    expect(readFailureText(new ServerError('The list could not be read', 500))).toBe('The list could not be read')
    expect(readFailureText('timeout')).toBe('The deploy steps could not be read. Try again.')
  })
})
