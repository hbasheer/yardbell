import { describe, expect, it } from 'vitest'
import type { InsightRequest, Insights } from '../types'
import {
  dayOf,
  duration,
  earlierLabel,
  factsOf,
  firstLine,
  fromLine,
  improveMark,
  leftOf,
  listed,
  parseSuggestion,
  pullWord,
  requestLine,
  seenElse,
  statusOf,
  suggestHref,
  suggestionOf,
  testRuns,
  times,
  toldOf,
  totalsLine,
  whereLine
} from './model'

const base = {
  machine: 'hp',
  name: 'yardbell-2',
  live: true,
  attachable: true,
  activity: 'idle',
  work: { title: 'Fix the webhook bug', screen: '', partial: false, shared: false },
  requests: [],
  older: 0,
  timeline: {
    machine: 'hp',
    name: 'yardbell-2',
    agent: 'claude',
    folder: 'yardbell',
    branch: 'fix',
    since: '2026-11-28T08:00:00Z',
    started: true,
    ended: null,
    periods: [
      { state: 'working', from: '2026-11-28T08:00:00Z', to: '2026-11-28T09:00:00Z', seconds: 3600 },
      { state: 'waiting', from: '2026-11-28T09:00:00Z', to: '2026-11-28T09:10:00Z', seconds: 600 },
      { state: 'idle', from: '2026-11-28T09:10:00Z', to: null, seconds: 60 }
    ],
    totals: { working: 3600, waiting: 600, idle: 60 },
    runs: [
      { at: '2026-11-28T08:30:00Z', kind: 'tool', text: 'cargo test' },
      { at: '2026-11-28T08:40:00Z', kind: 'test', text: '3 passed', ok: true },
      { at: '2026-11-28T08:50:00Z', kind: 'test', text: '1 failed', ok: false }
    ],
    dropped: 0
  },
  earlier: [],
  scrollback_error: null,
  task: '',
  conversation: null,
  pull: null,
  suggest: 'Look at the session',
  from: { name: 'Fix a bug', version: 1, current: 2 }
} as unknown as Insights

const timeline = base.timeline!
const spent = (working: number, waiting: number, oks: boolean[] = []) => ({
  ...timeline,
  totals: { working, waiting, idle: 9000 },
  runs: [
    { at: timeline.since, kind: 'tool', text: 'Bash: ls' },
    { at: timeline.since, kind: 'test', text: 'Bash: cargo test', ok: null },
    ...oks.map((ok) => ({ at: timeline.since, kind: 'test', text: 'test result', ok }))
  ]
})
const request = (more: Partial<InsightRequest> = {}): InsightRequest => ({
  at: timeline.since,
  asked: ['Fix the login'],
  answer: '',
  question: '',
  summary: '',
  did: [],
  more: 0,
  files: [],
  seconds: 0,
  news: [],
  open: false,
  ...more
})

