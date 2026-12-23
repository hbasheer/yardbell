import { describe, expect, it } from 'vitest'
import { arranged, asEvent, deletable, deleteWords, firstPicks, needYou, readBy, reviewFeedRows, reviewFeedSubtitle, reviewsHref, sentWords, standing, subtitleOf, type Review, type Row } from './model'

const finding = (severity: string) => ({ severity, text: severity })
const review = (more: Partial<Review> = {}): Review => ({
  id: 'r1',
  machine: 'hp',
  name: 'yb-1',
  path: '/r/app',
  branch: 'eng-7-login',
  stage: 'done',
  fresh: false,
  asked: '',
  started: '',
  done: '',
  note: '',
  standing: 'same',
  pin: { head: 'abc1234def' },
  report: { verdict: 'changes', findings: [finding('high'), finding('low')] },
  ...more
})
const row = (more: Partial<Row> = {}): Row => ({
  machine: 'hp',
  path: '/r/app',
  folder: 'app',
  branch: 'eng-7-login',
  ticket: 'ENG-7',
  there: true,
  pull: null,
  sessions: [{ name: 'yb-1', agent: 'claude', activity: 'idle' }],
  reviews: [],
  ...more
})
const pull = (head: string) => ({ forge: 'github', number: 7, url: 'u', title: 'Login', state: 'open', draft: false, review: '', head })
const of = (more: Partial<Review>) => standing(row({ reviews: [review(more)] }))

describe('standing', () => {
  it('says where a branch stands, from its newest review', () => {
    expect(standing(row()).word).toBe('Not reviewed')
    expect(of({ stage: 'offered', report: undefined })).toMatchObject({ word: 'Review offered', rank: 0 })
    expect(of({ stage: 'waiting', note: 'the session is still working' }).help).toBe('Not asked yet: the session is still working.')
    expect(of({ stage: 'reading' }).word).toBe('Reviewing')
    expect(of({ stage: 'failed', note: 'the session ended' })).toMatchObject({ word: 'No report', help: 'The session ended.', rank: 0 })
    expect(of({})).toMatchObject({ word: '1 high, 1 low', tone: 'error', rank: 0 })
    expect(of({ report: { verdict: 'changes', findings: [] } }).word).toBe('Changes needed')
    expect(of({ report: { verdict: 'ready', findings: [finding('low')] } })).toMatchObject({ word: 'Ready, 1 low', tone: 'ok' })
    expect(of({ sent: { at: '', to: 'yb-1', findings: [0] } }).word).toBe('1 sent to fix')
  })

  it('says when commits were pushed after the review', () => {
    expect(standing(row({ pull: pull('fff9999000'), reviews: [review()] }))).toMatchObject({ word: 'Reviewed an older commit', help: 'fff9999 was pushed after the review of abc1234.', rank: 2 })
    expect(standing(row({ pull: pull('abc1234def'), reviews: [review()] })).rank).toBe(0)
  })
})

describe('the list', () => {
  it('puts what needs the person first and branches without a session apart', () => {
    const offered = row({ ticket: 'ENG-9', reviews: [review({ stage: 'offered' })] })
    const fresh = row({ ticket: 'ENG-2' })
    const gone = row({ ticket: 'ENG-1', sessions: [], there: false, reviews: [review()] })
    const { here, resting } = arranged([gone, fresh, offered])
    expect(here).toEqual([offered, fresh])
    expect(resting).toEqual([gone])
    expect(needYou(here)).toBe(1)
  })

  it('names the place under the ticket', () => {
    expect(subtitleOf(row())).toBe('eng-7-login · hp')
    expect(subtitleOf(row({ pull: pull(''), sessions: [] }))).toBe('Login · hp · no session')
    expect(subtitleOf(row({ ticket: '-', sessions: [], there: false }))).toBe('hp · folder moved on')
  })

  it('links to one review', () => {
    expect(reviewsHref('http://hp:4000')).toBe('/reviews/http%3A%2F%2Fhp%3A4000')
    expect(reviewsHref('hp', 'a b')).toBe('/reviews/hp?r=a%20b')
  })
})

describe('a report', () => {
  it('picks small notes only when there is nothing else', () => {
    expect(firstPicks([finding('low'), finding('high'), finding('medium')])).toEqual([1, 2])
    expect(firstPicks([finding('low'), finding('low')])).toEqual([0, 1])
  })

  it('says who read it and what was sent', () => {
    expect(readBy(review())).toBe('Read in yb-1 · commit abc1234')
    expect(readBy(review({ fresh: true, name: 'yb-2', standing: 'moved', pin: { head: 'abc1234def', changes: 'x' } }))).toBe(
      'Read by a separate session, yb-2 · commit abc1234 with uncommitted changes · the code changed while it read'
    )
    expect(sentWords(review({ sent: { at: '', to: 'yb-1', findings: [0, 9] } }))).toBe('1 high sent to yb-1')
    expect(sentWords(review())).toBe('')
  })

  it('deletes a branch whose newest review is only queued, and says that cancels it', () => {
    expect(deletable(row({ reviews: [review()] }))).toBe(true)
    expect(deletable(row({ reviews: [review({ stage: 'waiting' })] }))).toBe(true)
    expect(deletable(row({ reviews: [review({ stage: 'reading' })] }))).toBe(false)
    expect(deletable(row({ reviews: [] }))).toBe(false)
    expect(deleteWords(row({ reviews: [review()] }))).toEqual({
      title: 'Delete the review of ENG-7?',
      message: 'Its report goes too. The branch and its code stay.'
    })
    expect(deleteWords(row({ reviews: [review({ stage: 'waiting' })] })).message).toBe('The queued review is cancelled. The branch and its code stay.')
    expect(deleteWords(row({ reviews: [review({ stage: 'waiting' }), review(), review()] }))).toEqual({
      title: 'Delete the 3 reviews of ENG-7?',
      message: 'The queued review is cancelled and the reports of the others go too. The branch and its code stay.'
    })
  })

  it('reads as the card of a Dispatch chat', () => {
    expect(asEvent(review())).toMatchObject({ role: 'review', path: '/r/app', verdict: 'changes' })
    expect(asEvent(review({ report: undefined })).findings).toEqual([])
  })
})

describe('the Feed', () => {
  it('shows a row for each server with a branch that needs you', () => {
    const servers = [
      { server: { id: 'a', machine: 'hp' }, state: { reviews_waiting: 2 } },
      { server: { id: 'b', machine: 'mini' }, state: {} }
    ]
    const rows = reviewFeedRows(servers)
    expect(rows).toEqual([{ serverId: 'a', machine: 'hp', waiting: 2 }])
    expect(reviewFeedSubtitle(rows[0], 2)).toBe('2 branches need you · hp')
    expect(reviewFeedSubtitle({ ...rows[0], waiting: 1 }, 1)).toBe('1 branch needs you')
  })
})
