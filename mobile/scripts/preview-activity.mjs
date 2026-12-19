const at = (minutes) => new Date(Date.now() - minutes * 60_000).toISOString()
const DAY = 24 * 60
const HEAD = '0f3c9a1b7de24c5f8a90b1c2d3e4f5a6b7c8d9e0'

const pull = (number, title, repo = 'acme/yardbell', forge = 'github') => ({
  forge,
  number,
  url: forge === 'gitlab' ? `https://gitlab.com/${repo}/-/merge_requests/${number}` : `https://github.com/${repo}/pull/${number}`,
  title,
  repo
})

const LOG = [
  [4, { who: 'pipeline', what: 'run.waiting', text: '"Ticket to pull request" for YB-180 waits for your approval', run: 'run-approval', pipeline: 'ticket-to-pr', why: 'wait_step' }],
  [9, { who: 'you', what: 'pull.merged', text: 'Merged pull request #398 in acme/yardbell', pull: pull(398, 'Revoke closes sockets'), commit: HEAD, risk: 'low', how: 'one_tap', machine: 'hp' }],
  [31, { who: 'you', what: 'step.approved', text: 'Approved a new session with Claude Code in feedgest on hp', outside: 'Find out why the import takes twice as long since Tuesday and fix it', conversation: 'needs-you', machine: 'hp' }],
  [44, { who: 'trigger', what: 'trigger.fired', text: 'The trigger "Morning summary": started Claude Code in notes on hp' }],
  [52, { who: 'yardbell', what: 'session.idle', text: 'feedgest-4 went idle on hp', machine: 'hp', session: 'feedgest-4', quiet: true }],
  [63, { who: 'yardbell', what: 'message.sent', text: 'Sent the failing checks to yardbell-1 on hp', machine: 'hp', session: 'yardbell-1', count: 3, since: at(96) }],
  [DAY + 70, { who: 'outside tool', from: 'GitHub', what: 'pull.merged', text: 'Pull request #77 in acme/feedgest was merged on GitHub', pull: pull(77, 'Dedup imports', 'acme/feedgest'), commit: HEAD, how: 'forge', risk: 'medium' }],
  [DAY + 130, { who: 'you', what: 'run.approved', text: 'Approved "Ticket to pull request" for YB-176', run: 'run-done', pipeline: 'ticket-to-pr', commit: HEAD, risk: 'high', how: 'card', read: 94, pull: pull(391, 'New sign-in page') }],
  [DAY + 200, { who: 'you', what: 'settings.changed', text: 'Changed the settings of Dispatch: when it asks', area: 'dispatch' }],
  [DAY + 260, { who: 'you', what: 'stop.off', text: 'Resumed after the emergency stop' }],
  [DAY + 290, { who: 'you', what: 'stop.on', text: 'Pressed the emergency stop: 2 sessions ended' }],
  [3 * DAY, { who: 'dispatch', what: 'step.failed', text: 'It failed: a message to eitjar-6 on hp', outside: 'no server running on /tmp/tmux-1000/default', conversation: 'needs-you', machine: 'hp' }]
].map(([minutes, entry], index) => ({ count: 1, since: at(minutes), ...entry, id: `2026-12:${10_000 - index}`, at: at(minutes) }))

const SHIPPED = [
  [9, pull(398, 'Revoke closes sockets'), 'A phone that is signed out loses its live view at once.', ''],
  [40, pull(402, 'Keep the sidebar width'), '', ''],
  [75, pull(80, 'Share sheet', 'acme/feedgest'), 'Feeds can be shared to other apps from the list.', 'v2.8.0'],
  [DAY + 70, pull(77, 'Dedup imports', 'acme/feedgest'), 'An import that runs twice no longer shows every entry twice.', 'v2.7.3'],
  [2 * DAY + 15, pull(2210, 'Fix webhook dedup', 'acme/commslayer', 'gitlab'), 'A webhook that arrives twice creates one ticket.', '']
].map(([minutes, p, says, release]) => ({
  ...p,
  merged: at(minutes),
  says,
  who: 'you',
  how: 'one_tap',
  risk: 'low',
  commit: HEAD,
  release,
  release_url: release && `https://github.com/${p.repo}/releases/tag/${release}`
}))

