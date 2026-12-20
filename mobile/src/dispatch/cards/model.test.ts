import { describe, expect, it } from 'vitest'
import type { ActionEvent, GroupEvent, Progress, PullEvent, ResultsEvent, ReviewEvent, SessionEvent } from '../types'
import {
  changeRows,
  childNote,
  childState,
  decidedWords,
  defaultPicked,
  findingGroups,
  firstError,
  groupBadge,
  groupBar,
  groupGather,
  isLate,
  lastWords,
  mergedLine,
  optionLabel,
  pendingSteps,
  pickedOf,
  pullKind,
  pullTitle,
  readable,
  repairNote,
  resultBadge,
  resultsHead,
  resultWhere,
  reviewHead,
  screenView,
  sendable,
  sentNote,
  serverTime,
  sessionBadge,
  settleAction,
  stuckLine,
  toolTarget,
  triggerLine,
  triggerStanding,
  verdictBox
} from './model'

const step = (fields: Partial<ActionEvent> = {}): ActionEvent => ({ role: 'action', id: 's1', tool: 'start_session', input: {}, status: 'pending', ...fields })
const pull = (fields: Partial<PullEvent> = {}): PullEvent => ({ role: 'pull', kind: 'ci', machine: 'hp', name: 'a', ...fields })

describe('session text', () => {
  it('cuts an option label at the preview box', () => {
    expect(optionLabel('1. Yes   ┌──────┐ preview')).toBe('1. Yes')
    expect(optionLabel('Plain label')).toBe('Plain label')
  })

  it('drops rules and the common left margin', () => {
    const screen = '────────\n   │ Do you want to proceed? │\n   │   1. Yes │\n────────'
    expect(readable(screen)).toBe('│ Do you want to proceed?\n│   1. Yes')
  })

  it('shows the last four lines until opened', () => {
    const screen = ['a', 'b', 'c', 'd', 'e', 'f'].join('\n')
    expect(screenView(screen, false)).toEqual({ text: 'c\nd\ne\nf', total: 6, long: true })
    expect(screenView(screen, true).text).toBe('a\nb\nc\nd\ne\nf')
    expect(screenView('a\nb', false).long).toBe(false)
  })

  it('never cuts a question that waits', () => {
    const question = ['Delete the old builds?', 'build', 'dist', 'tmp', '1. Yes', '2. No'].join('\n')
    expect(screenView(question, false, true)).toEqual({ text: question, total: 6, long: false })
  })

  it('badges a blocked, answered and ended session', () => {
    const base: SessionEvent = { role: 'session', machine: 'hp', name: 'a', state: 'blocked' }
    expect(sessionBadge(base).label).toBe('Waiting for you')
    expect(sessionBadge({ ...base, answer: { key: '1', label: 'Yes' } }).label).toBe('Answered')
    expect(sessionBadge({ ...base, state: 'ended' }).label).toBe('Ended')
  })

  it('badges a session by how it goes now, when the server says so', () => {
    const base: SessionEvent = { role: 'session', machine: 'hp', name: 'a', state: 'idle' }
    const line = (state: Progress['state'], now: string, open = true) => ({ kind: 'session', machine: 'hp', name: 'a', title: '', state, now, stages: [], open, since: '' }) as Progress
    expect(sessionBadge(base, line('waiting', 'CI running'))).toEqual({ label: 'CI running', tone: 'muted' })
    expect(sessionBadge(base, line('failed', 'CI failed: lint'))).toEqual({ label: 'CI failed: lint', tone: 'error' })
    expect(sessionBadge(base, line('done', 'Merged', false))).toEqual({ label: 'Finished', tone: 'ok' })
    const blocked = line('blocked', 'It asks you something')
    expect(sessionBadge({ ...base, state: 'blocked' }, blocked)).toEqual({ label: 'Waiting for you', tone: 'warn' })
    expect(sessionBadge({ ...base, state: 'blocked', answer: { key: '1', label: 'Yes' } }, blocked).label).toBe('Answered')
  })
})

