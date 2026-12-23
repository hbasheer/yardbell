import type { DispatchEvent } from '../dispatch/types'

export type Choice = 'now' | 'ticket' | 'later' | 'drop' | 'todo'

export type Made = { id: string; url: string }

export type FollowUp = {
  id: string
  text: string
  urgent: boolean
  choice: Choice | null
  busy: boolean
  made?: Made
  note?: string
}

export type FollowUpGroup = {
  from:
    | { kind: 'run'; run: string; pipeline: string; name: string }
    | { kind: 'session'; conversation: string; machine: string; name: string; since: string }
  work: { label?: string; ticket?: string; ticket_url?: string; branch?: string; pull?: string }
  now: boolean
  there: boolean
  items: FollowUp[]
}

// One kept for later is decided on its card, and still waits in the list.
export const waits = (item: FollowUp, inList: boolean) => !item.busy && (item.choice === null || (inList && item.choice === 'later'))

export const offersTodo = (group: FollowUpGroup, inList: boolean) => inList && group.items.some((item) => waits(item, true) && item.choice === 'later')

export function keptOnly(group: FollowUpGroup, ids: string[]): boolean {
  const kept = (id: string) => group.items.some((item) => item.id === id && item.choice === 'later')
  return ids.length > 0 && ids.every(kept)
}

export function chosenOf(group: FollowUpGroup, ticked: string[], inList: boolean): string[] {
  const left = group.items.filter((item) => waits(item, inList)).map((item) => item.id)
  return left.length === 1 ? left : left.filter((id) => ticked.includes(id))
}

// One on its way is sent or made anyway, so a Delete leaves it out.
export function deletableOf(group: FollowUpGroup, ticked: string[]): string[] {
  const free = group.items.filter((item) => !item.busy).map((item) => item.id)
  const picked = free.filter((id) => ticked.includes(id))
  return picked.length ? picked : free
}

export const countItems = (groups: FollowUpGroup[]) => groups.reduce((count, group) => count + group.items.length, 0)

type Session = { machine?: string; name?: string }

// A session can have several cards, and its follow-ups are on the newest of them.
export function groupOnCard(events: DispatchEvent[], groups: FollowUpGroup[], index: number, { machine, name }: Session): FollowUpGroup | undefined {
  const is = (x: Session) => x.machine === machine && x.name === name
  const group = groups.find(({ from }) => from.kind === 'session' && is(from))
  if (!group) return undefined
  const tells = (event: DispatchEvent) => (event.role === 'session' && is(event)) || (event.role === 'results' && event.children.some(is))
  const newest = events.reduce((at, event, i) => (tells(event) ? i : at), -1)
  return newest === index ? group : undefined
}

export function outcomeOf(item: FollowUp): string {
  if (item.busy) return item.choice === 'ticket' ? 'Making the ticket' : item.choice === 'todo' ? 'Adding to To do' : 'Sending'
  if (item.choice === 'now') return 'In this change'
  if (item.choice === 'later') return 'Kept for later'
  if (item.choice === 'todo') return 'Moved to To do'
  if (item.choice === 'ticket') return item.made?.id ?? 'Linear ticket'
  return 'Dropped'
}

export function saidAfter(group: FollowUpGroup, choice: Choice, made: Made[], added: string[] = []): string {
  if (choice === 'ticket') return `Made ${made.map((m) => m.id).join(', ')}.`
  if (choice === 'todo') return `Added ${added.join(', ')} to To do.`
  if (choice !== 'now') return ''
  return group.from.kind === 'run' ? 'The run goes back to its agent. You approve the new result.' : `Sent to ${group.from.name}.`
}

export type Origin = { title: string; where: string; href: string | null }

export function originOf({ from, work, there }: FollowUpGroup, serverId: string): Origin {
  const server = encodeURIComponent(serverId)
  if (from.kind === 'run') {
    const href = `/pipelines/${server}/run/${encodeURIComponent(from.run)}?p=${encodeURIComponent(from.pipeline)}`
    return { title: work.label || from.name, where: `Run of ${from.name}`, href: there ? href : null }
  }
  const href = `/dispatch/${server}/${encodeURIComponent(from.conversation)}`
  return { title: from.name, where: `Session on ${from.machine}${work.label ? `, ${work.label}` : ''}`, href: there ? href : null }
}
