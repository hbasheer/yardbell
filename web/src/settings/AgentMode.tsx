import { useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'
import { FolderPlus } from 'lucide-react'
import { api } from '@/pipelines/model'
import { useYardbellState, type AiState, type Mode, type Project, type Takes, type TakesFilter, type YardbellState } from '@/lib/state'
import { pauseAi, resumeAi } from '@/shell/AiPause'
import { AddProject } from '@/shell/AddProject'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/class-names'
import { askChoice } from '@/lib/confirm'
import { giveAll, startedWords, type Given, type NextItem } from '@/now/model'
import { Group, Row, Section, Segmented, SwitchRow, inputClass } from './ui'
import { AiRulesGroup } from './AiRules'

type Choice = Mode | 'inherit'

const AI_LINE =
  "New sessions and runs here are the AI's: they carry an AI mark, and you can take one over or hand it back. The AI follows them: it answers what it can, asks you with a card on Now for the rest, and hands finished work back as Ready for you. It also takes new work by itself: Linear tickets for the project Linear tickets go to, and To do items of projects where it works, top first, never one you started. What waited before you switched it on starts only when you say so."

type AiLine = { never: string[]; card: string[]; now: string[] }

function useAiLine(): AiLine | null {
  const [line, setLine] = useState<AiLine | null>(null)
  useEffect(() => {
    api<{ line: AiLine }>('GET', '/api/agent-mode').then(
      (r) => setLine(r.line),
      (e) => toast.error(`Could not read what the AI does: ${(e as Error).message}`)
    )
  }, [])
  return line
}

function WhenTheAiActs({ line }: { line: AiLine }) {
  const lists: [string, string[]][] = [
    ['Never', line.never],
    ['Asks you first', line.card],
    ['Does at once', line.now]
  ]
  return (
    <Group title="When the AI acts" description="In AI places. What your Dispatch rules deny, the AI may not do either.">
      {lists.map(([label, items]) => (
        <div key={label} data-ai-line={label} className="space-y-1 py-3">
          <div className="text-[13px] font-medium">{label}</div>
          <ul className="list-disc space-y-0.5 pl-4 text-xs leading-relaxed text-muted-foreground">
            {items.map((item) => (
              <li key={item}>{item}</li>
            ))}
          </ul>
        </div>
      ))}
    </Group>
  )
}

const DEFAULT_TAKES: Takes = { states: ['Todo'], at_once: 2 }
const AT_ONCE = [1, 2, 3, 4, 5, 6]

function listed(text: string): string[] {
  return text
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean)
}

const FILTERS: [keyof TakesFilter, string, string, string][] = [
  ['teams', 'Team', 'team', 'Only tickets of these teams, by key or name. Empty is every team.'],
  ['projects', 'Project', 'project', 'Only tickets in these Linear projects. Empty is any project.'],
  ['labels', 'Label', 'label', 'Only tickets with one of these labels. Empty is any label.']
]

type SaveTakes = (takes: Takes, key: string, choice: string, said: string) => void

function NamesInput({ label, names, onSave }: { label: string; names: string[]; onSave: (names: string[], input: HTMLInputElement) => void }) {
  const shown = names.join(', ')
  return (
    <input
      key={shown}
      defaultValue={shown}
      aria-label={label}
      placeholder="Any"
      spellCheck={false}
      maxLength={400}
      onBlur={(e) => {
        const next = listed(e.target.value)
        if (next.join(', ') !== shown) onSave(next, e.target)
      }}
      className={cn(inputClass, 'w-56')}
    />
  )
}

