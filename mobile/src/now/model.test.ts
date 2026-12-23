import { describe, expect, it } from 'vitest'
import type { PullView } from '../state/types'
import type { ServerState } from '../state/views'
import { ServerError } from '../api/client'
import { mergeBody, mergeConfirm, nextLine, nowHref, nowRows, nowRowSubtitle, askLines, askNotes, riskOf, sayWhere, sectionsOf, settled, summaryLines, summaryOf, sureConfirm, visible, withAsks, withEnded, type Card, type NowList } from './model'

const server = (id: string, machine: string, now?: number, now_ended?: number): ServerState =>
  ({ server: { id, machine }, state: { now, now_ended }, connection: 'connected' }) as unknown as ServerState

const card = (id: string, kind: Card['kind'] = 'question', state = 's1'): Card => ({
  id,
  kind,
  state,
  title: id,
  text: '',
  machine: 'hp',
  name: 'hp-app',
  since: '2026-12-20T10:00:00Z',
  can_hide: true,
  choices: [],
  conversation: '',
  about: ''
})

describe('now rows', () => {
  it('has one row per server with something waiting', () => {
    const rows = nowRows([server('s1', 'hp', 3), server('s2', 'mini', 0), server('s3', 'pro'), server('s4', 'box', 1)])
    expect(rows).toEqual([
      { serverId: 's1', machine: 'hp', waiting: 3, ended: 0 },
      { serverId: 's4', machine: 'box', waiting: 1, ended: 0 }
    ])
  })

  it('has a row for runs that ended, though nothing waits', () => {
    expect(nowRows([server('s1', 'hp', 0, 2)])).toEqual([{ serverId: 's1', machine: 'hp', waiting: 0, ended: 2 }])
    expect(nowRowSubtitle({ serverId: 's1', machine: 'hp', waiting: 0, ended: 2 }, 1)).toBe('2 runs ended')
    expect(nowRowSubtitle({ serverId: 's1', machine: 'hp', waiting: 0, ended: 1 }, 2)).toBe('1 run ended · hp')
    expect(nowRowSubtitle({ serverId: 's1', machine: 'hp', waiting: 1, ended: 1 }, 1)).toBe('1 waits for you')
  })

  it('has no row for a server without a state', () => {
    expect(nowRows([{ server: { id: 's1', machine: 'hp' }, state: undefined, connection: 'offline' } as unknown as ServerState])).toEqual([])
  })

  it('says how many wait, and names the server only when there are several', () => {
    const row = { serverId: 's1', machine: 'hp', waiting: 3, ended: 0 }
    expect(nowRowSubtitle(row, 1)).toBe('3 wait for you')
    expect(nowRowSubtitle({ ...row, waiting: 1 }, 2)).toBe('1 waits for you · hp')
  })

  it('encodes the server id in the route', () => {
    expect(nowHref('http://hp:4210')).toBe('/now/http%3A%2F%2Fhp%3A4210')
  })
})

describe('cards someone acted on', () => {
  const at = Date.parse('2026-12-20T10:00:00Z')

  it('leaves out a card for 30 seconds after someone acted on it', () => {
    const cards = [card('a'), card('b')]
    const acted = [{ id: 'a', state: 's1', at }]
    expect(visible(cards, acted, at + 29_000).map((c) => c.id)).toEqual(['b'])
    expect(visible(cards, acted, at + 30_000).map((c) => c.id)).toEqual(['a', 'b'])
  })

  it('shows the card again at once when its state changed', () => {
    expect(visible([card('a', 'question', 's2')], [{ id: 'a', state: 's1', at }], at + 1000).map((c) => c.id)).toEqual(['a'])
  })

  it('marks an act done once the list came without its card', () => {
    const acted = [
      { id: 'a', state: 's1', at },
      { id: 'b', state: 's1', at }
    ]
    expect(settled([card('a'), card('b', 'question', 's2')], acted, at + 1000)).toEqual([
      { id: 'a', state: 's1', at, done: false },
      { id: 'b', state: 's1', at, done: true }
    ])
  })

  it('keeps a done card away while the screen still holds it, even after 30 seconds', () => {
    const acted = settled([card('b')], [{ id: 'a', state: 's1', at }], at + 1000)
    expect(visible([card('a'), card('b')], acted, at + 60_000).map((c) => c.id)).toEqual(['b'])
  })

  it('waits the 30 seconds again when a later list has the card once more', () => {
    const done = settled([card('b')], [{ id: 'a', state: 's1', at }], at + 1000)
    const back = settled([card('a'), card('b')], done, at + 2000)
    expect(visible([card('a'), card('b')], back, at + 29_000).map((c) => c.id)).toEqual(['b'])
    expect(visible([card('a'), card('b')], back, at + 30_000).map((c) => c.id)).toEqual(['a', 'b'])
  })

  it('forgets an act after 10 minutes', () => {
    expect(settled([card('a')], [{ id: 'a', state: 's1', at }], at + 600_000)).toEqual([])
  })
})