describe('pull cards', () => {
  it('names each kind', () => {
    expect(pullKind(pull()).label).toBe('CI failed')
    expect(pullKind(pull({ kind: 'conflict' })).label).toBe('Merge conflicts')
    expect(pullKind(pull({ kind: 'limit' })).label).toBe('Limit reset')
    expect(pullKind(pull({ kind: 'merged', merged: true }))).toEqual({ label: 'Merged by itself', tone: 'ok' })
    expect(pullKind(pull({ kind: 'merged', merged: false }))).toEqual({ label: 'Not merged', tone: 'error' })
    expect(pullKind(pull({ kind: 'comments', notes: [{ kind: 'changes_requested' }] })).label).toBe('Changes requested')
    expect(pullKind(pull({ kind: 'comments', notes: [{ kind: 'inline' }] })).label).toBe('New comments')
  })

  it('says why a pull request merged by itself, or why it did not', () => {
    const card = pull({ kind: 'merged', merged: true, pull: { number: 7, base: 'main' } })
    expect(mergedLine(card)).toBe("It merged into main without asking, as Settings allows: it is low risk, CI passed and Yardbell's review of that commit found nothing.")
    expect(mergedLine({ ...card, merged: false, error: 'gh could not merge it: not allowed' })).toBe('It was ready to merge by itself, but did not merge: gh could not merge it: not allowed')
  })

  it('offers nothing to send for one that merged by itself', () => {
    expect(sendable(pull(), null)).toBe(true)
    expect(sendable(pull({ kind: 'merged', merged: false }), null)).toBe(false)
    expect(sendable(pull(), { text: 'Sent.', again: false, tone: 'ok' })).toBe(false)
    expect(sendable(pull(), { text: '', again: true, tone: 'muted' })).toBe(true)
  })

  it('names a session that stopped moving and what was tried', () => {
    const stuck = { role: 'pull' as const, kind: 'stuck' as const, machine: 'hp', name: 'app-fix', folder: 'app', minutes: 20, nudged: true }
    expect(pullKind(stuck)).toEqual({ label: 'Stuck', tone: 'error' })
    expect(pullTitle(stuck)).toEqual({ ref: '', text: 'app' })
    expect(stuckLine(stuck)).toBe('Nothing has moved on its screen for 20 minutes, also after Yardbell asked it to go on.')
    expect(stuckLine({ ...stuck, nudged: false, why: null })).toBe('Nothing has moved on its screen for 20 minutes.')
    const kept = { ...stuck, nudged: false, minutes: 40, why: 'its input box holds text that was not sent' }
    expect(stuckLine(kept)).toBe('Nothing has moved on its screen for 40 minutes. Yardbell did not ask it to go on, because its input box holds text that was not sent.')
    expect(sendable(stuck, null)).toBe(true)
    expect(sendable({ ...stuck, repair: { state: 'over', text: 'It moves again' } }, null)).toBe(false)
  })

  it('says what Yardbell did by itself, and offers the button again once that was in vain', () => {
    const card = (state: string, fields: Partial<PullEvent> = {}) => pull({ repair: { state, text: 'Two repairs did not fix it. It needs you' }, ...fields })
    expect(repairNote(pull())).toBeNull()
    expect(repairNote(card('sent'))).toEqual({ text: 'Two repairs did not fix it. It needs you.', tone: 'muted' })
    expect(repairNote(card('needs_you'))?.tone).toBe('warn')
    expect(repairNote(card('failed'))?.tone).toBe('warn')

    const went = step({ status: 'auto', result: { ok: true, text: 'Sent' } })
    const sent = (state: string) => {
      const event = card(state, { sent: { step: 's1' } })
      return sendable(event, sentNote(event, went, false))
    }
    expect(sent('sent')).toBe(false)
    expect(sent('needs_you')).toBe(true)
    expect(sendable(card('held'), null)).toBe(true)
    expect(sendable(card('over'), null)).toBe(false)
  })

  it('finds the line of a log that says what broke', () => {
    expect(firstError('compiling\nerror[E0425]: cannot find value\nmore')).toBe('error[E0425]: cannot find value')
    expect(firstError('one\ntwo')).toBe('one')
  })

  it('tracks what happened to the step that was sent', () => {
    const card = pull({ sent: { step: 's1' } })
    expect(sentNote(card, null, true)?.text).toBe('Sending…')
    expect(sentNote(pull(), null, false)).toBeNull()
    expect(sentNote(card, undefined, false)?.text).toBe('Sent to the session.')
    expect(sentNote(card, step(), false)?.text).toBe('Waiting for your approval below.')
    expect(sentNote(card, step({ status: 'rejected' }), false)).toMatchObject({ text: '', again: true })
    expect(sentNote(card, step({ status: 'withdrawn' }), false)?.again).toBe(true)
    expect(sentNote(card, step({ status: 'approved', result: { ok: false, text: 'hp is down' } }), false)).toMatchObject({ text: 'Not sent: hp is down', tone: 'error' })
    expect(sentNote(card, step({ status: 'approved', result: { ok: true, text: 'Sent' } }), false)?.text).toBe('Sent.')
  })
})

