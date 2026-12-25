import { useRef, useState } from 'react'
import { AlertCircle, Check, ChevronLeft, ChevronRight, Bot, Clock, ExternalLink, Hand, Loader2, MessageSquare, MoreHorizontal, Server, Square, Trash2, X } from 'lucide-react'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { later } from '@/components/ui/menu-items'
import { AiMark } from '@/shell/AiMark'
import { handToAi, openAiConversation, runBase, takeOver } from '@/lib/mode'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import { Markdown } from '@/lib/markdown'
import { PipelineCanvas } from './Canvas'
import { RunCard } from './RunCard'
import { StepLog } from './StepLog'
import {
  ANSWERABLE,
  asksForYou,
  canStartAnyway,
  canStartNext,
  cardItems,
  clock,
  ENDED,
  entryWord,
  heldHelp,
  KINDS,
  nameOf,
  nodeState,
  passed,
  passedNote,
  pauseHelp,
  PAUSES,
  refLink,
  refName,
  runLabel,
  silentPass,
  stateWord,
  stepCard,
  SUBJECTLESS,
  tokens,
  took,
  WORDS,
  type Definition,
  type Outcome,
  type PipelinesData,
  type Run,
  type Step
} from './model'

export type RunAct = {
  busy: boolean
  reload: () => Promise<unknown>
  act: (run: Run, what: string, body?: unknown) => Promise<boolean>
}

export type RunActions = RunAct & {
  removeRun: (run: Run) => void
  clearRuns: () => void
  stopSession: (run: Run, t: NonNullable<Run['terminals']>[number]) => void
}

const help = 'text-xs leading-relaxed text-muted-foreground'
const head = 'text-[11px] font-semibold tracking-[0.05em] text-muted-foreground uppercase'
const chip = 'inline-flex h-6 items-center gap-1 rounded-full border border-border px-2 text-[11px] text-muted-foreground hover:border-foreground/30 hover:text-foreground'
const TERMINAL_KEY = 'yb-pipeline-terminal'

type Tone = 'wait' | 'ok' | 'run' | 'later' | 'off'

function runTone(run: Run): Tone {
  if (asksForYou(run)) return 'wait'
  if (run.state === 'done') return 'ok'
  if (ENDED.includes(run.state)) return 'off'
  return run.state === 'running' ? 'run' : 'later'
}

export function RunDot({ run }: { run: Run }) {
  const tone = runTone(run)
  return (
    <span
      aria-hidden
      className={cn(
        'size-2 shrink-0 rounded-full',
        tone === 'wait' && 'bg-status-warning',
        tone === 'ok' && 'bg-status-success',
        tone === 'run' && 'animate-pulse bg-foreground motion-reduce:animate-none',
        tone === 'later' && 'bg-muted-foreground/60',
        tone === 'off' && 'border-[1.5px] border-muted-foreground'
      )}
    />
  )
}

function TokenUse({ run }: { run: Run }) {
  const t = run.tokens || {}
  const used = run.tokens_used || 0
  const unknown = Object.values(t.unknown || {})
  if (!used && !unknown.length && !t.limit) return null
  const passed = Boolean(t.limit && used >= t.limit)
  const total = used ? `${unknown.length ? 'At least ' : ''}${tokens(used)} tokens` : unknown.length ? 'Not known' : '0 tokens'
  const pct = t.limit ? Math.min(100, (used * 100) / t.limit) : 0
  return (
    <div className="grid gap-1.5 rounded-lg border border-border p-2.5">
      <p className="flex justify-between text-xs">
        <span>
          <b className="font-semibold">{total}</b> used
        </span>
        <span className="text-muted-foreground">{t.limit ? `Limit ${tokens(t.limit)}` : 'No limit'}</span>
      </p>
      {Boolean(t.limit) && (
        <div role="img" aria-label={`${Math.round(pct)}% of the limit`} className="h-1.5 overflow-hidden rounded-full bg-muted">
          <span className={cn('block h-full rounded-full', passed ? 'bg-red-500' : pct >= 80 ? 'bg-yellow-600 dark:bg-yellow-500' : 'bg-emerald-600 dark:bg-emerald-500')} style={{ width: `${pct}%` }} />
        </div>
      )}
      {passed && ['running', 'queued'].includes(run.state) && <p className="text-[11px] text-status-warning-text">Past its limit. This step finishes, and the next step that uses tokens waits for you.</p>}
      {unknown.map((why) => (
        <p key={why} className="text-[11px] text-status-warning-text">
          {why}, so the real total may be higher.
        </p>
      ))}
      {Boolean(run.tokens_from_cache) && <p className={help}>{tokens(run.tokens_from_cache)} more were read from cache and are not counted.</p>}
    </div>
  )
}

