const at = (minutes) => new Date(Date.now() - minutes * 60_000).toISOString()
const HEAD = '0f3c9a1b7de24c5f8a90b1c2d3e4f5a6b7c8d9e0'

const pull = (number, title, ci = 'passing') => ({
  forge: 'github', number, url: `https://github.com/acme/yardbell/pull/${number}`, title, state: 'open', draft: false, review: 'none', ci, failed: [], head: HEAD, base: 'main', mergeable: 'mergeable'
})

const FOUND = {
  verdict: 'changes',
  summary: 'The login works on a phone, but an old link still opens the account.',
  change: { problem: 'Nobody could log in on a phone.', now: 'The link works at every width.', how: 'The address is kept with the link.' },
  findings: [
    { severity: 'high', place: 'src/login.js:42', title: 'An old link signs in', problem: 'The expiry is read after the session is made.', fix: 'Read it first.', text: 'An old link signs in.' },
    { severity: 'medium', place: 'src/login.js:50', text: 'Nothing tests a link with capitals.' },
    { severity: 'low', place: 'docs/login.md:3', text: 'The note names the old setting.' }
  ]
}

const review = (id, branch, stage, more = {}) => ({
  id, machine: 'hp', name: 'yardbell-1', path: `/home/dev/Projects/${branch}`, branch, ticket: '-', stage, fresh: false, separate: false, by_itself: false,
  asked: at(30), started: at(28), done: at(20), note: '', standing: 'same', pin: { head: HEAD, top: '', changes: '' }, ...more
})

const row = (branch, ticket, more = {}) => ({
  machine: 'hp', path: `/home/dev/Projects/${branch}`, folder: 'yardbell', branch, ticket, there: true, pull: null,
  sessions: [{ name: 'yardbell-1', agent: 'claude', activity: 'idle' }], reviews: [], ...more
})

let rows = [
  row('yb-180-resume-import', 'YB-180', {
    pull: pull(418, 'Resume an import that was cut off'),
    reviews: [review('offered1', 'yb-180-resume-import', 'offered', { by_itself: true }), review('clean1', 'yb-180-resume-import', 'done', { report: { verdict: 'ready', findings: [] }, done: at(1600) })]
  }),
  row('yb-214-login-link', 'YB-214', {
    pull: pull(412, 'Keep the login link on a phone', 'failing'),
    reviews: [review('found1', 'yb-214-login-link', 'done', { report: FOUND }), review('older1', 'yb-214-login-link', 'done', { report: { ...FOUND, findings: FOUND.findings.slice(1) }, done: at(900) })]
  }),
  row('yb-221-dark-mode', 'YB-221', { reviews: [review('reading1', 'yb-221-dark-mode', 'reading')] }),
  row('yb-230-share-sheet', 'YB-230'),
  row('yb-90-old-login', 'YB-90', { there: false, sessions: [], reviews: [review('gone1', 'yb-90-old-login', 'done', { report: { verdict: 'ready', summary: 'It does what it should.', findings: [] } })] })
]

export const reviewsWaiting = () => rows.filter((r) => r.there && (r.reviews[0]?.stage === 'offered' || (r.reviews[0]?.report?.verdict === 'changes' && !r.reviews[0].sent))).length

async function bodyOf(req) {
  let text = ''
  for await (const part of req) text += part
  return text ? JSON.parse(text) : {}
}

export async function reviewsApi(req, res, path, { json }) {
  if (path === '/api/reviews' && req.method === 'GET') return json(res, 200, { rows, stopped: false })
  if (path === '/api/reviews') {
    const asked = await bodyOf(req)
    const found = rows.find((r) => (asked.path ? r.path === asked.path : r.sessions.some((s) => s.name === asked.name))) ?? rows[3]
    if (found.reviews[0]?.stage === 'offered') found.reviews.shift()
    found.reviews.unshift(review(`asked${Date.now()}`, found.branch, 'waiting'))
    return json(res, 200, found.reviews[0])
  }
  const [, id, what] = path.match(/^\/api\/reviews\/([^/]+)\/(cancel|fix)$/) ?? []
  const of = rows.find((r) => r.reviews.some((x) => x.id === id))
  if (!of) return json(res, 404, { error: 'no such review' })
  if (what === 'cancel') of.reviews = of.reviews.filter((r) => r.id !== id)
  else of.reviews.find((r) => r.id === id).sent = { at: at(0), to: 'yardbell-1', findings: (await bodyOf(req)).findings }
  return json(res, 200, { ok: true })
}
