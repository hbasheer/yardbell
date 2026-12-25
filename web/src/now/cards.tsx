import { useState, type ReactNode } from 'react'
import { Bot, CircleCheck, CircleQuestionMark, CircleSlash, CircleX, ExternalLink, Flag, GitMerge, GitPullRequest, Hourglass, ListChecks, OctagonAlert, Rocket, Workflow, type LucideIcon } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { follow } from '@/dashboard/DashboardPage'
import { mergePull } from '@/dashboard/merge'
import { api, enc, ref } from '@/dashboard/model'
import { PullBadge, RiskChip } from '@/dashboard/PullMarks'
import { AddStep, DeploySteps } from '@/deploysteps/DeploySteps'
import { deployLine, type DeployList } from '@/deploysteps/model'
import { Lit } from '@/dispatch/DispatchPage'
import type { Legacy } from '@/dispatch/legacy'
import { optionLabel, readable } from '@/dispatch/model'
import { FollowUps } from '@/followups/FollowUps'
import { cn } from '@/lib/class-names'
import { askText } from '@/lib/confirm'
import { sessionBase } from '@/lib/mode'
import { ago, clock, postRun, tokens } from '@/pipelines/model'
import { HeldBox, WaitBox, type RunAct } from '@/pipelines/Runs'
import { askNotes, summaryLines, type AskDetail, type Card, type Item, type Kind, type Summary } from './model'

export type Acts = {
  busy: (card: Card) => boolean
  // stays: after Send back or Take over the pull request is still ready to merge, so the card is not put away.
  decide: (card: Card, work: () => Promise<unknown>, stays?: boolean) => Promise<boolean>
  reload: () => Promise<unknown>
  openSession: (machine: string, name: string) => void
}

const ASKS = 'bg-amber-500/15 text-amber-700 dark:text-amber-400'
const WRONG = 'bg-destructive/10 text-destructive'
const FINE = 'bg-emerald-500/10 text-emerald-700 dark:text-emerald-300'

const LOOK: Record<Kind, [LucideIcon, string]> = {
  ask: [Bot, ASKS],
  question: [CircleQuestionMark, ASKS],
  run: [Workflow, ASKS],
  step: [Workflow, ASKS],
  approval: [Workflow, ASKS],
  deploy: [Rocket, ASKS],
  stopped: [OctagonAlert, WRONG],
  stuck: [Hourglass, ASKS],
  pull: [GitPullRequest, WRONG],
  review: [ListChecks, ASKS],
  merge: [GitMerge, ASKS],
  ready: [GitMerge, FINE],
  proposal: [Workflow, ASKS],
  followup: [Flag, ASKS],
  ended: [CircleCheck, FINE]
}

const ENDED: Record<string, [LucideIcon, string]> = {
  done: [CircleCheck, FINE],
  failed: [CircleX, WRONG],
  dropped: [CircleSlash, 'bg-muted text-muted-foreground']
}

const inText = 'underline-offset-2 hover:text-foreground hover:underline'

function Frame({ card, title = card.title, about, foot, children }: { card: Card; title?: ReactNode; about?: ReactNode; foot?: ReactNode; children?: ReactNode }) {
  const [Icon, tone] = (card.ended && ENDED[card.ended.outcome]) || LOOK[card.kind]
  return (
    <article data-now={card.id} className={cn('min-w-0 overflow-hidden rounded-xl border border-border bg-card', !foot && 'pb-4')}>
      <header className="flex items-start gap-3 px-4 pt-3.5">
        <span className={cn('grid size-[30px] shrink-0 place-items-center rounded-lg', tone)}>
          <Icon className="size-4" />
        </span>
        <div className="grid min-w-0 flex-1 gap-0.5">
          <h3 className="text-[13.5px] leading-snug font-semibold wrap-anywhere">{title}</h3>
          {about && <p className="flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs text-muted-foreground">{about}</p>}
        </div>
        {card.since && (
          <time dateTime={card.since} title={`Since ${clock(card.since)}`} className="shrink-0 pt-0.5 text-xs text-muted-foreground tabular-nums">
            {ago(card.since)}
          </time>
        )}
      </header>
      {children && <div className="mt-3 mr-4 ml-[58px] grid gap-2.5 max-sm:ml-4">{children}</div>}
      {foot && <footer className="mt-3 flex flex-wrap items-center gap-1.5 border-t border-border/60 px-4 py-3">{foot}</footer>}
    </article>
  )
}