function NeedBox({ run, d, a }: { run: Run; d: Definition; a: RunAct }) {
  const [text, setText] = useState('')
  const [raise, setRaise] = useState('')
  const opened = useRef(Date.now())
  const w = run.waiting || { kind: '', step: '' }
  const tokenWait = w.kind === 'token_limit' || w.kind === 'token_unknown'
  const outside = w.kind === 'outside'
  const approval = w.kind === 'wait_step'
  const answerable = ANSWERABLE.includes(w.kind)
  const open = (run.questions || []).filter((q) => !q.answer)
  const step = d.steps.find((s) => s.id === w.step)
  const command = step?.kind === 'command'
  const ran = run.steps?.[w.step]?.ran
  const didRun = Boolean(ran) && ran!.command === step?.command && step?.approved === step?.command
  const goOn = (outcome: Outcome) => a.act(run, 'continue', { outcome, head: run.card?.pull?.head, read: Math.round((Date.now() - opened.current) / 1000) })
  return (
    <div className="grid gap-2 rounded-lg border border-status-warning/50 bg-status-warning/8 p-3" id="pl-need">
      <p className="text-[13px]">
        {(w.reason || '').startsWith(nameOf(d, w.step)) ? (
          <b className="font-semibold">{w.reason}</b>
        ) : (
          <>
            <b className="font-semibold">{nameOf(d, w.step)}</b> · {w.reason}
          </>
        )}
      </p>
      {run.card && <RunCard card={run.card} reload={a.reload} />}
      {w.kind === 'questions' && open.length > 0 && (
        <ol className="list-decimal pl-5 text-[13px]">
          {open.map((q) => (
            <li key={q.asked}>{q.asked}</li>
          ))}
        </ol>
      )}
      {w.kind === 'no_result' && <p className={help}>The agent went quiet and Yardbell could not read a result from it. Show the terminal to see what it did, then retry the step, continue on pass or fail, or answer it.</p>}
      {w.kind === 'unchanged' && <p className={help}>Yardbell did not start this step and did not reuse its last verdict. Run it again to read the same code, or continue on pass or fail to take that line yourself.</p>}
      {w.kind === 'token_limit' && (
        <>
          <p className={help}>This step uses tokens and was not started. Raise the limit to go on, or start this one step and the run waits again after it.</p>
          <form
            className="flex items-end gap-2"
            onSubmit={async (e) => {
              e.preventDefault()
              if (await a.act(run, 'token-limit', { limit: Number(raise) })) setRaise('')
            }}
          >
            <label className="grid flex-1 gap-1 text-xs">
              <span className="text-muted-foreground">New limit for this run</span>
              <input
                type="number"
                min={1}
                value={raise}
                placeholder={tokens((run.tokens_used || 0) * 2 || 1000)}
                onChange={(e) => setRaise(e.target.value)}
                className="h-8 rounded-md border border-input bg-background px-2 text-[13px] outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
              />
            </label>
            <Button type="submit" size="sm" variant="outline" disabled={a.busy || !Number(raise)}>
              Raise the limit
            </Button>
          </form>
        </>
      )}
      {w.kind === 'token_unknown' && <p className={help}>Starting it anyway leaves its use out of the total, and the run does not ask again.</p>}
      {outside && <p className={help}>No agent has read it yet. Once you start it, the run does not ask about this ticket again.</p>}
      {w.screen && <pre className="max-h-48 overflow-auto rounded-md bg-muted p-2 font-mono text-[11px]">{w.screen}</pre>}
      {command && !didRun && <p className={help}>This command has not run in this attempt, so the step cannot continue on pass.</p>}
      {command && didRun && !ran!.passed && <p className={help}>This command failed. If you continue on pass, the run records that you overrode it.</p>}
      {answerable && (
        <textarea
          aria-label="Your answer"
          rows={3}
          value={text}
          placeholder="Your answer"
          onChange={(e) => setText(e.target.value)}
          className="resize-y rounded-md border border-input bg-background px-2 py-1.5 text-[13px] outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
        />
      )}
      <div className="flex flex-wrap justify-end gap-1.5">
        <Button size="sm" variant="ghost-destructive" disabled={a.busy} onClick={() => a.act(run, 'drop')}>
          Drop
        </Button>
        {w.kind === 'tool_changed' ? (
          <Button size="sm" disabled={a.busy} onClick={() => a.act(run, 'accept-tool')}>
            Accept and run
          </Button>
        ) : approval ? null : (
          <Button size="sm" variant="outline" disabled={a.busy} onClick={() => a.act(run, 'retry')}>
            {outside ? 'Start it anyway' : tokenWait ? 'Start this step anyway' : w.kind === 'unchanged' ? 'Run it again' : 'Retry step'}
          </Button>
        )}
        {!tokenWait && !outside && (
          <>
            <Button size="sm" variant="outline" disabled={a.busy} onClick={() => goOn('fail')}>
              {approval ? 'Reject' : 'Continue on fail'}
            </Button>
            {!(command && !didRun) && (
              <Button size="sm" variant={approval ? 'default' : 'outline'} disabled={a.busy} onClick={() => goOn('pass')}>
                {approval ? 'Approve' : 'Continue on pass'}
              </Button>
            )}
          </>
        )}
        {answerable && (
          <Button
            size="sm"
            disabled={a.busy || !text.trim()}
            onClick={async () => {
              if (await a.act(run, 'answer', { text })) setText('')
            }}
          >
            Send answer
          </Button>
        )}
      </div>
    </div>
  )
}

