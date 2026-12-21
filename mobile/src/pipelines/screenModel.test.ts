import { describe, expect, it } from 'vitest'
import type { ListedPipeline } from './api'
import { clock, type Card, type Definition, type Run, type Step, type StepState } from './model'
import {
  addItem,
  briefLabel,
  canStart,
  cardParts,
  clearEndedConfirm,
  deleteRunConfirm,
  diagramLabel,
  dropConfirm,
  heldText,
  historyRows,
  logTail,
  markRun,
  mergeRun,
  needBox,
  nextWords,
  nodeOrder,
  parseLimit,
  pauseBox,
  pipelineFeedRows,
  pipelineFeedSubtitle,
  pullWords,
  reportFolds,
  reportParts,
  runChips,
  runHref,
  runNowForm,
  runPollMs,
  runStartBody,
  runTone,
  runWord,
  sortPipelines,
  stepCard,
  stepFacts,
  stepLine,
  stepWhere,
  stopSessionConfirm,
  tokenBar,
  transcriptParts,
  triggerIcon,
  waitingReason,
  waitingRuns,
  withDefinition
} from './screenModel'

const step = (id: string, name: string, next: Step['next'], extra: Record<string, unknown> = {}): Step => ({ id, name, kind: 'agent', next, ...extra })

const def: Definition = {
  id: 'p',
  name: 'P',
  version: 1,
  enabled: true,
  start: 'plan',
  trigger: { kind: 'manual' },
  steps: [
    step('orphan', 'Orphan', {}),
    step('plan', 'Plan', { pass: 'build' }),
    step('build', 'Build', { pass: 'cmd', fail: 'plan' }),
    step('cmd', 'Lint', { pass: 'wait', fail: 'build' }, { kind: 'command', command: 'make lint', approved: 'make lint' }),
    step('wait', 'Wait', { needs_you: 'plan' }, { kind: 'wait' })
  ]
}

const run = (fields: Partial<Run>): Run => ({ id: 'r', pipeline: 'p', state: 'running', step: 'plan', started: '2026-11-28T10:00:00Z', ...fields })

describe('runTone and polling', () => {
  it('names the tone from the state and a told hold', () => {
    expect(runTone({ state: 'waiting' })).toBe('wait')
    expect(runTone({ state: 'queued', held: { kind: 'memory', told: true } })).toBe('wait')
    expect(runTone({ state: 'queued', held: { kind: 'memory', told: false } })).toBe('later')
    expect(runTone({ state: 'running' })).toBe('run')
    expect(runTone({ state: 'done' })).toBe('ok')
    expect(runTone({ state: 'dropped' })).toBe('off')
  })

  it('says Paused for a run that goes on by itself and Queued for one in the queue', () => {
    const paused = { state: 'waiting' as const, waiting: { kind: 'waits_for', step: 'plan' } }
    expect([runTone(paused), runWord(paused)]).toEqual(['later', 'Paused'])
    expect(runWord({ state: 'queued' })).toBe('Queued')
    expect(runWord({ state: 'waiting', waiting: { kind: 'your_step', step: 'plan' } })).toBe('Waiting for you')
  })

  it('polls a live run fast and an ended one slowly', () => {
    expect(runPollMs(undefined)).toBe(4000)
    expect(runPollMs({ state: 'running' })).toBe(4000)
    expect(runPollMs({ state: 'queued' })).toBe(4000)
    expect(runPollMs({ state: 'waiting' })).toBe(8000)
    expect(runPollMs({ state: 'done' })).toBe(30000)
  })
})