describe('sayWhere', () => {
  it('says why a tap failed inside its card while the card is listed, and at the top once it went', () => {
    expect(sayWhere([card('a')], card('a'))).toBe('card')
    expect(sayWhere([card('b')], card('a'))).toBe('notice')
    expect(sayWhere(null, card('a'))).toBe('card')
  })
})

describe('ended runs', () => {
  const list = (more: Partial<NowList>): NowList => ({ cards: [card('q')], hidden: [], steps: {}, runs: {}, proposals: {}, followups: {}, ...more })

  it('come after the cards, and a server from before them has none', () => {
    expect(withEnded(list({ ended: [card('e', 'ended')] })).cards.map((c) => c.id)).toEqual(['q', 'e'])
    expect(withEnded(list({})).cards.map((c) => c.id)).toEqual(['q'])
  })
})

describe('the AI asks', () => {
  const ask = { ...card('ask:c1:a1', 'ask', 'a1'), title: 'Add a migration?', can_hide: false, conversation: 'c1', about: 'a1' }
  const list = (more: Partial<NowList>): NowList => ({ cards: [card('step:c:s', 'step')], hidden: [], steps: {}, runs: {}, proposals: {}, followups: {}, ...more })

  it('puts the AI asks first', () => {
    expect(sectionsOf(withAsks(list({ asks: [ask] })).cards)[0]).toEqual({ title: 'The AI asks', cards: [ask] })
    expect(withAsks(list({ asks: undefined })).cards).toEqual(list({}).cards)
    expect(withEnded(withAsks(list({ asks: [ask], ended: [card('e', 'ended')] }))).cards.map((c) => c.id)).toEqual(['ask:c1:a1', 'step:c:s', 'e'])
  })

  it('says what the AI found, its advice and why, leaving out what it did not say', () => {
    expect(askLines({ about: 'docker stack', found: 'The ticket asks for it.', advice: 'Yes', why: 'It is additive.' })).toEqual([
      ['', 'The ticket asks for it.'],
      ['Advice', 'Yes'],
      ['Why', 'It is additive.']
    ])
    expect(askLines({ about: '', found: '', advice: 'Yes', why: '' })).toEqual([['Advice', 'Yes']])
    expect(askLines(undefined)).toEqual([])
  })

  it('says where an answer is remembered and why the AI asks again', () => {
    const detail = { about: 'docker stack', found: '', advice: '', why: '', remember_for: 'slots on hp', earlier: { answer: 'Slot 2 stack', dismissed: false, day: '22 Dec' }, again: 'The ticket now needs Postgres 17' }
    expect(askNotes(detail)).toEqual(['You answered this on 22 Dec: Slot 2 stack', 'The AI asks again because: The ticket now needs Postgres 17', 'Your answer is remembered for slots on hp.'])
    expect(askNotes({ about: 'x', found: '', advice: '', why: '' })).toEqual(['Your answer is used once.'])
  })
})

describe('the AI hands work back', () => {
  const summary = { changes: 'The inbox view', tested: 'cargo test', check: 'The inbox on a phone', risk: 'Low', decided: 'Kept the old route', conversation: 'c1', at: '' }

  it('says what changed, what was tested, what to check, the risk and what it decided, in that order', () => {
    expect(summaryLines(summary)).toEqual([
      ['What changed', 'The inbox view'],
      ['Tested', 'cargo test'],
      ['What to check', 'The inbox on a phone'],
      ['Risk', 'Low'],
      ['Decided on the way', 'Kept the old route']
    ])
    expect(summaryLines({ ...summary, decided: '' }).map(([label]) => label)).not.toContain('Decided on the way')
    expect(summaryLines(undefined)).toEqual([])
  })

  it('finds the summary of a card, and none on an old server', () => {
    const list: NowList = { cards: [card('ready:u1', 'ready')], hidden: [], steps: {}, runs: {}, proposals: {}, followups: {}, summaries: { 'ready:u1': summary } }
    expect(summaryOf(list, list.cards[0])).toEqual(summary)
    expect(summaryOf({ ...list, summaries: undefined }, list.cards[0])).toBeUndefined()
  })
})

describe('sections', () => {
  it('names the groups in the order of the cards, with their counts', () => {
    const cards = [card('q'), card('r', 'run'), card('s', 'step'), card('p', 'pull'), card('m', 'ready'), card('f', 'followup'), card('e', 'ended')]
    expect(sectionsOf(cards).map((s) => [s.title, s.cards.map((c) => c.id)])).toEqual([
      ['An agent stands still', ['q', 'r']],
      ['To approve', ['s']],
      ['Something went wrong', ['p']],
      ['Ready to merge', ['m']],
      ['Urgent follow-ups', ['f']],
      ['Runs that ended', ['e']]
    ])
  })

  it('puts deploy steps right after To approve', () => {
    const cards = [card('s', 'step'), card('d', 'deploy'), card('p', 'pull')]
    expect(sectionsOf(cards).map((s) => [s.title, s.cards.map((c) => c.id)])).toEqual([
      ['To approve', ['s']],
      ['Deploy steps to do', ['d']],
      ['Something went wrong', ['p']]
    ])
  })
})