function PauseBox({ run, d, a }: { run: Run; d: Definition; a: RunAct }) {
  const [note, setNote] = useState('')
  const w = run.waiting!
  const p = run.steps?.[w.step]?.pause || {}
  const yours = w.kind === 'your_step'
  const goOn = (did: boolean) => a.act(run, 'go-on', { note, did })
  return (
    <div id={yours ? 'pl-need' : 'pl-paused'} className={cn('grid gap-2 rounded-lg border p-3', yours ? 'border-status-warning/50 bg-status-warning/8' : 'border-border bg-muted/40')}>
      <p className="text-[13px]">
        {yours ? (
          <>
            <b className="font-semibold">{nameOf(d, w.step)}</b> needs a step from you
          </>
        ) : (
          <b className="font-semibold">{w.reason}</b>
        )}
      </p>
      {yours && (
        <ul className="list-disc pl-5 text-[13px] [overflow-wrap:anywhere]">
          {p.steps?.map((s) => (
            <li key={s}>{s}</li>
          ))}
        </ul>
      )}
      {Boolean(p.refs?.length) && (
        <div className="flex flex-wrap gap-1.5">
          {p.refs!.map((ref) => (
            <a key={ref} href={refLink(run, ref)} target="_blank" rel="noopener noreferrer" className={chip}>
              {p.done?.includes(ref) && <Check aria-label="Done" className="size-3" />} {refName(ref)} <ExternalLink className="size-3" />
            </a>
          ))}
        </div>
      )}
      {!yours && <p className={help}>{pauseHelp(p)}</p>}
      {p.then && <p className={help}>Then: {p.then}</p>}
      {p.problem && <p className="text-xs text-status-warning-text">Yardbell could not look the last time. {p.problem}</p>}
      {w.screen && <pre className="max-h-48 overflow-auto rounded-md bg-muted p-2 font-mono text-[11px] whitespace-pre-wrap">{w.screen}</pre>}
      <textarea
        aria-label="A note for the agent"
        rows={2}
        value={note}
        placeholder="A note for the agent, if you want"
        onChange={(e) => setNote(e.target.value)}
        className="resize-y rounded-md border border-input bg-background px-2 py-1.5 text-[13px] outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
      />
      <div className="flex flex-wrap justify-end gap-1.5">
        <Button size="sm" variant="ghost-destructive" disabled={a.busy} onClick={() => a.act(run, 'drop')}>
          Drop
        </Button>
        <Button size="sm" variant="outline" disabled={a.busy} onClick={() => goOn(false)}>
          Go on now
        </Button>
        {yours && (
          <Button size="sm" disabled={a.busy} onClick={() => goOn(true)}>
            I did it
          </Button>
        )}
      </div>
    </div>
  )
}

export function WaitBox({ run, d, a }: { run: Run; d: Definition; a: RunAct }) {
  if (PAUSES.includes(run.waiting?.kind || '')) return <PauseBox key={run.id} run={run} d={d} a={a} />
  return <NeedBox key={`${run.id} ${run.step_since}`} run={run} d={d} a={a} />
}

export function HeldBox({ run, a }: { run: Run; a: RunAct }) {
  const h = run.held!
  if (h.kind === 'spacing') return <p className={help}>{h.reason}</p>
  const next = heldHelp(h)
  return (
    <div role="status" id="pl-held" className="grid gap-2 rounded-lg border border-border bg-muted/40 p-3 text-[13px]">
      <p>
        <b className="font-semibold">{next ? h.reason : 'Held'}</b>
        {!next && ` · ${h.reason}`}
      </p>
      {next && <p className={help}>{next}</p>}
      {h.told && (
        <p className={help}>
          Held since {clock(h.since)}. It still starts by itself. To start it sooner, free memory on {h.machine} or raise the limit in the Pipelines settings, or stop this run.
        </p>
      )}
      {(canStartNext(h) || canStartAnyway(h)) && (
        <div className="flex flex-wrap justify-end gap-1.5">
          {canStartNext(h) && (
            <Button size="sm" variant="outline" disabled={a.busy} onClick={() => a.act(run, 'start-next')}>
              Start next
            </Button>
          )}
          {canStartAnyway(h) && (
            <Button size="sm" variant="outline" disabled={a.busy} onClick={() => a.act(run, 'go-on')}>
              Start it anyway
            </Button>
          )}
        </div>
      )}
    </div>
  )
}

