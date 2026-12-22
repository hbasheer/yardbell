import { useCallback, useEffect, useRef, useState } from 'react'
import {
  ArrowDown,
  ArrowUp,
  Check,
  ChevronDown,
  ChevronRight,
  FolderInput,
  GripVertical,
  ListTodo,
  MoreHorizontal,
  SquareTerminal,
  Trash2,
  Workflow
} from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog'
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { MenuItems, type MenuEntry } from '@/components/ui/menu-items'
import { follow } from '@/dashboard/DashboardPage'
import { cn } from '@/lib/class-names'
import { confirmAction } from '@/lib/confirm'
import { ago, api } from '@/pipelines/model'
import { useQuery } from '@/pipelines/PipelinesPage'
import { EmptyState } from '@/settings/ui'
import { AiMark, HumanMark } from '@/shell/AiMark'
import type { NewSessionRequest } from '@/workspace/NewSession'
import { doneAgo, grouped, joined, placeOf, runHref, split, startedBy, task, type Group, type Heading, type Todo, type TodoList } from './model'

const REFRESH = 10000
const field =
  'w-full resize-none rounded-md border border-input bg-background/50 px-3 py-2 text-sm leading-relaxed outline-none placeholder:text-muted-foreground/70 focus-visible:ring-[3px] focus-visible:ring-ring/50'
const select = 'h-9 min-w-0 rounded-md border border-input bg-background/50 px-2 text-sm outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50'

type Act = (work: () => Promise<unknown>) => Promise<boolean>
type How = 'session' | 'run'
type Pipeline = { id: string; name: string }

const rowsOf = (text: string) => Math.min(8, Math.max(1, text.split('\n').length))

function ProjectSelect({
  label,
  value,
  headings,
  also,
  onChange
}: {
  label: string
  value: string
  headings: Heading[]
  also?: string
  onChange: (id: string) => void
}) {
  return (
    <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} className={select}>
      <option value="">No project yet</option>
      {headings.map((h) => (
        <option key={h.id} value={h.id}>
          {h.name} · {h.machine}
        </option>
      ))}
      {also && !headings.some((h) => h.id === also) && <option value={also}>{also} (no longer a project)</option>}
    </select>
  )
}

function AddBox({ headings, project, onProject, act }: { headings: Heading[]; project: string; onProject: (id: string) => void; act: Act }) {
  const [text, setText] = useState('')
  const [busy, setBusy] = useState(false)
  const add = async () => {
    const { title, notes } = split(text)
    if (!title || busy) return
    setBusy(true)
    if (await act(() => api('POST', '/api/todos/add', { project: project || null, title, notes }))) setText('')
    setBusy(false)
  }
  return (
    <div className="grid gap-1.5">
      <div className="flex flex-wrap items-start gap-2">
        <textarea
          aria-label="Add a to do"
          placeholder="Add a to do…"
          rows={rowsOf(text)}
          value={text}
          readOnly={busy}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== 'Enter' || e.shiftKey || e.nativeEvent.isComposing) return
            e.preventDefault()
            void add()
          }}
          className={cn(field, 'min-w-0 flex-1 basis-72 py-1.5')}
        />
        <ProjectSelect label="Project for the new item" value={project} headings={headings} onChange={onProject} />
      </div>
      {text && (
        <p className="text-xs text-muted-foreground">
          Enter adds it at the bottom of its project. Shift+Enter starts a new line, and lines after the first are notes.
        </p>
      )}
    </div>
  )
}