describe('merging', () => {
  const pull = { forge: 'github', number: 34, url: 'u', title: 'Add the button', state: 'open', draft: false, review: 'approved', base: 'main', head: 'b2' } as PullView

  it('says what merges where, and that the branch is kept', () => {
    expect(mergeConfirm(pull)).toEqual({
      title: 'Merge #34?',
      message:
        'Add the button. It merges into main on GitHub, the way Settings says, and only if nothing was pushed to the pull request since this page showed it. The branch is kept.'
    })
  })

  it('names the steps before the deploy and counts the ones after', () => {
    const named = mergeConfirm({ ...pull, deploy_before: ['add MAIL_API_KEY to production', 'turn on the export flag.'], deploy_after: 2 })
    expect(named.message).toBe(
      'Add the button. It merges into main on GitHub, the way Settings says, and only if nothing was pushed to the pull request since this page showed it. The branch is kept. Before the deploy: add MAIL_API_KEY to production; turn on the export flag. After the deploy: 2 steps.'
    )
    expect(mergeConfirm({ ...pull, deploy_after: 1 }).message.endsWith('The branch is kept. After the deploy: 1 step.')).toBe(true)
    expect(mergeConfirm({ ...pull, deploy_after: 0 })).toEqual(mergeConfirm(pull))
    expect(mergeConfirm({ ...pull, deploy_before: [] })).toEqual(mergeConfirm(pull))
  })

  it('says that the tap approves a low-risk one that nobody approved', () => {
    const asked = mergeConfirm({ ...pull, forge: 'gitlab', review: '', risk: { level: 'low' } })
    expect(asked.title).toBe('Merge !34?')
    expect(asked.message).toContain('pushed to the merge request since')
    expect(asked.message.endsWith('The branch is kept. Nobody approved it on GitLab. It is low risk, so your tap approves it.')).toBe(true)
  })

  it('takes the server word on whether a tap approves', () => {
    const high = { ...pull, forge: 'gitlab', review: '', risk: { level: 'high', reasons: ['a migration', 'payments'] } }
    expect(mergeConfirm({ ...high, tap_approves: true }).message.endsWith('Nobody approved it on GitLab. It is high risk (a migration; payments), so your tap approves it.')).toBe(true)
    expect(mergeConfirm({ ...high, tap_approves: false }).message).not.toContain('your tap approves')
    expect(mergeConfirm({ ...pull, review: '', risk: { level: 'low' }, tap_approves: false }).message).not.toContain('your tap approves')
    expect(mergeConfirm({ ...pull, review: '', tap_approves: true }).message.endsWith('Nobody approved it on GitHub. Its risk is not known, so your tap approves it.')).toBe(true)
  })

  it('keeps the low-risk rule with a server that does not say', () => {
    expect(mergeConfirm({ ...pull, review: '', risk: { level: 'high', reasons: ['payments'] } }).message).not.toContain('your tap approves')
    expect(mergeConfirm({ ...pull, review: 'changes_requested', risk: { level: 'low' } }).message).not.toContain('your tap approves')
  })

  it('merges what an agent asked for by its number, under Ready to merge', () => {
    const asked = { ...card('merge:u', 'merge'), pull: { ...pull, number: 13 } }
    expect(sectionsOf([asked, card('ready:v', 'ready')]).map((s) => [s.title, s.cards.length])).toEqual([['Ready to merge', 2]])
    expect(mergeBody(asked, false)).toEqual({ head: 'b2', number: 13 })
    expect(mergeBody({ ...card('ready:v', 'ready'), pull }, false)).toEqual({ head: 'b2' })
  })

  it('asks once more on a high-risk merge, and the second tap is sure', () => {
    const refused = new ServerError('not approved', 409, false, { error: 'not approved', risk: { level: 'high', reasons: ['payments: lib/pay/charge.rb', 'payments: lib/pay/refund.rb', 'migration: db/migrate/1_x.rb'] } })
    const risk = riskOf(refused)
    expect(risk?.level).toBe('high')
    expect(sureConfirm(risk!).title).toBe('This is high risk: payments, migration. Merge it anyway?')
    expect(sureConfirm({ level: 'unknown', reasons: ['GitHub lists no changed files yet'] }).title).toBe('Its risk is not known: GitHub lists no changed files yet. Merge it anyway?')
    expect(riskOf(new ServerError('failing CI', 409, false, { error: 'failing CI' }))).toBeNull()
    expect(riskOf(new Error('offline'))).toBeNull()
    const asked = { ...card('merge:u', 'merge'), pull }
    expect(mergeBody(asked, true)).toEqual({ head: 'b2', number: 34, sure: true })
  })
})

describe('next for the AI', () => {
  const next = { key: 'ticket:COM-1', source: 'linear', id: 'COM-1', title: 'Fix login', place: 'slots on hp', why: 'waiting' } as const

  it('says where it comes from, where it goes and why it waits', () => {
    expect(nextLine(next)).toBe('Linear · slots on hp · Waiting from before AI mode')
    expect(nextLine({ ...next, source: 'todo', place: '', why: 'limit' })).toBe('To do · No project yet · Waits for room')
  })
})