function Report({ text }: { text: string }) {
  const lines = text.trim().split('\n')
  if (lines.length <= 3) return <p className="text-xs whitespace-pre-wrap text-muted-foreground">{text}</p>
  return (
    <details className="text-xs text-muted-foreground">
      <summary className="cursor-pointer whitespace-pre-wrap">{lines.slice(0, 2).join('\n')}</summary>
      <p className="whitespace-pre-wrap">{lines.slice(2).join('\n')}</p>
    </details>
  )
}

function FirstLine({ text }: { text: string }) {
  return (
    <p title={text} className="truncate text-xs text-muted-foreground">
      {text.trim().split('\n')[0]}
    </p>
  )
}

function RunHistory({ run, d, only }: { run: Run; d: Definition; only?: string }) {
  const rows = (run.history || []).map((e, i, all) => ({ e, last: i === all.length - 1 })).filter(({ e }) => (only ? e.step === only : true))
  if (!rows.length) return null
  return (
    <ol className="relative grid gap-0 before:absolute before:top-2 before:bottom-2 before:left-[calc(4rem+0.375rem+0.5rem-0.5px)] before:w-px before:bg-border">
      {rows.map(({ e, last }, i) => {
        const asked = e.outcome === 'needs_you' && !e.paused
        const tone = e.outcome === 'fail' ? 'bg-destructive' : e.paused ? 'bg-muted-foreground/50' : asked ? 'bg-amber-500' : e.outcome ? 'bg-emerald-500' : e.step ? 'bg-muted-foreground/50' : 'bg-foreground'
        return (
          <li key={i} className="relative grid grid-cols-[4rem_1rem_minmax(0,1fr)] items-baseline gap-x-1.5 py-1 text-xs">
            <time className="text-muted-foreground tabular-nums">{clock(e.at)}</time>
            <span className="relative z-10 grid size-4 place-items-center self-center">
              <span className={cn('size-2 rounded-full ring-[3px] ring-card', tone)} />
            </span>
            <span className={cn('min-w-0', e.outcome === 'fail' && 'text-destructive', asked && 'text-amber-700 dark:text-amber-400')}>
              {e.step ? (
                <>
                  {!only && <b className="font-medium text-foreground">{nameOf(d, e.step)} </b>}
                  {entryWord(run, e, last)}
                  {e.note && !e.paused && <span className="text-muted-foreground"> · {e.note}</span>}
                </>
              ) : (
                <>
                  <b className="font-medium text-foreground">Run</b> {e.note || 'started'}
                </>
              )}
            </span>
          </li>
        )
      })}
    </ol>
  )
}

function Section({ title, note, children }: { title: string; note?: string; children: React.ReactNode }) {
  return (
    <section className="grid gap-2">
      <h4 className="flex items-baseline gap-1.5 text-xs font-semibold">
        {title}
        {note && <span className="font-normal text-muted-foreground">{note}</span>}
      </h4>
      {children}
    </section>
  )
}

function Folded({ id, title, count, children }: { id: string; title: string; count?: number; children: React.ReactNode }) {
  return (
    <details id={id} className="group/folded">
      <summary className="flex w-fit cursor-pointer list-none items-center gap-1 text-xs font-semibold [&::-webkit-details-marker]:hidden">
        <ChevronRight className="size-3.5 text-muted-foreground transition-transform group-open/folded:rotate-90 motion-reduce:transition-none" />
        {title}
        {count !== undefined && <span className="font-normal text-muted-foreground tabular-nums">{count}</span>}
      </summary>
      <div className="pt-2">{children}</div>
    </details>
  )
}

const RUN_TONE: Record<Tone, string> = {
  wait: 'border-amber-500/40 bg-amber-500/10 text-amber-700 dark:text-amber-300',
  ok: 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300',
  run: 'border-sky-500/30 bg-sky-500/10 text-sky-700 dark:text-sky-300',
  later: 'border-border bg-muted/60 text-foreground',
  off: 'border-border bg-muted/60 text-muted-foreground'
}

function runWord(run: Run) {
  const tone = runTone(run)
  if (tone === 'later') return run.state === 'queued' ? 'Queued' : 'Paused'
  return { wait: 'Waiting for you', ok: 'Done', run: 'Running', off: 'Ended' }[tone]
}

function StepMark({ mark, cls }: { mark: string; cls: string }) {
  if (mark === '✓') return <Check className="size-3.5 text-emerald-600 dark:text-emerald-400" />
  if (mark === '✗') return <X className="size-3.5 text-destructive" />
  if (mark === '!') return <AlertCircle className="size-3.5 text-amber-600 dark:text-amber-400" />
  if (cls === 'paused') return <Clock className="size-3.5 text-muted-foreground" />
  if (cls === 'now') return <Loader2 className="size-3.5 animate-spin text-sky-600 motion-reduce:animate-none dark:text-sky-400" />
  return <span className="size-1.5 rounded-full bg-muted-foreground/40" />
}