describe('lists', () => {
  const listed = (name: string, waiting = 0): ListedPipeline => ({ definition: { ...def, id: name, name }, runs: { waiting } })

  it('puts pipelines with waiting runs first, then by name', () => {
    expect(sortPipelines([listed('b'), listed('c', 1), listed('a')]).map((p) => p.definition.name)).toEqual(['c', 'a', 'b'])
  })

  it('maps trigger kinds to icons', () => {
    expect(triggerIcon(undefined)).toBe('manual')
    expect(triggerIcon('schedule')).toBe('schedule')
    expect(triggerIcon('gitlab_reviewer')).toBe('pull')
    expect(triggerIcon('github_review')).toBe('pull')
    expect(triggerIcon('linear')).toBe('ticket')
    expect(triggerIcon('connector')).toBe('ticket')
  })

  it('keeps runs that ask for the person and words their reason', () => {
    const runs = [run({ id: 'a', state: 'waiting', waiting: { kind: 'x', step: 'plan', reason: 'Plan needs you' } }), run({ id: 'b' }), run({ id: 'c', state: 'queued', held: { kind: 'memory', told: true, reason: 'hp is short of memory' } })]
    const waiting = waitingRuns(runs)
    expect(waiting.map((r) => r.id)).toEqual(['a', 'c'])
    expect(waiting.map(waitingReason)).toEqual(['Plan needs you', 'hp is short of memory'])
    expect(waitingReason({})).toBe('Waiting')
  })

  it('labels a brief run by its subject', () => {
    expect(briefLabel({ subject: { ticket: { id: 'YB-1', title: 'Fix it' } } })).toBe('YB-1 Fix it')
    expect(briefLabel({ subject: { pr: { number: 3, url: 'u', forge: 'gitlab' } } })).toBe('!3')
    expect(briefLabel({})).toBe('Run with no ticket or link')
  })

  it('takes marks from the newest live run, else the newest run', () => {
    expect(markRun([run({ id: 'a', state: 'done' }), run({ id: 'b', state: 'waiting' })])?.id).toBe('b')
    expect(markRun([run({ id: 'a', state: 'done' }), run({ id: 'b', state: 'dropped' })])?.id).toBe('a')
    expect(markRun([])).toBeNull()
  })

  it('orders nodes along the pass path, then the rest', () => {
    expect(nodeOrder(def).map((s) => s.id)).toEqual(['plan', 'build', 'cmd', 'wait', 'orphan'])
    expect(nextWords(def, def.steps[2])).toEqual(['On pass, Lint', 'On fail, Plan'])
    expect(nextWords(def, def.steps[4])).toEqual(['When it needs you, Plan'])
  })

  it('builds one Feed row per server with waiting runs', () => {
    const rows = pipelineFeedRows([
      { server: { id: 'a', machine: 'hp' }, state: { runs_waiting: 2 } },
      { server: { id: 'b', machine: 'mini' }, state: { runs_waiting: 0 } },
      { server: { id: 'c', machine: 'pro' } }
    ])
    expect(rows).toEqual([{ serverId: 'a', machine: 'hp', waiting: 2 }])
    expect(pipelineFeedSubtitle(rows[0], 1)).toBe('2 runs wait for you')
    expect(pipelineFeedSubtitle({ ...rows[0], waiting: 1 }, 2)).toBe('1 run waits for you · hp')
  })

  it('has no Pipelines row on a server with a Now row', () => {
    expect(pipelineFeedRows([{ server: { id: 'a', machine: 'hp' }, state: { runs_waiting: 2, now: 2 } }])).toEqual([])
  })

  it('builds hrefs with the pipeline as a hint', () => {
    expect(runHref('http://h:1', 'r 1', 'p')).toBe('/pipelines/http%3A%2F%2Fh%3A1/run/r%201?p=p')
    expect(runHref('s', 'r')).toBe('/pipelines/s/run/r')
  })
})

