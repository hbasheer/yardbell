import type { FollowUpList } from '../followups/api'
import { countItems, type FollowUpGroup } from '../followups/model'
import type { Proposal } from './api'
import type { ServerState } from '../state/views'

export type InboxTab = 'all' | 'waiting' | 'followups' | 'decided'

export type InboxSection =
  | { key: 'waiting' | 'decided'; title: string; count: number; proposals: Proposal[] }
  | { key: 'followups' | 'settled'; title: string; count: number; groups: FollowUpGroup[] }

export type InboxCounts = { waiting: number; followups: number; decided: number }

export type InboxRow = { serverId: string; machine: string; waiting: number; followUps: number }

const isWaiting = (proposal: Proposal) => proposal.status === 'pending'

export function countsOf(proposals: Proposal[], followUps: FollowUpList): InboxCounts {
  const waiting = proposals.filter(isWaiting).length
  return { waiting, followups: countItems(followUps.open), decided: proposals.length - waiting + countItems(followUps.decided) }
}

export function sectionsFor(proposals: Proposal[], followUps: FollowUpList, tab: InboxTab): InboxSection[] {
  const waiting = proposals.filter(isWaiting)
  const decided = proposals.filter((proposal) => !isWaiting(proposal))
  const { open, decided: settled } = followUps
  const sections: [InboxTab, InboxSection][] = [
    ['waiting', { key: 'waiting', title: 'Waiting for you', count: waiting.length, proposals: waiting }],
    ['followups', { key: 'followups', title: 'Follow-ups', count: countItems(open), groups: open }],
    ['decided', { key: 'decided', title: 'Decided', count: decided.length, proposals: decided }],
    ['decided', { key: 'settled', title: 'Decided follow-ups', count: countItems(settled), groups: settled }]
  ]
  return sections.filter(([on, section]) => section.count > 0 && (tab === 'all' || tab === on)).map(([, section]) => section)
}

export function emptyCopy(tab: InboxTab): { title: string; message?: string } {
  if (tab === 'waiting') return { title: 'Nothing waits for you.' }
  if (tab === 'decided') return { title: 'Nothing decided yet.' }
  if (tab === 'followups') return { title: 'No follow-ups.', message: 'Work that agents noticed but did not do lands here when their own work is over.' }
  return { title: 'Nothing waits for you.', message: 'Changes that MCP clients ask for land here, and work that agents noticed but did not do.' }
}

export function deleteCopy(proposal: Proposal): { title: string; message?: string } {
  if (proposal.status === 'pending') {
    return { title: 'Delete this proposal?', message: 'It has not run, and it will not.' }
  }
  return { title: 'Delete this proposal?' }
}

export function deleteFollowUpsCopy(count: number): { title: string; message: string } {
  if (count === 1) return { title: 'Delete this follow-up?', message: 'It will not come back, even if the agent lists it again.' }
  return { title: `Delete ${count} follow-ups?`, message: 'They will not come back, even if the agent lists them again.' }
}

// One Clear takes both decided lists, so it sits on the first of them.
export function clearsOn(sections: InboxSection[]): 'decided' | 'settled' | null {
  if (sections.some((section) => section.key === 'decided')) return 'decided'
  return sections.some((section) => section.key === 'settled') ? 'settled' : null
}

// A server with a Now row shows there what waits, so its Inbox row is only for follow-ups.
export function inboxRows(servers: ServerState[]): InboxRow[] {
  return servers.flatMap(({ server, state }) => {
    const waiting = state?.now === undefined ? (state?.proposals ?? 0) : 0
    const followUps = state?.follow_ups ?? 0
    return waiting + followUps > 0 ? [{ serverId: server.id, machine: server.machine, waiting, followUps }] : []
  })
}

// An urgent follow-up is counted with the proposals that wait, so with both the first number is not only proposals.
function inboxRowText({ waiting, followUps }: InboxRow): string {
  const noticed = followUps === 1 ? '1 follow-up' : `${followUps} follow-ups`
  if (!waiting) return `${noticed} to decide`
  if (followUps) return `${waiting} ${waiting === 1 ? 'waits' : 'wait'} for you, ${noticed}`
  return waiting === 1 ? '1 proposal waits for you' : `${waiting} proposals wait for you`
}

export function inboxRowSubtitle(row: InboxRow, serverCount: number): string {
  const text = inboxRowText(row)
  return serverCount > 1 ? `${text} · ${row.machine}` : text
}

export const inboxHref = (serverId: string) => `/inbox/${encodeURIComponent(serverId)}`