function Detail({ run, d, a, onPick }: { run: Run; d: Definition; a: RunActions; onPick: (id: string) => void }) {
  const s = run.subject || {}
  const ended = ENDED.includes(run.state)
  const tone = runTone(run)
  const reached = d.steps.filter((st) => run.steps?.[st.id])
  return (
    <div id="pl-detail" className="grid content-start gap-5 p-4">
      <div className="grid gap-2">
        <div className="flex items-center gap-2">
          <span className={cn('inline-flex h-5 items-center gap-1.5 rounded-full border px-2 text-[11px] font-medium', RUN_TONE[tone])}>
            <RunDot run={run} /> {runWord(run)}
          </span>
          <AiMark driver={run.driver} line={run.line} />
          <span className="flex-1" />
          {(['queued', 'running'].includes(run.state) || ended) && (
            <DropdownMenu modal={false}>
              <DropdownMenuTrigger asChild>
                <Button size="icon-xs" variant="ghost" aria-label="More for this run">
                  <MoreHorizontal />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="w-44">
                {ended ? (
                  <DropdownMenuItem variant="destructive" disabled={a.busy} onSelect={() => later(() => a.removeRun(run))}>
                    <Trash2 /> Delete this run
                  </DropdownMenuItem>
                ) : (
                  <>
                    {run.driver === 'ai' && (
                      <>
                        <DropdownMenuItem disabled={a.busy} onSelect={() => later(() => takeOver(runBase(run.id)).then(a.reload))}>
                          <Hand /> Take over
                        </DropdownMenuItem>
                        <DropdownMenuItem onSelect={() => later(() => openAiConversation(runBase(run.id)))}>
                          <MessageSquare /> Open the AI's conversation
                        </DropdownMenuItem>
                      </>
                    )}
                    {run.driver === 'you' && (
                      <DropdownMenuItem disabled={a.busy} onSelect={() => later(() => handToAi(runBase(run.id), runLabel(run)).then(a.reload))}>
                        <Bot /> Hand to the AI…
                      </DropdownMenuItem>
                    )}
                    <DropdownMenuItem variant="destructive" disabled={a.busy} onSelect={() => later(() => a.act(run, 'drop'))}>
                      <Square /> Stop this run
                    </DropdownMenuItem>
                  </>
                )}
              </DropdownMenuContent>
            </DropdownMenu>
          )}
        </div>
        <h3 className="text-[15px] leading-snug font-semibold">{runLabel(run)}</h3>
        <p className="text-xs text-muted-foreground">
          Started {clock(run.started)} by {run.started_by === 'you' || run.started_by === 'the AI' ? run.started_by : 'a trigger'} · {stateWord(run, d)}
        </p>
        {run.runs_on && (
          <p id="pl-runs-on" className="text-xs text-muted-foreground">
            {run.runs_on}
          </p>
        )}
        <div className="flex flex-wrap gap-1.5">
          {s.ticket?.url && (
            <a href={s.ticket.url} target="_blank" rel="noopener noreferrer" className={chip}>
              {s.ticket.id} <ExternalLink className="size-3" />
            </a>
          )}
          {s.pr && (
            <a href={s.pr.url} target="_blank" rel="noopener noreferrer" className={chip}>
              {s.pr.forge === 'gitlab' ? `!${s.pr.number}` : `#${s.pr.number}`} <ExternalLink className="size-3" />
            </a>
          )}
          {run.pull && (
            <a href={run.pull.url} target="_blank" rel="noopener noreferrer" className={chip}>
              Draft #{run.pull.number} <ExternalLink className="size-3" />
            </a>
          )}
          {run.conversation && (
            <a href={`/dispatch?c=${encodeURIComponent(run.conversation)}`} className={chip}>
              <MessageSquare className="size-3" /> Conversation
            </a>
          )}
          {run.place?.machine && (
            <span className={cn(chip, 'hover:border-border hover:text-muted-foreground')}>
              <Server className="size-3" /> {[run.place.machine, run.place.branch].filter(Boolean).join(' · ')}
            </span>
          )}
        </div>
      </div>
      {run.state === 'waiting' && <WaitBox run={run} d={d} a={a} />}
      {run.state !== 'waiting' && run.card && (
        <div className="rounded-lg border border-border bg-card p-3 shadow-xs">
          <RunCard card={run.card} reload={a.reload} />
        </div>
      )}
      {run.state === 'queued' && run.held && <HeldBox run={run} a={a} />}
      {run.report &&
        (run.card && cardItems(run.card).length > 0 ? (
          <Folded id="pl-run-report" title="Report">
            <Markdown text={run.report} className="text-[13px] leading-relaxed" />
          </Folded>
        ) : (
          <section id="pl-run-report" className="grid gap-2">
            <h4 className="text-xs font-semibold">Report</h4>
            <Markdown text={run.report} className="text-[13px] leading-relaxed" />
          </section>
        ))}
      <TokenUse run={run} />
      {run.teardown_problem && (
        <p role="alert" className="text-xs text-destructive">
          {run.teardown_problem}
        </p>
      )}
      {reached.length > 0 && (
        <Section title="Steps" note={`${reached.length} of ${d.steps.length}`}>
          <ol id="pl-steps" className="relative grid before:absolute before:top-3 before:bottom-3 before:left-[10.5px] before:w-px before:bg-border">
            {reached.map((st) => {
              const state = run.steps![st.id]
              const n = nodeState(run, st)
              const short = n.cls === 'done' && passed(state)
              return (
                <li key={st.id} className="relative flex gap-2.5 rounded-md py-1.5 pr-1.5">
                  <span className="relative z-10 mt-0.5 grid size-[22px] shrink-0 place-items-center rounded-full border border-border bg-card">
                    <StepMark mark={n.mark} cls={n.cls} />
                  </span>
                  <div className="grid min-w-0 flex-1 gap-0.5 pt-0.5">
                    <span className="flex flex-wrap items-baseline gap-x-1.5">
                      <button type="button" data-step={st.id} onClick={() => onPick(st.id)} className="pl-st-open text-[13px] font-medium hover:underline">
                        {st.name}
                      </button>
                      <span className={cn('text-xs', n.cls === 'failed' ? 'text-destructive' : n.cls === 'waiting' ? 'text-amber-700 dark:text-amber-400' : 'text-muted-foreground')}>{short ? passedNote(st, state) : n.note}</span>
                    </span>
                    {state.overridden && <small className="text-xs text-amber-700 dark:text-amber-400">Passed by a person after its command failed</small>}
                    {silentPass(st, state) && <small className="text-xs text-amber-700 dark:text-amber-400">Passed without a report. Check its transcript before trusting the next step.</small>}
                    {state.report && !run.report && (short ? <FirstLine text={state.report} /> : <Report text={state.report} />)}
                  </div>
                  <time className="shrink-0 pt-1 text-[11px] text-muted-foreground tabular-nums">{clock(state.ended || state.started)}</time>
                </li>
              )
            })}
          </ol>
        </Section>
      )}
      {Boolean(run.history?.length) && (
        <Folded id="pl-history" title="History" count={run.history!.length}>
          <RunHistory run={run} d={d} />
        </Folded>
      )}
    </div>
  )
}