function TicketsFromLinear({ takes, atOnce, save }: { takes: Takes; atOnce: number; save: SaveTakes }) {
  const filter = takes.filter || {}
  return (
    <Group title="Tickets from Linear" description="What the AI takes by itself for the project Linear tickets go to, when it is an AI place.">
      <Row label="Assigned to" control={<span className="text-[13px] text-muted-foreground">You, the owner of the Linear key</span>} />
      <Row
        label="Statuses"
        description="The AI takes a ticket in any of these. Separate them with commas."
        control={
          <NamesInput
            label="Statuses"
            names={takes.states}
            onSave={(states, input) => {
              if (!states.length) {
                input.value = takes.states.join(', ')
                toast.error('The AI needs at least one status to take tickets in.')
                return
              }
              save({ ...takes, states }, 'takes', input.value, `The AI takes Linear tickets in ${states.join(', ')} now.`)
            }}
          />
        }
      />
      {FILTERS.map(([field, label, word, description]) => (
        <Row
          key={field}
          label={label}
          description={description}
          control={
            <NamesInput
              label={label}
              names={filter[field] || []}
              onSave={(names, input) =>
                save(
                  { ...takes, filter: { ...filter, [field]: names } },
                  'takes',
                  input.value,
                  names.length ? `The AI takes only tickets with the ${word} ${names.join(', ')} now.` : `The AI takes tickets of any ${word} now.`
                )
              }
            />
          }
        />
      ))}
      <Row
        label="Tickets at once"
        description="Linear tickets and To do items together"
        control={
          <select
            aria-label="Tickets at once"
            value={atOnce}
            onChange={(e) => {
              const n = Number(e.target.value)
              save({ ...takes, at_once: n }, 'at_once', e.target.value, `The AI takes ${n} at once now.`)
            }}
            className={cn(inputClass, 'w-20')}
          >
            {AT_ONCE.map((n) => (
              <option key={n} value={n}>
                {n}
              </option>
            ))}
          </select>
        }
      />
      <p className="py-3 text-xs leading-relaxed text-muted-foreground">
        To move tickets in Linear as the work goes, switch on{' '}
        <a href="/ui/settings#integrations" className="font-medium text-foreground underline underline-offset-2">
          Move Linear tickets by itself
        </a>{' '}
        under Integrations.
      </p>
    </Group>
  )
}

type Waiting = NextItem & { project?: string }

// Switching AI on starts nothing that already waits, so the person is asked, as a ticket pipeline asks.
async function offerWaiting(inside: (w: Waiting) => boolean) {
  let next: Waiting[]
  try {
    next = (await api<{ next?: Waiting[] }>('POST', '/api/ai/look', {})).next ?? []
  } catch (e) {
    toast.error(`Could not see what already waits: ${(e as Error).message}`)
    return
  }
  const waiting = next.filter((n) => n.why === 'waiting' && inside(n))
  const n = waiting.length
  if (!n) return
  const picked = await askChoice({
    title: n === 1 ? '1 item is already waiting' : `${n} items are already waiting`,
    body: `The AI takes only new ones by itself. Start ${n === 1 ? 'this one' : 'these'} now too?\n\n${waiting.map((w) => `${w.id} ${w.title}`).join('\n')}`,
    choices: [
      { value: 'new', label: 'Only new ones' },
      { value: 'start', label: n === 1 ? 'Start it' : 'Start them', primary: true }
    ]
  })
  if (picked !== 'start') return
  try {
    const r = await giveAll(
      waiting.map((w) => w.key),
      (keys) => api<Partial<Given>>('POST', '/api/ai/next/start', { keys })
    )
    for (const left of r.left) toast.error(left.why)
    if (r.started.length) toast(startedWords(r.started, waiting))
  } catch (e) {
    toast.error((e as Error).message)
  }
}

function kept(n: number): string {
  if (n === 0) return ''
  return n === 1 ? ' The session running in it stays yours.' : ` The ${n} sessions running in it stay yours.`
}

export function switchedText(name: string, mode: Mode | null, n: number): string {
  if (mode === null) return `${name} follows its machine now.${kept(n)}`
  if (mode === 'human') return `${name} is Human now.`
  return `${name} is AI now.${kept(n)}`
}

function levelText(name: string, mode: Mode | null, n: number): string {
  if (mode === null) return `${name} follows everywhere now.${kept(n)}`
  return `${name} is ${mode === 'ai' ? 'AI' : 'Human'} now.${mode === 'ai' ? kept(n) : ''}`
}

function names(all: string[]): string {
  if (all.length < 2) return all.join('')
  return `${all.slice(0, -1).join(', ')} and ${all[all.length - 1]}`
}

function machineMode(ai: AiState, machine: string): Mode {
  return ai.machines?.[machine] || ai.everywhere || 'human'
}

function holds(project: string, path: string): boolean {
  if (project === '/') return path.startsWith('/')
  if (!path.startsWith(project)) return false
  const rest = path.slice(project.length)
  return rest === '' || rest.startsWith('/') || (rest.startsWith('-worktrees/') && rest.length > '-worktrees/'.length)
}

function around(ai: AiState, projects: Project[], p: Project): Mode {
  const outer = projects
    .filter((o) => o.id !== p.id && o.machine === p.machine && holds(o.path, p.path))
    .sort((a, b) => b.path.length - a.path.length)[0]
  return outer ? outer.mode || 'human' : machineMode(ai, p.machine)
}