function Editor({ todo, headings, act, onClose }: { todo: Todo; headings: Heading[]; act: Act; onClose: () => void }) {
  const [text, setText] = useState(() => joined(todo))
  const [project, setProject] = useState(todo.project ?? '')
  const save = async () => {
    const { title, notes } = split(text)
    if (!title) return
    if (await act(() => api('POST', '/api/todos/edit', { id: todo.id, title, notes, project: project || null }))) onClose()
  }
  return (
    <div className="grid gap-2 px-3 py-2.5">
      <textarea
        aria-label="Edit the item"
        autoFocus
        rows={Math.max(2, rowsOf(text))}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Escape') onClose()
          if (e.key !== 'Enter' || e.shiftKey || e.nativeEvent.isComposing) return
          e.preventDefault()
          void save()
        }}
        className={field}
      />
      <div className="flex flex-wrap items-center gap-2">
        <ProjectSelect label="Project of the item" value={project} headings={headings} also={todo.project} onChange={setProject} />
        <span className="flex-1" />
        <Button size="sm" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button size="sm" disabled={!split(text).title} onClick={save}>
          Save
        </Button>
      </div>
    </div>
  )
}

function Line({
  todo,
  onOpenSession,
  onStart,
  act
}: {
  todo: Todo
  onOpenSession: (machine: string, name: string) => void
  onStart: (todo: Todo, how: How) => void
  act: Act
}) {
  const s = todo.started
  const link = 'text-foreground underline-offset-2 hover:underline'
  const toRun = (run: string) => (
    <a
      href={runHref(todo.pipeline || '', run)}
      className={link}
      onClick={(e) => {
        if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey) return
        e.preventDefault()
        follow(e.currentTarget.href)
      }}
    >
      {s?.run === run ? `run ${run}` : 'Open the run'}
    </a>
  )
  const parts: React.ReactNode[] = []
  if (todo.session_ended)
    return (
      <p data-todo-line className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
        <span>The session ended</span>
        <Button size="xs" variant="outline" onClick={() => act(() => api('POST', '/api/todos/done', { id: todo.id }))}>
          Done
        </Button>
        {!todo.gone && (
          <Button size="xs" variant="outline" onClick={() => onStart(todo, 'session')}>
            Start again
          </Button>
        )}
      </p>
    )
  if (todo.state === 'started' && s) {
    parts.push(startedBy(s))
    if (s.session && s.machine)
      parts.push(
        <>
          session{' '}
          <button type="button" className={link} onClick={() => onOpenSession(s.machine!, s.session!)}>
            {s.machine}/{s.session}
          </button>
        </>
      )
    if (s.run) parts.push(todo.pipeline ? toRun(s.run) : `run ${s.run}`)
    parts.push(ago(s.at))
  } else if (todo.note) {
    parts.push(todo.note)
    if (todo.note_run && todo.pipeline) parts.push(toRun(todo.note_run))
  } else if (todo.by === 'dispatch') {
    parts.push('Added by Dispatch')
  }
  if (!parts.length) return null
  return (
    <p data-todo-line className="text-xs text-muted-foreground">
      {parts.map((part, i) => (
        <span key={i}>
          {i > 0 && ' · '}
          {part}
        </span>
      ))}
    </p>
  )
}