function Fact({ name, children }: { name: string; children: React.ReactNode }) {
  if (!children) return null
  return (
    <>
      <dt className="text-muted-foreground">{name}</dt>
      <dd className="min-w-0 break-words">{children}</dd>
    </>
  )
}

function StepPanel({ run, d, step, onBack }: { run: Run; d: Definition; step: Step; onBack: () => void }) {
  const st = run.steps?.[step.id]
  const n = nodeState(run, step)
  const last = (st?.runs || 0) > 1
  const times = (run.history || []).filter((e) => e.step === step.id).length
  return (
    <div id="pl-step" className="grid content-start gap-4 p-4" aria-label={`${step.name} in this run`}>
      <div className="grid gap-1">
        <button id="pl-step-back" type="button" onClick={onBack} className="inline-flex w-fit items-center gap-1 text-xs text-muted-foreground hover:text-foreground">
          <ChevronLeft className="size-3.5" /> This run
        </button>
        <h3 className="text-[15px] font-semibold">{step.name}</h3>
        <p className="text-xs text-muted-foreground">
          {KINDS[step.kind] || step.kind} · {st ? n.note : 'not reached in this run'}
        </p>
      </div>
      {st ? (
        <>
          {st.overridden && <p className="text-xs text-status-warning-text">Passed by a person after its command failed.</p>}
          {st.report && <p className="text-[13px] leading-relaxed whitespace-pre-wrap">{st.report}</p>}
          {st.sections && <RunCard card={stepCard(st.sections)} />}
          {Boolean(st.details?.length) && (
            <div className="grid gap-1.5">
              <p className={head}>Details</p>
              <ul className="list-disc pl-4 text-xs">
                {st.details!.map((x) => (
                  <li key={x}>{x}</li>
                ))}
              </ul>
            </div>
          )}
          {st.answer && (
            <div className="grid gap-1.5">
              <p className={head}>Your answer</p>
              <p className="text-xs whitespace-pre-wrap">{st.answer}</p>
            </div>
          )}
          {st.ran && (
            <p className={help}>
              Its command {st.ran.passed ? 'passed' : 'failed'}: <code className="font-mono">{st.ran.command}</code>
            </p>
          )}
          <dl className="grid grid-cols-[6rem_1fr] gap-x-3 gap-y-1.5 rounded-lg border border-border/60 bg-muted/20 p-3 text-xs">
            <Fact name="Outcome">{n.cls === 'paused' ? n.note : st.outcome ? WORDS[st.outcome] : n.cls === 'now' || n.cls === 'waiting' ? n.note : 'No result'}</Fact>
            <Fact name={last ? 'Last started' : 'Started'}>{clock(st.started)}</Fact>
            <Fact name={last ? 'Last ended' : 'Ended'}>{clock(st.ended)}</Fact>
            <Fact name="Took">{took(st.started, st.ended)}</Fact>
            <Fact name="Ran">{st.runs === 1 ? 'Once' : st.runs ? `${st.runs} times` : ''}</Fact>
            <Fact name="Machine">{st.machine}</Fact>
          </dl>
          {(st.path || st.session || st.pin?.head) && (
            <Folded id="pl-where" title="Where it ran">
              <dl className="grid grid-cols-[6rem_1fr] gap-x-3 gap-y-1.5 text-xs">
                <Fact name="Folder">{st.path && <code className="font-mono text-[11px]">{st.path}</code>}</Fact>
                <Fact name="Session">{st.session && <code className="font-mono text-[11px]">{st.session}</code>}</Fact>
                <Fact name="Commit">
                  {st.pin?.head && (
                    <>
                      <code title={st.pin.head} className="font-mono text-[11px]">
                        {st.pin.head.slice(0, 7)}
                      </code>
                      {st.pin.changes && ' with uncommitted changes'}
                    </>
                  )}
                </Fact>
              </dl>
            </Folded>
          )}
          {times > 1 && (
            <Folded id="pl-step-history" title="Each time it ran" count={times}>
              <RunHistory run={run} d={d} only={step.id} />
            </Folded>
          )}
        </>
      ) : (
        <p className={help}>The run has not reached this step.</p>
      )}
    </div>
  )
}