describe('group cards', () => {
  const group: GroupEvent = { role: 'group', id: 'g', title: 'T', status: 'running', children: [{ label: 'a', step: 's1' }, { label: 'b', step: 's2' }] }
  const live = (activity: 'active' | 'blocked' | 'idle' | null) => () => activity

  it('classifies a child by its step', () => {
    expect(childState({ label: 'x', refused: 'no rule' }, undefined, false).key).toBe('refused')
    expect(childState({ label: 'x' }, undefined, false).key).toBe('lost')
    expect(childState({ label: 'x', step: 's' }, step(), false).key).toBe('pending')
    expect(childState({ label: 'x', step: 's' }, step(), true).key).toBe('starting')
    expect(childState({ label: 'x', step: 's' }, step({ status: 'approved' }), false).key).toBe('starting')
    expect(childState({ label: 'x', step: 's' }, step({ status: 'rejected' }), false).key).toBe('rejected')
    expect(childState({ label: 'x', step: 's' }, step({ status: 'withdrawn' }), false).key).toBe('withdrawn')
    expect(childState({ label: 'x', step: 's' }, step({ status: 'approved', result: { ok: false, text: 'boom' } }), false).key).toBe('failed')
  })

  it('reads a started child from the live session, then from what the server last saw', () => {
    const started = step({ status: 'approved', result: { ok: true, text: 'ok', session: { machine: 'hp', name: 'a-1' } } })
    expect(childState({ label: 'x' }, started, false, live('active')).badge.label).toBe('Working')
    expect(childState({ label: 'x' }, started, false, live('blocked')).badge.label).toBe('Needs you')
    expect(childState({ label: 'x', worked: true }, started, false, live('idle')).badge.label).toBe('Done')
    expect(childState({ label: 'x' }, started, false, live('idle')).badge.label).toBe('Idle')
    expect(childState({ label: 'x', state: 'ended' }, started, false, live(null)).key).toBe('ended')
    expect(childState({ label: 'x' }, started, false).badge.label).toBe('Started')
  })

  it('counts a child that waits for its own command as working', () => {
    const started = step({ status: 'approved', result: { ok: true, text: 'ok', session: { machine: 'hp', name: 'a-1' } } })
    const child = { label: 'x', worked: true, waits: ['cargo test', 'npm test'] }
    const waiting = childState(child, started, false, live('idle'))
    expect(waiting.badge.label).toBe('Working')
    expect(childNote(child, waiting)?.text).toBe('Running as a-1 on hp, waiting for cargo test and npm test')
    expect(groupBadge({ ...group, children: [child] }, [waiting]).label).toBe('0 of 1 done')
    expect(childNote(child, childState(child, started, false, live('active')))?.text).toBe('Running as a-1 on hp')
  })

  it('says how a child that gave its result did, once it stopped', () => {
    const started = step({ status: 'approved', result: { ok: true, text: 'ok', session: { machine: 'hp', name: 'a-1' } } })
    const child = (status: 'done' | 'partial' | 'failed', fields = {}) => ({ label: 'x', worked: true, state: 'idle', result: { status, summary: 'So far.' }, ...fields })
    const word = (of: GroupEvent['children'][number], activity: 'active' | 'idle' | null = null) => childState(of, started, false, live(activity)).badge.label
    expect(word(child('done'))).toBe('Done')
    expect(word(child('partial'))).toBe('Partly done')
    expect(word(child('failed', { state: 'ended' }))).toBe('Failed')
    expect(word(child('partial'), 'active')).toBe('Working')
    expect(word(child('partial', { waits: ['cargo test'] }), 'idle')).toBe('Working')
    const states = [child('partial'), child('failed', { state: 'ended' }), { label: 'x', worked: true, state: 'working' }].map((c) => childState(c, started, false))
    expect(groupBadge(group, states).label).toBe('2 of 3 done')
  })

  it('gives the bar one part for each child, in the words of its row', () => {
    const at = (label: string, fields = {}) => ({ label, step: label, worked: true, ...fields })
    const children = [
      at('Guard', { state: 'working' }),
      at('Router', { state: 'blocked' }),
      at('Cookie', { state: 'idle', waits: ['cargo test'] }),
      at('Cache', { state: 'idle', result: { status: 'partial' } }),
      at('Proxy', { state: 'ended', result: { status: 'failed' } }),
      at('Docs', { state: 'ended' }),
      at('Old'),
      { label: 'Pro', refused: 'no rule' },
      { label: 'Lost', step: 'gone' }
    ]
    const started = step({ status: 'approved', result: { ok: true, text: 'ok', session: { machine: 'hp', name: 'a-1' } } })
    const states = children.map((c) => childState(c, c.label === 'Lost' ? undefined : c.label === 'Old' ? step({ status: 'rejected' }) : started, false))
    expect(groupBar(children, states)).toEqual([
      { text: 'Guard: Working', tone: 'muted' },
      { text: 'Router: Needs you', tone: 'warn' },
      { text: 'Cookie: Working', tone: 'muted' },
      { text: 'Cache: Partly done', tone: 'warn' },
      { text: 'Proxy: Failed', tone: 'error' },
      { text: 'Docs: Ended', tone: 'ok' },
      { text: 'Pro: Refused', tone: 'error' }
    ])
  })

  it('has no bar before the first child starts', () => {
    const children = [...group.children, { label: 'Pro', refused: 'no rule' }]
    const waiting = children.map((c) => childState(c, step(), false))
    expect(groupBar(children, waiting)).toEqual([])
    expect(groupBar(children, [childState({ label: 'a' }, step(), true), ...waiting.slice(1)]).map((part) => part.text)).toEqual(['a: Starting', 'b: Waiting for you', 'Pro: Refused'])
  })

  it('explains a refused or failed child', () => {
    const refused = { label: 'x', refused: 'your rule refuses it' }
    expect(childNote(refused, childState(refused, undefined, false))?.text).toBe('Not started: your rule refuses it.')
    const failed = step({ status: 'approved', result: { ok: false, text: 'no room' } })
    expect(childNote({ label: 'x' }, childState({ label: 'x' }, failed, false))).toEqual({ text: 'no room', tone: 'error' })
  })

  it('summarises the group', () => {
    const waiting = group.children.map(() => childState({ label: 'x' }, step(), false))
    expect(groupBadge(group, waiting).label).toBe('Waiting for you')
    expect(groupBadge(group, [waiting[0], childState({ label: 'x' }, undefined, false)]).label).toBe('1 wait for you')
    expect(groupBadge({ ...group, status: 'gathering' }, []).label).toBe('Running')
    expect(groupBadge({ ...group, status: 'gathered' }, []).label).toBe('Results below')
    expect(groupBadge({ ...group, status: 'dropped' }, []).label).toBe('Nothing started')
    expect(groupBadge(group, []).label).toBe('Starting')
    expect(pendingSteps(waiting)).toHaveLength(2)
  })

  it('says when Dispatch hears the results', () => {
    expect(groupGather(group)).toBe('Dispatch hears the results with your next message.')
    expect(groupGather({ ...group, gather: 'merge them' })).toBe('Dispatch hears the results with your next message, then: merge them.')
    expect(groupGather({ ...group, gather: 'merge them', follow: true })).toBe('Then Dispatch acts on the results: merge them.')
  })
})