describe('needBox', () => {
  it('offers an answer and every outcome for questions', () => {
    const box = needBox(
      run({ state: 'waiting', step: 'build', waiting: { kind: 'questions', step: 'build', reason: 'Build has questions for you' }, questions: [{ asked: 'Q1' }, { asked: 'Q2', answer: 'A' }] }),
      def
    )
    expect(box).toMatchObject({ title: 'Build has questions for you', reason: '', questions: ['Q1'], answerable: true, fail: true, pass: true, raise: null })
    expect(box.primary).toEqual({ action: 'retry', label: 'Retry step' })
  })

  it('puts the step name first when the reason does not start with it', () => {
    const box = needBox(run({ state: 'waiting', waiting: { kind: 'needs_you', step: 'plan', reason: 'pick a folder' } }), def)
    expect(box.title).toBe('Plan')
    expect(box.reason).toBe('pick a folder')
  })

  it('offers raising the limit and no outcomes for a token wait', () => {
    const box = needBox(run({ state: 'waiting', tokens_used: 5000, waiting: { kind: 'token_limit', step: 'build' } }), def)
    expect(box.raise).toEqual({ placeholder: '10,000' })
    expect(box.primary?.label).toBe('Start this step anyway')
    expect(box.fail).toBe(false)
    expect(box.pass).toBe(false)
    expect(box.answerable).toBe(false)
    expect(needBox(run({ state: 'waiting', waiting: { kind: 'token_unknown', step: 'build' } }), def).raise).toBeNull()
  })

  it('accepts a changed tool and runs an unchanged step again', () => {
    expect(needBox(run({ state: 'waiting', waiting: { kind: 'tool_changed', step: 'build' } }), def).primary).toEqual({ action: 'accept-tool', label: 'Accept and run' })
    const unchanged = needBox(run({ state: 'waiting', waiting: { kind: 'unchanged', step: 'build' } }), def)
    expect(unchanged.primary?.label).toBe('Run it again')
    expect(unchanged.help).toMatch(/^Yardbell did not start this step/)
  })

  it('hides continue on pass for a command that has not run', () => {
    const box = needBox(run({ state: 'waiting', waiting: { kind: 'failed', step: 'cmd' } }), def)
    expect(box.pass).toBe(false)
    expect(box.fail).toBe(true)
    expect(box.commandNote).toMatch(/has not run in this attempt/)
  })

  it('warns that continuing on pass overrides a failed command', () => {
    const box = needBox(run({ state: 'waiting', waiting: { kind: 'failed', step: 'cmd' }, steps: { cmd: { ran: { command: 'make lint', passed: false } } } }), def)
    expect(box.pass).toBe(true)
    expect(box.commandNote).toMatch(/records that you overrode it/)
  })

  it('starts a ticket from outside only when the person says so', () => {
    const box = needBox(run({ state: 'waiting', waiting: { kind: 'outside', step: 'plan', reason: 'COM-1: made by a bot' } }), def)
    expect(box.primary).toEqual({ action: 'retry', label: 'Start it anyway' })
    expect([box.pass, box.fail]).toEqual([false, false])
    expect(box.help).toBe('No agent has read it yet. Once you start it, the run does not ask about this ticket again.')
  })

  it('asks to approve or reject at a step that waits for you', () => {
    const box = needBox(run({ state: 'waiting', waiting: { kind: 'wait_step', step: 'wait', reason: 'Wait waits for you to continue' } }), def)
    expect(box).toMatchObject({ approval: true, primary: null, pass: true, fail: true, answerable: false })
    expect(needBox(run({ state: 'waiting', waiting: { kind: 'failed', step: 'build' } }), def).approval).toBe(false)
  })

  it('reads a token limit typed with separators', () => {
    expect(parseLimit('500,000')).toBe(500000)
    expect(parseLimit('0')).toBeNull()
    expect(parseLimit('abc')).toBeNull()
  })
})