const shownTerminal = new Map<string, string>()

function Terminal({ run, step, a, open, onToggle }: { run: Run; step: Step | null; a: RunActions; open: boolean; onToggle: () => void }) {
  const [, redraw] = useState(0)
  const list = run.terminals || []
  const live = step && list.find((t) => t.name === run.steps?.[step.id]?.session)
  if (step && !live) return <StepLog run={run} step={step} open={open} onToggle={onToggle} />
  if (!list.length)
    return (
      <section className="flex h-12 shrink-0 items-center border-t border-border px-4">
        <p className={help}>This run has no live session. Pick a step to see what it did.</p>
      </section>
    )
  const shown = live || list.find((t) => t.name === shownTerminal.get(run.id)) || list.find((t) => t.current) || list[0]
  const src = `/term/${encodeURIComponent(shown.machine)}/${encodeURIComponent(shown.name)}`
  return (
    <section className="flex min-h-0 flex-col border-t border-border">
      <header className="flex h-9 shrink-0 items-center gap-2 px-3 text-xs">
        <Button size="xs" variant="ghost" aria-expanded={open} onClick={onToggle}>
          {open ? 'Hide terminal' : 'Show terminal'}
        </Button>
        {list.length > 1 && !live ? (
          <div role="group" aria-label="Sessions of this run" className="flex rounded-md bg-muted p-0.5">
            {list.map((t) => (
              <button
                key={t.name}
                type="button"
                aria-pressed={t === shown}
                onClick={() => {
                  shownTerminal.set(run.id, t.name)
                  redraw((n) => n + 1)
                }}
                className={cn('rounded-[5px] px-2 py-0.5', t === shown ? 'bg-background shadow-xs' : 'text-muted-foreground hover:text-foreground')}
              >
                {t.label}
              </button>
            ))}
          </div>
        ) : (
          <strong className="font-semibold">{live ? step!.name : shown.label}</strong>
        )}
        {live && <small className="rounded-full bg-status-success/15 px-1.5 text-[10px] font-medium text-status-success">Live</small>}
        <span className="flex-1" />
        <a href={src} target="_blank" rel="noopener noreferrer" className="inline-flex h-6 items-center gap-1 rounded-md px-2 text-muted-foreground hover:bg-accent hover:text-foreground">
          Open <ExternalLink className="size-3" />
        </a>
        <Button size="xs" variant="ghost-destructive" disabled={a.busy} onClick={() => a.stopSession(run, shown)}>
          Stop session
        </Button>
      </header>
      {open && (
        <div className="relative min-h-0 flex-1">
          <iframe title={`Terminal of ${shown.label}`} src={`${src}?embed=1`} data-unzoom="" className="absolute inset-0 size-full border-0" />
        </div>
      )}
    </section>
  )
}