export function worksOn(ai: AiState, projects: Project[]): string {
  const everywhere = ai.everywhere || 'human'
  const machines = Object.entries(ai.machines || {}).filter(([, m]) => m !== everywhere)
  const against = projects.filter((p) => (p.mode || 'human') !== around(ai, projects, p))
  const ais = against.filter((p) => p.mode === 'ai').map((p) => p.name)
  const humans = against.filter((p) => p.mode !== 'ai').map((p) => p.name)
  if (everywhere === 'ai') {
    const out = [...machines.map(([n]) => n), ...humans]
    if (!out.length) return 'The AI works everywhere.'
    return `The AI works everywhere, except ${names(out)}${ais.length ? `, but it works on ${names(ais)}` : ''}.`
  }
  const places = [...machines.map(([n]) => n), ...ais]
  if (!places.length) return 'The AI works nowhere.'
  return `The AI works on ${names(places)}${humans.length ? `, except ${names(humans)}` : ''}.`
}

function counts(state: YardbellState, inside: (machine: string, id: string) => boolean): string {
  let yours = 0
  let ai = 0
  for (const s of state.sessions) {
    if (!inside(s.machine, s.id)) continue
    if (s.driver === 'ai') ai++
    else if (s.driver === 'you') yours++
  }
  if (yours + ai === 0) return ''
  const word = (n: number) => (n === 1 ? 'session is' : 'sessions are')
  return `${yours} ${word(yours)} yours, ${ai} ${ai === 1 ? 'is' : 'are'} the AI's.`
}