describe('pauseBox', () => {
  const waits = (kind: string, reason: string, pause: StepState['pause'], fields: Partial<Run> = {}) =>
    pauseBox(run({ state: 'waiting', waiting: { kind, step: 'build', reason, screen: 'The API is missing.' }, steps: { build: { pause } }, ...fields }), def)

  it('is only there for the waits an agent asked for', () => {
    expect(pauseBox(run({ state: 'waiting', waiting: { kind: 'needs_you', step: 'build' } }), def)).toBeNull()
    expect(pauseBox(run({}), def)).toBeNull()
  })

  it('names what it waits for, with links and what is done already', () => {
    const pull = 'https://github.com/acme/app/pull/12'
    const merge = 'https://git.acme.com/web/app/-/merge_requests/7'
    const ticket = { id: 'COM-1', url: 'https://linear.app/acme/issue/COM-1/fix-the-login' }
    const box = waits('waits_for', 'Waits for acme/app#12', { refs: ['COM-123', pull, merge], done: ['COM-123'] }, { subject: { ticket } })
    expect(box).toMatchObject({ yours: false, title: 'Waits for acme/app#12', steps: [], problem: '', screen: 'The API is missing.' })
    expect(box?.refs).toEqual([
      { name: 'COM-123', url: 'https://linear.app/acme/issue/COM-123', done: true },
      { name: 'acme/app#12', url: pull, done: false },
      { name: 'web/app!7', url: merge, done: false }
    ])
    expect(box?.help).toBe('It goes on by itself once that is done. Yardbell looks every five minutes.')
    expect(waits('waits_for', '', { refs: ['COM-123'] })?.refs).toEqual([{ name: 'COM-123', url: '', done: false }])
  })

  it('says when it goes on, what it does then and why it could not look', () => {
    const box = waits('continue_on', 'Goes on Thu 24 Dec, 09:00', { until: '2026-12-24T09:00:00+01:00', then: 'read the error rate' })
    expect([box?.help, box?.then]).toEqual(['It goes on by itself at that time.', 'Then: read the error rate'])
    const both = waits('waits_for', '', { refs: ['COM-5'], until: '2026-12-24T09:00:00+01:00', problem: 'Linear answered 502' })
    expect(both?.help).toBe('It goes on by itself when all of it has come. Yardbell looks every five minutes.')
    expect(both?.problem).toBe('Yardbell could not look the last time. Linear answered 502')
  })

  it('lists the steps of the person', () => {
    const box = waits('your_step', 'Your steps: make the key; save it', { steps: ['make the key', 'save it'] })
    expect(box).toMatchObject({ yours: true, title: 'Build needs a step from you', steps: ['make the key', 'save it'], help: '', refs: [] })
  })
})

describe('tokenBar', () => {
  it('shows nothing when there is no use, unknown or limit', () => {
    expect(tokenBar(run({}))).toBeNull()
  })

  it('colours the bar by how much of the limit is used', () => {
    expect(tokenBar(run({ tokens: { limit: 1000 }, tokens_used: 500 }))).toMatchObject({ total: '500 tokens', limit: 'Limit 1,000', pct: 50, tone: 'ok', pastLimit: false })
    expect(tokenBar(run({ tokens: { limit: 1000 }, tokens_used: 850 }))?.tone).toBe('warn')
    expect(tokenBar(run({ tokens: { limit: 1000 }, tokens_used: 1200 }))).toMatchObject({ pct: 100, tone: 'over', pastLimit: true })
    expect(tokenBar(run({ state: 'done', tokens: { limit: 1000 }, tokens_used: 1200 }))?.pastLimit).toBe(false)
  })

  it('says when the total is a floor and what came from cache', () => {
    const bar = tokenBar(run({ tokens: { unknown: { build: 'Codex does not report tokens' } }, tokens_used: 10, tokens_from_cache: 2000 }))
    expect(bar).toMatchObject({ total: 'At least 10 tokens', limit: 'No limit', pct: null, unknown: ['Codex does not report tokens, so the real total may be higher.'], cache: '2,000 more were read from cache and are not counted.' })
    expect(tokenBar(run({ tokens: { unknown: { a: 'x' } } }))?.total).toBe('Not known')
  })
})