describe('results cards', () => {
  it('badges each child', () => {
    expect(resultBadge({ label: 'x' }).label).toBe('Did not start')
    expect(resultBadge({ label: 'x', started: true, result: { status: 'done' } }).label).toBe('Done')
    expect(resultBadge({ label: 'x', started: true, result: { status: 'partial' } }).label).toBe('Partly done')
    expect(resultBadge({ label: 'x', started: true, state: 'needs input' }).label).toBe('Needs you')
    expect(resultBadge({ label: 'x', started: true, state: 'still working' }).label).toBe('Still working')
    expect(resultBadge({ label: 'x', started: true }).label).toBe('No result')
  })

  it('shows the last words of a child without a result, or else its screen', () => {
    expect(lastWords({ label: 'x', said: 'Running the tests now.', screen: '$' })).toEqual({ summary: 'No result block. The last it said', text: 'Running the tests now.' })
    expect(lastWords({ label: 'x', screen: '$' })).toEqual({ summary: 'No result block. Where its screen ended', text: '$' })
    expect(lastWords({ label: 'x' })).toEqual({ summary: 'No result block, and no screen to show' })
    expect(lastWords({ label: 'x', state: 'needs input', said: 'Done.', screen: 'Go on? 1. Yes' }).text).toBe('Go on? 1. Yes')
  })

  it('says where a child ran and that its result was replaced', () => {
    const child = { label: 'x', started: true, name: 'a-1', machine: 'hp', branch: 'fix' }
    expect(resultWhere(child)).toBe('a-1 on hp · fix')
    expect(resultWhere({ ...child, updated: true })).toBe('a-1 on hp · fix · newer result')
    expect(resultWhere({ label: 'x', note: 'refused: no' })).toBe('Refused: no')
  })

  it('heads a finished and a timed out card', () => {
    const done: ResultsEvent = { role: 'results', group: 'g', title: 'Fix', children: [{ label: 'a', started: true }, { label: 'b', started: true }] }
    expect(resultsHead(done)).toMatchObject({ title: 'Results of Fix', summary: 'Both sessions are done', timedOut: false })
    const late: ResultsEvent = { ...done, why: 'timeout', minutes: 120, children: [{ label: 'a', started: true, result: { status: 'done' } }, { label: 'b', started: true }, { label: 'c' }] }
    expect(resultsHead(late).summary).toBe('Gathered after 2 hours, 1 of 2 sessions finished')
    expect(resultsHead(late).badge.label).toBe('Timed out')
  })
})