const OLDER = [[8 * DAY, pull(371, 'Show the pull request on the board'), 'Each session shows its pull request.', 'v0.11.100']].map(([minutes, p, says, release]) => ({
  ...SHIPPED[0],
  ...p,
  merged: at(minutes),
  says,
  release,
  release_url: `https://github.com/${p.repo}/releases/tag/${release}`
}))

const NUMBERS = {
  numbers: [
    { id: 'merged', value: '14', label: 'pull requests merged', detail: '11 in Yardbell, 3 on GitHub or GitLab' },
    { id: 'until_approved', value: '38 min', label: 'from ready to approved', detail: 'median of 12 approvals' },
    { id: 'sent_back', value: '5', label: 'sent back after they were ready', detail: 'of 16 that were ready' },
    { id: 'answers', value: '4', label: 'times a run waited for your answer', detail: '' },
    { id: 'lost', value: '2', label: 'sessions got stuck or ended without a result', detail: 'of 31 that were started' },
    { id: 'repairs', value: '6', label: 'repairs sent to sessions', detail: '4 helped' }
  ],
  approvals: [
    { label: 'One tap', count: 8 },
    { label: 'After the card', count: 5 },
    { label: 'On GitHub or GitLab', count: 2 }
  ],
  followups: [
    { label: 'Done in the same change', count: 3 },
    { label: 'Made a ticket', count: 2 },
    { label: 'Dropped', count: 1 }
  ],
  begins: at(16 * DAY),
  suggestions: [
    {
      id: 'auto_merge',
      text: 'You merged 8 low-risk pull requests with one tap. Yardbell can merge such ones by itself when their checks passed and its own review found nothing.',
      setting: 'Settings, Integrations, Merge low-risk pull requests by themselves',
      href: '/settings#integrations'
    },
    {
      id: 'sent_back',
      text: "You sent back 5 of 16 changes that were ready. Write what you ask for again and again into the notes of that folder, or into the project's CLAUDE.md or AGENTS.md.",
      setting: 'Pipelines, Settings, QA notes per folder',
      href: '/pipeline?view=settings'
    }
  ]
}
const FEW = { ...NUMBERS, numbers: NUMBERS.numbers.slice(0, 1), approvals: NUMBERS.approvals.slice(0, 1), followups: [], begins: null, suggestions: [] }

const kinds = {
  pulls: (e) => e.pull || e.what.startsWith('pull.'),
  runs: (e) => e.run || /^(run|trigger)\./.test(e.what),
  sessions: (e) => /^(session|message)\./.test(e.what),
  decisions: (e) => /^(step|stop)\.|^run\.approved|^pull\.merged/.test(e.what),
  settings: (e) => e.what.startsWith('settings.')
}

function log(query) {
  const says = (e) => JSON.stringify(e).toLowerCase()
  const entries = LOG.filter(
    (e) =>
      (query.get('all') || !e.quiet) &&
      (!query.get('who') || e.who === query.get('who')) &&
      (!query.get('kind') || kinds[query.get('kind')]?.(e)) &&
      (!query.get('place') || says(e).includes(query.get('place').toLowerCase())) &&
      (!query.get('q') || says(e).includes(query.get('q').toLowerCase()))
  )
  return { entries, cursor: null, problem: null }
}

export function activityApi(req, res, { json }) {
  const url = new URL(req.url, 'http://x')
  const answers = {
    '/api/activity': () => log(url.searchParams),
    '/api/activity/places': () => ({ machines: ['hp', 'nas'], repositories: ['acme/commslayer', 'acme/feedgest', 'acme/yardbell'] }),
    '/api/activity/shipped': () => (url.searchParams.get('before') ? { pulls: OLDER, older: null } : { pulls: SHIPPED, older: at(7 * DAY) }),
    '/api/activity/numbers': () => (url.searchParams.get('days') === '7' ? FEW : NUMBERS)
  }
  const answer = answers[url.pathname]
  if (!answer) return false
  json(res, 200, answer())
  return true
}
