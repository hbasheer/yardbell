import { describe, expect, it } from 'vitest'
import {
  byDay,
  byRepo,
  dayName,
  details,
  logQuery,
  NO_FILTER,
  onDay,
  refreshed,
  shippedAgain,
  shippedText,
  targetOf,
  withOlder,
  type Entry,
  type LogPage,
  type Merged,
  type Shipped
} from './model'

const entry = (id: string, more: Partial<Entry> = {}): Entry => ({
  id,
  at: '2026-12-19T10:00:00',
  who: 'you',
  what: 'session.started',
  text: `Entry ${id}`,
  count: 1,
  since: '2026-12-19T10:00:00',
  ...more
})
const page = (ids: string[], cursor: string | null): LogPage => ({ entries: ids.map((id) => entry(id)), cursor })
const ids = (p: LogPage) => p.entries.map((e) => e.id)

describe('what a line of the log says', () => {
  const pull = { forge: 'gitlab', number: 34, url: 'https://gitlab.com/acme/app/-/merge_requests/34', repo: 'acme/app' }

  it('names who, how, the risk, the request and the commit', () => {
    const merged = entry('1', { what: 'pull.merged', pull, commit: '0123456789abcdef', risk: 'low', how: 'one_tap' })
    expect(details(merged)).toBe('You · one tap · low risk · acme/app !34 · 01234567')
  })

  it('says how long a card was read only when that is known', () => {
    expect(details(entry('1', { how: 'card', read: 12 }))).toBe('You · after the card, read for 12 s')
    expect(details(entry('1', { how: 'card', read: 100 }))).toBe('You · after the card, read for 2 min')
    expect(details(entry('1', { how: 'card' }))).toBe('You · after the card')
  })

  it('names the outside tool and the forge', () => {
    expect(details(entry('1', { who: 'outside tool', from: 'codex' }))).toBe('codex')
    expect(details(entry('1', { who: 'outside tool', how: 'forge', pull: { ...pull, repo: undefined } }))).toBe('Outside tool · approved on GitLab')
  })
})

describe('where a line leads', () => {
  const live = new Set(['hp/hp-demo-1'])

  it('opens the run, then the conversation, then a session that still runs', () => {
    const all = entry('1', { run: 'r1', pipeline: 'p 1', conversation: 'c1', machine: 'hp', session: 'hp-demo-1' })
    expect(targetOf('srv', all, live)).toEqual({ kind: 'screen', href: '/pipelines/srv/run/r1?p=p%201' })
    expect(targetOf('srv', { ...all, run: undefined }, live)).toEqual({ kind: 'screen', href: '/dispatch/srv/c1' })
    const session = entry('1', { machine: 'hp', session: 'hp-demo-1' })
    expect(targetOf('srv', session, live)).toEqual({ kind: 'screen', href: '/session/srv/hp/hp-demo-1' })
    expect(targetOf('srv', { ...session, session: 'hp-gone' }, live)).toBeNull()
  })

  it('opens a pull request on its forge when nothing in the app shows it', () => {
    const pull = { forge: 'github', number: 1, url: 'https://github.com/acme/app/pull/1' }
    expect(targetOf('srv', entry('1', { pull }), live)).toEqual({ kind: 'web', url: pull.url })
  })
})

describe('asking for the log', () => {
  it('sends only what was chosen', () => {
    expect(logQuery(NO_FILTER)).toBe('')
    const filter = { who: 'outside tool', kind: 'pulls', place: 'acme/app', text: ' red tests ', all: true }
    expect(logQuery(filter, '2026-12:50')).toBe('who=outside%20tool&kind=pulls&place=acme%2Fapp&q=red%20tests&all=1&cursor=2026-12%3A50')
  })
})

describe('reading on', () => {
  it('puts new entries above the older ones already loaded', () => {
    const old = withOlder(page(['2026-12:90', '2026-12:80'], '2026-12:80'), page(['2026-12:9', '2026-11:500'], '2026-11:500'))
    const fresh = page(['2026-12:100', '2026-12:90'], '2026-12:90')
    expect(ids(refreshed(old, fresh))).toEqual(['2026-12:100', '2026-12:90', '2026-12:80', '2026-12:9', '2026-11:500'])
    expect(refreshed(old, fresh).cursor).toBe('2026-11:500')
  })

  it('starts over when entries between the two were never read', () => {
    const old = page(['2026-12:50', '2026-12:40'], '2026-12:40')
    const fresh = page(['2026-12:100', '2026-12:90'], '2026-12:90')
    expect(refreshed(old, fresh)).toEqual(fresh)
  })

  it('takes the new page alone when it holds everything', () => {
    expect(refreshed(page(['2026-12:50'], null), page(['2026-12:60', '2026-12:50'], null))).toEqual(page(['2026-12:60', '2026-12:50'], null))
  })
})