// What the terminal says is shown as the terminal shows it.
function Said({ card }: { card: Card }) {
  if (!card.text) return null
  if (card.kind === 'question' || card.kind === 'stopped')
    return <pre className="max-h-96 overflow-auto rounded-lg bg-muted/50 px-3 py-2 font-mono text-[11.5px] leading-relaxed wrap-anywhere whitespace-pre-wrap">{readable(card.text)}</pre>
  return <p className="text-[13px] leading-relaxed wrap-anywhere">{card.text}</p>
}

async function sendToAgent(card: Card) {
  const sent = await api('POST', `/dispatch/conversations/${enc(card.conversation)}/pulls`, { card: card.event })
  toast(sent.step?.status === 'pending' ? 'It waits for you under To approve.' : `Sent to ${card.name}.`)
}

async function merge(card: Card) {
  const pull = card.pull!
  const merged = await mergePull({ machine: card.machine, tmux: card.name, pull, number: card.kind === 'merge' ? pull.number : undefined })
  if (merged) toast(`Merged ${ref(pull)}`)
  return merged
}

function SummaryBox({ summary }: { summary: Summary }) {
  return (
    <div data-summary className="grid gap-1.5 rounded-lg bg-muted/50 px-3 py-2 text-[13px] leading-relaxed">
      <dl className="grid gap-1.5">
        {summaryLines(summary).map(([label, said]) => (
          <div key={label} className="wrap-anywhere whitespace-pre-line">
            <dt className="inline font-semibold">{label}: </dt>
            <dd className="inline">{said}</dd>
          </div>
        ))}
      </dl>
      <a href={`/dispatch?c=${enc(summary.conversation)}`} className={cn('justify-self-start text-xs text-muted-foreground', inText)}>
        Open the conversation
      </a>
    </div>
  )
}

const unsentLines = new Map<string, string>()

async function sendBack(summary: Summary, a: Acts, card: Card) {
  const line = await askText({
    title: 'Send it back to the AI?',
    body: 'What should it change? The AI goes on with your line.',
    confirm: 'Send back',
    value: unsentLines.get(summary.conversation) ?? '',
    max: 500
  })
  if (line === null || !line.trim()) return
  const sent = await a.decide(
    card,
    async () => {
      await api('POST', `/api/ai/work/${enc(summary.conversation)}/send-back`, { line: line.trim() })
      toast('Sent back to the AI.')
    },
    true
  )
  if (sent) unsentLines.delete(summary.conversation)
  else unsentLines.set(summary.conversation, line.trim())
}

function SummaryButtons({ card, summary, a }: { card: Card; summary?: Summary; a: Acts }) {
  if (!summary) return null
  const busy = a.busy(card)
  const takeOver = () =>
    a.decide(
      card,
      async () => {
        await api('POST', `${sessionBase(card.machine, card.name)}/take-over`, {})
        toast(`${card.name} is yours now.`)
      },
      true
    )
  return (
    <>
      <Button size="sm" variant="outline" disabled={busy} onClick={() => void sendBack(summary, a, card)}>
        Send back
      </Button>
      {card.name && (
        <Button size="sm" variant="outline" disabled={busy} onClick={() => void takeOver()}>
          Take over
        </Button>
      )}
    </>
  )
}

// A review that was opened has been read, so it stays away until a new one finishes.
function openReview(card: Card) {
  api('POST', '/api/now/hide', { id: card.id, state: card.state }).catch(() => {})
  follow(card.conversation ? `/dispatch?c=${enc(card.conversation)}` : '/ui/reviews')
}

function SessionCard({ card, summary, a }: { card: Card; summary?: Summary; a: Acts }) {
  const { kind, pull } = card
  const busy = a.busy(card)
  const answer = (key: string) => a.decide(card, () => api('POST', '/api/now/answer', { machine: card.machine, name: card.name, state: card.state, key }))
  const main: [string, () => void] | null =
    kind === 'review'
      ? ['Open the review', () => openReview(card)]
      : (kind === 'ready' || kind === 'merge') && card.name && pull
        ? ['Merge', () => a.decide(card, () => merge(card))]
        : kind === 'pull' && card.event !== undefined
          ? ['Send to the agent', () => a.decide(card, () => sendToAgent(card))]
          : null
  const opens = card.name && kind !== 'review'
  return (
    <Frame
      card={card}
      title={
        pull && kind !== 'review' ? (
          <a href={pull.url} target="_blank" rel="noopener" className="hover:underline">
            {card.title} <ExternalLink aria-hidden className="inline size-3 align-[-1px] text-muted-foreground" />
          </a>
        ) : undefined
      }
      about={
        <>
          <span>
            {card.name ? `${card.name} on` : 'On'} {card.machine}
          </span>
          {kind === 'review' && <PullBadge p={pull} />}
          <RiskChip p={pull} />
        </>
      }
      foot={
        <>
          {card.choices.map((c, i) => (
            <Button
              key={c.key}
              size="sm"
              variant={i === 0 ? 'default' : 'outline'}
              disabled={busy}
              onClick={() => answer(c.key)}
              className="h-auto min-h-8 max-w-full shrink py-1.5 text-left wrap-anywhere whitespace-normal"
            >
              {optionLabel(c.label)}
            </Button>
          ))}
          <span className="ml-auto flex flex-wrap justify-end gap-1.5">
            {card.can_hide && (
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                title="Hides this until something about it changes"
                onClick={() => a.decide(card, () => api('POST', '/api/now/hide', { id: card.id, state: card.state }))}
              >
                Not now
              </Button>
            )}
            {opens && (
              <Button size="sm" variant={main || card.choices.length ? 'outline' : 'default'} onClick={() => a.openSession(card.machine, card.name)}>
                Open session
              </Button>
            )}
            <SummaryButtons card={card} summary={summary} a={a} />
            {main && (
              <Button size="sm" disabled={busy} onClick={main[1]}>
                {main[0]}
              </Button>
            )}
          </span>
        </>
      }
    >
      <Said card={card} />
      {summary && <SummaryBox summary={summary} />}
    </Frame>
  )
}

