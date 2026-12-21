import { describe, expect, it } from 'vitest'
import type { SessionView } from '../state/types'
import { markOf, modeActions, pauseBannerOf, toPause } from './model'

const session = (more: Partial<SessionView> = {}) =>
  ({ id: 'hp:hp-app', machine: 'hp', agent: 'claude', folder: 'app', branch: 'main', activity: 'idle', attachable: true, tmux: 'hp-app', stale: false, ...more }) as SessionView

describe('the mark of a session', () => {
  it('a_session_outside_an_ai_project_has_no_mark', () => {
    expect(markOf(session())).toBeNull()
    expect(markOf(session({ driver: null }))).toBeNull()
  })

  it('says who has it, with the line the AI was given', () => {
    expect(markOf(session({ driver: 'you' }))).toEqual({ word: 'You', hint: 'Yours. The AI does not decide here.' })
    expect(markOf(session({ driver: 'ai' }))).toEqual({ word: 'AI', hint: 'The AI follows this. Typing in it makes it yours.' })
    expect(markOf(session({ driver: 'ai', line: 'keep the tests green' }))?.hint).toBe(
      'The AI follows this. Typing in it makes it yours. Your line: keep the tests green'
    )
  })
})

describe('what the menu offers', () => {
  it('take_over_only_on_ai_and_hand_only_on_you', () => {
    expect(modeActions(session({ driver: 'ai' }))).toEqual(['take-over'])
    expect(modeActions(session({ driver: 'you' }))).toEqual(['hand'])
    expect(modeActions(session())).toEqual([])
    expect(modeActions(session({ driver: 'ai', stale: true }))).toEqual([])
    expect(modeActions(session({ driver: 'ai', tmux: null }))).toEqual([])
  })
})

describe('the pause banner', () => {
  it('the_banner_says_since_when', () => {
    const now = new Date(2026, 11, 21, 15, 0)
    const since = new Date(2026, 11, 21, 10, 42).toISOString()
    const banner = pauseBannerOf({ projects: 1, paused: { since } }, now)
    expect(banner?.title).toMatch(/^The AI is paused since 10:42( AM)?\./)
    expect(banner?.title).toContain('It decides nothing until you resume, and the sessions go on.')
    expect(pauseBannerOf({ projects: 1, paused: null }, now)).toBeNull()
    expect(pauseBannerOf(undefined, now)).toBeNull()
  })
})

describe('what Pause the AI holds', () => {
  it('only servers with an AI project that are not paused', () => {
    const one = { state: { ai: { projects: 1, paused: null } } }
    const held = { state: { ai: { projects: 1, paused: { since: 'x' } } } }
    const human = { state: { ai: { projects: 0 } } }
    expect(toPause([one, held, human, { state: undefined }])).toEqual([one])
  })
})