function Item({
  todo,
  n,
  last,
  headings,
  act,
  editing,
  onEdit,
  onOpenSession,
  onStart,
  drag
}: {
  todo: Todo
  n: number | null
  last: boolean
  headings: Heading[]
  act: Act
  editing: boolean
  onEdit: (on: boolean) => void
  onOpenSession: (machine: string, name: string) => void
  onStart: (todo: Todo, how: How) => void
  drag?: { start: () => void; end: () => void; mark: 'top' | 'bottom' | null }
}) {
  const done = todo.state === 'done'
  const move = (index: number) => act(() => api('POST', '/api/todos/move', { id: todo.id, index }))
  const remove = async () => {
    const sure = await confirmAction({ title: `Delete ${todo.label}?`, body: `"${todo.title}" goes for good.`, confirm: 'Delete', danger: true })
    if (sure) await act(() => api('POST', '/api/todos/delete', { id: todo.id }))
  }
  const items: MenuEntry[] = [
    todo.gone && { label: 'Move to…', icon: FolderInput, onSelect: () => onEdit(true) },
    !todo.gone && n !== null && n > 1 && { label: 'Move up', icon: ArrowUp, onSelect: () => move(n - 2) },
    !todo.gone && n !== null && !last && { label: 'Move down', icon: ArrowDown, onSelect: () => move(n) },
    'separator',
    { label: 'Done', icon: Check, onSelect: () => act(() => api('POST', '/api/todos/done', { id: todo.id })) }
  ]
  return (
    <li
      data-todo={todo.id}
      draggable={Boolean(drag) && !editing}
      onDragStart={(e) => {
        if (!drag) return
        e.dataTransfer.effectAllowed = 'move'
        e.dataTransfer.setData('text/plain', todo.label)
        drag.start()
      }}
      onDragEnd={drag?.end}
      className={cn(
        'group/todo grid grid-cols-[minmax(0,1fr)]',
        drag?.mark === 'top' && 'shadow-[inset_0_2px_0_var(--ring)]',
        drag?.mark === 'bottom' && 'shadow-[inset_0_-2px_0_var(--ring)]'
      )}
    >
      {editing ? (
        <Editor todo={todo} headings={headings} act={act} onClose={() => onEdit(false)} />
      ) : (
        <div className="flex items-start gap-2 px-3 py-2">
          <span className="relative mt-px flex h-5 w-5 shrink-0 items-center justify-center text-xs text-muted-foreground tabular-nums">
            {n !== null ? (
              <>
                <span data-todo-number className={cn(drag && 'group-hover/todo:invisible')}>
                  {n}
                </span>
                {drag && <GripVertical aria-hidden className="invisible absolute size-3.5 cursor-grab group-hover/todo:visible" />}
              </>
            ) : (
              <Check aria-hidden className="size-3.5" />
            )}
          </span>
          <div className="grid min-w-0 flex-1 gap-0.5">
            <button
              type="button"
              title="Edit"
              onClick={() => onEdit(true)}
              className="grid min-w-0 gap-0.5 rounded-sm text-left outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
            >
              <span data-todo-title className={cn('text-[13px] leading-5 font-medium break-words', done && 'text-muted-foreground')}>
                {todo.title}
              </span>
              {todo.notes && <span className="line-clamp-2 text-xs whitespace-pre-line text-muted-foreground">{todo.notes}</span>}
            </button>
            {todo.gone && <p className="truncate text-xs text-muted-foreground">Was in {todo.project}</p>}
            {done ? (
              <p className="text-xs text-muted-foreground">{doneAgo(todo.done_at)}</p>
            ) : (
              <Line todo={todo} onOpenSession={onOpenSession} onStart={onStart} act={act} />
            )}
          </div>
          <div className="flex shrink-0 items-center gap-0.5">
            {todo.state === 'open' && !todo.gone && (
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button size="xs" variant="outline" aria-label={`Start ${todo.label}`} className="mr-1">
                    Start <ChevronDown />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  <MenuItems
                    as="dropdown"
                    items={[
                      { label: 'Start a session', icon: SquareTerminal, onSelect: () => onStart(todo, 'session') },
                      { label: 'Run a pipeline…', icon: Workflow, onSelect: () => onStart(todo, 'run') }
                    ]}
                  />
                </DropdownMenuContent>
              </DropdownMenu>
            )}
            {done && (
              <Button size="xs" variant="ghost" onClick={() => act(() => api('POST', '/api/todos/reopen', { id: todo.id }))}>
                Put back
              </Button>
            )}
            {!done && (
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button size="icon-xs" variant="ghost" title="More" aria-label={`More for ${todo.label}`} className="text-muted-foreground">
                    <MoreHorizontal className="size-3.5" />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  <MenuItems as="dropdown" items={items} />
                </DropdownMenuContent>
              </DropdownMenu>
            )}
            <Button
              size="icon-xs"
              variant="ghost"
              title="Delete"
              aria-label={`Delete ${todo.label}`}
              className="text-muted-foreground hover:text-destructive focus-visible:text-destructive"
              onClick={remove}
            >
              <Trash2 className="size-3.5" />
            </Button>
          </div>
        </div>
      )}
    </li>
  )
}