export function RunsTab({
  d,
  runs,
  query,
  setQuery,
  a
}: {
  d: Definition
  runs: Run[]
  data: PipelinesData
  query: URLSearchParams
  setQuery: (change: Record<string, string | null>) => void
  a: RunActions
}) {
  const [terminalOpen, setTerminalOpen] = useState(() => localStorage.getItem(TERMINAL_KEY) !== 'false')
  const [picked, setPicked] = useState<{ key: string; open: boolean } | null>(null)
  const chosen = runs.find((r) => r.id === query.get('run')) || runs[0]
  if (!runs.length)
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <p className="border-b border-border px-5 py-3 text-[13px] text-muted-foreground">
          No runs yet. {SUBJECTLESS.includes(d.trigger.kind) ? 'Run it now, or' : 'Run it now with a ticket or link, or'} switch it on and let its trigger start one.
        </p>
        <PipelineCanvas def={d} viewKey={`${d.id}:${d.version}:`} className="flex-1" />
      </div>
    )
  const shape = chosen.definition || d
  const step = shape.steps.find((s) => s.id === query.get('step')) || null
  const ended = runs.filter((r) => ENDED.includes(r.state)).length
  const st = step ? chosen.steps?.[step.id] : undefined
  const key = `${chosen.id}:${step?.id}:${st?.runs}:${st?.outcome}`
  const logOpen = picked?.key === key ? picked.open : !passed(st)
  const open = step ? logOpen : terminalOpen && Boolean(chosen.terminals?.length)
  const live = !step || chosen.terminals?.some((t) => t.name === st?.session)
  const toggle = () => {
    if (step) return setPicked({ key, open: !logOpen })
    setTerminalOpen((o) => {
      localStorage.setItem(TERMINAL_KEY, String(!o))
      return !o
    })
  }
  return (
    <div className="grid min-h-0 flex-1 grid-cols-[16rem_minmax(0,1fr)_22rem] max-lg:grid-cols-[minmax(0,1fr)_20rem] max-md:grid-cols-[minmax(0,1fr)] max-md:grid-rows-[minmax(0,2fr)_minmax(0,3fr)]">
      <nav aria-label="Runs" className="scrollbar-sleek flex min-h-0 flex-col overflow-y-auto border-r border-border bg-card/40 max-lg:hidden">
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-border/60 px-3">
          <span className="text-xs font-semibold">Runs</span>
          <span className="text-xs text-muted-foreground tabular-nums">{runs.length}</span>
          <span className="flex-1" />
          {ended > 0 && (
            <Button size="xs" variant="ghost" disabled={a.busy} onClick={a.clearRuns} className="text-muted-foreground hover:text-destructive" title="Delete every run that has ended">
              <Trash2 /> Clear ended
            </Button>
          )}
        </div>
        <div className="grid gap-1 p-2">
          {runs.map((r) => {
            const tone = runTone(r)
            return (
              <button
                key={r.id}
                type="button"
                aria-current={r === chosen}
                onClick={() => setQuery({ run: r.id, step: null })}
                className={cn(
                  'grid gap-1 rounded-lg border px-2.5 py-2 text-left transition-colors',
                  r === chosen ? 'border-border bg-background shadow-xs' : 'border-transparent hover:bg-accent/50',
                  tone === 'wait' && r !== chosen && 'border-amber-500/25'
                )}
              >
                <span className="flex min-w-0 items-center gap-2 text-[13px] font-medium">
                  <RunDot run={r} />
                  <span className="truncate">{runLabel(r)}</span>
                </span>
                <small className={cn('truncate pl-4 text-xs', tone === 'wait' ? 'text-amber-700 dark:text-amber-400' : 'text-muted-foreground')}>{stateWord(r, r.definition || d)}</small>
              </button>
            )
          })}
        </div>
      </nav>
      <div className={cn('grid min-h-0 min-w-0', !open ? 'grid-rows-[minmax(0,1fr)_auto]' : live ? 'grid-rows-[minmax(0,1fr)_minmax(0,45%)]' : 'grid-rows-[minmax(0,1fr)_fit-content(45%)]')}>
        <PipelineCanvas def={shape} run={chosen} selected={step?.id || null} on={{ select: (id) => setQuery({ step: id && id !== query.get('step') ? id : null }) }} viewKey={`${d.id}:${chosen.version}:${chosen.id}`} />
        <Terminal run={chosen} step={step} a={a} open={open} onToggle={toggle} />
      </div>
      <aside className="scrollbar-sleek min-h-0 overflow-y-auto border-l border-border max-md:border-t max-md:border-l-0">
        {step ? <StepPanel run={chosen} d={shape} step={step} onBack={() => setQuery({ step: null })} /> : <Detail run={chosen} d={shape} a={a} onPick={(id) => setQuery({ step: id })} />}
      </aside>
    </div>
  )
}

