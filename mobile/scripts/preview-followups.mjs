const minutes = (n) => new Date(Date.now() - n * 60_000).toISOString()

const item = (id, text, fields) => ({ id, text, urgent: false, at: minutes(9), choice: null, decided: null, busy: false, ...fields })

const CHAT = 'followups0000001'
const session = (name) => ({ kind: 'session', conversation: CHAT, machine: 'hp', name, since: minutes(60) })

const ofRun = {
  from: { kind: 'run', run: 'run-follow-ups', pipeline: 'implement-my-tickets', name: 'Implement my tickets' },
  work: { label: 'YB-251 Show the branch in the session menu', ticket: 'YB-251', pull: 'https://github.com/acme/yardbell/pull/421' },
  now: true,
  there: true,
  items: [
    item('f1', 'The long press on a session row opens the menu twice on a slow phone', { urgent: true }),
    item('f2', '`SessionMenu` and `MachineMenu` share most of their code and could be one file'),
    item('f3', 'The README still names the old port 4200')
  ]
}

const ofSession = {
  from: session('yardbell-2'),
  work: { label: 'YB-214', ticket: 'YB-214' },
  now: true,
  there: true,
  items: [item('f4', 'The retry has no limit, so a broken webhook is tried for ever')]
}

const ofChild = {
  from: session('feedgest-2'),
  work: { label: 'the branch inl-90-search' },
  now: false,
  there: true,
  items: [item('f5', 'Two tests of the importer depend on their order'), item('f6', 'The importer logs the whole feed at every start')]
}

const over = {
  from: session('sama-1'),
  work: { label: 'the branch wip-audio' },
  now: false,
  there: false,
  items: [
    item('f7', 'The audio buffer is copied twice for each frame'),
    item('f8', 'The settings file is written at every start, also without a change', { choice: 'later', decided: minutes(30) })
  ]
}

const groups = [ofRun, ofSession, ofChild, over]

export const followUpRun = () => ({
  state: 'waiting',
  step: 'push',
  step_since: minutes(7),
  started: minutes(90),
  subject: { ticket: { id: 'YB-251', title: 'Show the branch in the session menu', url: 'https://linear.app/acme/issue/YB-251' } },
  waiting: { kind: 'wait_step', step: 'push', reason: 'Push and open the pull request waits for your approval' },
  steps: {
    plan: { outcome: 'pass', started: minutes(89), ended: minutes(85), runs: 1, report: 'Plan done.' },
    implement: {
      outcome: 'pass',
      started: minutes(84),
      ended: minutes(20),
      runs: 1,
      report: 'The menu shows the branch.',
      sections: { changes: 'The session menu shows the branch under the name.', followups: ofRun.items.map((i) => i.text) }
    }
  },
  card: {
    open: true,
    says_check: true,
    check: [{ step: 'Implement', text: 'The menu of a session shows its branch' }],
    changes: [{ step: 'Implement', text: 'The session menu shows the branch under the name.' }],
    tested: [{ step: 'Implement', text: 'By hand on Android, and 4 new tests' }],
    left: [],
    followups: ofRun
  }
})

export function followUpChat() {
  return {
    id: CHAT,
    title: 'Fix the webhook retry and tidy the importer.',
    followups: [ofSession, ofChild],
    events: [
      { role: 'user', text: 'Fix the webhook retry and tidy the importer.' },
      { role: 'session', machine: 'hp', name: 'yardbell-2', path: '/home/dev/Projects/yardbell', state: 'idle', screen: 'All 41 tests passed. The branch is pushed.' },
      {
        role: 'results',
        group: 'g3000001',
        title: 'Tidy the importer',
        gather: true,
        follow: false,
        at: minutes(5),
        children: [
          { label: 'feedgest', started: true, name: 'feedgest-2', machine: 'hp', branch: 'inl-90-search', state: 'ended', result: { status: 'done', summary: 'The importer is one file now.' } }
        ]
      }
    ]
  }
}

const undecided = (i) => i.choice === null
const some = (keep) =>
  groups.map((group) => ({ ...group, items: group.items.filter((i) => keep(i, group)) })).filter((group) => group.items.length)
const listed = (i, group) => i.choice === 'later' || (undecided(i) && (i.urgent || group === over))

export const followUpCounts = () => ({
  follow_ups: some(listed).reduce((n, group) => n + group.items.length, 0),
  urgent: groups.flatMap((group) => group.items).filter((i) => i.urgent && undecided(i)).length
})

function read(req) {
  return new Promise((resolve) => {
    let raw = ''
    req.on('data', (chunk) => (raw += chunk))
    req.on('end', () => resolve(JSON.parse(raw || '{}')))
  })
}

let tickets = 300

export async function followUpsApi(req, res, path, { json }) {
  if (path === '/api/follow-ups') {
    return json(res, 200, { open: some(listed), decided: some((i) => ['now', 'ticket', 'drop'].includes(i.choice)) })
  }
  const { ids, choice, team } = await read(req)
  const chosen = groups.flatMap((group) => group.items.filter((i) => ids.includes(i.id)).map((i) => ({ i, group })))
  if (path === '/api/follow-ups/undo') {
    for (const { i } of chosen) i.choice = null
    return json(res, 200, { ok: true })
  }
  if (choice === 'ticket' && !team && chosen.some(({ group }) => !group.work.ticket)) {
    return json(res, 200, { teams: [{ id: 't1', name: 'Yardbell' }, { id: 't2', name: 'Feedgest' }] })
  }
  const made = []
  for (const { i } of chosen) {
    i.choice = choice
    i.decided = minutes(0)
    if (choice !== 'ticket') continue
    i.made = { id: `YB-${++tickets}`, url: `https://linear.app/acme/issue/YB-${tickets}` }
    made.push(i.made)
  }
  json(res, 200, choice === 'ticket' ? { made } : { ok: true })
}