describe('review cards', () => {
  const findings = [
    { severity: 'low', text: 'nit' },
    { severity: 'high', text: 'leak' },
    { severity: 'medium', text: 'slow' },
    { severity: 'info', text: 'other' }
  ]
  const review: ReviewEvent = { role: 'review', machine: 'hp', name: 'rev-1', of: { name: 'work-1', branch: 'fix' }, verdict: 'changes', findings }

  it('groups findings worst first and keeps their stored positions', () => {
    const groups = findingGroups(findings)
    expect(groups.map((g) => g.label)).toEqual(['High', 'Medium', 'Low', 'Other'])
    expect(groups[0].items[0]).toMatchObject({ index: 1, finding: { text: 'leak' } })
  })

  it('starts with everything but the low findings ticked', () => {
    expect(defaultPicked(findings)).toEqual([1, 2, 3])
    expect(pickedOf(review, undefined)).toEqual([1, 2, 3])
    expect(pickedOf(review, [0])).toEqual([0])
    expect(pickedOf({ ...review, outcome: { decision: 'sent', findings: [2] } }, [0])).toEqual([2])
  })

  it('says what the findings come to', () => {
    const box = (verdict: string, ...severities: string[]) => verdictBox({ ...review, verdict, findings: severities.map((severity) => ({ severity, text: 'x' })) })
    expect(box('changes', 'low', 'high', 'medium', 'medium')).toEqual({ tone: 'error', head: '3 to fix: 1 high, 2 medium', notes: '1 small note' })
    expect(box('changes', 'medium')).toEqual({ tone: 'warn', head: '1 to fix: 1 medium', notes: '' })
    expect(box('ready', 'medium')).toMatchObject({ tone: 'warn', head: '1 to look at: 1 medium' })
    expect(box('ready', 'low', 'low')).toEqual({ tone: 'ok', head: 'Nothing to fix', notes: '2 small notes' })
    expect(box('ready')).toEqual({ tone: 'ok', head: 'No problems found', notes: '' })
    expect(box('changes')).toMatchObject({ tone: 'warn', head: 'The reviewer asks for changes' })
    expect(reviewHead({ ...review, findings: [{ severity: 'high', text: 'x' }] }).badge).toEqual({ label: 'Changes needed', tone: 'error' })
    expect(reviewHead({ ...review, findings: [{ severity: 'medium', text: 'x' }] }).badge).toEqual({ label: 'Changes needed', tone: 'warn' })
  })

  it('shows only the parts of the change that were told', () => {
    expect(changeRows({ problem: 'It broke.', how: 'A guard.' }).map((r) => r.word)).toEqual(['Problem', 'How'])
    expect(changeRows(undefined)).toEqual([])
  })

  it('sends a review to its own session and a scan to the picked session or a new one', () => {
    expect(settleAction(review, [2, 1], '')).toEqual({ label: 'Send 2 findings', body: { decision: 'send', findings: [1, 2] } })
    const scan: ReviewEvent = { ...review, of: { scan: 'dead_code', path: '/home/dev/app' } }
    expect(settleAction(scan, [1], 'work-1')).toEqual({ label: 'Send 1 finding', body: { decision: 'send', findings: [1], to: 'work-1' } })
    expect(settleAction(scan, [3, 1], '')).toEqual({ label: 'Fix 2 in a new session', body: { decision: 'start', findings: [1, 3] } })
  })

  it('words what was decided', () => {
    expect(decidedWords(review, { decision: 'sent', findings: [1], to: 'work-1' })).toMatch(/^Sent 1 finding to work-1/)
    expect(decidedWords(review, { decision: 'started', findings: [1, 2] })).toMatch(/^Asked for a new session to fix 2 findings/)
    expect(decidedWords(review, { decision: 'dismissed' })).toMatch(/^Dismissed/)
  })
})