export function AgentModeSection() {
  const { state } = useYardbellState()
  const [pending, setPending] = useState<Record<string, Choice | string>>({})
  const [adding, setAdding] = useState(false)
  const projects = state?.projects || []
  const machines = state?.machines || []
  const ai: AiState = state?.ai || { projects: 0 }
  const line = useAiLine()

  async function send(key: string, choice: Choice | string, url: string, body: object, said: (n: number) => string) {
    setPending((p) => ({ ...p, [key]: choice }))
    try {
      const res = await api<{ kept?: number }>('POST', url, body)
      toast(said(res.kept || 0))
      return true
    } catch (e) {
      toast.error((e as Error).message)
      return false
    } finally {
      setPending((p) => {
        const next = { ...p }
        delete next[key]
        return next
      })
    }
  }

  const mode = (c: Choice): Mode | null => (c === 'inherit' ? null : c)
  const level = async (key: string, c: Choice, url: string, body: object, said: (n: number) => string, inside: (w: Waiting) => boolean, inherited: Mode = 'human') => {
    if ((await send(key, c, url, body, said)) && (c === 'inherit' ? inherited : c) === 'ai') await offerWaiting(inside)
  }
  const home = (w: Waiting) => projects.find((p) => p.id === w.project)
  const onMachine = (machine: string) => (w: Waiting) => home(w)?.machine === machine
  const under = (p: Project) => (w: Waiting) => {
    const q = home(w)
    return q !== undefined && q.machine === p.machine && holds(p.path, q.path)
  }
  const everywhere = (pending.everywhere as Choice) || ai.everywhere || 'human'
  const linearTo = (pending.linear as string | undefined) ?? ai.linear_to ?? ''
  const savedTakes = ai.takes || DEFAULT_TAKES
  const savedTakesJson = JSON.stringify(savedTakes)
  // Every save sends the whole of takes, so a change made before the state catches up must build
  // on the one sent just before it, or it would put the older value back. Once the state moves on
  // it is the truth, even if Undo or another tab later brings back the value from before the save.
  const sentTakes = useRef<{ over: string; takes: Takes } | null>(null)
  useEffect(() => {
    if (sentTakes.current && sentTakes.current.over !== savedTakesJson) sentTakes.current = null
  }, [savedTakesJson])
  const takes = sentTakes.current?.over === savedTakesJson ? sentTakes.current.takes : savedTakes
  const atOnce = Number(pending.at_once ?? takes.at_once)
  const saveTakes: SaveTakes = (next, key, choice, said) => {
    const sent = { over: savedTakesJson, takes: next }
    sentTakes.current = sent
    void send(key, choice, '/api/agent-mode', { takes: next }, () => said).then((ok) => {
      if (!ok && sentTakes.current === sent) sentTakes.current = null
    })
  }

  return (
    <Section title="Agent mode" description="Where Yardbell's AI works, and what it does there.">
      <div className="space-y-1.5 text-[12.5px] leading-relaxed text-muted-foreground">
        <p>
          <span className="font-medium text-foreground">Human</span> You follow each session and decide. Yardbell works as it always has.
        </p>
        <p>
          <span className="font-medium text-foreground">AI</span> {AI_LINE}
        </p>
        <p>In both, only you merge.</p>
      </div>
      <p data-agent-summary className="text-[13px] font-medium">
        {worksOn(ai, projects)}
      </p>

      <Group>
        <Row
          label="Everywhere"
          description="Every machine and folder, unless a machine or project below chooses otherwise."
          control={
            <Segmented<Choice>
              label="Agent mode everywhere"
              value={everywhere}
              onChange={(c) => void level('everywhere', c, '/api/agent-mode', { everywhere: c }, (n) => levelText('Everywhere', mode(c), n), () => true)}
              options={[
                ['human', 'Human'],
                ['ai', 'AI']
              ]}
            />
          }
        />
      </Group>

      <Group title="Machines">
        {machines.map((m) => {
          const value = (pending[`m:${m.name}`] as Choice) || ai.machines?.[m.name] || 'inherit'
          const shown = counts(state!, (machine) => machine === m.name)
          return (
            <Row
              key={m.name}
              label={m.name}
              description={machineMode(ai, m.name) === 'ai' && shown ? shown : undefined}
              control={
                <Segmented<Choice>
                  label={`Agent mode for ${m.name}`}
                  value={value}
                  onChange={(c) => void level(`m:${m.name}`, c, '/api/agent-mode', { machines: { [m.name]: mode(c) } }, (n) => levelText(m.name, mode(c), n), onMachine(m.name), ai.everywhere || 'human')}
                  options={[
                    ['human', 'Human'],
                    ['ai', 'AI'],
                    ['inherit', 'As everywhere']
                  ]}
                />
              }
            />
          )
        })}
      </Group>

      <Group
        title="Projects"
        action={
          <Button variant="outline" size="sm" onClick={() => setAdding(true)}>
            <FolderPlus className="size-3.5" /> Add project
          </Button>
        }
      >
        {projects.length === 0 ? (
          <Row label="No projects yet. Add one to choose its mode." />
        ) : (
          projects.map((p) => {
            const value = (pending[`p:${p.id}`] as Choice) || p.chosen || 'inherit'
            const lines = [`${p.machine} · ${p.path}`]
            if (p.mode === 'ai') {
              const shown = counts(state!, (_, id) => p.sessions.includes(id))
              if (shown) lines.push(shown)
            }
            if (ai.linear_to === p.id) lines.push('Linear tickets come here.')
            return (
              <Row
                key={p.id}
                label={p.name}
                description={lines.map((l, i) => (
                  <span key={i} className="block">
                    {l}
                  </span>
                ))}
                control={
                  <Segmented<Choice>
                    label={`Agent mode for ${p.name}`}
                    value={value}
                    onChange={(c) => void level(`p:${p.id}`, c, '/api/projects/mode', { id: p.id, mode: mode(c) }, (n) => switchedText(p.name, mode(c), n), under(p), around(ai, projects, p))}
                    options={[
                      ['human', 'Human'],
                      ['ai', 'AI'],
                      ['inherit', 'As its machine']
                    ]}
                  />
                }
              />
            )
          })
        )}
      </Group>

      <Group>
        <Row
          label="Linear tickets go to"
          description="Only this project gets Linear tickets."
          control={
            <select
              aria-label="Linear tickets go to"
              value={linearTo}
              onChange={(e) => {
                const to = e.target.value || null
                const name = projects.find((p) => p.id === to)?.name
                void send('linear', e.target.value, '/api/agent-mode', { linear_to: to }, () =>
                  name ? `Linear tickets go to ${name} now.` : 'Linear tickets go to no project now.'
                ).then((ok) => {
                  if (ok && to) void offerWaiting((w) => w.source === 'linear' && w.project === to)
                })
              }}
              className={cn(inputClass, 'w-56')}
            >
              <option value="">None</option>
              {projects.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} · {p.machine}
                </option>
              ))}
            </select>
          }
        />
      </Group>

      <TicketsFromLinear takes={takes} atOnce={atOnce} save={saveTakes} />

      {line && <WhenTheAiActs line={line} />}

      <AiRulesGroup machines={machines.map((m) => m.name)} seen={state?.ai?.rules_seen} />

      <Group>
        <SwitchRow
          label="Pause the AI"
          description="It decides nothing until you resume. The sessions go on."
          checked={Boolean(state?.ai?.paused)}
          onChange={(on) => void (on ? pauseAi() : resumeAi())}
        />
      </Group>
      <AddProject open={adding} state={state} onClose={() => setAdding(false)} />
    </Section>
  )
}
