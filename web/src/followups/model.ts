export type Choice = 'now' | 'ticket' | 'later' | 'drop' | 'todo'
export type FollowUp = {
  id: string
  text: string
  urgent: boolean
  choice: Choice | null
  busy: boolean
  made?: { id: string; url: string }
  note?: string
}
export type Team = { id: string; name: string }
export type FollowUpGroup = {
  from: { kind: 'run'; run: string; pipeline: string; name: string } | { kind: 'session'; conversation: string; machine: string; name: string; since: string }
  now: boolean
  items: FollowUp[]
}

type Shown = { role: string; machine?: string; name?: string; children?: { machine?: string; name?: string }[] }

export const waits = (item: FollowUp) => !item.busy && item.choice === null

// A session can have several cards, and its follow-ups are on the newest of them.
export function newestCard(events: Shown[], group: FollowUpGroup) {
  const { from } = group
  if (from.kind !== 'session') return -1
  const is = (x: { machine?: string; name?: string }) => x.machine === from.machine && x.name === from.name
  const tells = (e: Shown) => (e.role === 'session' && is(e)) || (e.role === 'results' && e.children?.some(is))
  return events.reduce((newest, e, i) => (tells(e) ? i : newest), -1)
}
