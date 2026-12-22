import { describe, expect, it } from 'vitest'
import type { DispatchEvent } from '../dispatch/types'
import { chosenOf, countItems, deletableOf, groupOnCard, keptOnly, offersTodo, originOf, outcomeOf, saidAfter, waits, type FollowUp, type FollowUpGroup } from './model'

const item = (id: string, over: Partial<FollowUp> = {}): FollowUp => ({ id, text: `Work ${id}`, urgent: false, choice: null, busy: false, ...over })

const session = (name: string, items: FollowUp[]): FollowUpGroup => ({
  from: { kind: 'session', conversation: 'c1', machine: 'hp', name, since: 's' },
  work: { label: 'COM-7' },
  now: true,
  there: true,
  items
})

const run = (over: Partial<FollowUpGroup> = {}): FollowUpGroup => ({
  from: { kind: 'run', run: 'r1', pipeline: 'p1', name: 'Ticket to pull request' },
  work: { label: 'COM-12 Fix the login', pull: 'https://github.com/o/r/pull/4' },
  now: true,
  there: true,
  items: [item('a')],
  ...over
})

describe('which follow-ups still wait', () => {
  it('lets one kept for later be decided in the list, not on its card', () => {
    expect(waits(item('a'), false)).toBe(true)
    expect(waits(item('a', { busy: true }), true)).toBe(false)
    expect(waits(item('a', { choice: 'later' }), false)).toBe(false)
    expect(waits(item('a', { choice: 'later' }), true)).toBe(true)
    expect(waits(item('a', { choice: 'drop' }), true)).toBe(false)
  })

  it('chooses the only one from the start, and of several none', () => {
    const several = session('fix', [item('a'), item('b'), item('c', { choice: 'drop' })])
    expect(chosenOf(session('fix', [item('a'), item('c', { choice: 'drop' })]), [], false)).toEqual(['a'])
    expect(chosenOf(several, [], false)).toEqual([])
    expect(chosenOf(several, ['b', 'c', 'gone'], false)).toEqual(['b'])
  })

  it('offers Add to To do in the list, for ones kept for later only', () => {
    const group = session('fix', [item('a', { choice: 'later' }), item('b'), item('c', { choice: 'todo' })])
    expect(offersTodo(group, true)).toBe(true)
    expect(offersTodo(group, false)).toBe(false)
    expect(offersTodo(session('fix', [item('b'), item('c', { choice: 'todo' })]), true)).toBe(false)
    expect(keptOnly(group, ['a'])).toBe(true)
    expect(keptOnly(group, ['a', 'b'])).toBe(false)
    expect(keptOnly(group, [])).toBe(false)
  })

  it('counts them in every group', () => {
    expect(countItems([session('fix', [item('a'), item('b')]), run()])).toBe(3)
    expect(countItems([])).toBe(0)
  })
})

describe('the card that shows them', () => {
  const events = [
    { role: 'session', machine: 'hp', name: 'fix', state: 'idle' },
    { role: 'user', text: 'go on' },
    { role: 'session', machine: 'hp', name: 'fix', state: 'idle' },
    { role: 'results', group: 'g', title: 'Both', children: [{ label: 'One', machine: 'hp', name: 'child' }] }
  ] as DispatchEvent[]
  const fix = session('fix', [item('a')])
  const child = session('child', [item('b')])

  it('is the newest one of that session', () => {
    expect(groupOnCard(events, [fix, child], 0, { machine: 'hp', name: 'fix' })).toBeUndefined()
    expect(groupOnCard(events, [fix, child], 2, { machine: 'hp', name: 'fix' })).toBe(fix)
    expect(groupOnCard(events, [fix, child], 3, { machine: 'hp', name: 'child' })).toBe(child)
    expect(groupOnCard(events, [fix, child], 3, { machine: 'mac', name: 'child' })).toBeUndefined()
  })
})

describe('the words', () => {
  it('say what was decided', () => {
    expect(outcomeOf(item('a', { busy: true, choice: 'ticket' }))).toBe('Making the ticket')
    expect(outcomeOf(item('a', { busy: true, choice: 'now' }))).toBe('Sending')
    expect(outcomeOf(item('a', { choice: 'now' }))).toBe('In this change')
    expect(outcomeOf(item('a', { choice: 'later' }))).toBe('Kept for later')
    expect(outcomeOf(item('a', { choice: 'drop' }))).toBe('Dropped')
    expect(outcomeOf(item('a', { choice: 'todo' }))).toBe('Moved to To do')
    expect(outcomeOf(item('a', { busy: true, choice: 'todo' }))).toBe('Adding to To do')
    expect(outcomeOf(item('a', { choice: 'ticket', made: { id: 'COM-41', url: 'https://linear.app/x' } }))).toBe('COM-41')
  })

  it('say what happens next', () => {
    expect(saidAfter(run(), 'now', [])).toBe('The run goes back to its agent. You approve the new result.')
    expect(saidAfter(session('fix', []), 'now', [])).toBe('Sent to fix.')
    expect(saidAfter(run(), 'ticket', [{ id: 'COM-41', url: '' }, { id: 'COM-42', url: '' }])).toBe('Made COM-41, COM-42.')
    expect(saidAfter(run(), 'drop', [])).toBe('')
    expect(saidAfter(run(), 'todo', [], ['TODO-14', 'TODO-15'])).toBe('Added TODO-14, TODO-15 to To do.')
  })

  it('say where a group comes from, and open it only while it is there', () => {
    expect(originOf(run(), 'http://hp:4210')).toEqual({
      title: 'COM-12 Fix the login',
      where: 'Run of Ticket to pull request',
      href: '/pipelines/http%3A%2F%2Fhp%3A4210/run/r1?p=p1'
    })
    expect(originOf(session('fix', []), 's')).toEqual({ title: 'fix', where: 'Session on hp, COM-7', href: '/dispatch/s/c1' })
    expect(originOf(run({ there: false, work: {} }), 's')).toEqual({ title: 'Ticket to pull request', where: 'Run of Ticket to pull request', href: null })
  })
})

describe('which follow-ups a Delete takes', () => {
  it('takes the ticked ones, or every one on the card when none is ticked, never one on its way', () => {
    const card = session('fix', [item('a', { busy: true, choice: 'ticket' }), item('b'), item('c', { choice: 'drop' })])
    expect(deletableOf(card, [])).toEqual(['b', 'c'])
    expect(deletableOf(card, ['c'])).toEqual(['c'])
    expect(deletableOf(card, ['gone'])).toEqual(['b', 'c'])
    expect(deletableOf(session('fix', [item('a', { busy: true, choice: 'now' })]), [])).toEqual([])
  })
})