describe('run detail', () => {
  it('words a hold', () => {
    expect(heldText(run({}))).toBeNull()
    expect(heldText(run({ held: { kind: 'spacing', reason: 'next start soon' } }))).toEqual({ reason: 'next start soon', help: null, shape: 'plain', next: false, anyway: false })
    const told = heldText(run({ held: { kind: 'memory', machine: 'hp', reason: 'hp is short of memory', since: '2026-11-28T09:00:00Z', told: true, place: 2 } }))
    expect(told?.help).toContain('free memory on hp')
    expect([told?.shape, told?.next, told?.anyway]).toEqual(['held', true, false])
    expect(heldText(run({ held: { kind: 'memory', machine: 'hp', reason: 'hp is short of memory' } }))?.help).toBeNull()
  })

  it('says what comes next for a queued run and what the person can do about it', () => {
    const says = (kind: string, reason: string, place?: number) => heldText(run({ held: { kind, machine: 'hp', reason, place } }))
    expect(says('blocked', 'Blocked by COM-12 in Linear')).toEqual({
      reason: 'Blocked by COM-12 in Linear',
      help: 'It starts by itself once that is completed or canceled. Yardbell looks every five minutes.',
      shape: 'says',
      next: false,
      anyway: true
    })
    expect(says('plan_limit', 'Waits for the Claude plan: 94% of the weekly limit is used. Resets Mon 09:00')).toMatchObject({
      help: 'It starts by itself once the plan has room again. Runs that have started go on.',
      next: false,
      anyway: true
    })
    expect(says('offline', 'hp is offline', 1)).toMatchObject({
      help: 'It starts by itself once hp is back.',
      next: false,
      anyway: false
    })
    const third = says('in_line', '3rd in line on hp: 2 of 2 places are in use', 3)
    expect(third).toMatchObject({ shape: 'says', next: true, anyway: false })
    expect(third?.help).toContain('by their priority in Linear')
    expect(says('in_line', '1st in line on hp: 2 of 2 places are in use', 1)?.next).toBe(false)
  })

  it('lists chips for the ticket, pull request, draft, conversation and place', () => {
    const chips = runChips(
      run({
        subject: { ticket: { id: 'YB-1', url: 'https://t/1' }, pr: { number: 9, url: 'https://g/9', forge: 'gitlab' } },
        pull: { number: 4, url: 'https://p/4' },
        conversation: 'c1',
        place: { machine: 'hp', branch: 'b' }
      })
    )
    expect(chips).toEqual([
      { kind: 'ticket', label: 'YB-1', url: 'https://t/1' },
      { kind: 'pr', label: '!9', url: 'https://g/9' },
      { kind: 'draft', label: 'Draft #4', url: 'https://p/4' },
      { kind: 'conversation', label: 'Conversation', id: 'c1' },
      { kind: 'place', label: 'hp · b' }
    ])
  })

  it('folds a report longer than three lines after two', () => {
    expect(reportParts('a\nb\nc')).toEqual({ head: 'a\nb\nc', rest: '' })
    expect(reportParts('a\nb\nc\nd')).toEqual({ head: 'a\nb', rest: 'c\nd' })
  })

  it('words history entries as the web does', () => {
    const rows = historyRows(
      run({
        state: 'waiting',
        history: [
          { at: '1', note: 'started by you' },
          { at: '2', step: 'plan', outcome: 'pass' },
          { at: '3', step: 'build', outcome: 'fail', note: 'tests failed' },
          { at: '4', step: 'plan' },
          { at: '5', step: 'build' }
        ]
      }),
      def
    )
    expect(rows.map((r) => [r.tone, r.name, r.word, r.note])).toEqual([
      ['run', 'Run', 'started by you', ''],
      ['ok', 'Plan', 'passed', ''],
      ['fail', 'Build', 'failed', 'tests failed'],
      ['step', 'Plan', 'ended without a result', ''],
      ['step', 'Build', 'waiting for you', '']
    ])
    const paused = historyRows(run({ history: [{ at: '1', step: 'build', outcome: 'needs_you', note: 'Waits for COM-123', paused: true }] }), def)
    expect(paused).toEqual([{ at: '1', tone: 'step', name: 'Build', word: 'waits for COM-123', note: '' }])
    expect(historyRows(run({ history: [{ at: '1', step: 'plan', outcome: 'pass' }, { at: '2', step: 'build' }] }), def, 'plan')).toEqual([{ at: '1', tone: 'ok', name: '', word: 'passed', note: '' }])
  })

  it('lists the facts a step has', () => {
    const r = run({ steps: { plan: { outcome: 'pass', started: '2026-11-28T10:00:00Z', ended: '2026-11-28T10:05:00Z', runs: 2, machine: 'hp', session: 'plan-1' } } })
    const facts = stepFacts(r, def.steps[1], { note: '', cls: 'done' })
    expect(facts.map((f) => f.name)).toEqual(['Outcome', 'Last started', 'Last ended', 'Took', 'Ran', 'Machine'])
    expect(facts.find((f) => f.name === 'Took')?.value).toBe('5 min')
    expect(facts.find((f) => f.name === 'Ran')?.value).toBe('2 times')
    expect(stepFacts(r, def.steps[2], { note: '', cls: '' })).toEqual([])
  })

  const shape = (items: Parameters<typeof transcriptParts>[0]) =>
    transcriptParts(items).map((p) => (p.kind === 'tools' ? p.list.map((t) => t.name).join('+') : p.kind === 'tool' ? `alone ${p.name}` : p.kind))

  it('folds calls that follow each other, but not one that failed', () => {
    expect(
      shape([
        { kind: 'prompt', text: 'go' },
        { kind: 'tool', name: 'a', result: 'x' },
        { kind: 'tool', name: 'b', result: 'x' },
        { kind: 'tool', name: 'bad', result: 'no', failed: true },
        { kind: 'tool', name: 'c', result: 'x' },
        { kind: 'agent', text: 'done' }
      ])
    ).toEqual(['prompt', 'a+b', 'alone bad', 'c', 'agent'])
  })

  it('shows a last call that never came back on its own', () => {
    expect(shape([{ kind: 'tool', name: 'a', result: 'x' }, { kind: 'tool', name: 'b' }, { kind: 'tool', name: 'stuck' }])).toEqual(['a+b', 'alone stuck'])
  })

  it('shows the end of the log of a step that did not pass', () => {
    const parts = transcriptParts(Array.from({ length: 30 }, (_, n) => ({ kind: 'agent' as const, text: `${n}` })))
    const failed = logTail(parts, { outcome: 'fail' }, false)
    expect(failed.earlier).toBe(18)
    expect(failed.shown.at(-1)).toEqual(parts.at(-1))
    expect(logTail(parts, { outcome: 'fail' }, true)).toEqual({ shown: parts, earlier: 0 })
    expect(logTail(parts, { outcome: 'pass' }, false).earlier).toBe(0)
    expect(logTail(parts.slice(0, 3), { outcome: 'fail' }, false).earlier).toBe(0)
  })

  it('keeps the folder, the session and the commit apart from the facts', () => {
    const r = run({ steps: { plan: { outcome: 'pass', machine: 'hp', path: '/r/app', session: 'plan-1', pin: { head: 'abcdef1234567', changes: true } } } })
    expect(stepFacts(r, def.steps[1], { note: '', cls: 'done' }).map((f) => f.name)).toEqual(['Outcome', 'Machine'])
    expect(stepWhere(r, def.steps[1])).toEqual([
      { name: 'Folder', value: '/r/app', mono: true },
      { name: 'Session', value: 'plan-1', mono: true },
      { name: 'Commit', value: 'abcdef1 with uncommitted changes', mono: true }
    ])
  })
})