describe('insights model', () => {
  it('words durations as the web does', () => {
    expect(duration(30)).toBe('under a minute')
    expect(duration(600)).toBe('10 min')
    expect(duration(3600)).toBe('1 h')
    expect(duration(5400)).toBe('1 h 30 min')
    expect(times(1, 'step')).toBe('1 step')
    expect(times(2, 'step')).toBe('2 steps')
  })

  it('reads the status', () => {
    expect(statusOf(base)).toBe('Running, idle now')
    expect(statusOf({ ...base, activity: 'blocked' })).toBe('Running, waiting for you now')
    expect(statusOf({ ...base, live: false })).toBe('No longer running')
    expect(statusOf({ ...base, timeline: { ...base.timeline!, ended: '2026-11-28T10:00:00Z' } })).toBe('Ended')
  })

  it('says in one line how long it worked and waited and how the tests went', () => {
    expect(totalsLine(spent(6000, 1200, [true, false]))).toBe('Worked 1 h 40 min, waited for you 20 min. 2 test runs, 1 failed.')
    expect(totalsLine(spent(6000, 30, [true]))).toBe('Worked 1 h 40 min. 1 test run passed.')
    expect(totalsLine(spent(40, 0, [false, false]))).toBe('Worked under a minute. 2 test runs failed.')
    expect(totalsLine(spent(0, 600))).toBe('Waited for you 10 min.')
    expect(totalsLine(spent(0, 0))).toBe('')
  })

  it('says how long a request took and what it needed', () => {
    expect(requestLine(request({ seconds: 750, summary: '6 commands, 2 files' }))).toBe('12 min, 6 commands, 2 files')
    expect(requestLine(request({ seconds: 20 }))).toBe('Under a minute')
    expect(requestLine(request({ summary: '1 command' }))).toBe('1 command')
    expect(requestLine(request())).toBe('')
  })

  it('reads the first line of an answer that says something', () => {
    expect(firstLine('## Done\n\nThe **login** keeps `error.text`, see [the docs](https://example.com/a).\nMore.')).toBe('The login keeps error.text, see the docs.')
    expect(firstLine('```\ncargo test\n```\n- **`src/auth.rs`** is fixed')).toBe('src/auth.rs is fixed')
    expect(firstLine('| a | b |\n|---|---|\n\n---\n2. Both work')).toBe('Both work')
    expect(firstLine('It edits `__init__.py` and 2 * 3 * 4 stays')).toBe('It edits __init__.py and 2 * 3 * 4 stays')
    expect(firstLine('# Only a title')).toBe('Only a title')
    expect(firstLine('\n \n')).toBe('')
  })

  it('says under a request how it ended or where it stands', () => {
    expect(toldOf(request({ answer: '# Done\nIt works.' }), 'idle')).toEqual({ text: 'It works.', tone: 'plain' })
    expect(toldOf(request(), 'idle')).toEqual({ text: 'No answer.', tone: 'muted' })
    expect(toldOf(request({ open: true, answer: 'I look at the tests now.' }), 'active')).toEqual({ text: 'Working now', tone: 'ok' })
    expect(toldOf(request({ open: true }), 'blocked')).toEqual({ text: 'Waiting for you', tone: 'warn' })
    const asks = { question: 'Which **database**?\nOne of two.' }
    expect(toldOf(request({ ...asks, open: true }), 'blocked')).toEqual({ text: 'Waiting for you: Which database?', tone: 'warn' })
    expect(toldOf(request({ ...asks, answer: 'One question.' }), 'idle')).toEqual({ text: 'It asked: Which database?', tone: 'plain' })
  })

  it('lists requests newest first, ten at a time, with a heading where the day changes', () => {
    const now = new Date(2026, 10, 28, 12)
    const at = (day: number, hour: number) => new Date(2026, 10, day, hour).toISOString()
    const some = [request({ at: at(26, 9) }), request({ at: at(27, 8) }), request({ at: at(27, 9) }), request({ at: at(28, 8) }), request({ at: at(28, 9) })]
    expect(listed(some, 10, now).map((row) => [new Date(row.request.at).getDate(), row.day])).toEqual([
      [28, ''],
      [28, ''],
      [27, 'Yesterday'],
      [27, ''],
      [26, dayOf(at(26, 9), now)]
    ])
    expect(listed(some, 2, now).map((row) => row.request.at)).toEqual([at(28, 9), at(28, 8)])
    expect(leftOf({ requests: some, older: 0 }, 2)).toBe(3)
    expect(leftOf({ requests: Array.from({ length: 10 }, () => request()), older: 4 }, 10)).toBe(4)
    expect(leftOf({ requests: null, older: 0 }, 10)).toBe(0)
    expect(earlierLabel(2)).toBe('Show 2 earlier')
    expect(earlierLabel(32)).toBe('Show 10 of 32 earlier')
  })

  it('puts where the session runs in one line and its facts under Details', () => {
    const now = new Date('2026-11-28T12:00:00Z')
    const start = factsOf(base, now).find((f) => f.name === 'Started')!.value
    expect(whereLine(base, now)).toBe(`hp · yardbell · fix · claude · started ${start}`)
    expect(whereLine({ ...base, timeline: { ...timeline, started: false, branch: '' } }, now)).toBe(`hp · yardbell · claude · watched since ${start}`)
    expect(whereLine({ ...base, timeline: null }, now)).toBe('hp')
    expect(factsOf(base, now).map((f) => f.name)).toEqual(['Title', 'Started', 'Machine', 'Folder', 'Branch', 'Agent'])
  })

  it('shows test runs with a result, and the rest of what it saw under Details', () => {
    const data = { ...base, earlier: [{ kind: 'tool', text: 'Bash: ls' }], timeline: { ...timeline, runs: [...timeline.runs, { at: '2026-11-28T08:55:00Z', kind: 'test', text: 'Bash: cargo test', ok: null }] } }
    expect(testRuns(data).map((r) => r.text)).toEqual(['1 failed', '3 passed'])
    expect(seenElse(data).map((r) => r.text)).toEqual(['Bash: cargo test', 'cargo test', 'Bash: ls'])
    expect(testRuns({ ...data, timeline: null })).toEqual([])
  })

  it('describes a pull request and the task it came from', () => {
    expect(pullWord({ state: 'open', draft: true } as never)).toBe('Draft')
    expect(pullWord({ state: 'merged', draft: false } as never)).toBe('Merged')
    expect(fromLine(base.from!)).toBe('From the task Fix a bug, version 1. It is at version 2 now.')
    expect(fromLine({ name: 'A', version: 2, current: 2 })).toBe('From the task A, version 2.')
  })

  it('builds the improve mark the way the web does', () => {
    expect(improveMark(base)).toEqual({ machine: 'hp', name: 'yardbell-2', task: { name: 'Fix a bug', version: 1 } })
    expect(improveMark({ ...base, from: undefined })).toEqual({ machine: 'hp', name: 'yardbell-2' })
  })

  it('round trips a suggestion through the route and rejects bad input', () => {
    const suggestion = suggestionOf(base)
    const href = suggestHref('srv 1', suggestion)
    expect(href.startsWith('/dispatch/srv%201/new?suggest=')).toBe(true)
    const value = decodeURIComponent(href.split('suggest=')[1])
    expect(parseSuggestion(value)).toEqual(suggestion)
    expect(parseSuggestion(undefined)).toBeNull()
    expect(parseSuggestion('nope')).toBeNull()
    expect(parseSuggestion(JSON.stringify({ text: ' ', improve: { machine: 'a', name: 'b' } }))).toBeNull()
    expect(parseSuggestion(JSON.stringify({ text: 'x', improve: { machine: 'a' } }))).toBeNull()
  })
})