describe('tool lines', () => {
  it('name the place a tool looked at', () => {
    expect(toolTarget({ machine: 'hp', folder: 'app', branch: 'fix' })).toBe('hp · app · fix')
    expect(toolTarget({ server: 'linear', tool: 'get_issue', arguments: { id: 'COM-1' } })).toBe('linear · get_issue')
    expect(toolTarget(null)).toBe('')
  })
})

describe('trigger header', () => {
  const trigger = { name: 'Morning', task: 'Standup', version: 2, what: 'Every weekday at 08:00', at: '2026-11-27T08:03:10+03:00', slot: '2026-11-27T08:00:00+03:00' }

  it('reads the stamp as written, without the time zone', () => {
        expect(serverTime('2026-11-27T08:03:10+03:00')).toContain('08:03')
    expect(serverTime(undefined)).toBe('')
  })

  it('is late from two minutes behind its slot', () => {
    expect(isLate(trigger)).toBe(true)
    expect(isLate({ ...trigger, at: '2026-11-27T08:01:59+03:00' })).toBe(false)
    expect(isLate({ name: 'x' })).toBe(false)
  })

  it('describes the run and the state of the trigger', () => {
    const line = triggerLine(trigger, { known: true, enabled: false })
    expect(line).toContain('Task Standup, version 2')
    expect(line).toContain('Every weekday at 08:00')
    expect(line).toContain('late for 08:00')
    expect(line).toContain('The trigger is off')
    expect(triggerLine(trigger, 'deleted')).toContain('The trigger was deleted')
    expect(triggerLine(trigger, { known: true, enabled: true })).not.toContain('is off')
  })

  it('finds the trigger in the list, or reports it deleted, or unknown before the list loads', () => {
    const list = { triggers: [{ trigger: { name: 'Morning', enabled: true } }] }
    expect(triggerStanding(list, 'Morning')).toEqual({ known: true, enabled: true })
    expect(triggerStanding(list, 'Gone')).toBe('deleted')
    expect(triggerStanding(null, 'Morning')).toBeNull()
  })
})