describe('what a step shows in the list', () => {
  const at = { started: '2026-11-28T10:00:00Z', ended: '2026-11-28T10:05:00Z' }
  const line = (fields: Partial<Run>, id = 'build') => stepLine(run(fields), def.steps.find((s) => s.id === id)!)

  it('is one line for a step that passed', () => {
    expect(line({ steps: { build: { ...at, outcome: 'pass', runs: 2, report: 'Fixed it.\nMore words.' } } })).toEqual({ note: '5 min · 2 runs', text: 'Fixed it.', short: true })
    expect(line({ steps: { build: { ...at, outcome: 'pass', report: '' } } }).note).toBe('5 min · no report')
  })

  it('is everything it said for a step that did not', () => {
    expect(line({ steps: { build: { ...at, outcome: 'fail', report: 'Two specs fail.\nBoth in export.' } } })).toEqual({ note: 'failed', text: 'Two specs fail.\nBoth in export.', short: false })
  })

  it('leaves the words to the final report once there is one', () => {
    expect(line({ state: 'done', report: 'All good.', steps: { build: { ...at, outcome: 'pass', report: 'Fixed it.' } } }).text).toBe('')
  })
})

describe('the card', () => {
  const said = (text: string, step = 'Build') => ({ step, text })
  const card = (fields: Partial<Card>): Card => ({ open: true, says_check: true, check: [], changes: [], tested: [], left: [], ...fields })

  it('keeps its order and leaves out what nobody said', () => {
    const parts = cardParts(card({ left: [said('the app')], check: [said('the total')], tested: [said('by hand')], changes: [said('a button')] }))
    expect(parts.map((p) => p.title)).toEqual(['Your part', 'What changes', 'Tested', 'Not done'])
    expect(cardParts(card({ check: [said('the total')] })).map((p) => p.id)).toEqual(['check'])
  })

  it('tells nothing to check from nobody saying so', () => {
    expect(cardParts(card({}))[0]).toMatchObject({ lines: [], note: 'Nothing to check.', warn: false })
    expect(cardParts(card({ says_check: false }))[0]).toMatchObject({ lines: [], note: 'The report does not say what to check.', warn: true })
  })

  it('has no part for the person once nothing is left to decide', () => {
    expect(cardParts(card({ open: false, says_check: true, changes: [said('a button')] })).map((p) => p.id)).toEqual(['changes'])
    expect(cardParts(card({ open: false, check: [said('the total')] })).map((p) => p.id)).toEqual(['check'])
  })

  it('names the steps only when more than one spoke', () => {
    expect(cardParts(card({ check: [said('the total')] }))[0].lines).toEqual([{ text: 'the total', step: '' }])
    expect(cardParts(card({ check: [said('the total'), said('the label', 'QA')] }))[0].lines.map((l) => l.step)).toEqual(['Build', 'QA'])
  })

  it('folds the final report only under a card that says something', () => {
    const run = (c?: Card) => ({ report: 'All good.', card: c }) as unknown as Run
    expect(reportFolds(run())).toBe(false)
    expect(reportFolds(run(card({})))).toBe(false)
    expect(reportFolds(run(card({ left: [said('the app')] })))).toBe(true)
  })

  it('reads what one step said the same way', () => {
    const parts = cardParts(stepCard({ changes: 'a button', check: [], left: ['the app'] }))
    expect(parts.map((p) => [p.id, p.note, p.lines.map((l) => l.text)])).toEqual([
      ['check', 'Nothing to check.', []],
      ['changes', '', ['a button']],
      ['left', '', ['the app']]
    ])
    expect(cardParts(stepCard({ tested: 'by hand' })).map((p) => p.id)).toEqual(['tested'])
  })

  it('lists the follow-ups that one step noticed', () => {
    const parts = cardParts(stepCard({ left: ['the app'], followups: ['rename the helper', 'urgent: the key is in the log'] }))
    expect(parts.map((p) => [p.title, p.lines.map((l) => l.text)])).toEqual([
      ['Not done', ['the app']],
      ['Follow-ups', ['rename the helper', 'urgent: the key is in the log']]
    ])
  })

  it('words the pull request the way the web does', () => {
    const p = { forge: 'github', number: 7, url: 'u', title: 'T', state: 'open', draft: false, review: 'none', ci: 'passing' }
    expect(pullWords({ ...p, risk: { level: 'low', reasons: [] } })).toEqual({ ref: '#7', word: 'CI passing', tone: 'ok', risk: 'low risk', riskTone: '', why: '' })
    expect(pullWords({ ...p, forge: 'gitlab', ci: 'failing', risk: { level: 'high', reasons: ['Touches migrations', 'More than 600 lines'] } })).toEqual({
      ref: '!7',
      word: 'CI failing',
      tone: 'bad',
      risk: 'high risk',
      riskTone: 'bad',
      why: 'Touches migrations. More than 600 lines'
    })
    expect(pullWords({ ...p, state: 'merged', risk: { level: 'high', reasons: ['x'] } })).toMatchObject({ word: 'merged', risk: '', why: '' })
    expect(pullWords({ ...p, risk_why: 'no access' })).toMatchObject({ risk: 'risk unknown' })
  })
})

