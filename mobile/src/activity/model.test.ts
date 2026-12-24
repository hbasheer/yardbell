import { describe, expect, it } from 'vitest'
import {
  byDay,
  byRepo,
  cannotDelete,
  dayName,
  deleteConfirm,
  deletedText,
  details,
  emptyWeek,
  entriesText,
  logQuery,
  monthName,
  monthNames,
  NO_FILTER,
  NO_SHIPPED_FILTER,
  onDay,
  refreshed,
  shippedAgain,
  shippedFiltersOn,
  shippedOlder,
  shippedQuery,
  shippedText,
  targetOf,
  withOlder,
  WHO,
  type Entry,
  type LogPage,
  type Merged,
  type Month,
  type Months,
  type Shipped
} from './model'
import { shippedSteps } from '../deploy-steps/model'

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
const page = (ids: string[], cursor: string | null, deleteNumber = 1): LogPage => ({ entries: ids.map((id) => entry(id)), cursor, delete_number: deleteNumber })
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

  it('names the AI', () => {
    expect(WHO).toContainEqual(['ai', 'The AI'])
    expect(details(entry('1', { who: 'ai' }))).toBe('The AI')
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

describe('asking for what shipped', () => {
  it('sends only what was chosen, with the week to read before', () => {
    expect(shippedQuery(NO_SHIPPED_FILTER)).toBe('')
    expect(shippedQuery(NO_SHIPPED_FILTER, '2026-12-12T10:00:00+03:00')).toBe('before=2026-12-12T10%3A00%3A00%2B03%3A00')
    const filter = { text: ' #12 ', repo: 'acme/app', steps: true, unreleased: true }
    expect(shippedQuery(filter, '2026-12-12T10:00:00')).toBe('q=%2312&repo=acme%2Fapp&steps=1&unreleased=1&before=2026-12-12T10%3A00%3A00')
    expect(shippedQuery({ ...NO_SHIPPED_FILTER, text: '   ' })).toBe('')
  })

  it('counts the filters that are on, apart from the words searched for', () => {
    expect(shippedFiltersOn(NO_SHIPPED_FILTER)).toBe(0)
    expect(shippedFiltersOn({ ...NO_SHIPPED_FILTER, text: 'flag' })).toBe(0)
    expect(shippedFiltersOn({ text: '', repo: 'acme/app', steps: true, unreleased: true })).toBe(3)
  })

  it('says a week has nothing that matches, or nothing at all', () => {
    expect(emptyWeek(true, true)).toBe('Nothing shipped matches in the last 7 days')
    expect(emptyWeek(true, false)).toBe('Nothing shipped matches in this week')
    expect(emptyWeek(false, true)).toBe('Nothing merged in the last 7 days')
    expect(emptyWeek(false, false)).toBe('Nothing merged in this week')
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

  it('starts over after a delete, even where the two would join', () => {
    const old = withOlder(page(['2026-12:90', '2026-12:80'], '2026-12:80'), page(['2026-12:9', '2026-11:500'], '2026-11:500'))
    const fresh = page(['2026-12:100', '2026-12:90'], '2026-12:90', 2)
    expect(refreshed(old, fresh)).toEqual(fresh)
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

  it('copies the open deploy steps under their pull request, the ones before the deploy first', () => {
    const open = [
      { text: 'Run rake orders:backfill', when: 'after' as const },
      { text: 'Add MAIL_API_KEY to production', when: 'before' as const }
    ]
    const pulls = [merged(77, 'acme/app', '2026-12-18T12:00:00', { deploy_steps: { list: 'l1', done: 1, all: 3, suggested: 0, open } }), merged(12, 'acme/app', '2026-12-18T11:00:00')]
    expect(shippedText(pulls, now).split('\n').slice(2)).toEqual([
      'acme/app',
      '- #77 Change 77 https://github.com/acme/app/pull/77',
      '  - Before the deploy: Add MAIL_API_KEY to production',
      '  - After the deploy: Run rake orders:backfill',
      '- #12 Change 12 https://github.com/acme/app/pull/12'
    ])
  })

  it('says how many deploy steps of a merged pull request are done', () => {
    expect(shippedSteps({ list: 'l1', done: 1, all: 3, suggested: 0, open: [] })).toBe('Deploy steps: 1 of 3 done')
    expect(shippedSteps(undefined)).toBeNull()
  })

  it('copies several days under their dates, never as today or yesterday', () => {
    const pulls = [merged(2, 'acme/app', '2026-12-19T12:00:00'), merged(1, 'acme/app', '2026-12-18T11:00:00')]
    expect(shippedText(pulls, now).split('\n\n')).toEqual([
      `Shipped from ${named('2026-12-18')} to ${named('2026-12-19')}`,
      `${named('2026-12-19', 'long')}\nacme/app\n- #2 Change 2 https://github.com/acme/app/pull/2`,
      `${named('2026-12-18', 'long')}\nacme/app\n- #1 Change 1 https://github.com/acme/app/pull/1`
    ])
  })

  const week = (older: string | null, deleteNumber = 1): Shipped => ({ pulls: [], older, delete_number: deleteNumber })

  it('keeps older days below the newest ones only while the two join', () => {
    const old = [week('2026-12-12T00:00:00+02:00'), week(null)]
    const fresh = week('2026-12-12T00:00:00+02:00')
    expect(shippedAgain(old, fresh)).toEqual([fresh, week(null)])
    expect(shippedAgain(old, week('2026-12-13T00:00:00+02:00'))).toHaveLength(1)
    expect(shippedAgain([], fresh)).toEqual([fresh])
  })

  it('starts over after a delete, even where the days would join', () => {
    const fresh = week('2026-12-12T00:00:00+02:00', 2)
    expect(shippedAgain([week('2026-12-12T00:00:00+02:00'), week(null)], fresh)).toEqual([fresh])
  })

  it('adds an older week only below the page it was asked from, and never across a delete', () => {
    const before = '2026-12-12T00:00:00+02:00'
    const pages = [week(before)]
    const next = week(null)
    expect(shippedOlder(pages, before, next)).toEqual([week(before), next])
    expect(shippedOlder(pages, '2026-12-05T00:00:00+02:00', next)).toBe(pages)
    expect(shippedOlder(pages, before, week(null, 2))).toBe(pages)
    expect(shippedOlder([], before, next)).toEqual([])
  })

  it('names a day inside a sentence', () => {
    expect(onDay('2026-12-18T08:00:00', now)).toBe('yesterday')
    expect(onDay('2026-12-01T08:00:00', now)).toBe(`on ${named('2026-12-01', 'long')}`)
  })
})

describe('deleting the log', () => {
  const month = (name: string, more: Partial<Month> = {}): Month => ({ month: name, bytes: 4096, unread: false, ...more })
  const three: Months = { months: [month('2026-10'), month('2026-11'), month('2026-12')], before: ['2026-12', '2026-11'] }
  const whole = 'Every entry goes, and Shipped and Numbers start again from nothing. One line stays saying you deleted it.'

  it('names months in English, joined as a sentence', () => {
    expect(monthName('2026-12')).toBe('December 2026')
    expect(monthName('2027-01')).toBe('January 2027')
    expect(monthNames(['2026-11'])).toBe('November 2026')
    expect(monthNames(['2026-11', '2026-12'])).toBe('November 2026 and December 2026')
    expect(monthNames(['2026-09', '2026-10', '2026-11'])).toBe('September 2026, October 2026 and November 2026')
  })

  it('counts what went', () => {
    expect(entriesText(1)).toBe('1 entry')
    expect(entriesText(1234)).toBe('1,234 entries')
    expect(deletedText(1)).toBe('Deleted 1 entry.')
    expect(deletedText(1234)).toBe('Deleted 1,234 entries.')
  })

  it('says why an item cannot delete, and holds both back without a word while the months load', () => {
    expect(cannotDelete({ months: [], before: [] })).toEqual({ old: 'The log is empty.', whole: 'The log is empty.' })
    expect(cannotDelete({ months: [month('2026-12')], before: [] })).toEqual({ old: 'The log only holds this month.', whole: null })
    expect(cannotDelete(three)).toEqual({ old: null, whole: null })
    expect(cannotDelete(undefined)).toEqual({ old: '', whole: '' })
    const refused = 'The server refused the request (500)'
    expect(cannotDelete(undefined, refused)).toEqual({ old: refused, whole: refused })
    expect(cannotDelete(three, refused)).toEqual({ old: refused, whole: refused })
  })

  it('asks before it deletes, with a red Delete', () => {
    expect(deleteConfirm('2026-12', three)).toEqual({
      title: 'Delete the log before December 2026?',
      message: 'Entries from December 2026 on are kept. Shipped and Numbers lose what goes.',
      confirmLabel: 'Delete',
      destructive: true
    })
    expect(deleteConfirm(null, three)).toEqual({ title: 'Delete the whole log?', message: whole, confirmLabel: 'Delete', destructive: true })
  })

  it('ends the question with the months that go unread', () => {
    const unread: Months = {
      months: [month('2026-09', { unread: true }), month('2026-10'), month('2026-11', { unread: true }), month('2026-12')],
      before: ['2026-12', '2026-11', '2026-10']
    }
    expect(deleteConfirm('2026-11', unread).message).toBe(
      "Entries from November 2026 on are kept. Shipped and Numbers lose what goes.\n\nThe entries of September 2026 can't be read. They are deleted unread."
    )
    expect(deleteConfirm(null, unread).message).toBe(`${whole}\n\nThe entries of September 2026 and November 2026 can't be read. They are deleted unread.`)
  })
})