describe('days', () => {
  it('groups by the day of this device and names the last two', () => {
    const now = new Date('2026-12-19T15:00:00')
    const at = ['2026-12-19T10:00:00', '2026-12-19T09:00:00', '2026-12-18T23:59:00', '2026-12-01T08:00:00']
    const days = byDay(at, (t) => t)
    expect(days.map(([day, items]) => [dayName(day, now), items.length])).toEqual([
      ['Today', 2],
      ['Yesterday', 1],
      [new Date('2026-12-01T12:00:00').toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long' }), 1]
    ])
  })
})

describe('what shipped', () => {
  const now = new Date('2026-12-19T15:00:00')
  const merged = (number: number, repo: string, at: string, more: Partial<Merged> = {}): Merged => ({
    forge: 'github',
    number,
    url: `https://github.com/${repo}/pull/${number}`,
    title: `Change ${number}`,
    repo,
    merged: at,
    ...more
  })
  const named = (day: string, weekday?: 'long') => new Date(`${day}T12:00:00`).toLocaleDateString(undefined, { weekday, day: 'numeric', month: 'long' })

  it('groups a day by repository and keeps the newest first in each', () => {
    const pulls = [merged(3, 'acme/web', '2026-12-19T12:00:00'), merged(2, 'acme/app', '2026-12-19T11:00:00'), merged(1, 'acme/web', '2026-12-19T10:00:00')]
    expect(byRepo(pulls).map(([repo, of]) => [repo, of.map((p) => p.number)])).toEqual([
      ['acme/app', [2]],
      ['acme/web', [3, 1]]
    ])
  })

  it('copies one day with what each change does, where it is live and its address', () => {
    const pulls = [
      merged(77, 'acme/app', '2026-12-18T12:00:00', { says: 'An import no longer runs twice.', release: 'v2.7.3' }),
      merged(12, 'acme/app', '2026-12-18T11:00:00', { forge: 'gitlab' })
    ]
    expect(shippedText(pulls, now)).toBe(
      [
        `Shipped on ${named('2026-12-18', 'long')}`,
        '',
        'acme/app',
        '- #77 Change 77: An import no longer runs twice. Live in v2.7.3 https://github.com/acme/app/pull/77',
        '- !12 Change 12 https://github.com/acme/app/pull/12'
      ].join('\n')
    )
  })

  it('copies several days under their dates, never as today or yesterday', () => {
    const pulls = [merged(2, 'acme/app', '2026-12-19T12:00:00'), merged(1, 'acme/app', '2026-12-18T11:00:00')]
    expect(shippedText(pulls, now).split('\n\n')).toEqual([
      `Shipped from ${named('2026-12-18')} to ${named('2026-12-19')}`,
      `${named('2026-12-19', 'long')}\nacme/app\n- #2 Change 2 https://github.com/acme/app/pull/2`,
      `${named('2026-12-18', 'long')}\nacme/app\n- #1 Change 1 https://github.com/acme/app/pull/1`
    ])
  })

  it('keeps older days below the newest ones only while the two join', () => {
    const week = (older: string | null): Shipped => ({ pulls: [], older })
    const old = [week('2026-12-12T00:00:00+02:00'), week(null)]
    const fresh = week('2026-12-12T00:00:00+02:00')
    expect(shippedAgain(old, fresh)).toEqual([fresh, week(null)])
    expect(shippedAgain(old, week('2026-12-13T00:00:00+02:00'))).toHaveLength(1)
    expect(shippedAgain([], fresh)).toEqual([fresh])
  })

  it('names a day inside a sentence', () => {
    expect(onDay('2026-12-18T08:00:00', now)).toBe('yesterday')
    expect(onDay('2026-12-01T08:00:00', now)).toBe(`on ${named('2026-12-01', 'long')}`)
  })
})