describe('confirms', () => {
  it('uses the web wording for delete, clear and stop session', () => {
    const r = run({ state: 'done', sessions_left: [{ name: 'impl-1', machine: 'hp' }] })
    const del = deleteRunConfirm(r)
    expect(del.title).toBe('Delete this run?')
    expect(del.body).toMatch(/^Its record goes: the step results, reports and history shown here\.\nBranches/)
    expect(del.body).toContain('impl-1 on hp')
    expect(clearEndedConfirm([r]).title).toBe('Delete 1 finished run?')
    expect(clearEndedConfirm([r, r]).body).toMatch(/^Their records go/)
    expect(stopSessionConfirm({ name: 's', current: true })).toEqual({ title: 'Stop s?', body: 'The agent in it stops. The step then waits for you.', confirm: 'Stop session' })
    expect(stopSessionConfirm({ name: 's' }).body).toBe('The agent in it stops.')
  })

  it('says drop for a waiting run and stop for a live one', () => {
    expect(dropConfirm({ state: 'waiting' }).confirm).toBe('Drop')
    expect(dropConfirm({ state: 'running' }).title).toBe('Stop this run?')
  })
})

describe('run now', () => {
  it('asks for what the trigger needs', () => {
    expect(runNowForm('schedule').kind).toBe('none')
    expect(runNowForm('webhook')).toEqual({ kind: 'none', message: 'Starts one run with no item.' })
    expect(runNowForm('manual')).toMatchObject({ kind: 'items', required: false, diagrams: true })
    expect(runNowForm('linear')).toMatchObject({ label: 'Ticket ids', required: true, tickets: true })
    expect(runNowForm('connector')).toMatchObject({ label: 'Item ids or links' })
    expect(runNowForm('gitlab_reviewer')).toMatchObject({ label: 'Merge or pull request links', required: true })
  })

  it('needs items only when the trigger needs them', () => {
    expect(canStart(runNowForm('linear'), ' ')).toBe(false)
    expect(canStart(runNowForm('linear'), 'YB-1')).toBe(true)
    expect(canStart(runNowForm('manual'), '')).toBe(true)
    expect(canStart(runNowForm('schedule'), '')).toBe(true)
  })

  it('splits tickets from links and adds a diagram', () => {
    expect(runStartBody('schedule', 'x', null)).toEqual({})
    expect(runStartBody('linear', 'YB-1, https://github.com/a/b/pull/2', null)).toEqual({ tickets: ['YB-1'], prs: ['https://github.com/a/b/pull/2'] })
    const diagram = { machine: 'hp', folder: 'app', dir: 'login-flow-20261101-101010' }
    expect(runStartBody('manual', '', diagram)).toEqual({ tickets: [], prs: [], diagram })
    expect(diagramLabel(diagram)).toBe('login flow, app on hp')
  })

  it('adds a picked ticket once', () => {
    expect(addItem('', 'YB-1')).toBe('YB-1')
    expect(addItem('YB-1, YB-2', 'YB-3')).toBe('YB-1 YB-2 YB-3')
    expect(addItem('yb-1', 'YB-1')).toBe('yb-1')
  })
})

describe('cache updates after an action', () => {
  it('keeps the live fields the action reply leaves out', () => {
    const now = run({ state: 'waiting', terminals: [{ name: 't', machine: 'hp', label: 'T' }], tokens_used: 9 })
    const merged = mergeRun(now, run({ state: 'running' }))
    expect(merged.state).toBe('running')
    expect(merged.terminals).toHaveLength(1)
    expect(merged.tokens_used).toBe(9)
    expect(mergeRun(undefined, now)).toBe(now)
  })

  it('puts the saved definition in the list', () => {
    const list = { pipelines: [{ definition: def, runs: {} }, { definition: { ...def, id: 'q' }, runs: {} }], templates: [], settings: {}, machines: [], agents: [], default_agent: '', mcp_servers: [], gitlab_hosts: [], connectors: [] }
    const next = withDefinition(list, { ...def, enabled: false })
    expect(next?.pipelines.map((p) => p.definition.enabled)).toEqual([false, true])
    expect(withDefinition(undefined, def)).toBeUndefined()
  })
})
