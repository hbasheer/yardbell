import { useState } from 'react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Inline } from '@/lib/markdown'
import { api } from '@/pipelines/model'
import { waits, type Choice, type FollowUp, type FollowUpGroup, type Team } from './model'

type Reply = { teams?: Team[]; made?: { id: string; url: string }[] }

function Outcome({ item, undo, sending }: { item: FollowUp; undo: () => void; sending: boolean }) {
  if (item.busy) return <>{item.choice === 'ticket' ? 'Making the ticket' : item.choice === 'todo' ? 'Adding to To do' : 'Sending'}</>
  if (item.choice === 'now') return <>In this change</>
  if (item.choice === 'later') return <>Kept for later</>
  if (item.choice === 'todo') return <>Moved to To do</>
  if (item.choice === 'ticket')
    return item.made ? (
      <a href={item.made.url} target="_blank" rel="noopener" className="font-medium text-foreground underline underline-offset-2">
        {item.made.id}
      </a>
    ) : (
      <>Linear ticket</>
    )
  return (
    <>
      Dropped{' '}
      <button type="button" disabled={sending} onClick={undo} className="font-medium text-foreground underline underline-offset-2">
        Undo
      </button>
    </>
  )
}

function Words({ item }: { item: FollowUp }) {
  return (
    <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
      <Inline text={item.text} />
      {item.urgent && (
        <span className="ml-1.5 inline-flex h-[18px] items-center rounded-full border border-amber-500/35 bg-amber-500/10 px-1.5 align-middle text-[11px] font-medium text-amber-700 dark:text-amber-300">
          Urgent
        </span>
      )}
      {item.note && <small className="block text-xs text-muted-foreground">{item.note}</small>}
    </span>
  )
}

// Where a card goes once nothing in it waits, the Undo beside a dropped item goes with it.
export function FollowUps({ group, reload, leaves = false }: { group: FollowUpGroup; reload: () => Promise<unknown>; leaves?: boolean }) {
  const [ticked, setTicked] = useState<string[]>([])
  const [sending, setSending] = useState(false)
  const [question, setQuestion] = useState<{ ids: string[]; teams: Team[]; team: string } | null>(null)
  const run = group.from.kind === 'run'
  const left = group.items.filter(waits)
  const many = left.length > 1
  const chosen = many ? left.filter((i) => ticked.includes(i.id)) : left
  const ids = chosen.map((i) => i.id)

  const said = (choice: Choice, made: Reply['made']) => {
    if (choice === 'ticket') return `Made ${(made || []).map((m) => m.id).join(', ')}.`
    if (choice !== 'now') return ''
    return run ? 'The run goes back to its agent. You approve the new result.' : `Sent to ${group.from.name}.`
  }

  const decide = async (picked: string[], choice: Choice | 'undo', team?: string) => {
    setSending(true)
    try {
      if (choice === 'undo') {
        await api('POST', '/api/follow-ups/undo', { ids: picked })
      } else {
        const reply = await api<Reply>('POST', '/api/follow-ups/decide', { ids: picked, choice, ...(team ? { team } : {}) })
        setQuestion(reply.teams ? { ids: picked, teams: reply.teams, team: '' } : null)
        if (!reply.teams) {
          setTicked([])
          const message = said(choice, reply.made)
          if (message) toast(message)
          if (choice === 'drop' && leaves) toast('Dropped', { duration: 8000, action: { label: 'Undo', onClick: () => void decide(picked, 'undo') } })
        }
      }
    } catch (e) {
      toast.error((e as Error).message)
    }
    await reload()
    setSending(false)
  }

  const button = (choice: Choice, label: string, title: string, variant: 'outline' | 'ghost' = 'outline') => (
    <Button type="button" size="sm" variant={variant} data-choice={choice} title={title} disabled={sending || !ids.length} onClick={() => void decide(ids, choice)}>
      {label}
    </Button>
  )

  return (
    <div data-follow-ups className="grid gap-2.5 text-[13px] leading-relaxed">
      <ul className="grid gap-1.5">
        {group.items.map((item) => (
          <li key={item.id}>
            {!waits(item) ? (
              <div className="flex items-baseline gap-3 text-muted-foreground">
                <Words item={item} />
                <span className="shrink-0 text-xs">
                  <Outcome item={item} sending={sending} undo={() => void decide([item.id], 'undo')} />
                </span>
              </div>
            ) : many ? (
              <label className="flex cursor-pointer items-start gap-2">
                <input
                  type="checkbox"
                  className="mt-[3px] size-3.5 shrink-0 accent-foreground"
                  checked={ticked.includes(item.id)}
                  onChange={(e) => setTicked(e.target.checked ? [...ticked, item.id] : ticked.filter((id) => id !== item.id))}
                />
                <Words item={item} />
              </label>
            ) : (
              <Words item={item} />
            )}
          </li>
        ))}
      </ul>
      {question ? (
        <div className="grid gap-2 rounded-lg border border-border bg-muted/40 p-3">
          <label className="grid gap-1.5 font-medium">
            Which team gets {question.ids.length === 1 ? 'the ticket' : 'the tickets'}?
            <select
              value={question.team}
              onChange={(e) => setQuestion({ ...question, team: e.target.value })}
              className="h-8 w-full max-w-64 rounded-md border border-border bg-background px-2 text-[13px] font-normal"
            >
              <option value="">Choose a team</option>
              {question.teams.map((t) => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </select>
          </label>
          <p className="text-xs text-muted-foreground">Yardbell remembers it for work that has no ticket. You can change it in Settings.</p>
          <div className="flex flex-wrap gap-1.5">
            <Button type="button" size="sm" disabled={sending || !question.team} onClick={() => void decide(question.ids, 'ticket', question.team)}>
              {question.ids.length === 1 ? 'Make the ticket' : 'Make the tickets'}
            </Button>
            <Button type="button" size="sm" variant="ghost" onClick={() => setQuestion(null)}>
              Cancel
            </Button>
          </div>
        </div>
      ) : (
        left.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5">
            {group.now && button('now', 'Do it now', run ? 'The run goes back to the step that writes the code, and you approve the new result' : 'Sends it to this session, to do in the same change')}
            {button('ticket', ids.length > 1 ? `${ids.length} Linear tickets` : 'Linear ticket', 'Makes a ticket in Linear, which your team sees')}
            {button('later', 'Later', 'Keeps it in the list on the Proposals page')}
            {button('drop', 'Drop', 'Takes it away. You can undo that for a moment', 'ghost')}
            {many && (
              <button
                type="button"
                onClick={() => setTicked(chosen.length < left.length ? left.map((i) => i.id) : [])}
                className="ml-1 text-xs text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
              >
                {chosen.length < left.length ? 'Choose all' : 'Choose none'}
              </button>
            )}
          </div>
        )
      )}
    </div>
  )
}