function Section({
  group,
  headings,
  act,
  chosen,
  onOpenSession,
  onStart
}: {
  group: Group
  headings: Heading[]
  act: Act
  chosen: boolean
  onOpenSession: (machine: string, name: string) => void
  onStart: (todo: Todo, how: How) => void
}) {
  const [editing, setEditing] = useState<number | null>(null)
  const [showDone, setShowDone] = useState(false)
  // Refs, since the events of one drag can come faster than the page draws between them.
  const dragged = useRef<number | null>(null)
  const target = useRef<number | null>(null)
  const [at, setAt] = useState<number | null>(null)
  const aim = (i: number | null) => {
    target.current = i
    setAt(i)
  }
  const stop = () => {
    dragged.current = null
    aim(null)
  }
  const here = useRef<HTMLElement>(null)
  useEffect(() => {
    if (chosen) here.current?.scrollIntoView({ block: 'start' })
  }, [chosen])
  const h = group.heading
  const edit = (id: number) => (on: boolean) => setEditing(on ? id : null)
  const card = 'rounded-xl border border-border bg-card [&>li+li]:border-t [&>li+li]:border-border/60'
  const drop = () => {
    const id = dragged.current
    const from = group.open.findIndex((t) => t.id === id)
    const to = target.current
    stop()
    if (from < 0 || to === null) return
    const index = to > from ? to - 1 : to
    if (index !== from) void act(() => api('POST', '/api/todos/move', { id, index }))
  }
  return (
    <section ref={here} data-todo-group={group.key} aria-label={group.name} className="grid scroll-mt-4 gap-2">
      <h2 className="flex min-w-0 items-center gap-2 px-1 text-[13px] font-semibold">
        <span className="min-w-0 truncate">
          {group.name}
          {h && <span className="font-normal text-muted-foreground"> · {h.machine}</span>}
        </span>
        <span className="flex-1" />
        {h && (h.mode === 'ai' ? <AiMark driver="ai" title="The AI works here. It does not take items from this list yet, so start them yourself." /> : <HumanMark />)}
      </h2>
      {group.open.length > 0 ? (
        <ul
          data-todo-open
          className={card}
          onDragOver={(e) => {
            if (dragged.current === null) return
            e.preventDefault()
            const rows = [...e.currentTarget.children] as HTMLElement[]
            const i = rows.findIndex((r) => e.clientY < r.getBoundingClientRect().top + r.offsetHeight / 2)
            aim(i < 0 ? rows.length : i)
          }}
          onDrop={(e) => {
            if (dragged.current === null) return
            e.preventDefault()
            drop()
          }}
        >
          {group.open.map((t, i) => (
            <Item
              key={t.id}
              todo={t}
              n={i + 1}
              last={i === group.open.length - 1}
              headings={headings}
              act={act}
              editing={editing === t.id}
              onEdit={edit(t.id)}
              onOpenSession={onOpenSession}
              onStart={onStart}
              drag={
                group.open.length > 1 && !group.gone
                  ? {
                      start: () => (dragged.current = t.id),
                      end: stop,
                      mark: at === i ? 'top' : at === i + 1 && i === group.open.length - 1 ? 'bottom' : null
                    }
                  : undefined
              }
            />
          ))}
        </ul>
      ) : (
        !group.done.length && <p className="px-1 text-xs text-muted-foreground">Nothing to do here yet. Add one above.</p>
      )}
      {group.done.length > 0 && (
        <div data-todo-done className="grid gap-2">
          <button
            type="button"
            aria-expanded={showDone}
            onClick={() => setShowDone(!showDone)}
            className="flex items-center gap-1.5 justify-self-start rounded-md px-1 text-xs font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50"
          >
            <ChevronRight aria-hidden className={cn('size-3.5 transition-transform', showDone && 'rotate-90')} />
            Done <span className="tabular-nums">({group.done.length})</span>
          </button>
          {showDone && (
            <ul className={card}>
              {group.done.map((t) => (
                <Item
                  key={t.id}
                  todo={t}
                  n={null}
                  last
                  headings={headings}
                  act={act}
                  editing={editing === t.id}
                  onEdit={edit(t.id)}
                  onOpenSession={onOpenSession}
                  onStart={onStart}
                />
              ))}
            </ul>
          )}
        </div>
      )}
    </section>
  )
}