function AskCard({ card, ask, a }: { card: Card; ask?: AskDetail; a: Acts }) {
  const [text, setText] = useState('')
  const busy = a.busy(card)
  const answer = (body: { key: string } | { text: string }) =>
    a.decide(card, () => api('POST', `/api/ai/asks/${enc(card.conversation)}/${enc(card.about)}`, body))
  const stop = () => a.decide(card, () => api('POST', `/api/ai/asks/${enc(card.conversation)}/${enc(card.about)}/dismiss`, {}))
  const lines = ([['Advice', ask?.advice], ['Why', ask?.why]] as const).filter(([, said]) => said)
  return (
    <Frame
      card={card}
      title={
        <>
          {ask?.about && <span className="mb-0.5 block text-xs font-normal text-muted-foreground">{ask.about}</span>}
          {card.title}
        </>
      }
      foot={
        <>
          {card.choices.map((c, i) => (
            <Button
              key={c.key}
              size="sm"
              variant={i === 0 ? 'default' : 'outline'}
              disabled={busy}
              onClick={() => answer({ key: c.key })}
              className="h-auto min-h-8 max-w-full shrink py-1.5 text-left wrap-anywhere whitespace-normal"
            >
              {c.label}
            </Button>
          ))}
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => void stop()} className="text-muted-foreground">
            Stop asking about this
          </Button>
          <a href={`/dispatch?c=${enc(card.conversation)}`} className={cn('ml-auto text-xs text-muted-foreground', inText)}>
            Open the conversation
          </a>
          {ask && (
            <div className="grid basis-full gap-0.5 text-xs text-muted-foreground">
              {askNotes(ask).map((note) => (
                <p key={note} className="wrap-anywhere whitespace-pre-line">
                  {note}
                </p>
              ))}
            </div>
          )}
          <form
            className="flex basis-full items-end gap-1.5 pt-1"
            onSubmit={async (e) => {
              e.preventDefault()
              if (await answer({ text: text.trim() })) setText('')
            }}
          >
            <textarea
              aria-label="Your answer"
              rows={2}
              maxLength={2000}
              value={text}
              placeholder="Or answer in your own words"
              onChange={(e) => setText(e.target.value)}
              className="min-w-0 flex-1 resize-y rounded-md border border-input bg-background px-2 py-1.5 text-[13px] outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
            />
            <Button type="submit" size="sm" variant="outline" disabled={busy || !text.trim()}>
              Send
            </Button>
          </form>
        </>
      }
    >
      {ask?.found && <p className="text-[13px] leading-relaxed wrap-anywhere whitespace-pre-line">{ask.found}</p>}
      {lines.map(([label, said]) => (
        <p key={label} className="text-[13px] leading-relaxed wrap-anywhere whitespace-pre-line">
          <strong className="font-semibold">{label}:</strong> {said}
        </p>
      ))}
    </Frame>
  )
}

function RunsCard({ card, run, a }: { card: Card; run: NonNullable<Item['run']>; a: Acts }) {
  const act: RunAct = { busy: a.busy(card), reload: a.reload, act: (r, what, body) => a.decide(card, () => postRun(r, what, body)) }
  const live = run.terminals?.find((t) => t.current)
  return (
    <Frame
      card={card}
      title={
        <a href={`/pipeline?p=${enc(run.pipeline)}&run=${enc(run.id)}`} className="hover:underline">
          {card.title}
        </a>
      }
      about={
        <>
          <span>{run.pipeline_name || run.pipeline}</span>
          {live && (
            <>
              <span aria-hidden>·</span>
              <button type="button" onClick={() => a.openSession(live.machine, live.name)} className={inText}>
                Open session
              </button>
            </>
          )}
        </>
      }
    >
      {run.state === 'waiting' && run.definition ? <WaitBox run={run} d={run.definition} a={act} /> : run.held ? <HeldBox run={run} a={act} /> : <Said card={card} />}
    </Frame>
  )
}

