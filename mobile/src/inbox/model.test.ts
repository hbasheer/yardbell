import { describe, expect, it } from 'vitest'
import type { FollowUpList } from '../followups/api'
import type { FollowUpGroup } from '../followups/model'
import type { Proposal } from './api'
import type { ServerState } from '../state/views'
import { clearsOn, countsOf, deleteCopy, deleteFollowUpsCopy, emptyCopy, inboxHref, inboxRows, inboxRowSubtitle, sectionsFor } from './model'

const proposal = (id: string, status: string): Proposal =>
  ({ role: 'action', id, tool: 'save_task', input: {}, status, by: 'client', at: '2026-01-01T00:00:00Z' }) as Proposal

const list = [proposal('a', 'pending'), proposal('b', 'approved'), proposal('c', 'pending'), proposal('d', 'rejected'), proposal('e', 'edited')]

const none: FollowUpList = { open: [], decided: [] }
const group = (...ids: string[]) =>
  ({
    from: { kind: 'session', conversation: 'c', machine: 'hp', name: 'fix', since: 's' },
    work: {},
    now: false,
    there: true,
    items: ids.map((id) => ({ id, text: id, urgent: false, choice: null, busy: false }))
  }) as FollowUpGroup
const followUps: FollowUpList = { open: [group('f1', 'f2'), group('f3')], decided: [group('f4')] }

describe('inbox sections', () => {
  it('counts waiting, follow-ups and decided', () => {
    expect(countsOf(list, none)).toEqual({ waiting: 2, followups: 0, decided: 3 })
    expect(countsOf(list, followUps)).toEqual({ waiting: 2, followups: 3, decided: 4 })
  })

  it('groups All into Waiting, Follow-ups, then Decided, keeping order', () => {
    const sections = sectionsFor(list, followUps, 'all')
    expect(sections.map((s) => [s.key, s.title, s.count])).toEqual([
      ['waiting', 'Waiting for you', 2],
      ['followups', 'Follow-ups', 3],
      ['decided', 'Decided', 3],
      ['settled', 'Decided follow-ups', 1]
    ])
    expect(sections[0]).toMatchObject({ proposals: [{ id: 'a' }, { id: 'c' }] })
    expect(sections[1]).toMatchObject({ groups: followUps.open })
    expect(sections[2]).toMatchObject({ proposals: [{ id: 'b' }, { id: 'd' }, { id: 'e' }] })
  })

  it('filters by tab and skips empty sections', () => {
    const keys = (proposals: Proposal[], found: FollowUpList, tab: Parameters<typeof sectionsFor>[2]) => sectionsFor(proposals, found, tab).map((s) => s.key)
    expect(keys(list, followUps, 'waiting')).toEqual(['waiting'])
    expect(keys(list, followUps, 'followups')).toEqual(['followups'])
    expect(keys(list, followUps, 'decided')).toEqual(['decided', 'settled'])
    expect(keys([proposal('a', 'approved')], none, 'all')).toEqual(['decided'])
    expect(keys([], none, 'all')).toEqual([])
  })
})

describe('inbox copy', () => {
  it('uses the web empty texts', () => {
    expect(emptyCopy('all')).toEqual({
      title: 'Nothing waits for you.',
      message: 'Changes that MCP clients ask for land here, and work that agents noticed but did not do.'
    })
    expect(emptyCopy('waiting')).toEqual({ title: 'Nothing waits for you.' })
    expect(emptyCopy('followups')).toEqual({
      title: 'No follow-ups.',
      message: 'Work that agents noticed but did not do lands here when their own work is over.'
    })
    expect(emptyCopy('decided')).toEqual({ title: 'Nothing decided yet.' })
  })

  it('warns that a waiting proposal will not run when deleted', () => {
    expect(deleteCopy(proposal('a', 'pending')).message).toBe('It has not run, and it will not.')
    expect(deleteCopy(proposal('b', 'approved')).message).toBeUndefined()
  })
})

describe('inbox rows', () => {
  const server = (id: string, machine: string, proposals?: number, follow_ups?: number): ServerState =>
    ({ server: { id, machine }, state: proposals === undefined ? undefined : { proposals, follow_ups }, connection: 'connected' }) as unknown as ServerState

  it('has one row per server with proposals or follow-ups', () => {
    const rows = inboxRows([server('s1', 'hp', 2), server('s2', 'mini', 0), server('s3', 'pro'), server('s4', 'box', 1), server('s5', 'air', 0, 3)])
    expect(rows).toEqual([
      { serverId: 's1', machine: 'hp', waiting: 2, followUps: 0 },
      { serverId: 's4', machine: 'box', waiting: 1, followUps: 0 },
      { serverId: 's5', machine: 'air', waiting: 0, followUps: 3 }
    ])
  })

  it('names the server only when there are several', () => {
    const row = { serverId: 's1', machine: 'hp', waiting: 2, followUps: 0 }
    expect(inboxRowSubtitle(row, 1)).toBe('2 proposals wait for you')
    expect(inboxRowSubtitle({ ...row, waiting: 1 }, 2)).toBe('1 proposal waits for you · hp')
  })

  it('says how many follow-ups there are to decide', () => {
    const row = { serverId: 's1', machine: 'hp', waiting: 0, followUps: 1 }
    expect(inboxRowSubtitle(row, 1)).toBe('1 follow-up to decide')
    expect(inboxRowSubtitle({ ...row, followUps: 3 }, 2)).toBe('3 follow-ups to decide · hp')
    expect(inboxRowSubtitle({ ...row, waiting: 2, followUps: 3 }, 1)).toBe('2 wait for you, 3 follow-ups')
  })

  it('encodes the server id in the route', () => {
    expect(inboxHref('http://hp:4210')).toBe('/inbox/http%3A%2F%2Fhp%3A4210')
  })

  it('leaves what waits to the Now row on a server that has one', () => {
    const now = (id: string, proposals: number, follow_ups: number): ServerState =>
      ({ server: { id, machine: id }, state: { proposals, follow_ups, now: proposals }, connection: 'connected' }) as unknown as ServerState
    expect(inboxRows([now('s1', 2, 0), now('s2', 1, 3), now('s3', 0, 1)])).toEqual([
      { serverId: 's2', machine: 's2', waiting: 0, followUps: 3 },
      { serverId: 's3', machine: 's3', waiting: 0, followUps: 1 }
    ])
  })
})

describe('deleting follow-ups', () => {
  it('says that a deleted follow-up does not come back', () => {
    expect(deleteFollowUpsCopy(1)).toEqual({ title: 'Delete this follow-up?', message: 'It will not come back, even if the agent lists it again.' })
    expect(deleteFollowUpsCopy(3)).toEqual({ title: 'Delete 3 follow-ups?', message: 'They will not come back, even if the agent lists them again.' })
  })

  it('puts Clear on the decided proposals, or on the decided follow-ups when there are none', () => {
    const decided = [proposal('b', 'approved')]
    const settled: FollowUpList = { open: [group('f1')], decided: [group('f4')] }
    expect(clearsOn(sectionsFor([...list], settled, 'all'))).toBe('decided')
    expect(clearsOn(sectionsFor(decided, none, 'all'))).toBe('decided')
    expect(clearsOn(sectionsFor([], settled, 'all'))).toBe('settled')
    expect(clearsOn(sectionsFor([proposal('a', 'pending')], none, 'all'))).toBeNull()
  })
})