function StartDialog({
  todo,
  how,
  headings,
  onClose,
  onSession,
  onRan
}: {
  todo: Todo
  how: How
  headings: Heading[]
  onClose: () => void
  onSession: (todo: Todo) => void
  onRan: (pipeline: string) => void
}) {
  const [asked] = useState(() => !todo.project)
  const [saved, setSaved] = useState(todo.project ?? '')
  const [project, setProject] = useState(saved)
  const [pipelines, setPipelines] = useState<Pipeline[] | null>(how === 'run' ? null : [])
  const [pipeline, setPipeline] = useState('')
  const [unread, setUnread] = useState('')
  const [tries, setTries] = useState(0)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  useEffect(() => {
    if (how !== 'run') return
    setUnread('')
    api<{ pipelines: { definition: Pipeline & { steps?: unknown[] } }[] }>('GET', '/api/pipelines')
      .then(({ pipelines }) => {
        const usable = (pipelines || []).map((p) => p.definition).filter((p) => p.steps?.length)
        setPipelines(usable)
        setPipeline(usable[0]?.id || '')
      })
      .catch((e) => setUnread((e as Error).message))
  }, [how, tries])
  const heading = headings.find((h) => h.id === project)
  const ready = Boolean(project) && !busy && (how === 'session' || Boolean(pipeline))
  const submit = async () => {
    if (!ready) return
    setBusy(true)
    setError('')
    try {
      if (project !== saved) {
        await api('POST', '/api/todos/edit', { id: todo.id, title: todo.title, notes: todo.notes ?? '', project })
        setSaved(project)
      }
      if (how === 'session') return onSession({ ...todo, project })
      await api('POST', '/api/todos/run', { id: todo.id, pipeline })
      onRan(pipelines?.find((p) => p.id === pipeline)?.name || pipeline)
    } catch (e) {
      setError((e as Error).message)
      setBusy(false)
    }
  }
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="gap-4 sm:max-w-md">
        <DialogTitle>{how === 'run' ? `Run a pipeline for ${todo.label}` : `Start a session for ${todo.label}`}</DialogTitle>
        <DialogDescription className="text-xs">
          {asked ? `"${todo.title}" has no project yet. Pick the project it is worked in, and it moves there.` : "The item becomes the run's ticket."}
        </DialogDescription>
        {asked && (
          <label className="grid gap-1">
            <span className="text-xs font-medium text-muted-foreground">Project</span>
            <select aria-label="Project to work in" value={project} onChange={(e) => setProject(e.target.value)} className={select}>
              <option value="" disabled>
                Pick a project
              </option>
              {headings.map((h) => (
                <option key={h.id} value={h.id}>
                  {h.name} · {h.machine}
                </option>
              ))}
            </select>
          </label>
        )}
        {how === 'run' &&
          (pipelines === null ? (
            unread ? (
              <p role="alert" className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-destructive">
                <span>Your pipelines could not be read: {unread}</span>
                <Button size="xs" variant="outline" onClick={() => setTries(tries + 1)}>
                  Try again
                </Button>
              </p>
            ) : (
              <p className="text-xs text-muted-foreground">Reading your pipelines…</p>
            )
          ) : pipelines.length ? (
            <label className="grid gap-1">
              <span className="text-xs font-medium text-muted-foreground">Pipeline</span>
              <select aria-label="Pipeline" value={pipeline} onChange={(e) => setPipeline(e.target.value)} className={select}>
                {pipelines.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
              {heading && (
                <small className="text-[11.5px] text-muted-foreground">
                  The run works in {heading.name} on {heading.machine}.
                </small>
              )}
            </label>
          ) : (
            <p className="text-xs text-muted-foreground">You have no pipelines with steps yet. Make one on the Pipelines page.</p>
          ))}
        {error && (
          <p role="alert" className="text-xs text-destructive">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={!ready} onClick={submit}>
            {how === 'session' ? 'Next' : busy ? 'Starting…' : 'Start the run'}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  )
}

type Props = {
  updated: number
  collapsed: boolean
  onOpenSession: (machine: string, name: string) => void
  onStartSession: (request: NewSessionRequest) => void
}

export function TodoPage({ updated, collapsed, onOpenSession, onStartSession }: Props) {
  const [data, setData] = useState<TodoList | null>(null)
  const [error, setError] = useState('')
  const [query] = useQuery()
  const chosen = query.get('project')
  const [project, setProject] = useState(chosen ?? '')
  useEffect(() => setProject(chosen ?? ''), [chosen])
  const read = useCallback(async () => {
    try {
      setData(await api<TodoList>('GET', '/api/todos'))
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
  }, [])
  useEffect(() => void read(), [read, updated])
  useEffect(() => {
    const again = setInterval(() => document.visibilityState === 'visible' && read(), REFRESH)
    return () => clearInterval(again)
  }, [read])
  const act: Act = async (work) => {
    let worked = true
    try {
      await work()
    } catch (e) {
      worked = false
      toast.error((e as Error).message)
    }
    await read()
    return worked
  }
  const [starting, setStarting] = useState<{ id: number; how: How } | null>(null)
  const session = (todo: Todo) => {
    const place = placeOf(todo.project)
    onStartSession({ machine: place?.machine || todo.started?.machine, path: place?.path, task: task(todo), todo: todo.id })
  }
  const start = (todo: Todo, how: How) => (how === 'session' && todo.project ? session(todo) : setStarting({ id: todo.id, how }))
  const startingTodo = starting && data?.items.find((t) => t.id === starting.id)

  const headings = data?.projects ?? []
  const groups = data ? grouped(data, chosen) : []
  const open = data?.items.filter((t) => t.state !== 'done').length ?? 0
  return (
    <div data-todo-page className="flex h-full min-h-0 flex-col bg-background">
      <header className="shrink-0 border-b border-border/60">
        <div className={cn('flex min-h-12 w-full items-center gap-3 px-3 md:px-5', collapsed && 'pl-10 md:pl-10')}>
          <h1 className="text-sm font-semibold">To do</h1>
          {open > 0 && <span className="text-xs text-muted-foreground tabular-nums">{open} open</span>}
        </div>
      </header>
      <div className="scrollbar-sleek min-h-0 flex-1 overflow-auto">
        <div className="mx-auto grid w-full max-w-[920px] grid-cols-[minmax(0,1fr)] gap-6 px-3 pt-4 pb-10 md:px-5">
          <AddBox headings={headings} project={project} onProject={setProject} act={act} />
          {error && (
            <p role="alert" className="text-[13px] text-destructive">
              The list could not be read: {error}
            </p>
          )}
          {data?.stopped && <p className="text-[13px] text-muted-foreground">Everything is stopped, so nothing starts until you resume.</p>}
          {data && !groups.length && (
            <EmptyState icon={ListTodo} title="Nothing to do yet">
              Add what you want done, in a project or with no project yet. Start it as a session when you are ready.
            </EmptyState>
          )}
          {groups.map((g) => (
            <Section key={g.key} group={g} headings={headings} act={act} chosen={g.key === chosen} onOpenSession={onOpenSession} onStart={start} />
          ))}
          {starting && startingTodo && (
            <StartDialog
              key={starting.id}
              todo={startingTodo}
              how={starting.how}
              headings={headings}
              onClose={() => setStarting(null)}
              onSession={(todo) => {
                setStarting(null)
                session(todo)
                void read()
              }}
              onRan={(pipeline) => {
                setStarting(null)
                toast.success(`Started ${pipeline} for ${startingTodo.label}`)
                void read()
              }}
            />
          )}
        </div>
      </div>
    </div>
  )
}