function FollowUpsCard({ card, group, a }: { card: Card; group: NonNullable<Item['group']>; a: Acts }) {
  const { from } = group
  return (
    <Frame
      card={card}
      title={
        from.kind === 'run' ? (
          <a href={`/pipeline?p=${enc(from.pipeline)}&run=${enc(from.run)}`} className="hover:underline">
            {card.title}
          </a>
        ) : undefined
      }
      about={from.kind === 'session' ? `${from.name} on ${from.machine}` : undefined}
    >
      <FollowUps group={group} reload={a.reload} leaves />
    </Frame>
  )
}

// A tick or a drop leaves the card for the next read to settle, since the list may still be due.
function DeployCard({ card, list, a }: { card: Card; list: DeployList; a: Acts }) {
  const pull = list.key.kind === 'pull' ? list.key.url : ''
  return (
    <Frame
      card={card}
      title={
        pull ? (
          <a href={pull} target="_blank" rel="noopener" className="hover:underline">
            {card.title} <ExternalLink aria-hidden className="inline size-3 align-[-1px] text-muted-foreground" />
          </a>
        ) : undefined
      }
      about={deployLine({ ...list, list: list.id })}
      foot={
        <span className="ml-auto flex flex-wrap justify-end gap-1.5">
          <Button
            size="sm"
            variant="ghost"
            disabled={a.busy(card)}
            title="Hides this until tomorrow morning"
            onClick={() => a.decide(card, () => api('POST', '/api/now/hide', { id: card.id, state: card.state }))}
          >
            Not now
          </Button>
        </span>
      }
    >
      <DeploySteps list={list} reload={a.reload} shown={5} />
      <AddStep target={{ list: list.id }} onAdded={a.reload} />
    </Frame>
  )
}

function EndedCard({ card, ended, summary, a }: { card: Card; ended: NonNullable<Card['ended']>; summary?: Summary; a: Acts }) {
  const { pull } = card
  const run = `/pipeline?p=${enc(ended.pipeline)}&run=${enc(ended.run)}`
  return (
    <Frame
      card={card}
      title={
        <a href={run} className="hover:underline">
          {card.title}
        </a>
      }
      about={
        <>
          {ended.tokens > 0 && <span>{tokens(ended.tokens)} tokens</span>}
          {pull && <PullBadge p={pull} />}
        </>
      }
      foot={
        <span className="ml-auto flex flex-wrap justify-end gap-1.5">
          <Button size="sm" variant="ghost" disabled={a.busy(card)} onClick={() => a.decide(card, () => api('POST', '/api/now/hide', { id: card.id, state: card.state }))}>
            Got it
          </Button>
          <SummaryButtons card={card} summary={summary} a={a} />
          {ended.pull_url && (
            <Button size="sm" variant="outline" asChild>
              <a href={ended.pull_url} target="_blank" rel="noopener">
                Open pull request <ExternalLink aria-hidden />
              </a>
            </Button>
          )}
          <Button size="sm" asChild>
            <a href={run}>Open run</a>
          </Button>
        </span>
      }
    >
      {card.text && <p className="text-[13px] leading-relaxed wrap-anywhere whitespace-pre-line">{card.text}</p>}
      {summary && <SummaryBox summary={summary} />}
    </Frame>
  )
}

export function NowCard({ item, legacy, a }: { item: Item; legacy: Legacy | null; a: Acts }) {
  const { card, step, run, group, list } = item
  if (card.kind === 'ask') return <AskCard card={card} ask={item.ask} a={a} />
  if (step && legacy)
    return (
      <div data-now={card.id} className="min-w-0">
        <Lit legacy={legacy} tpl={legacy.steps.stepCard(step)} />
      </div>
    )
  if (run) return <RunsCard card={card} run={run} a={a} />
  if (group) return <FollowUpsCard card={card} group={group} a={a} />
  if (list) return <DeployCard card={card} list={list} a={a} />
  if (card.ended) return <EndedCard card={card} ended={card.ended} summary={item.summary} a={a} />
  if (card.kind === 'step' || card.kind === 'proposal' || card.kind === 'deploy') return <Frame card={card} />
  return <SessionCard card={card} summary={item.summary} a={a} />
}
